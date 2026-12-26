use super::*;
fn primary_image_dimensions(ctx: &Context, attribute: &str) -> [Option<String>; 2] {
    let mut dimensions = [None, None];
    let mut attached = false;
    for meta in ctx.select("head meta[property], head meta[name]") {
        let element = meta.value();
        let key = element
            .attr("property")
            .or_else(|| element.attr("name"))
            .unwrap_or("");
        if key.eq_ignore_ascii_case("og:image") || key.eq_ignore_ascii_case("og:image:url") {
            if attached {
                break;
            }
            if element.attr(attribute) != Some(key) {
                continue;
            }
            attached = true;
        } else if attached {
            let index = match key {
                "og:image:width" => 0,
                "og:image:height" => 1,
                key if key.starts_with("og:image:") => continue,
                key if key.starts_with("og:") => break,
                _ => continue,
            };
            if dimensions[index].is_none() {
                dimensions[index] = element
                    .attr("content")
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned);
            }
        }
    }
    dimensions
}
fn canonical_identity(mut url: url::Url) -> Option<url::Url> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_fragment(None);
    Some(url)
}

fn compare_canonical(ctx: &Context) -> Value {
    let id = "social-og-url-canonical";
    let share = ctx
        .open_graph("og:url")
        .map(|(value, _)| value)
        .filter(|v| !v.is_empty());
    let canonical = ctx
        .attr("head link[rel=canonical]", "href")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    match (share, canonical) {
        (None, None) => warn(
            id,
            "Add og:url and a canonical URL for a consistent share identifier",
            json!({"hasOgUrl":false,"hasCanonical":false}),
        ),
        (None, Some(canonical)) => fail(
            id,
            format!("Missing og:url. The declared canonical is {canonical}"),
            json!({"hasOgUrl":false,"hasCanonical":true,"canonical":canonical}),
        ),
        (Some(share), None) => warn(
            id,
            "og:url exists but no canonical URL is available for comparison",
            json!({"hasOgUrl":true,"hasCanonical":false,"ogUrl":share}),
        ),
        (Some(share), Some(canonical)) => {
            let share_url = url::Url::parse(&share).ok().and_then(canonical_identity);
            let canonical_url = ctx
                .document_url()
                .join(&canonical)
                .ok()
                .and_then(canonical_identity);
            let mut details =
                json!({"hasOgUrl":true,"hasCanonical":true,"ogUrl":share,"canonical":canonical});
            match (share_url, canonical_url) {
                (Some(share_url), Some(canonical_url)) if share_url == canonical_url => {
                    details["match"] = json!(true);
                    pass(id, "og:url matches canonical URL", details)
                }
                (Some(share_url), Some(canonical_url)) => {
                    details["match"] = json!(false);
                    details["normalizedOgUrl"] = json!(share_url);
                    details["normalizedCanonical"] = json!(canonical_url);
                    fail(
                        id,
                        format!("og:url ({share}) does not match canonical URL ({canonical})"),
                        details,
                    )
                }
                (share_url, canonical_url) => {
                    details["match"] = json!(false);
                    details["invalidOgUrl"] = json!(share_url.is_none());
                    details["invalidCanonical"] = json!(canonical_url.is_none());
                    fail(
                        id,
                        "A declared share or canonical URL cannot identify an HTTP or HTTPS page",
                        details,
                    )
                }
            }
        }
    }
}

