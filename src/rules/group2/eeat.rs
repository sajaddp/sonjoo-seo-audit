use super::*;
use crate::context::trimmed_text;
use std::sync::LazyLock;
fn location(e: ElementRef<'_>, about: bool) -> &'static str {
    for p in e.ancestors().filter_map(ElementRef::wrap) {
        let tag = p.value().name();
        let class = p.value().attr("class").unwrap_or("").to_lowercase();
        let id = p.value().attr("id").unwrap_or("").to_lowercase();
        let role = p.value().attr("role").unwrap_or("").to_lowercase();
        if about && (tag == "nav" || role == "navigation" || class.contains("nav")) {
            return "navigation";
        }
        if tag == "footer"
            || role == "contentinfo"
            || class.contains("footer")
            || id.contains("footer")
        {
            return "footer";
        }
        if tag == "header" || role == "banner" || class.contains("header") || id.contains("header")
        {
            return "header";
        }
        if tag == "nav" || role == "navigation" || class.contains("nav") {
            return "navigation";
        }
    }
    "body"
}
// Resolve each set of pinned expressions once, outside the anchor loop.
fn matches_any(patterns: &Value) -> impl Fn(&str) -> bool {
    let expressions: Vec<_> = patterns.as_array().into_iter().flatten().map(rx).collect();
    move |value| expressions.iter().any(|pattern| pattern.is_match(value))
}

#[derive(Default)]
struct LinkMatches {
    count: usize,
    in_navigation: bool,
    in_footer: bool,
    samples: Vec<Value>,
}

fn links_matching(ctx: &Context, file: &str, key: &str, about: bool) -> LinkMatches {
    let pats = constants(file, key);
    let matches_text = matches_any(&pats["linkText"]);
    let matches_path = matches_any(&pats["urlPaths"]);
    let urls = strings(&pats["urls"]);
    let mut found = LinkMatches::default();
    for e in ctx.anchors() {
        let href = e.attr("href").unwrap_or_default();
        if about && !internal_about_destination(ctx, href) {
            continue;
        }
        let t = trimmed_text(e);
        let matched = matches_path(href)
            || if about {
                matches_text(&t)
            } else {
                matches_text(&format!(
                    "{} {} {}",
                    t,
                    e.attr("aria-label").unwrap_or_default(),
                    e.attr("title").unwrap_or_default()
                ))
            }
            || (!urls.is_empty() && {
                let lower = href.to_lowercase();
                urls.iter().any(|p| lower.contains(p))
            });
        if matched {
            let location = location(e, about);
            found.count += 1;
            found.in_navigation |= matches!(location, "navigation" | "header");
            found.in_footer |= location == "footer";
            if found.samples.len() < 3 {
                found.samples.push(json!({"href":href,"text":if t.is_empty()&&about{"About".to_owned()}else{truncate(&t,50)},"location":location}));
            }
        }
    }
    found
}
fn policy_key(value: &str) -> String {
    let decomposed = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd().normalize(value);
    crate::rules::language::fold_arabic(&decomposed)
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric() && !matches!(c, '\u{300}'..='\u{36f}'))
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

fn policy_links(ctx: &Context) -> [LinkMatches; 2] {
    static NAMES: LazyLock<[HashSet<String>; 2]> = LazyLock::new(|| {
        [
            ("eeat/privacy-policy.ts", "PRIVACY_PATTERNS"),
            ("eeat/terms-of-service.ts", "TOS_PATTERNS"),
        ]
        .map(|(file, key)| {
            strings(&constants(file, key)["names"])
                .iter()
                .map(|name| policy_key(name))
                .collect()
        })
    });
    let mut found = [LinkMatches::default(), LinkMatches::default()];
    for e in ctx.anchors() {
        let href = e.attr("href").unwrap_or_default();
        if href.trim().is_empty() || href.trim_start().starts_with(['#', '?']) {
            continue;
        }
        let Some(url) = ctx
            .resolve(href)
            .filter(|u| matches!(u.scheme(), "http" | "https"))
        else {
            continue;
        };
        let path = url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        let path = crate::rules::group1::percent_decode(path).unwrap_or_default();
        let path = policy_key(
            path.strip_suffix(".html")
                .or_else(|| path.strip_suffix(".htm"))
                .unwrap_or(&path),
        );
        let label = crate::context::anchor_text(e);
        let aria = crate::rules::group4::explicit_aria_name(ctx, e);
        let mut matched = [
            crate::context::has_link_rel(e, "privacy-policy") || path == "privacy",
            crate::context::has_link_rel(e, "terms-of-service")
                || matches!(path.as_str(), "terms" | "tos"),
        ];
        for (i, names) in NAMES.iter().enumerate() {
            matched[i] |= names.contains(&path);
        }
        for value in [Some(label.as_ref()), aria.as_deref(), e.attr("title")]
            .into_iter()
            .flatten()
        {
            let key = policy_key(value);
            let lower = value.to_lowercase();
            for (i, names) in NAMES.iter().enumerate() {
                matched[i] |= names.contains(&key);
            }
            if [
                "privacyandterms",
                "termsandprivacy",
                "privacyterms",
                "termsprivacy",
            ]
            .contains(&key.as_str())
                || [" & ", " / ", " | ", " and ", " و ", " e ", "、"]
                    .iter()
                    .any(|sep| {
                        lower.split_once(sep).is_some_and(|(a, b)| {
                            let (a, b) = (policy_key(a), policy_key(b));
                            (NAMES[0].contains(&a) && NAMES[1].contains(&b))
                                || (NAMES[1].contains(&a) && NAMES[0].contains(&b))
                        })
                    })
            {
                matched = [true, true];
            }
        }
        for (item, present) in found.iter_mut().zip(matched) {
            if !present {
                continue;
            }
            let location = location(e, false);
            item.count += 1;
            item.in_footer |= location == "footer";
            if item.samples.len() < 3 {
                let mut sample =
                    json!({"href":href,"text":truncate(&label,150),"location":location});
                if let Some(name) = &aria {
                    sample["accessibleName"] = json!(truncate(name, 150));
                }
                item.samples.push(sample);
            }
        }
    }
    found
}

fn internal_about_destination(ctx: &Context, href: &str) -> bool {
    let url = ctx.document_url();
    !href.is_empty()
        && !href.starts_with('#')
        && ctx
            .resolve(href)
            .is_some_and(|target| target.origin() == url.origin())
}
pub(super) fn run(ctx: &Context) -> Vec<Value> {
    let english = crate::context::english_document(&ctx.document);
    let mut about = links_matching(ctx, "eeat/about-page.ts", "ABOUT_PATTERNS", true);
    if about.count == 0 {
        for e in ctx.select("nav a,header a,[role=navigation] a") {
            let href = e.value().attr("href").unwrap_or("");
            let t = text(e);
            if internal_about_destination(ctx, href)
                && (t.to_lowercase().contains("about") || href.to_lowercase().contains("/about"))
            {
                about.in_navigation = true;
                about.count += 1;
                about
                    .samples
                    .push(json!({"href":href,"text":t,"location":"navigation"}));
                if about.samples.len() == 3 {
                    break;
                }
            }
        }
    }
    let nav = about.in_navigation;
    let mut out = vec![if about.count == 0 {
        warn(
            "eeat-about-page",
            "No About page link detected on this page",
            json!({"hasAboutPage":false,"recommendation":"Where readers need information about the publisher, provide an easy-to-find About page."}),
        )
    } else {
        pass(
            "eeat-about-page",
            format!(
                "About page link found{}",
                if nav { " in navigation" } else { "" }
            ),
            json!({"hasAboutPage":true,"inNavigation":nav,"links":about.samples}),
        )
    }];
    let [privacy, tos] = policy_links(ctx);
    let footer = privacy.in_footer;
    out.push(if privacy.count == 0 {
        warn(
            "eeat-privacy-policy",
            "No privacy policy link detected on this page",
            json!({"hasPrivacyPolicy":false,"recommendation":"Review whether visitors need a link to the site's privacy information."}),
        )
    } else {
        let schema = ctx.select("script[type='application/ld+json']").iter()
            .any(|element| re("(?i)privacyPolicy|privacy.?policy").is_match(&element.inner_html()));
        pass(
            "eeat-privacy-policy",
            format!("Privacy policy link found{} ({} link{})", if footer { " in footer" } else { "" }, privacy.count, if privacy.count > 1 { "s" } else { "" }),
            json!({"hasPrivacyPolicy":true,"inFooter":footer,"hasSchemaMarkup":schema,"links":privacy.samples}),
        )
    });
    let footer = tos.in_footer;
    out.push(if tos.count != 0 {
        pass(
            "eeat-terms-of-service",
            format!(
                "Terms of service link found{} ({} link{})",
                if footer { " in footer" } else { "" },
                tos.count,
                if tos.count > 1 { "s" } else { "" }
            ),
            json!({"hasTermsOfService":true,"inFooter":footer,"links":tos.samples}),
        )
    } else if let Some(kind) = site_type(ctx) {
        warn(
            "eeat-terms-of-service",
            "No terms of service link detected. Review which terms apply to this site.",
            json!({"hasTermsOfService":false,"siteType":kind}),
        )
    } else {
        not_measured(
            "eeat-terms-of-service",
            "No terms link or applicable site-type evidence detected",
            json!({"hasTermsOfService":false}),
            "not-applicable",
        )
    });
    let body = ctx.body_text();
    out.push(contact(ctx, &body));
    let entities = items(ctx);
    let kind = page_type(ctx, &entities);
    for (id, check, relevant) in [
        (
            "eeat-author-byline",
            author as fn(&Context) -> Value,
            matches!(kind, "article" | "guide"),
        ),
        (
            "eeat-author-expertise",
            expertise,
            matches!(kind, "article" | "guide"),
        ),
        (
            "eeat-citations",
            citations,
            matches!(kind, "article" | "guide" | "faq"),
        ),
        (
            "eeat-content-dates",
            content_dates,
            matches!(kind, "article" | "guide"),
        ),
    ] {
        let mut result = if relevant {
            check(ctx)
        } else {
            not_measured(
                id,
                format!("This check does not apply to this {kind} page"),
                json!({}),
                "not-applicable",
            )
        };
        result["details"]["pageUrl"] = json!(ctx.url.as_str());
        result["details"]["pageType"] = json!(kind);
        out.push(result);
    }
    out.push(affiliate(ctx, &body));
    out.push(editorial(ctx, &body));
    out.push(physical(ctx, &entities));
    out.push(trust(ctx, &body));
    let ymyl = if english {
        detect_ymyl(ctx, &body)
    } else {
        Value::Null
    };
    let topics = strings(&ymyl["categories"]);
    let message = if topics.is_empty() {
        "No candidate YMYL topic matched the keyword screen".to_owned()
    } else {
        format!(
            "Candidate YMYL topics from keyword matches: {}",
            topics.join(", ")
        )
    };
    out.push(if english { pass(
        "eeat-ymyl-detection",
        message,
        json!({"isYMYL":ymyl["isYMYL"],"categories":topics,"categoryDetails":ymyl["details"],
            "manualReview":"This English keyword screen suggests topics to review. Assess the page's purpose, claims, and potential for harm in context."}),
    ) } else {
        not_measured("eeat-ymyl-detection", "The available YMYL keyword screen requires English", Value::Null, "could-not-verify")
    });
    let disclosure = disclaimers(ctx, &body, &ymyl);
    drop(body);
    out.push(if !english && disclosure["status"] == "not-measured" {
        not_measured(
            "eeat-disclaimers",
            "Disclosure wording could not be assessed for this document",
            disclosure["details"].clone(),
            "could-not-verify",
        )
    } else {
        disclosure
    });
    let local = !by_type(
        &entities,
        &[
            "LocalBusiness",
            "Restaurant",
            "Store",
            "Dentist",
            "Physician",
            "Hotel",
        ],
    )
    .is_empty();
    let present: Vec<_> = ["geo.region", "geo.placename", "geo.position", "icbm"]
        .into_iter()
        .filter(|tag| ctx.has(&format!("meta[name=\"{tag}\" i]")))
        .collect();
    let details = json!({"local":local,"present":present,"note":"Google Search ignores locational meta tags. Use relevant LocalBusiness structured data for a public business location."});
    out.push(if present.is_empty() {
        not_measured(
            "eeat-geo-meta",
            "No legacy location meta tags detected",
            details,
            "not-applicable",
        )
    } else {
        pass(
            "eeat-geo-meta",
            format!("Legacy location meta tags detected: {}", present.join(", ")),
            details,
        )
    });
    out.push(nap(ctx));
    if !english {
        for row in &mut out {
            let Some(id) = row["ruleId"].as_str() else {
                continue;
            };
            if row["status"] == "warn"
                && matches!(
                    id,
                    "eeat-about-page"
                        | "eeat-contact-page"
                        | "eeat-privacy-policy"
                        | "eeat-terms-of-service"
                        | "eeat-editorial-policy"
                        | "eeat-author-byline"
                        | "eeat-physical-address"
                        | "eeat-affiliate-disclosure"
                )
            {
                let mut details = row["details"].clone();
                if let Some(fields) = details.as_object_mut() {
                    fields.remove("recommendation");
                }
                *row = not_measured(
                    id,
                    "No supported evidence was detected; localized signals may still be present",
                    details,
                    "could-not-verify",
                );
            }
        }
    }
    out
}
fn page_type(ctx: &Context, entities: &[Item<'_>]) -> &'static str {
    if !by_type(
        entities,
        &[
            "Article",
            "BlogPosting",
            "NewsArticle",
            "TechArticle",
            "ScholarlyArticle",
            "Report",
            "Review",
        ],
    )
    .is_empty()
        || ctx.has("meta[property='og:type'][content='article']")
    {
        "article"
    } else if !by_type(entities, &["Product"]).is_empty() {
        "product"
    } else if !by_type(entities, &["HowTo"]).is_empty() {
        "guide"
    } else if !by_type(entities, &["FAQPage", "QAPage"]).is_empty() {
        "faq"
    } else if ctx.has("article, [rel=author], .byline, .author-bio, meta[name=author]") {
        "article"
    } else if site_type(ctx) == Some("e-commerce") {
        "product"
    } else if ctx.document_url().path() == "/" {
        "home"
    } else {
        "general"
    }
}
fn site_type(ctx: &Context) -> Option<&'static str> {
    if ctx.has("[class*=cart],[class*=checkout],[class*=add-to-cart],[class*=buy-now],[class*=product-price],form[action*=checkout]")
        || ctx.select("button").into_iter().any(|e| {
            let t = trimmed_text(e);
            t.contains("Add to Cart") || t.contains("Buy Now")
        }) {
        Some("e-commerce")
    } else if ctx.has("form[action*=login],form[action*=signup],form[action*=register],[class*=login],[class*=signup],[class*=register]")
        || ctx.select("button,a").into_iter().any(|e| {
            let t = trimmed_text(e);
            ["Sign Up","Log In","Create Account"].iter().any(|s| t.contains(s))
        }) {
        Some("SaaS/membership")
    } else if ctx.has("[class*=comment],[class*=review],form[action*=comment],textarea[name*=comment],[class*=user-content]") {
        Some("user-generated content")
    } else {
        None
    }
}
fn contact(ctx: &Context, body: &str) -> Value {
    let links = links_matching(ctx, "eeat/contact-page.ts", "CONTACT_PATTERNS", false);
    let mut methods = vec![];
    for (kind, selector, pattern) in [
        (
            "email",
            "a[href^='mailto:']",
            r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}",
        ),
        (
            "phone",
            "a[href^='tel:']",
            r"(\+?1?[-.\s]?)?\(?\d{3}\)?[-.\s]?\d{3}[-.\s]?\d{4}",
        ),
    ] {
        if ctx.has(selector) {
            methods.push(kind.to_owned())
        } else if re(pattern).is_match(body) {
            methods.push(format!("{kind} (visible)"))
        }
    }
    for (kind, s) in [
        (
            "contact form",
            "form[action*=contact],form[id*=contact],form[class*=contact],form:has(textarea)",
        ),
        (
            "address (structured)",
            "[itemtype*=PostalAddress],[itemprop=address]",
        ),
        (
            "live chat",
            "[class*=chat],[id*=chat],[class*=intercom],[class*=zendesk],[class*=crisp],[class*=drift]",
        ),
    ] {
        if ctx.has(s) {
            methods.push(kind.to_owned())
        }
    }
    if ctx
        .select("script[type='application/ld+json']")
        .iter()
        .any(|e| re("(?i)ContactPoint").is_match(&e.inner_html()))
    {
        methods.push("Schema.org ContactPoint".to_owned())
    }
    let has = links.count != 0;
    let details = json!({"hasContactPage":has,"contactMethods":methods,"links":links.samples});
    if has {
        pass("eeat-contact-page", "Contact page link detected", details)
    } else if !methods.is_empty() {
        pass(
            "eeat-contact-page",
            format!("Contact method evidence: {}", methods.join(", ")),
            details,
        )
    } else {
        warn(
            "eeat-contact-page",
            "No contact link or contact method detected on this page",
            json!({"hasContactPage":false,"contactMethods":[],"recommendation":"Where visitors need to reach a responsible person or business, make an appropriate contact method easy to find."}),
        )
    }
}
fn shallow_walk(v: &Value, fun: &mut impl FnMut(&Value)) {
    if let Some(items) = v.as_array() {
        for item in items {
            shallow_walk(item, fun);
        }
    } else if v.is_object() {
        fun(v);
        if let Some(g) = v["@graph"].as_array() {
            for n in g {
                shallow_walk(n, fun)
            }
        }
    }
}
fn author(ctx: &Context) -> Value {
    let mut signals = vec![];
    let mut schema = None;
    for v in json_scripts(ctx).iter().flatten() {
        shallow_walk(v, &mut |v| {
            if let Some(s) = v["author"].as_str().or(v["author"]["name"].as_str()) {
                schema = Some(s.to_owned())
            }
        })
    }
    if let Some(s) = schema {
        signals.push(format!("Schema.org author: \"{s}\""))
    }
    if ctx.has("a[rel=author]") {
        let t = ctx.text("a[rel=author]");
        let t = if t.is_empty() {
            ctx.attr("a[rel=author]", "href").unwrap_or_default()
        } else {
            t
        };
        signals.push(format!("rel=\"author\" link: \"{t}\""))
    }
    if let Some(s) = ctx
        .attr("meta[name=author]", "content")
        .filter(|s| !s.trim().is_empty())
    {
        signals.push(format!("Meta author: \"{}\"", s.trim()))
    }
    for s in [
        ".author",
        ".byline",
        ".written-by",
        ".post-author",
        ".article-author",
        "[class*=\"author\"]",
        "[class*=\"byline\"]",
        "[rel=\"author\"]",
        "[itemprop=\"author\"]",
    ] {
        let t = ctx.text(s);
        if !t.is_empty() && length(&t) < 100 {
            signals.push(format!("Byline element ({s}): \"{}\"", short(&t, 50)));
            break;
        }
    }
    if signals.is_empty() {
        warn(
            "eeat-author-byline",
            "No author attribution detected",
            json!({"signals":[],"recommendation":"Add author attribution using Schema.org Person markup, meta author tag, or visible byline","manualReview":"Check whether readers would expect author attribution for this page."}),
        )
    } else {
        pass(
            "eeat-author-byline",
            format!(
                "Author attribution detected ({} signal{})",
                signals.len(),
                if signals.len() > 1 { "s" } else { "" }
            ),
            json!({"signals":signals,"manualReview":"Review whether readers can identify the author and find relevant background."}),
        )
    }
}
fn expertise(ctx: &Context) -> Value {
    static AUTHOR: LazyLock<Selector> =
        LazyLock::new(|| Selector::parse("[class*=author],[class*=bio],.byline").unwrap());
    let selectors = [
        ".author-bio",
        ".author",
        ".byline",
        ".post-author",
        ".article-author",
        ".author-info",
        ".author-box",
        "[class*=author]",
        "[itemprop=author]",
        "[rel=author]",
    ];
    let mut author_text = String::new();
    let mut bio = String::new();
    let mut has_link = false;
    let mut signals = vec![];
    let mut social = vec![];
    let pats = constants("eeat/author-expertise.ts", "SOCIAL_PATTERNS");
    for s in selectors {
        if let Some(e) = ctx.first(s) {
            let t = text(e);
            if !t.is_empty() {
                author_text = t.clone();
                if s == ".author-bio" {
                    bio = t.clone();
                    signals.push(format!("Author bio found ({} chars)", length(&t)))
                }
                if !select_in(e, "a[href*=author],a[href*=team],a[href*=about]").is_empty() {
                    has_link = true;
                    signals.push("Author page link found".to_owned())
                }
                break;
            }
        }
    }
    for v in json_scripts(ctx).iter().flatten() {
        shallow_walk(v, &mut |v| {
            let a = &v["author"];
            if !a.is_object() {
                return;
            }
            if let Some(s) = a["description"].as_str().filter(|s| !s.trim().is_empty()) {
                signals.push("Schema.org author description found".to_owned());
                if bio.is_empty() {
                    bio = s.to_owned()
                }
            }
            if present(&a["jobTitle"]) {
                signals.push(format!(
                    "Schema.org jobTitle: {}",
                    value_string(&a["jobTitle"])
                ))
            }
            if let Some(o) = pats.as_object() {
                for link in strings(&a["sameAs"]) {
                    for (k, p) in o {
                        if rx(p).is_match(&link) {
                            social.push(k.clone())
                        }
                    }
                }
            }
            if present(&a["url"]) {
                has_link = true
            }
        })
    }
    let check = if author_text.is_empty() {
        &bio
    } else {
        &author_text
    };
    let mut credentials = vec![];
    if let Some(ps) = constants("eeat/author-expertise.ts", "CREDENTIAL_PATTERNS").as_array() {
        for p in ps {
            for m in rx(p).find_iter(check) {
                let s = m.as_str().to_owned();
                if !credentials.contains(&s) {
                    credentials.push(s)
                }
            }
        }
    }
    if !credentials.is_empty() {
        signals.push(format!(
            "Credentials found: {}{}",
            credentials
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            if credentials.len() > 3 { "..." } else { "" }
        ))
    }
    for e in ctx.anchors() {
        if inside(e, &AUTHOR)
            && let Some(o) = pats.as_object()
        {
            for (k, p) in o {
                if rx(p).is_match(e.value().attr("href").unwrap_or("")) && !social.contains(k) {
                    social.push(k.clone())
                }
            }
        }
    }
    if !social.is_empty() {
        signals.push(format!("Social profiles: {}", social.join(", ")))
    }
    let mut details = json!({"signals":signals,"credentials":credentials,"socialLinks":social,"hasAuthorBio":!bio.is_empty(),"hasAuthorLink":has_link,
        "manualReview":"Verify any claimed qualifications and assess whether the author's experience is relevant to the subject."});
    if !check.is_empty() {
        details["credentialEvidence"] = json!(truncate(check, 300));
    }
    if credentials.is_empty()
        && !signals
            .iter()
            .any(|signal| signal.starts_with("Schema.org jobTitle:"))
    {
        not_measured(
            "eeat-author-expertise",
            "Review the author's expertise in context",
            details,
            "manual-review",
        )
    } else {
        pass(
            "eeat-author-expertise",
            "Author credential or role claims detected",
            details,
        )
    }
}
fn site_of(host: &str) -> String {
    let labels: Vec<_> = host.split('.').collect();
    let n = labels.len();
    let count = if n > 2
        && labels[n - 1].len() == 2
        && ["co", "com", "ac", "gov", "org", "net", "edu"].contains(&labels[n - 2])
    {
        3
    } else {
        2
    };
    labels[n.saturating_sub(count)..].join(".").to_lowercase()
}
fn citations(ctx: &Context) -> Value {
    static CHROME: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse(
            "nav,header,footer,aside,[role=navigation],[role=banner],[role=contentinfo]",
        )
        .unwrap()
    });
    let patterns = constants("eeat/citations.ts", "AUTHORITATIVE_DOMAINS");
    let mut found = vec![];
    let mut sources = vec![];
    let mut external = 0;
    let document_url = ctx.document_url();
    let site = site_of(document_url.host_str().unwrap_or(""));
    for e in ctx.anchors() {
        let href = e.value().attr("href").unwrap_or("");
        let Ok(u) = document_url.join(href) else {
            continue;
        };
        if crate::context::validate_url(u.as_str()).is_err() {
            continue;
        }
        let domain = u.host_str().unwrap_or("");
        if Some(domain) != document_url.host_str() {
            external += 1
        }
        if inside(e, &CHROME) || site_of(domain) == site {
            continue;
        }
        if sources.len() < 8 {
            sources.push(json!({"url":u.as_str(),"label":truncate(&text(e),120)}));
        }
        if let Some(obj) = patterns.as_object()
            && let Some((kind, _)) = obj.iter().find(|(_, p)| first_match(p, domain).is_some())
        {
            found.push(json!({"href":truncate(href,100),"domain":domain,"type":kind,"hasNofollow":e.value().attr("rel").unwrap_or("").contains("nofollow")}));
        }
    }
    let markup = strings(constants("eeat/citations.ts", "CITATION_SELECTORS"))
        .iter()
        .any(|s| ctx.has(s));
    let refs = ctx.select("h2,h3,h4").iter().any(|e| {
        re("(?i)references|sources|bibliography|works cited|further reading").is_match(&text(*e))
    });
    let n = found.len();
    let mut by = json!({});
    for v in &found {
        let k = v["type"].as_str().unwrap();
        by[k] = json!(by[k].as_u64().unwrap_or(0) + 1)
    }
    let nofollow = found.iter().filter(|v| v["hasNofollow"] == true).count();
    let mut details = json!({"citationCount":n,"hasCitationMarkup":markup,"hasReferencesSection":refs,"sources":sources,
        "externalLinkCount":external,"manualReview":"Review whether sources substantiate the relevant claims. Link destinations alone cannot establish source quality."});
    if n > 0 {
        details["citationsByType"] = by;
        details["citations"] = json!(found.iter().take(5).collect::<Vec<_>>());
        details["nofollowedCount"] = json!(nofollow);
        pass(
            "eeat-citations",
            format!("Candidate citation links detected: {n}"),
            details,
        )
    } else {
        not_measured(
            "eeat-citations",
            "Review sources and claims in context",
            details,
            "manual-review",
        )
    }
}
fn content_dates(ctx: &Context) -> Value {
    static CHROME: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("nav,footer,aside,[role=navigation],[role=contentinfo]").unwrap()
    });
    let mut signals = vec![];
    for v in json_scripts(ctx).iter().flatten() {
        shallow_walk(v, &mut |v| {
            for key in ["datePublished", "dateModified"] {
                if let Some(s) = v[key].as_str() {
                    signals.push(json!({"type":format!("Schema.org {key}"),"value":s}))
                }
            }
        })
    }
    for e in ctx.select("time[datetime]") {
        if inside(e, &CHROME) {
            continue;
        }
        if let Some(s) = e.value().attr("datetime").filter(|s| !s.is_empty()) {
            signals.push(json!({"type":"HTML time element","value":s}))
        }
    }
    for key in ["article:published_time", "article:modified_time"] {
        if let Some(s) = ctx
            .attr(&format!("meta[property=\"{key}\"]"), "content")
            .filter(|s| !s.is_empty())
        {
            signals.push(json!({"type":key,"value":s}))
        }
    }
    if let Some(s) = ctx.header("last-modified") {
        signals.push(json!({"type":"Last-Modified header","value":s}))
    }
    for sel in [
        ".published",
        ".date",
        ".post-date",
        ".entry-date",
        "[class*=\"date\"]",
    ] {
        let t = ctx.text(sel);
        if !t.is_empty()
            && length(&t) < 50
            && re(r"(?i)\d{1,4}[-/]\d{1,2}[-/]\d{1,4}|\w+\s+\d{1,2},?\s+\d{4}").is_match(&t)
        {
            signals.push(json!({"type":format!("Visible date ({sel})"),"value":t}));
            break;
        }
    }
    let mut seen = HashSet::new();
    signals.retain(|v| seen.insert(v["type"].clone().to_string()));
    let n = signals.len();
    if signals.iter().any(|signal| {
        !matches!(
            signal["type"].as_str(),
            Some("Last-Modified header" | "Schema.org dateModified" | "article:modified_time")
        )
    }) {
        pass(
            "eeat-content-dates",
            format!(
                "Content date signals found ({n} type{})",
                if n > 1 { "s" } else { "" }
            ),
            json!({"signals":signals,"recommendation":"Update dateModified when making significant content changes"}),
        )
    } else {
        warn(
            "eeat-content-dates",
            "No publication date evidence found",
            json!({"signals":signals,"recommendation":"Add datePublished to Article schema or show a publication date using a <time> element."}),
        )
    }
}
fn affiliate(ctx: &Context, body: &str) -> Value {
    let pats = constants("eeat/affiliate-disclosure.ts", "AFFILIATE_PATTERNS");
    let dp = constants("eeat/affiliate-disclosure.ts", "DISCLOSURE_PATTERNS");
    let locations = strings(constants(
        "eeat/affiliate-disclosure.ts",
        "DISCLOSURE_LOCATIONS",
    ));
    let mut links = vec![];
    let mut sponsored_links = 0;
    let matches_param = matches_any(&pats["urlParams"]);
    let matches_network = matches_any(&pats["networks"]);
    for e in ctx.anchors() {
        let href = e.value().attr("href").unwrap_or("");
        let sponsored = e.value().attr("rel").is_some_and(|rel| {
            rel.split_ascii_whitespace()
                .any(|token| token.eq_ignore_ascii_case("sponsored"))
        }) && !href.trim().is_empty()
            && !href.trim_start().starts_with('#')
            && ctx
                .document_url()
                .join(href)
                .is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
        sponsored_links += usize::from(sponsored);
        let kind = if matches_param(href) {
            Some("url-param")
        } else if matches_network(href) {
            Some("network")
        } else {
            sponsored.then_some("sponsored-markup")
        };
        if let Some(kind) = kind {
            links.push(json!({"href":truncate(href,80),"type":kind}))
        }
    }
    for selector in strings(&pats["selectors"]) {
        for e in ctx.select(&selector) {
            let href = truncate(e.value().attr("href").unwrap_or(""), 80);
            if !links.iter().any(|v| v["href"] == href) {
                links.push(json!({"href":href,"type":"selector"}))
            }
        }
    }
    let mut disclosures = vec![];
    for sel in locations {
        for e in ctx.select(&sel) {
            if let Some(m) = first_match(&dp["explicit"], &text(e)) {
                disclosures.push(json!({"location":sel,"text":truncate(&m,80)}))
            }
        }
    }
    if disclosures.is_empty()
        && let Some(m) = first_match(&dp["explicit"], body)
    {
        disclosures.push(json!({"location":"body","text":truncate(&m,80)}))
    }
    let ftc = first_match(&dp["ftcCompliant"], body).is_some();
    let page = ctx
        .select("a[href*=disclosure],a[href*=affiliate],a[href*=sponsored]")
        .iter()
        .any(|e| {
            let t = text(*e).to_lowercase();
            t.contains("disclosure") || t.contains("affiliate")
        });
    let has = !disclosures.is_empty() || page;
    let n = links.len();
    let mut result = if n == 0 {
        if has {
            pass(
                "eeat-affiliate-disclosure",
                "Candidate disclosure found with no detected affiliate links",
                json!({"hasAffiliateLinks":false,"hasDisclosure":true,"disclosures":disclosures.iter().take(3).collect::<Vec<_>>()}),
            )
        } else {
            not_measured(
                "eeat-affiliate-disclosure",
                "No candidate affiliate links or disclosure detected",
                json!({"hasAffiliateLinks":false,"hasDisclosure":false}),
                "not-applicable",
            )
        }
    } else if has {
        let prominent = disclosures
            .iter()
            .any(|v| v["location"] != "body" && v["location"] != "aside");
        let mut d = json!({"hasAffiliateLinks":true,"affiliateLinkCount":n,"hasDisclosure":true,"hasCompensationWording":ftc,"hasDisclosurePage":page,"hasDisclosureInCandidateSection":prominent,"disclosures":disclosures.iter().take(3).collect::<Vec<_>>(),"affiliateLinks":links.iter().take(5).collect::<Vec<_>>()});
        if !prominent {
            d["recommendation"] = json!(
                "Review whether visitors can see and understand the disclosure near the endorsement."
            )
        }
        pass(
            "eeat-affiliate-disclosure",
            "Candidate affiliate disclosure found",
            d,
        )
    } else {
        warn(
            "eeat-affiliate-disclosure",
            format!(
                "{n} candidate affiliate link{} detected with no recognized disclosure",
                if n > 1 { "s" } else { "" }
            ),
            json!({"hasAffiliateLinks":true,"affiliateLinkCount":n,"hasDisclosure":false,"affiliateLinks":links.iter().take(5).collect::<Vec<_>>(),"recommendation":"Add a clear affiliate disclosure near the top of content. Example: \"This post contains affiliate links. We may earn a commission at no extra cost to you.\""}),
        )
    };
    result["details"]["explicitCommercialLinks"] = json!(sponsored_links);
    result
}
fn editorial(ctx: &Context, body: &str) -> Value {
    let pats = constants("eeat/editorial-policy.ts", "EDITORIAL_PATTERNS");
    let matches_text = matches_any(&pats["linkText"]);
    let matches_path = matches_any(&pats["urlPaths"]);
    let mut links = vec![];
    for e in ctx.anchors() {
        let t = trimmed_text(e);
        let href = e.attr("href").unwrap_or_default();
        if matches_text(&t) || matches_path(href) {
            links.push(json!({"href":href,"text":if t.is_empty(){"Editorial Policy".to_owned()}else{truncate(&t,50)}}));
            if links.len() == 3 {
                break;
            }
        }
    }
    let mut signals = vec![];
    if let Some(p) = constants("eeat/editorial-policy.ts", "EDITORIAL_SIGNALS").as_object() {
        for (k, v) in p {
            if first_match(v, body).is_some() {
                signals.push(k.clone())
            }
        }
    }
    let mut schema = false;
    for v in json_scripts(ctx).iter().flatten() {
        shallow_walk(v, &mut |v| {
            if ["reviewedBy", "correction", "editor"]
                .iter()
                .any(|k| present(&v[*k]))
            {
                schema = true
            }
        })
    }
    if schema {
        signals.push("schema.org editorial markup".to_owned())
    }
    let content = ctx.has("article,.post,.blog-post,[class*=article],[class*=blog],[class*=news]");
    let n = signals.len();
    if !links.is_empty() {
        pass(
            "eeat-editorial-policy",
            format!(
                "Editorial policy page found{}",
                if n > 0 {
                    format!(" with {n} editorial signal{}", if n > 1 { "s" } else { "" })
                } else {
                    String::new()
                }
            ),
            json!({"hasEditorialPolicy":true,"links":links,"signals":signals}),
        )
    } else if n >= 2 {
        pass(
            "eeat-editorial-policy",
            format!(
                "Editorial signals found ({}) but no dedicated policy page",
                signals.join(", ")
            ),
            json!({"hasEditorialPolicy":false,"signals":signals,"recommendation":"Consider creating a dedicated editorial policy page explaining your content standards"}),
        )
    } else if n == 1 {
        pass(
            "eeat-editorial-policy",
            format!(
                "Editorial signal found ({}) - consider adding editorial policy page",
                signals[0]
            ),
            json!({"hasEditorialPolicy":false,"signals":signals,"recommendation":"Create an editorial policy page to document your content quality standards"}),
        )
    } else if content {
        warn(
            "eeat-editorial-policy",
            "No editorial policy link detected on a page with publisher indicators",
            json!({"hasEditorialPolicy":false,"signals":[],"isContentSite":true,"recommendation":"Add an editorial policy page explaining your content creation, review, and correction processes"}),
        )
    } else {
        not_measured(
            "eeat-editorial-policy",
            "No editorial policy or publisher indicators detected",
            json!({"hasEditorialPolicy":false,"signals":[],"isContentSite":false}),
            "not-applicable",
        )
    }
}
fn physical(ctx: &Context, entities: &[Item<'_>]) -> Value {
    let mut addresses = vec![];
    for v in json_scripts(ctx).iter().flatten() {
        shallow_walk(v, &mut |v| {
            if v["@type"].as_str().is_some_and(|s| {
                ["PostalAddress", "Place", "LocalBusiness", "Organization"]
                    .iter()
                    .any(|k| s.contains(k))
            }) {
                let address = if v["@type"] == "PostalAddress" {
                    v
                } else {
                    &v["address"]
                };
                let parts: Vec<_> = [
                    "streetAddress",
                    "addressLocality",
                    "addressRegion",
                    "postalCode",
                    "addressCountry",
                ]
                .iter()
                .filter_map(|k| address[*k].as_str().map(str::trim))
                .filter(|part| !part.is_empty())
                .collect();
                if parts.len() >= 2 {
                    addresses.push(
                        json!({"source":"Schema.org","value":truncate(&parts.join(", "),100)}),
                    )
                }
            }
        })
    }
    let pats = constants("eeat/physical-address.ts", "ADDRESS_PATTERNS");
    for s in strings(constants("eeat/physical-address.ts", "ADDRESS_SELECTORS")) {
        for e in ctx.select(&s) {
            let t = text(e);
            if length(&t) > 10
                && length(&t) < 200
                && let Some(config) = pats.as_object()
                && let Some(m) = config
                    .values()
                    .find_map(|p| rx(p).find(&t).map(|m| m.as_str().to_owned()))
            {
                addresses.push(json!({"source":format!("HTML ({s})"),"value":truncate(&m,100)}));
            }
        }
    }
    let footer = ctx
        .select("footer,[role=contentinfo],.footer")
        .iter()
        .map(|e| text(*e))
        .collect::<String>();
    if addresses.is_empty()
        && let Some(pats) = pats.as_object()
        && let Some(m) = pats
            .values()
            .find_map(|p| rx(p).find(&footer).map(|m| m.as_str().to_owned()))
    {
        addresses.push(json!({"source":"Footer","value":truncate(&m,100)}))
    }
    let maps = ctx.has("iframe[src*='google.com/maps'],iframe[src*='maps.google']");
    let street = ctx
        .select("[itemprop=streetAddress]")
        .iter()
        .map(|e| text(*e))
        .collect::<String>();
    let city = ctx
        .select("[itemprop=addressLocality]")
        .iter()
        .map(|e| text(*e))
        .collect::<String>();
    if !street.is_empty() && !city.is_empty() {
        addresses
            .push(json!({"source":"Microdata","value":truncate(&format!("{street}, {city}"),100)}))
    }
    let mut seen = HashSet::new();
    addresses.retain(|v| seen.insert(v["value"].to_string()));
    let id = "eeat-physical-address";
    if !addresses.is_empty() {
        let schema = addresses.iter().any(|v| v["source"] == "Schema.org");
        pass(
            id,
            "Address-like text detected",
            json!({"hasAddress":true,"hasSchemaMarkup":schema,
            "hasGoogleMaps":maps,"addresses":addresses.iter().take(3).collect::<Vec<_>>()}),
        )
    } else {
        let local = !by_type(
            entities,
            &[
                "LocalBusiness",
                "Restaurant",
                "Store",
                "Hotel",
                "MedicalBusiness",
            ],
        )
        .is_empty();
        let mut details = json!({"hasAddress":false,"isBusinessSite":local,"hasGoogleMaps":maps});
        if local {
            details["recommendation"] = json!(
                "If this business has a location open to visitors, review how the site communicates its address."
            );
            warn(
                id,
                "No address-like text detected for the declared local business",
                details,
            )
        } else {
            not_measured(
                id,
                "No address text or local-business schema detected",
                details,
                "not-applicable",
            )
        }
    }
}
fn trust(ctx: &Context, body: &str) -> Value {
    let mut found: Vec<(String, String)> = vec![];
    if let Some(config) = constants("eeat/trust-signals.ts", "TRUST_BADGES").as_object() {
        for (kind, p) in config {
            if let Some(m) = first_match(&p["patterns"], body) {
                found.push((kind.clone(), format!("Text: \"{}\"", truncate(&m, 50))));
            } else if let Some(s) = strings(&p["selectors"]).iter().find(|s| ctx.has(s)) {
                let t = truncate(&ctx.text(s), 50);
                found.push((
                    kind.clone(),
                    format!(
                        "Element: {s}{}",
                        if t.is_empty() {
                            String::new()
                        } else {
                            format!(" (\"{t}\")")
                        }
                    ),
                ));
            }
        }
    }
    if !found.iter().any(|(k, _)| k == "reviews")
        && ctx
            .select("script[type='application/ld+json']")
            .iter()
            .any(|e| re("(?i)Review|AggregateRating|rating").is_match(&e.inner_html()))
    {
        found.push((
            "reviews".to_owned(),
            "Schema.org Review/Rating markup".to_owned(),
        ))
    }
    if !found.iter().any(|(k, _)| k == "media")
        && let Some(m)=re(r"(?i)(\d{1,3}(,\d{3})*|\d+[kKmM]?)\+?\s*(customers?|users?|clients?|subscribers?|downloads?|reviews?)").find(body){found.push(("social-proof".to_owned(),format!("Text: \"{}\"",truncate(m.as_str(),50))))}
    let types: Vec<_> = found.iter().map(|(k, _)| k.clone()).collect();
    let mut signals = json!({});
    for (k, v) in &found {
        signals[k] = json!([v])
    }
    let n = types.len();
    let mut d = json!({"signalCount":found.len(),"signalTypes":types});
    if n > 0 {
        d["signals"] = signals;
    }
    if n > 0 {
        pass(
            "eeat-trust-signals",
            format!("Candidate trust signals detected: {}", types.join(", ")),
            d,
        )
    } else {
        not_measured(
            "eeat-trust-signals",
            "No candidate trust signals found on this page",
            d,
            "not-applicable",
        )
    }
}
fn detect_ymyl(ctx: &Context, body: &str) -> Value {
    let main = ctx.text("main,article,[role=main],.content,.post-content,.entry-content");
    let body = if main.is_empty() { body } else { &main };
    let full = format!(
        "{} {} {}",
        ctx.text("title:not(svg title)"),
        ctx.attr("meta[name=description]", "content")
            .unwrap_or_default(),
        body
    );
    let config = constants("eeat/ymyl-detection.ts", "YMYL_CATEGORIES");
    let mut cats = vec![];
    let mut details = json!({});
    if let Some(o) = config.as_object() {
        for (k, p) in o {
            let matches = p["patterns"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|p| rx(p).find_iter(&full).count())
                        .sum::<usize>()
                })
                .unwrap_or(0);
            let threshold = p["threshold"].as_u64().unwrap_or(1) as usize;
            details[k] = json!({"matches":matches,"threshold":threshold});
            if matches >= threshold {
                cats.push(p["name"].as_str().unwrap_or("").to_owned())
            }
        }
    }
    json!({"isYMYL":!cats.is_empty(),"categories":cats,"details":details})
}
fn disclaimers(ctx: &Context, body: &str, ymyl: &Value) -> Value {
    const ID: &str = "eeat-disclaimers";
    let patterns = constants("eeat/disclaimers.ts", "DISCLAIMER_PATTERNS");
    let selectors = strings(constants("eeat/disclaimers.ts", "DISCLAIMER_SELECTORS"));
    let topics = strings(&ymyl["categories"]);
    let matches: Vec<_> = ["medical", "financial", "legal", "general"]
        .into_iter()
        .filter_map(|kind| {
            first_match(&patterns[kind], body)
                .map(|found| json!({"type":kind,"text":truncate(&found,100)}))
        })
        .collect();
    let mut matched_topics = Vec::new();
    let mut unmatched_topics = Vec::new();
    for topic in &topics {
        let kind = match topic.as_str() {
            "Health & Medical" => "medical",
            "Financial" => "financial",
            "Legal" => "legal",
            _ => continue,
        };
        if matches.iter().any(|evidence| evidence["type"] == kind) {
            matched_topics.push(topic.as_str());
        } else {
            unmatched_topics.push(topic.as_str());
        }
    }
    let details = json!({"isYMYL":ymyl["isYMYL"],"ymylCategories":topics,"disclaimers":matches,
        "matchedTopics":matched_topics,"unmatchedTopics":unmatched_topics,
        "hasDisclaimerSection":selectors.iter().any(|selector| ctx.has(selector)),
        "manualReview":"Review any disclosure needs in context. Detected wording alone cannot establish accuracy or compliance."});
    if !unmatched_topics.is_empty() {
        let message = if matches.is_empty() {
            "No disclaimer wording detected for a candidate YMYL topic".to_owned()
        } else {
            format!(
                "No topic-specific disclaimer wording detected for {}",
                unmatched_topics.join(", ")
            )
        };
        warn(ID, message, details)
    } else if !matched_topics.is_empty() {
        pass(ID, "Topic-specific disclaimer wording detected", details)
    } else if !matches.is_empty() {
        pass(ID, "Candidate disclaimer wording detected", details)
    } else {
        not_measured(
            ID,
            if topics.is_empty() {
                "No disclaimer wording or candidate YMYL topic detected"
            } else {
                "Candidate topic has no topic-specific disclaimer check"
            },
            details,
            if topics.is_empty() {
                "not-applicable"
            } else {
                "manual-review"
            },
        )
    }
}
fn nap(ctx: &Context) -> Value {
    ctx.crawl_result("eeat-nap-consistency", || nap_site(ctx))
}