fn og_rule(ctx: &Context, key: &str, label: &str, field: &str, is_url: bool) -> Value {
    let id = format!("social-{}", key.replace(':', "-"));
    let Some((value, attr)) = ctx.open_graph(key) else {
        return fail(
            &id,
            format!("No <meta property=\"{key}\"> tag found in the document"),
            json!({"found":false}),
        );
    };
    if value.is_empty() {
        return fail(
            &id,
            format!("{label} tag exists but has no content"),
            json!({"found":true,"empty":true}),
        );
    }
    if is_url && !url::Url::parse(&value).is_ok_and(|u| ["http", "https"].contains(&u.scheme())) {
        return warn(
            &id,
            format!(
                "{label}{} is not a valid absolute URL: \"{value}\"",
                if key == "og:image" { " URL" } else { "" }
            ),
            json!({field:value,"isValidUrl":false}),
        );
    }
    let mut d = json!({"found":true,field:value});
    if is_url {
        d["isValidUrl"] = json!(true)
    }
    if attr == "name" {
        d["attribute"] = json!("name");
        return warn(
            &id,
            format!(
                "{label} is present but declared as <meta name=\"{key}\">; the Open Graph protocol specifies <meta property=\"{key}\">"
            ),
            d,
        );
    }
    pass(
        &id,
        format!(
            "{label} tag is present{}",
            if is_url { " with a valid URL" } else { "" }
        ),
        d,
    )
}
pub(super) fn run(ctx: &Context) -> Vec<Value> {
    let mut out = vec![
        og_rule(ctx, "og:title", "Open Graph title", "ogTitle", false),
        og_rule(
            ctx,
            "og:description",
            "Open Graph description",
            "ogDescription",
            false,
        ),
        og_rule(ctx, "og:image", "Open Graph image", "ogImage", true),
        og_rule(ctx, "og:url", "Open Graph URL", "ogUrl", true),
    ];
    let card = ctx
        .attr("head meta[name=\"twitter:card\"]", "content")
        .map(|s| s.trim().to_owned());
    let valid = ["summary", "summary_large_image", "app", "player"];
    out.push(match card {
        None => fail(
            "social-twitter-card",
            "No <meta name=\"twitter:card\"> tag found in the document",
            json!({"found":false}),
        ),
        Some(v) if v.is_empty() => fail(
            "social-twitter-card",
            "Twitter card tag exists but has no content",
            json!({"found":true,"empty":true}),
        ),
        Some(v) if !valid.contains(&v.as_str()) => warn(
            "social-twitter-card",
            format!(
                "Twitter card type \"{v}\" is not a recognized type. Valid types: {}",
                valid.join(", ")
            ),
            json!({"twitterCard":v,"isValidType":false,"validTypes":valid}),
        ),
        Some(v) => pass(
            "social-twitter-card",
            "Twitter card tag is present with a valid type",
            json!({"found":true,"twitterCard":v,"isValidType":true}),
        ),
    });
    out.push(compare_canonical(ctx));
    let mut values: Vec<(String, Vec<String>)> = vec![];
    for e in ctx.select("head meta[property],head meta[name]") {
        let k = e
            .value()
            .attr("property")
            .or(e.value().attr("name"))
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if !k.starts_with("og:") && !k.starts_with("twitter:") {
            continue;
        }
        let v = e.value().attr("content").unwrap_or("").trim().to_owned();
        if let Some((_, vs)) = values.iter_mut().find(|(s, _)| s == &k) {
            if !vs.contains(&v) {
                vs.push(v)
            }
        } else {
            values.push((k, vec![v]))
        }
    }
    let arrays = re(
        r"^(?:og:image(?::(?:url|secure_url|type|width|height|alt))?|og:video(?::.*)?|og:audio(?::.*)?|og:locale:alternate|article:tag|article:author)$",
    );
    let conflicting: Vec<_> = values
        .iter()
        .filter(|(k, v)| v.len() > 1 && !arrays.is_match(k))
        .map(|(k, v)| json!({"property":k,"values":v}))
        .collect();
    out.push(if values.is_empty(){not_measured("social-meta-multiple","No Open Graph or Twitter tags on this page",Value::Null,"not-applicable")}else if conflicting.is_empty(){pass("social-meta-multiple","Each social property has one value",json!({"properties":values.len()}))}else{warn("social-meta-multiple",format!("Declared more than once with different values: {}",conflicting.iter().map(|v|v["property"].as_str().unwrap_or("")).collect::<Vec<_>>().join(", ")),json!({"conflicting":conflicting,"recommendation":"Keep one tag per property; platforms pick differently when there are several."}))});
    let names = ctx
        .select("head meta[name]")
        .iter()
        .filter(|e| {
            e.value()
                .attr("name")
                .unwrap_or("")
                .to_lowercase()
                .starts_with("twitter:")
        })
        .count();
    let props: Vec<_> = ctx
        .select("head meta[property]")
        .iter()
        .filter_map(|e| e.value().attr("property").map(str::to_lowercase))
        .filter(|s| s.starts_with("twitter:"))
        .collect();
    out.push(if names+props.len()==0{not_measured("social-twitter-attribute","No Twitter card tags on this page",Value::Null,"not-applicable")}else if props.is_empty(){pass("social-twitter-attribute","Twitter card tags are declared with name=",json!({"tags":names}))}else{warn("social-twitter-attribute",format!("{} declared with property= instead of name=",props.join(", ")),json!({"properties":props,"recommendation":"Write Twitter card tags as <meta name=\"twitter:...\" content=\"...\">."}))});
    out.push(share_buttons(ctx));
    out.push(profiles(ctx));
    out.push(duplicate_og(ctx));
    out.extend(share_images(ctx));
    out
}
fn share_buttons(ctx: &Context) -> Value {
    let patterns = [
        ("Facebook", r"facebook\.com/(?:share|sharer|dialog/share)"),
        ("Twitter/X", r"(?:twitter|x)\.com/(?:intent/tweet|share)"),
        ("LinkedIn", r"linkedin\.com/(?:share|sharing/share-offsite)"),
        ("Pinterest", r"pinterest\.com/pin/create"),
        ("Reddit", r"reddit\.com/submit"),
        ("WhatsApp", r"(?:wa\.me/|whatsapp\.com/send)"),
        ("Telegram", r"(?:t|telegram)\.me/share"),
        ("Email", r"mailto:\?.*subject="),
    ];
    let mut platforms = vec![];
    let mut links = vec![];
    let document_url = ctx.document_url();
    for e in ctx.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let Ok(url) = document_url.join(href) else {
            continue;
        };
        let candidate = match url.scheme() {
            "http" | "https" => {
                let host = url.host_str().unwrap_or("");
                let host = host
                    .strip_prefix("www.")
                    .or_else(|| host.strip_prefix("m."))
                    .unwrap_or(host);
                format!("{host}{}", url.path())
            }
            "mailto" => url.to_string(),
            _ => continue,
        };
        for (p, r) in patterns {
            if re(&format!("(?i)^{r}")).is_match(&candidate) {
                if !platforms.contains(&p) {
                    platforms.push(p)
                }
                if links.len() < 10 {
                    links.push(href.to_owned())
                }
                break;
            }
        }
    }
    let container=ctx.has("[class*=share],[class*=sharing],[id*=share],.addthis_toolbox,.addtoany_share,.sharethis-inline,[class*=addtoany],[aria-label*=share],[aria-label*=Share],[data-share],[data-social-share]");
    let script = ctx.select("script[src]").iter().any(|e| {
        re("(?i)addthis|sharethis|addtoany|socialshare")
            .is_match(e.value().attr("src").unwrap_or(""))
    });
    let n = platforms.len();
    if n >= 2 {
        pass(
            "social-share-buttons",
            format!(
                "Found share buttons for {n} platforms: {}",
                platforms.join(", ")
            ),
            json!({"hasShareButtons":true,"platformCount":n,"platforms":platforms,"shareLinks":links.into_iter().take(5).collect::<Vec<_>>()}),
        )
    } else if container || script {
        pass(
            "social-share-buttons",
            "Social sharing widget detected",
            json!({"hasShareButtons":true,"hasShareContainer":container,"hasShareScript":script,"platforms":platforms}),
        )
    } else if n == 1 {
        warn(
            "social-share-buttons",
            format!(
                "Only found share button for {}. Consider adding more platforms (Facebook, Twitter/X, LinkedIn)",
                platforms[0]
            ),
            json!({"hasShareButtons":true,"platformCount":1,"platforms":platforms,"limitedPlatforms":true}),
        )
    } else {
        warn(
            "social-share-buttons",
            "No social sharing buttons detected. Add share buttons to encourage social engagement",
            json!({"hasShareButtons":false,"platformCount":0,"suggestion":"Add share buttons for Facebook, Twitter/X, and LinkedIn"}),
        )
    }
}
fn profile(href: &str) -> Option<&'static str> {
    let u = url::Url::parse(href).ok()?;
    if !["http", "https"].contains(&u.scheme()) {
        return None;
    }
    let host = u.host_str()?.trim_start_matches("www.");
    let p = u.path().trim_matches('/');
    let segments: Vec<_> = p.split('/').collect();
    if u.query().is_some() || u.fragment().is_some() {
        return None;
    }
    let platform = match host {
        "facebook.com" if segments.len() == 1 && !p.starts_with("share") => "Facebook",
        "twitter.com" | "x.com"
            if segments.len() == 1 && !p.starts_with("intent") && !p.starts_with("share") =>
        {
            "Twitter/X"
        }
        "instagram.com" if segments.len() == 1 => "Instagram",
        "linkedin.com" if segments.len() == 2 && ["company", "in"].contains(&segments[0]) => {
            "LinkedIn"
        }
        "youtube.com"
            if (segments.len() == 1 && p.starts_with('@'))
                || (segments.len() == 2 && ["channel", "c", "user"].contains(&segments[0])) =>
        {
            "YouTube"
        }
        "tiktok.com" if p.starts_with('@') => "TikTok",
        "pinterest.com" if segments.len() == 1 => "Pinterest",
        "github.com" if segments.len() == 1 => "GitHub",
        "threads.net" if p.starts_with('@') => "Threads",
        "bsky.app" if segments.len() == 2 && segments[0] == "profile" => "Bluesky",
        _ if segments.len() == 1 && p.starts_with('@') => "Mastodon",
        _ => return None,
    };
    if p.is_empty() { None } else { Some(platform) }
}
fn profiles(ctx: &Context) -> Value {
    let mut found = vec![];
    let mut platforms = vec![];
    let mut add = |href: &str| {
        if let Some(p) = profile(href)
            && !platforms.contains(&p)
        {
            platforms.push(p);
            found.push(json!({"platform":p,"url":href}));
        }
    };
    for script in json_scripts(ctx).iter().flatten() {
        let vals = script
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(script));
        for v in vals {
            for href in strings(&v["sameAs"]) {
                add(&href)
            }
        }
    }
    for container in [
        "header",
        "footer",
        "nav",
        "[class*=social]",
        "[class*=follow]",
        "[id*=social]",
        "[aria-label*=social]",
    ] {
        for e in ctx.select(&format!("{container} a[href]")) {
            add(e.value().attr("href").unwrap_or(""))
        }
    }
    drop(add);
    if found.is_empty() {
        for e in ctx.select("a[href]") {
            let href = e.value().attr("href").unwrap_or("");
            if let Some(p) = profile(href)
                && !platforms.contains(&p)
            {
                platforms.push(p);
                found.push(json!({"platform":p,"url":href}));
            }
        }
    }
    let n = found.len();
    if n >= 3 {
        pass(
            "social-profiles",
            format!(
                "Found links to {n} social profiles: {}",
                platforms.join(", ")
            ),
            json!({"hasProfiles":true,"profileCount":n,"profiles":found.into_iter().take(10).collect::<Vec<_>>()}),
        )
    } else if n > 0 {
        warn(
            "social-profiles",
            format!(
                "Only {n} social profile{} found ({}). Consider adding more for brand presence",
                if n == 1 { "" } else { "s" },
                platforms.join(", ")
            ),
            json!({"hasProfiles":true,"profileCount":n,"profiles":found,"suggestion":"Add links to major platforms like Facebook, Twitter/X, Instagram, or LinkedIn"}),
        )
    } else {
        warn(
            "social-profiles",
            "No social media profile links found. Add links to your social profiles in header/footer",
            json!({"hasProfiles":false,"profileCount":0,"suggestion":"Add social profile links in header/footer and include sameAs in Organization schema"}),
        )
    }
}
fn duplicate_og(ctx: &Context) -> Value {
    let id = "social-duplicate-og";
    if ctx.peer_count() == 0 {
        return not_measured(
            id,
            "Needs other pages to compare against - run with --crawl",
            Value::Null,
            "needs-crawl",
        );
    }
    if let Some(reason) = own_eligibility(ctx, id) {
        return not_measured(
            id,
            format!("Not compared: {reason}"),
            Value::Null,
            "not-compared",
        );
    }
    let title = ctx.open_graph("og:title").map(|v| v.0).unwrap_or_default();
    let desc = ctx
        .open_graph("og:description")
        .map(|v| v.0)
        .unwrap_or_default();
    if title.is_empty() && desc.is_empty() {
        return not_measured(
            id,
            "No og:title or og:description on this page",
            Value::Null,
            "not-applicable",
        );
    }
    let matching = |field: &'static str, value: &str| {
        if value.is_empty() {
            return crate::peers::Matches::default();
        }
        crate::config::matching_crawl_urls(
            ctx,
            id,
            &normalize(value),
            crate::peers::Comparison::Social(field),
            |page| {
                let url = page["url"].as_str().unwrap_or("");
                let document = ctx.peer_html(page).unwrap_or_default().into_context(url);
                document.open_graph(field).map(|v| normalize(&v.0))
            },
        )
    };
    let same_title = matching("og:title", &title);
    let same_desc = matching("og:description", &desc);
    if same_title.count == 0 && same_desc.count == 0 {
        return pass(
            id,
            "og:title and og:description are unique across the crawl",
            Value::Null,
        );
    }
    let mut parts = vec![];
    let mut d = json!({"recommendation":"Write a share title and description for each page."});
    if same_title.count != 0 {
        parts.push(format!(
            "og:title is shared with {} other page(s)",
            same_title.count
        ));
        d["ogTitle"] = json!(title);
        d["sameTitleUrls"] = same_title.evidence();
    }
    if same_desc.count != 0 {
        parts.push(format!(
            "og:description is shared with {} other page(s)",
            same_desc.count
        ));
        d["ogDescription"] = json!(desc);
        d["sameDescriptionUrls"] = same_desc.evidence();
    }
    warn(id, parts.join("; "), d)
}
fn image_header(b: &[u8]) -> (&'static str, Option<(u32, u32)>) {
    fn b16(b: &[u8], i: usize) -> u32 {
        u16::from_be_bytes([b[i], b[i + 1]]) as u32
    }
    fn l16(b: &[u8], i: usize) -> u32 {
        u16::from_le_bytes([b[i], b[i + 1]]) as u32
    }
    fn b32(b: &[u8], i: usize) -> u32 {
        u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
    }
    let sized = |f, w, h| {
        if w > 0 && h > 0 {
            (f, Some((w, h)))
        } else {
            (f, None)
        }
    };
    if b.len() >= 24 && b[..8] == [137, 80, 78, 71, 13, 10, 26, 10] && &b[12..16] == b"IHDR" {
        return sized("png", b32(b, 16), b32(b, 20));
    }
    if b.len() >= 10 && (&b[..6] == b"GIF87a" || &b[..6] == b"GIF89a") {
        return sized("gif", l16(b, 6), l16(b, 8));
    }
    if b.len() >= 3 && b[..3] == [255, 216, 255] {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 255 {
                return ("jpeg", None);
            }
            let m = b[i + 1];
            if m == 255 {
                i += 1;
                continue;
            }
            if [
                0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf,
            ]
            .contains(&m)
            {
                return sized("jpeg", b16(b, i + 7), b16(b, i + 5));
            }
            if (0xd0..=0xd9).contains(&m) || m == 1 {
                i += 2
            } else {
                i += 2 + b16(b, i + 2) as usize
            }
        }
        return ("jpeg", None);
    }
    if b.len() >= 16 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        if b.len() < 30 {
            return ("webp", None);
        }
        match &b[12..16] {
            b"VP8 " => return sized("webp", l16(b, 26) & 0x3fff, l16(b, 28) & 0x3fff),
            b"VP8L" => {
                return sized(
                    "webp",
                    1 + (((b[22] as u32 & 0x3f) << 8) | b[21] as u32),
                    1 + (((b[24] as u32 & 15) << 10)
                        | ((b[23] as u32) << 2)
                        | ((b[22] as u32 & 0xc0) >> 6)),
                );
            }
            b"VP8X" => {
                return sized(
                    "webp",
                    1 + (b[24] as u32 | ((b[25] as u32) << 8) | ((b[26] as u32) << 16)),
                    1 + (b[27] as u32 | ((b[28] as u32) << 8) | ((b[29] as u32) << 16)),
                );
            }
            _ => return ("webp", None),
        }
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" && (&b[8..12] == b"avif" || &b[8..12] == b"avis") {
        return ("avif", None);
    }
    let t = String::from_utf8_lossy(&b[..b.len().min(512)]);
    if re(r"(?is)^\s*(?:<\?xml[^>]*>\s*)?(?:<!--.*?-->\s*)*<svg[\s>]").is_match(&t) {
        return ("svg", None);
    }
    ("unknown", None)
}
fn share_images(ctx: &Context) -> Vec<Value> {
    let reachable = ctx.rule_enabled("social-og-image-reachable");
    let size_enabled = ctx.rule_enabled("social-og-image-size");
    if !reachable && !size_enabled {
        return vec![];
    }
    let primary_image = ctx
        .open_graph("og:image")
        .filter(|(value, _)| !value.is_empty());
    let [width, height] = primary_image.as_ref().map_or([None, None], |(_, attr)| {
        primary_image_dimensions(ctx, attr)
    });
    let dimensions = [width.as_ref(), height.as_ref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let need_size = size_enabled
        && !dimensions.is_empty()
        && dimensions
            .iter()
            .all(|v| v.parse::<u32>().is_ok_and(|n| n > 0));
    let mut images = vec![];
    if let Some((s, _)) = primary_image
        && let Some(u) = ctx
            .resolve(&s)
            .filter(|u| ["http", "https"].contains(&u.scheme()))
    {
        images.push(("og:image", u.to_string(), false))
    }
    let twitter=ctx.attr("head meta[name=\"twitter:image\" i],head meta[property=\"twitter:image\" i],head meta[name=\"twitter:image:src\" i]","content");
    if let Some(s) = twitter.filter(|value| !value.trim().is_empty())
        && let Some(u) = ctx
            .resolve(s.trim())
            .filter(|u| ["http", "https"].contains(&u.scheme()))
        && !images.iter().any(|(_, s, _)| s == u.as_str())
    {
        let square = ctx
            .attr(
                "head meta[name=\"twitter:card\" i],head meta[property=\"twitter:card\" i]",
                "content",
            )
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("summary"));
        images.push(("twitter:image", u.to_string(), square))
    }
    let mut details = vec![];
    let mut failures = vec![];
    let mut warnings = vec![];
    let mut checked = 0;
    let mut first_error = None;
    let mut og_size = None;
    for (role, url, square) in &images {
        if !reachable && (!need_size || *role != "og:image") {
            continue;
        }
        match ctx.fetch_url_with_headers(url, &[("Range", "bytes=0-65535")]) {
            Ok(f) => {
                let ct = f.headers.get("content-type").cloned().unwrap_or_default();
                let mut d = json!({"role":role,"url":url,"status":f.status,"contentType":ct});
                let same_origin =
                    url::Url::parse(url).is_ok_and(|u| u.origin() == ctx.url.origin());
                let externally_refused = !same_origin
                    && f.status >= 400
                    && ![404, 410].contains(&f.status)
                    && !(500..=599).contains(&f.status);
                if f.status == 0 || [429, 503].contains(&f.status) || externally_refused {
                    let why = if externally_refused {
                        format!("refused (HTTP {})", f.status)
                    } else {
                        format!("rate-limited (HTTP {})", f.status)
                    };
                    d["couldNotVerify"] = json!(why);
                    if first_error.is_none() {
                        first_error = Some(why)
                    }
                    details.push(d);
                    continue;
                }
                checked += 1;
                let size = if f.status == 206 {
                    f.headers
                        .get("content-range")
                        .and_then(|s| s.rsplit('/').next()?.trim().parse::<u64>().ok())
                } else {
                    f.headers
                        .get("content-length")
                        .and_then(|s| s.trim().parse::<u64>().ok())
                };
                if let Some(n) = size {
                    d["bytes"] = json!(n)
                }
                let (fmt, shape) = image_header(&f.bytes);
                d["format"] = json!(fmt);
                if let Some((w, h)) = shape {
                    d["width"] = json!(w);
                    d["height"] = json!(h)
                }
                let mime = ct.split(';').next().unwrap_or("").trim().to_lowercase();
                let recognizable_image =
                    fmt != "unknown" && (mime.is_empty() || mime.starts_with("image/"));
                if *role == "og:image" {
                    let measurable = [200, 206].contains(&f.status) && recognizable_image;
                    og_size = Some((
                        url.clone(),
                        if measurable { shape } else { None },
                        fmt.to_owned(),
                        f.status,
                    ));
                }
                let label = format!("{role} {url}");
                if ![200, 206].contains(&f.status) {
                    failures.push(format!("{label} cannot be loaded (HTTP {})", f.status));
                } else {
                    if !recognizable_image {
                        failures.push(format!(
                            "{label} is not an image (served as {})",
                            if mime.is_empty() {
                                "no content type"
                            } else {
                                &mime
                            }
                        ));
                    } else {
                        if let Some(n) = size
                            && n > 5 * 1024 * 1024
                        {
                            failures.push(format!(
                                "{label} is {:.1} MB; platforms may refuse images over 5 MB",
                                n as f64 / (1024. * 1024.)
                            ))
                        }
                        if let Some((w, h)) = shape {
                            let (minw, minh, goodw, goodh, ratio_percent) = if *square {
                                (144, 144, 144, 144, 100)
                            } else {
                                (600, 315, 1200, 630, 191)
                            };
                            if w < minw || h < minh {
                                failures.push(format!(
                                    "{label} is {w}×{h}; the minimum is {minw}×{minh}"
                                ))
                            } else if w < goodw || h < goodh {
                                warnings.push(format!(
                                    "{label} is {w}×{h}; {goodw}×{goodh} displays sharply"
                                ))
                            }
                            let expected_ratio = i64::from(h) * ratio_percent;
                            let actual_ratio = i64::from(w) * 100;
                            if (actual_ratio - expected_ratio).abs() * 100 > expected_ratio * 5 {
                                let r = f64::from(w) / f64::from(h);
                                let ratio = ratio_percent as f64 / 100.;
                                warnings
                                    .push(format!("{label} is {r:.2}:1; cards crop to {ratio}:1"))
                            }
                        }
                    }
                }
                details.push(d);
            }
            Err(e) => {
                let why = e.to_string();
                if first_error.is_none() {
                    first_error = Some(why.clone())
                }
                details.push(json!({"role":role,"url":url,"couldNotVerify":why}));
            }
        }
    }
    let reachable = if images.is_empty() {
        not_measured(
            "social-og-image-reachable",
            "No og:image or twitter:image to check",
            Value::Null,
            "not-applicable",
        )
    } else if checked == 0 {
        not_measured(
            "social-og-image-reachable",
            format!(
                "The share image could not be checked: {}",
                first_error.clone().unwrap_or_default()
            ),
            json!({"images":details}),
            "could-not-verify",
        )
    } else if !failures.is_empty() {
        fail(
            "social-og-image-reachable",
            failures.join("; "),
            json!({"images":details,"recommendation":"Serve a JPEG or PNG of at least 1200×630 and under 5 MB at the og:image URL."}),
        )
    } else if !warnings.is_empty() {
        warn(
            "social-og-image-reachable",
            warnings.join("; "),
            json!({"images":details}),
        )
    } else {
        pass(
            "social-og-image-reachable",
            format!(
                "The share image loads and is {}",
                if checked == 1 {
                    "the right size"
                } else {
                    "right for each card"
                }
            ),
            json!({"images":details}),
        )
    };
    let size = if !images.iter().any(|(r, _, _)| *r == "og:image") {
        not_measured(
            "social-og-image-size",
            "No og:image to check",
            Value::Null,
            "not-applicable",
        )
    } else if width.is_none() && height.is_none() {
        not_measured(
            "social-og-image-size",
            "og:image:width and og:image:height are not declared, so there is nothing to compare",
            Value::Null,
            "not-applicable",
        )
    } else {
        let u = images
            .iter()
            .find(|(r, _, _)| *r == "og:image")
            .map(|(_, u, _)| u.clone())
            .unwrap_or_default();
        let dw = width.as_deref().and_then(|s| s.parse::<u32>().ok());
        let dh = height.as_deref().and_then(|s| s.parse::<u32>().ok());
        if (width.is_some() && dw.unwrap_or(0) == 0) || (height.is_some() && dh.unwrap_or(0) == 0) {
            let mut d = json!({"ogImage":u});
            if let Some(s) = width {
                d["widthMeta"] = json!(s)
            }
            if let Some(s) = height {
                d["heightMeta"] = json!(s)
            }
            warn(
                "social-og-image-size",
                "og:image:width or og:image:height is not a whole number of pixels",
                d,
            )
        } else if let Some((_, Some((w, h)), _, _)) = og_size {
            let mut d = json!({"ogImage":u,"declared":{"width":dw,"height":dh},"actual":{"width":w,"height":h}});
            if dw.is_some_and(|v| v != w) || dh.is_some_and(|v| v != h) {
                d["recommendation"] = json!(format!(
                    "Set og:image:width to {w} and og:image:height to {h}."
                ));
                warn(
                    "social-og-image-size",
                    format!(
                        "og:image declares {}×{} but the image is {w}×{h}",
                        dw.map(|v| v.to_string()).unwrap_or("?".to_owned()),
                        dh.map(|v| v.to_string()).unwrap_or("?".to_owned())
                    ),
                    d,
                )
            } else {
                pass(
                    "social-og-image-size",
                    format!("og:image:width and og:image:height match the image ({w}×{h})"),
                    d,
                )
            }
        } else {
            let why = first_error.unwrap_or_else(|| {
                og_size
                    .map(|(_, _, fmt, status)| {
                        if ![200, 206].contains(&status) {
                            format!("HTTP {status}")
                        } else {
                            format!("the {fmt} header does not state its size")
                        }
                    })
                    .unwrap_or_else(|| "the image header does not state its size".to_owned())
            });
            not_measured(
                "social-og-image-size",
                format!("The real size of the og:image could not be read: {why}"),
                json!({"ogImage":u}),
                "could-not-verify",
            )
        }
    };
    vec![size, reachable]
}

#[test]
fn open_graph_image_url_alias_uses_first_image() {
    let ctx = Context::from_html(
        "https://example.test/",
        "<head><meta property='og:image:url' content='https://example.test/i'><meta property='og:image:width' content='600'><meta property='og:image' content='https://example.test/j'></head>",
    );
    assert_eq!(
        og_rule(&ctx, "og:image", "Open Graph image", "ogImage", true)["status"],
        "pass"
    );
    assert_eq!(
        ctx.open_graph("og:image").unwrap().0,
        "https://example.test/i"
    );
    assert_eq!(
        primary_image_dimensions(&ctx, "property")[0].as_deref(),
        Some("600")
    );
}