fn nap_site(ctx: &Context) -> Value {
    let id = "eeat-nap-consistency";
    if ctx.peer_count() < 2 {
        return not_measured(
            id,
            "Schema identity across pages needs a crawl of at least two pages — run with --crawl",
            Value::Null,
            "needs-crawl",
        );
    }
    let (any, observed, issues) = site_query(ctx, |db| {
        db.execute_batch("CREATE TABLE labels(key TEXT UNIQUE, label TEXT);
            CREATE TABLE contacts(kind TEXT,key TEXT,value TEXT,PRIMARY KEY(kind,key,value)) WITHOUT ROWID;")?;
        let mut label =
            db.prepare("INSERT INTO labels VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET label=?2")?;
        let mut add = db.prepare("INSERT OR IGNORE INTO contacts VALUES(?1,?2,?3)")?;
        let mut any = false;
        for p in ctx.peer_rows() {
            let page = ctx
                .peer_html(&p)
                .unwrap_or_default()
                .into_context(p["url"].as_str().unwrap_or(ctx.url.as_str()));
            let items = summary_items(&page);
            page.check_parser_memory()?;
            for i in items {
                any = true;
                if !(i.kind == "Organization"
                    || i.kind.ends_with("Organization")
                    || i.kind.ends_with("Business"))
                {
                    continue;
                }
                let Some(name) = i.data["name"].as_str() else {
                    continue;
                };
                let key = re(r"[^\p{L}\p{N}\p{M}\u{200c}\u{200d}]+")
                    .replace_all(&name.to_lowercase(), " ")
                    .trim()
                    .to_owned();
                if key.is_empty() {
                    continue;
                }
                label.execute([&key, name])?;
                if let Some(phone) = i.data["telephone"].as_str() {
                    let digits = re(r"\D").replace_all(phone, "");
                    if !digits.is_empty() {
                        let normalized = digits
                            .strip_prefix('1')
                            .filter(|suffix| suffix.chars().count() == 10)
                            .unwrap_or(&digits);
                        add.execute(["phone", &key, normalized])?;
                    }
                }
                let address = &i.data["address"];
                let address = if let Some(s) = address.as_str() {
                    s.to_owned()
                } else {
                    [
                        "streetAddress",
                        "addressLocality",
                        "addressRegion",
                        "postalCode",
                        "addressCountry",
                    ]
                    .iter()
                    .filter_map(|k| address[*k].as_str().or(address[*k]["name"].as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
                };
                let a = re(r"[^\p{L}\p{N}\p{M}\u{200c}\u{200d}]+")
                    .replace_all(&address.to_lowercase(), " ")
                    .trim()
                    .to_owned();
                if !a.is_empty() {
                    add.execute(["address", &key, &a])?;
                }
            }
        }
        let mut issues = crate::peers::evidence::Evidence::new(ctx);
        let mut stmt=db.prepare("SELECT label,count(*) FROM labels JOIN contacts USING(key) WHERE kind=?1 GROUP BY labels.rowid HAVING count(*)>1 ORDER BY labels.rowid")?;
        for (kind, unit) in [("phone", "phone numbers"), ("address", "addresses")] {
            let mut rows = stmt.query([kind])?;
            while let Some(row) = rows.next()? {
                issues.push(&format!(
                    "{} has {} {unit}",
                    row.get_ref(0)?.as_str()?,
                    row.get::<_, usize>(1)?
                ))?;
            }
        }
        let observed = db.prepare("SELECT 1 FROM contacts LIMIT 1")?.exists([])?;
        Ok((any, observed, issues.finish(id, "", 4)?))
    });
    if !any {
        return not_measured(
            id,
            "No structured data on the crawled pages to compare",
            Value::Null,
            "not-applicable",
        );
    }
    if !observed {
        not_measured(
            id,
            "No organization phone or address data found to compare",
            json!({"issues":[]}),
            "not-applicable",
        )
    } else if issues.count == 0 {
        pass(
            id,
            "No differing phone or address values detected for matching organization names",
            json!({"issues":[]}),
        )
    } else {
        warn(
            id,
            issues.message,
            json!({"issues":issues.data,"recommendation":"Review whether different values describe distinct locations or departments of the same organization."}),
        )
    }
}
pub(super) fn cookie(ctx: &Context) -> Value {
    let pats = constants("legal/cookie-consent.ts", "CONSENT_PATTERNS");
    let mut detected = vec![];
    for e in ctx.select("script[src]") {
        let src = e.value().attr("src").unwrap_or("");
        if let Some(platform) = strings(&pats["scripts"])
            .iter()
            .find(|s| src.contains(s.as_str()))
        {
            detected.push(format!("Script: {platform}"))
        }
    }
    for e in ctx.select("[class],[id]") {
        let combined = format!(
            "{} {}",
            e.value().attr("class").unwrap_or(""),
            e.value().attr("id").unwrap_or("")
        )
        .to_lowercase();
        if let Some(p) = strings(&pats["platforms"])
            .iter()
            .find(|p| combined.contains(p.as_str()))
        {
            detected.push(format!("Element: {p}"))
        } else if let Some(m) = first_match(&pats["elements"], &combined) {
            detected.push(format!("Element: {m}"))
        }
    }
    for e in ctx.select("button,a,[role=button]") {
        let t = text(e);
        if re("(?i)\\bcookies?\\b").is_match(&t) && first_match(&pats["buttons"], &t).is_some() {
            detected.push(format!("Button: \"{}...\"", truncate(&t, 30)))
        }
    }
    if ctx.select("script:not([src])").iter().any(|e| {
        let s = e.inner_html();
        s.encode_utf16().count() < 50000
            && re("(?i)cookie.?consent|gdpr.?consent|accept.?cookies|cookie.?banner").is_match(&s)
    }) {
        detected.push("Inline consent script".to_owned())
    }
    let mut seen = HashSet::new();
    detected.retain(|s| seen.insert(s.clone()));
    let n = detected.len();
    let mut result = if n>0{pass("legal-cookie-consent",format!("Cookie consent mechanism detected ({n} indicator{})",if n>1{"s"}else{""}),json!({"detected":detected.iter().take(5).collect::<Vec<_>>(),"hasConsent":true}))}else if ctx.has("script[src*=googletagmanager],script[src*=google-analytics],script[src*=analytics],script[src*=facebook],script[src*=hotjar],script[src*=mixpanel]"){warn("legal-cookie-consent","No cookie consent mechanism detected (tracking scripts present)",json!({"hasConsent":false,"hasTracking":true,"issues":["Tracking scripts detected but no cookie consent mechanism found"]}))}else{pass("legal-cookie-consent","No cookie consent mechanism detected (may not be required if no tracking cookies used)",json!({"hasConsent":false,"hasTracking":false}))};
    if result["status"] == "warn" && !crate::context::english_document(&ctx.document) {
        result = not_measured(
            "legal-cookie-consent",
            "Tracking indicators were observed; localized consent controls could not be verified",
            json!({"hasTracking":true}),
            "could-not-verify",
        );
    }
    // A native dialog submission exposes a choice in the document. Its
    // presence cannot establish whether the website honors the decision.
    let choices = ctx.select("dialog[open][aria-label]")
        .into_iter()
        .filter(|dialog| {
            matches!(dialog.value().attr("aria-label").unwrap_or("").trim().to_ascii_lowercase().as_str(),
                "cookie choices" | "cookie preferences" | "cookie consent")
        })
        .filter_map(|dialog| {
            let controls = select_in(dialog, "form[method=dialog i] button[value],form[method=dialog i] input[type=submit i][value]");
            let mut accept = false;
            let mut decline = false;
            for control in controls {
                let element = control.value();
                if element.attr("form").is_some()
                    || element.attr("formmethod").is_some_and(|method| !method.eq_ignore_ascii_case("dialog"))
                    || element.attr("type").is_some_and(|kind| !kind.eq_ignore_ascii_case("submit"))
                    || std::iter::once(control)
                        .chain(control.ancestors().filter_map(ElementRef::wrap))
                        .any(|ancestor| {
                            let node = ancestor.value();
                            node.attr("hidden").is_some() || node.attr("inert").is_some()
                                || node.attr("disabled").is_some()
                        })
                {
                    continue;
                }
                if element.name() == "button"
                    && element.attr("aria-label").is_none_or(|name| name.trim().is_empty())
                    && text(control).trim().is_empty()
                {
                    continue;
                }
                match element.attr("value").unwrap_or("").trim().to_ascii_lowercase().as_str() {
                    "accept" | "accept-all" | "allow-all" => accept = true,
                    "reject" | "reject-all" | "decline" | "deny" | "necessary-only" => decline = true,
                    _ => ()
                }
            }
            accept.then_some(decline)
        })
        .reduce(|first, second| first && second);
    if let Some(choice) = choices {
        result["details"]["choiceControl"] = json!(choice);
        result["details"]["choiceControlScope"] = json!("declared-native-dialog");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_signup_policy_links() {
        for (path, label, expected) in [
            ("yasal", "Kişisel Verilerin Korunması", [1, 0]),
            ("yasal", "KVKK Aydınlatma Metni", [1, 0]),
            ("yasal", "Hizmet Şartları", [0, 1]),
            ("yasal", "Üyelik Sözleşmesi", [0, 1]),
            ("kvkk", "Oku", [1, 0]),
            ("blog/kvkk-news", "Oku", [0, 0]),
            ("search?q=kvkk", "Oku", [0, 0]),
        ] {
            let page = Context::from_html(
                "https://example.test/signup",
                &format!(
                    r#"<form><input type=password></form><footer><a href="/tr/{path}">{label}</a></footer>"#
                ),
            );
            assert_eq!(
                policy_links(&page).map(|links| links.count),
                expected,
                "{path} {label}"
            );
        }
    }

    #[test]
    fn policy_labels_paths_and_accessible_names_are_independent() {
        let check = |body: &str| {
            let page = Context::from_html("https://example.test/", body);
            policy_links(&page).map(|links| links.count)
        };
        for pair in [
            ["سیاست حفظ حریم خصوصی", "قوانین و مقررات"],
            ["سياست‌ حفظ حريم خصوصي", "شرايط استفاده"],
            ["隐私政策", "服务条款"],
            ["隱私政策", "服務條款"],
            ["Политика конфиденциальности", "Условия использования"],
            ["Informativa sulla privacy", "Termini e condizioni"],
            ["Política de Privacidade", "Termos de Uso"],
            ["Politica de Privacidade", "Termos e Condições"],
            ["Kişisel Verilerin Korunması", "HİZMET ŞARTLARI"],
            ["KVKK Aydınlatma Metni", "Üyelik Sözleşmesi"],
            ["GİZLİLİK POLİTİKASI", "Kullanım Koşulları"],
            ["سياسة الخصوصية", "الشروط والأحكام"],
            ["Privacy Policy", "Terms & Conditions"],
            ["Datenschutz", "Nutzungsbedingungen"],
            ["Politique de confidentialité", "Conditions d'utilisation"],
            ["Política de privacidad", "Términos de servicio"],
            ["Informativa privacy", "Termini di servizio"],
        ] {
            for (i, label) in pair.into_iter().enumerate() {
                let expected = if i == 0 { [1, 0] } else { [0, 1] };
                let slug = label.replace(' ', "-");
                let path = url::Url::parse(&format!("https://example.test/pt-BR/{slug}/")).unwrap();
                for anchor in [
                    format!(r#"<a href="/info">{label}</a>"#),
                    format!(r#"<a href="/info" aria-label="{label}"></a>"#),
                    format!(r#"<a href="{path}">Read</a>"#),
                ] {
                    assert_eq!(check(&anchor), expected, "{anchor}");
                }
                assert_eq!(
                    check(&format!(
                        r#"<p>{label}</p><a href="/blog/about-{slug}">More about {label}</a><a href="/find?q={slug}">Search</a>"#
                    )),
                    [0, 0],
                    "{label}"
                );
            }
        }
        assert_eq!(
            check(
                r#"<footer><span id="policy">隱私政策</span><a href="/p" aria-labelledby="policy"></a><a href="/t"><img alt="Termos de Serviço"></a></footer>"#
            ),
            [1, 1]
        );
        assert_eq!(
            check(r#"<a href="/both">Privacy policy and Terms of service</a>"#),
            [1, 1]
        );
        assert_eq!(
            check(
                r#"<a href="/blog/privacy-tips?terms">Privacy</a><a href="/articles?privacy">Terms</a>"#
            ),
            [0, 0]
        );
    }

    #[test]
    fn link_samples_keep_document_order_and_include_later_matches_in_totals() {
        let page = Context::from_html(
            "https://example.test/",
            r#"<html lang="en"><body>
                <a href="/one" rel="PRIVACY-POLICY">One</a>
                <a href="/two" aria-label="Privacy policy">Two</a>
                <a href="/three">Privacy <b>policy</b></a>
                <footer><a href="/privacy">Four</a></footer>"#,
        );
        let rows = run(&page);
        let row = rows
            .iter()
            .find(|r| r["ruleId"] == "eeat-privacy-policy")
            .unwrap();
        assert_eq!(
            row["message"],
            "Privacy policy link found in footer (4 links)"
        );
        assert_eq!(row["details"]["inFooter"], true);
        let links = row["details"]["links"].as_array().unwrap();
        assert_eq!(
            links
                .iter()
                .map(|link| link["href"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["/one", "/two", "/three"]
        );
        assert_eq!(links[2]["text"], "Privacy policy");
    }

    #[test]
    fn shared_entities_preserve_rule_specific_business_types() {
        let page = Context::from_html(
            "https://example.test/",
            r#"<html lang=en><script type="application/ld+json">{"@type":"Dentist"}</script>"#,
        );
        let rows = run(&page);
        let rule = |id: &str| rows.iter().find(|r| r["ruleId"] == id).unwrap();
        assert_eq!(rule("eeat-geo-meta")["details"]["local"], true);
        assert_eq!(
            rule("eeat-physical-address")["details"]["isBusinessSite"],
            false
        );
    }
}
