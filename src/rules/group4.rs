//! Native port of accessibility, mobile, internationalization, source validation and JS rules.
use crate::context::Context;
use crate::rules::{compiled_regex as re, fail, not_measured, pass, text, warn};
use scraper::{ElementRef, Html, Selector};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use unicode_segmentation::UnicodeSegmentation;

fn short(s: &str, n: usize) -> String {
    String::from_utf16_lossy(&s.encode_utf16().take(n).collect::<Vec<_>>())
}
fn js_number(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n.abs() <= i64::MAX as f64 {
        json!(n as i64)
    } else {
        json!(n)
    }
}
fn parse_float(s: &str) -> Option<f64> {
    re(r"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?")
        .find(s.trim_start())
        .and_then(|m| m.as_str().parse().ok())
}
fn parse_int(s: &str) -> Option<i64> {
    re(r"^[+-]?\d+")
        .find(s.trim_start())
        .and_then(|m| m.as_str().parse().ok())
}
fn len(s: &str) -> usize {
    s.encode_utf16().count()
}
fn children(el: ElementRef<'_>) -> Vec<ElementRef<'_>> {
    el.children().filter_map(ElementRef::wrap).collect()
}
fn find<'a>(el: ElementRef<'a>, sel: &str) -> Vec<ElementRef<'a>> {
    el.select(&Selector::parse(sel).expect("static selector"))
        .collect()
}
fn closest<'a>(el: ElementRef<'a>, sel: &str) -> Option<ElementRef<'a>> {
    let selector = Selector::parse(sel).ok()?;
    std::iter::once(el)
        .chain(el.ancestors().filter_map(ElementRef::wrap))
        .find(|e| selector.matches(e))
}
fn parent(el: ElementRef<'_>) -> Option<ElementRef<'_>> {
    el.parent().and_then(ElementRef::wrap)
}
fn attr(el: ElementRef<'_>, name: &str) -> String {
    el.value().attr(name).unwrap_or("").to_owned()
}
fn has(el: ElementRef<'_>, name: &str) -> bool {
    el.value().attr(name).is_some_and(|s| !s.trim().is_empty())
}
fn normalize(s: &str) -> String {
    re(r"[^\p{L}\p{N}\p{M}\u{200c}\u{200d}]+")
        .replace_all(&crate::context::fold_text(s), " ")
        .trim()
        .to_owned()
}
fn norm_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn unique<T: Eq + Clone>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item)
        }
    }
    out
}
fn emit(id: &str, status: &str, message: impl Into<String>, details: Value) -> Value {
    match status {
        "fail" => fail(id, message, details),
        "warn" => warn(id, message, details),
        _ => pass(id, message, details),
    }
}
fn nm(id: &str, msg: &str, details: Value, reason: &str) -> Value {
    let mut v = not_measured(id, msg, details, reason);
    if reason.is_empty() {
        v.as_object_mut().unwrap().remove("reason");
    }
    v
}
fn optional(o: &mut Value, key: &str, v: Option<&str>) {
    if let Some(v) = v {
        o[key] = json!(v)
    }
}

pub fn run(ctx: &Context) -> Vec<Value> {
    run_filtered(ctx, &[])
}

/// A category filter prevents excluded categories from fetching paired pages.
pub fn run_filtered(ctx: &Context, categories: &[String]) -> Vec<Value> {
    let selected =
        |category: &str| categories.is_empty() || categories.iter().any(|c| c == category);
    let mut out = Vec::new();
    if selected("htmlval") {
        html_validation(ctx, &mut out);
    }
    if selected("i18n") {
        internationalization(ctx, &mut out);
    }
    if selected("js") {
        javascript(ctx, &mut out);
    }
    if selected("a11y") {
        accessibility(ctx, &mut out);
    }
    if selected("mobile") {
        mobile(ctx, &mut out);
    }
    out
}

#[derive(Debug)]
struct SourceTag {
    name: String,
    start: usize,
    end: usize,
    closing: bool,
}
// Mirrors upstream's source scanner: quoted attributes, comments and inert text cannot create tags.
fn scan_source(html: &str) -> (String, Vec<SourceTag>) {
    let mut masked = html.as_bytes().to_vec();
    let bytes = html.as_bytes();
    let lower = html.to_ascii_lowercase();
    let mut tags = Vec::new();
    let mut i = 0;
    fn blank(b: &mut [u8], from: usize, to: usize) {
        for c in &mut b[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    }
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with("<!--") {
            let end = html[i + 4..]
                .find("-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(bytes.len());
            blank(&mut masked, i, end);
            i = end;
            continue;
        }
        if matches!(bytes.get(i + 1), Some(b'!' | b'?')) {
            i = html[i..]
                .find('>')
                .map(|p| i + p + 1)
                .unwrap_or(bytes.len());
            continue;
        }
        let closing = bytes.get(i + 1) == Some(&b'/');
        let from = i + if closing { 2 } else { 1 };
        if !bytes.get(from).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        let mut j = from;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || b"_:-".contains(&bytes[j])) {
            j += 1
        }
        let name = lower[from..j].to_owned();
        while j < bytes.len() && bytes[j] != b'>' {
            if bytes[j] == b'\'' || bytes[j] == b'"' {
                let q = bytes[j];
                let end = bytes[j + 1..]
                    .iter()
                    .position(|v| *v == q)
                    .map(|p| j + 1 + p)
                    .unwrap_or(bytes.len());
                blank(&mut masked, j + 1, end);
                j = (end + 1).min(bytes.len());
            } else {
                j += 1
            }
        }
        let end = (j + 1).min(bytes.len());
        tags.push(SourceTag {
            name: name.clone(),
            start: i,
            end,
            closing,
        });
        i = end;
        if !closing && ["script", "style", "textarea", "title", "template"].contains(&name.as_str())
        {
            let stop = lower[i..]
                .find(&format!("</{name}"))
                .map(|p| i + p)
                .unwrap_or(bytes.len());
            blank(&mut masked, i, stop);
            i = stop
        }
    }
    (String::from_utf8(masked).expect("masked UTF8"), tags)
}
fn head_source(source: &str) -> Option<String> {
    let (masked, _) = scan_source(source);
    let start = re(r"(?i)<head(?:\s[^>]*|/?)>")
        .find(&masked)
        .or_else(|| re(r"(?i)<head>").find(&masked))?;
    let rest = &masked[start.end()..];
    let end = re(r"(?i)</head\s*>|<body(?:\s|/|>)")
        .find(rest)
        .map(|m| m.start())
        .unwrap_or(rest.len());
    Some(rest[..end].to_owned())
}
fn start_tags(s: &str) -> Vec<String> {
    re(r"<([a-zA-Z][\w-]*)")
        .captures_iter(s)
        .map(|m| m[1].to_lowercase())
        .collect()
}
fn declares_charset(content_type: &str) -> bool {
    content_type
        .split(';')
        .skip(1)
        .filter_map(|parameter| parameter.split_once('='))
        .any(|(name, value)| {
            name.trim().eq_ignore_ascii_case("charset")
                && !value.trim().trim_matches(['"', '\'']).trim().is_empty()
        })
}
fn html_validation(c: &Context, out: &mut Vec<Value>) {
    let id = "htmlval-missing-doctype";
    let has_html_doctype = c
        .document
        .tree
        .root()
        .children()
        .filter_map(|node| node.value().as_doctype())
        .any(|doctype| {
            doctype.name() == "html"
                && doctype.public_id().is_empty()
                && matches!(doctype.system_id(), "" | "about:legacy-compat")
        });
    out.push(if has_html_doctype {
        pass(id, "DOCTYPE declaration is present", Value::Null)
    } else {
        fail(
            id,
            "Missing DOCTYPE declaration. Add <!DOCTYPE html> at the beginning of the document",
            json!({"found":false}),
        )
    });
    let id = "htmlval-missing-charset";
    let meta_charset = c
        .select("head meta[charset]")
        .into_iter()
        .filter_map(|element| element.value().attr("charset"))
        .find(|value| !value.trim().is_empty());
    let meta_pragma = c
        .select("head meta[http-equiv='content-type' i]")
        .into_iter()
        .filter_map(|element| element.value().attr("content"))
        .find(|value| declares_charset(value));
    out.push(if let Some(value) = meta_charset {
        pass(
            id,
            "Charset is declared via <meta charset>",
            json!({"method":"meta-charset","value":value}),
        )
    } else if let Some(value) = meta_pragma {
        pass(
            id,
            "Charset is declared via <meta http-equiv=\"Content-Type\">",
            json!({"method":"http-equiv","value":value}),
        )
    } else if let Some(value) = c.header("content-type").filter(|value| declares_charset(value)) {
        warn(id,"Charset is only declared in the HTTP Content-Type header, not in HTML. Add <meta charset=\"utf-8\"> to <head>",json!({"method":"header-only","headerValue":value}))
    } else {
        fail(id,"No charset declaration found. Put <meta charset=\"utf-8\"> at the very top of <head>",json!({"found":false}))
    });
    let (masked, tags) = scan_source(&c.html);
    let head = head_source(&c.html);
    let id = "htmlval-invalid-head";
    let metadata = [
        "base", "link", "meta", "noscript", "script", "style", "template", "title",
    ];
    let invalid = unique(
        start_tags(
            &re(r"(?is)<noscript\b[^>]*>.*?</noscript\s*>")
                .replace_all(head.as_deref().unwrap_or(""), ""),
        )
        .into_iter()
        .filter(|name| !metadata.contains(&name.as_str())),
    );
    out.push(if head.is_none() {
        pass(id, "No <head> element found to validate", Value::Null)
    } else if !invalid.is_empty() {
        warn(
            id,
            format!(
                "<head> contains elements that belong in <body>: <{}>",
                invalid.join(">, <")
            ),
            json!({"invalidElements":invalid,"count":invalid.len()}),
        )
    } else {
        pass(
            id,
            "<head> contains only valid metadata elements",
            Value::Null,
        )
    });
    let id = "htmlval-noscript-in-head";
    let noscripts: Vec<_> = re(r"(?is)<noscript\b[^>]*>(.*?)</noscript\s*>")
        .captures_iter(head.as_deref().unwrap_or(""))
        .map(|m| m[1].to_owned())
        .collect();
    let invalid = unique(
        noscripts
            .iter()
            .flat_map(|s| start_tags(s))
            .filter(|t| !["link", "style", "meta"].contains(&t.as_str())),
    );
    out.push(if noscripts.is_empty(){pass(id,"No <noscript> elements found in <head>",Value::Null)}else if invalid.is_empty(){pass(id,"<noscript> in <head> contains only permitted elements",Value::Null)}else{warn(id,format!("<noscript> in <head> contains non-permitted elements: <{}>. Only <link>, <style>, and <meta> are allowed",invalid.join(">, <")),json!({"invalidElements":invalid,"count":invalid.len()}))});
    let id = "htmlval-multiple-heads";
    let n = tags
        .iter()
        .filter(|t| !t.closing && t.name == "head")
        .count();
    out.push(if n <= 1 {
        pass(
            id,
            "Document has a single <head> element",
            json!({"count":n}),
        )
    } else {
        fail(
            id,
            format!("Document has {n} <head> elements. Only one <head> is allowed per document"),
            json!({"count":n}),
        )
    });
    let n = c.html.len();
    let formatted = if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.2} MB", n as f64 / 1048576.0)
    };
    let id = "htmlval-size-limit";
    let (status, msg, threshold) = if n > 2 * 1024 * 1024 {
        (
            "fail",
            format!(
                "HTML document is {formatted}, which exceeds the ~2 MB Googlebot crawl cutoff. Googlebot may only crawl and index the first part of the HTML, so content and links near the end of the document may be missed entirely"
            ),
            Some("~2 MB"),
        )
    } else if n > 500 * 1024 {
        (
            "fail",
            format!(
                "HTML document is {formatted}, which exceeds the 500 KB limit. Consider reducing inline styles, scripts, or splitting content"
            ),
            Some("500 KB"),
        )
    } else if n > 250 * 1024 {
        (
            "warn",
            format!(
                "HTML document is {formatted}. Consider keeping it under 250 KB for optimal performance"
            ),
            Some("250 KB"),
        )
    } else {
        ("pass", format!("HTML document size is {formatted}"), None)
    };
    let mut d = json!({"sizeBytes":n,"sizeFormatted":formatted});
    if let Some(t) = threshold {
        d["threshold"] = json!(t)
    }
    out.push(emit(id, status, msg, d));
    let id = "htmlval-lorem-ipsum";
    let body = c.body_text();
    let matched: Vec<String> = [
        r"(?i)lorem\s+ipsum",
        r"(?i)dolor\s+sit\s+amet",
        r"(?i)consectetur\s+adipiscing",
    ]
    .iter()
    .filter_map(|p| re(p).find(&body).map(|m| m.as_str().to_owned()))
    .collect();
    out.push(if matched.is_empty(){pass(id,"No placeholder text detected",Value::Null)}else{fail(id,format!("Placeholder/dummy text detected: \"{}\". Remove all placeholder text before publishing",matched[0]),json!({"matchedPhrases":matched,"count":matched.len()}))});
    let title_elements = c.html_title_elements().collect::<Vec<_>>();
    let n = title_elements.len();
    out.push(if n <= 1 {
        pass(
            "htmlval-multiple-titles",
            if n == 0 {
                "No <title> element found (checked by core-title-present)"
            } else {
                "Document has a single <title> element"
            },
            json!({"count":n}),
        )
    } else {
        fail(
            "htmlval-multiple-titles",
            format!("Document has {n} <title> elements. Only one <title> is allowed per document"),
            json!({"count":n,"titles":title_elements.iter().map(|e|text(*e)).collect::<Vec<_>>()}),
        )
    });
    let desc = c.select("meta[name=\"description\" i]");
    let n = desc.len();
    out.push(if n<=1{pass("htmlval-multiple-descriptions",if n==0{"No meta description found (checked by core-description-present)"}else{"Document has a single meta description"},json!({"count":n}))}else{fail("htmlval-multiple-descriptions",format!("Document has {n} <meta name=\"description\"> elements. Only one is allowed per document"),json!({"count":n,"descriptions":desc.iter().map(|e|attr(*e,"content")).collect::<Vec<_>>()}))});
    let outside: Vec<_> = title_elements
        .iter()
        .filter(|e| closest(**e, "head").is_none())
        .map(|e| text(*e))
        .collect();
    out.push(if outside.is_empty(){pass("htmlval-title-outside-head",if title_elements.is_empty(){"No <title> element found (checked by core-title-present)"}else{"All <title> elements are inside <head>"},json!({"count":title_elements.len()}))}else{fail("htmlval-title-outside-head",format!("Found {} <title> element(s) outside of <head>. Search engines may ignore a title that is not in <head>",outside.len()),json!({"count":outside.len(),"titles":outside}))});
    let id = "htmlval-base-url";
    let bases = c.select("base");
    let hrefs: Vec<_> = bases.iter().map(|e| attr(*e, "href")).collect();
    let mut problems = Vec::new();
    for raw in &hrefs {
        let h = raw.trim();
        let reason = if h.is_empty() {
            Some("empty")
        } else if h.chars().any(char::is_whitespace) {
            Some("malformed")
        } else if re(r"^[a-zA-Z][a-zA-Z0-9+.-]*:").is_match(h) && !re(r"(?i)^https?://").is_match(h)
        {
            Some("invalid-protocol")
        } else if c.url.join(h).is_err() {
            Some("malformed")
        } else {
            None
        };
        if let Some(reason) = reason {
            problems.push(json!({"href":if reason=="empty"{raw}else{h},"reason":reason}))
        }
    }
    out.push(if bases.is_empty(){pass(id,"No <base> element found",json!({"count":0}))}else if !problems.is_empty(){let descriptions:Vec<_>=problems.iter().map(|p|if p["reason"]=="empty"{"empty href".to_owned()}else{format!("\"{}\" ({})",p["href"].as_str().unwrap(),p["reason"].as_str().unwrap())}).collect();fail(id,format!("<base> href is empty or malformed: {}. Relative links on the page may not resolve correctly for crawlers",descriptions.join(", ")),json!({"count":bases.len(),"hrefs":hrefs,"problems":problems}))}else if bases.len()>1{let distinct=unique(hrefs.iter().map(|s|s.trim()));emit(id,if distinct.len()>1{"fail"}else{"warn"},if distinct.len()>1{format!("Document has {} <base> elements with different hrefs ({}). Only one <base> element is allowed per document",bases.len(),distinct.join(", "))}else{format!("Document has {} <base> elements. Only one <base> element is allowed per document",bases.len())},json!({"count":bases.len(),"hrefs":hrefs}))}else{pass(id,format!("Document has a single valid <base> element ({})",hrefs[0]),json!({"count":1,"hrefs":hrefs}))});
    let starts: Vec<_> = tags.iter().filter(|t| !t.closing).collect();
    let html = starts.iter().find(|t| t.name == "html");
    let head = starts.iter().find(|t| t.name == "head");
    let bodies: Vec<_> = starts.iter().filter(|t| t.name == "body").collect();
    let mut problems = Vec::new();
    if bodies.len() > 1 {
        problems.push(json!({"case":"multiple-body","offset":len(&c.html[..bodies[1].start]),"message":format!("{} <body> start tags",bodies.len())}))
    }
    if let (Some(h), Some(b)) = (html, bodies.first())
        && b.start < h.start
    {
        problems.push(json!({"case":"body-before-html","offset":len(&c.html[..b.start]),"message":"<body> comes before <html>"}))
    }
    if let (Some(h), Some(head)) = (html, head)
        && head.start > h.end
    {
        let between = &masked[h.end..head.start];
        if let Some((first, ch)) = between.char_indices().find(|(_, v)| !v.is_whitespace()) {
            problems.push(json!({"case":"content-before-head","offset":len(&c.html[..h.end+first]),"message":format!("{} between <html> and <head>",if ch=='<'{"an element"}else{"text"})}))
        }
    }
    out.push(if problems.is_empty(){pass("htmlval-body-structure","The document has one <body> and nothing before <head>",Value::Null)}else{fail("htmlval-body-structure",problems.iter().map(|p|format!("{} (at character {})",p["message"].as_str().unwrap(),p["offset"])).collect::<Vec<_>>().join("; "),json!({"problems":problems,"recommendation":"Keep one <head> and one <body> inside <html>, with nothing but whitespace or comments before <head>. Content before <head> makes browsers and search engines ignore the head."}))});
}

fn well_formed_bcp47(tag: &str) -> bool {
    let normal = re(
        r"^(?:[a-z]{2,3}(?:-[a-z]{3}){0,3}|[a-z]{4,8})(?:-[a-z]{4})?(?:-(?:[a-z]{2}|[0-9]{3}))?((?:-(?:[a-z0-9]{5,8}|[0-9][a-z0-9]{3}))*)((?:-[a-wy-z0-9](?:-[a-z0-9]{2,8})+)*)(?:-x(?:-[a-z0-9]{1,8})+)?$",
    );
    if let Some(subtags) = normal.captures(tag) {
        let mut variants = HashSet::new();
        let mut singletons = HashSet::new();
        return subtags[1]
            .split('-')
            .filter(|subtag| !subtag.is_empty())
            .all(|subtag| variants.insert(subtag))
            && subtags[2]
                .split('-')
                .filter(|subtag| subtag.len() == 1)
                .all(|subtag| singletons.insert(subtag));
    }
    re(r"^(?:x(?:-[a-z0-9]{1,8})+|art-lojban|cel-gaulish|en-gb-oed|i-(?:ami|bnn|default|enochian|hak|klingon|lux|mingo|navajo|pwn|tao|tay|tsu)|no-(?:bok|nyn)|sgn-(?:be-fr|be-nl|ch-de)|zh-(?:guoyu|hakka|min(?:-nan)?|xiang))$").is_match(tag)
}

pub(super) fn language_tag(s: &str, hreflang: bool) -> bool {
    let s = s.to_ascii_lowercase();
    if hreflang && s == "x-default" {
        return true;
    }
    if !(if hreflang {
        re(r"^[a-z]{2}(?:-[a-z]{4})?(?:-[a-z]{2})?$").is_match(&s)
    } else {
        well_formed_bcp47(&s)
    }) {
        return false;
    }
    if hreflang {
        // Assigned ISO 3166-1 alpha-2 values. Reserved spellings such as UK
        // and broad geographic codes such as EU do not identify a region here.
        const REGIONS: &str = concat!(
            "ad ae af ag ai al am ao aq ar as at au aw ax az ba bb bd be bf bg bh bi bj bl bm bn bo bq br bs bt bv bw by bz ",
            "ca cc cd cf cg ch ci ck cl cm cn co cr cu cv cw cx cy cz de dj dk dm do dz ec ee eg eh er es et fi fj fk fm fo fr ",
            "ga gb gd ge gf gg gh gi gl gm gn gp gq gr gs gt gu gw gy hk hm hn hr ht hu id ie il im in io iq ir is it je jm jo jp ",
            "ke kg kh ki km kn kp kr kw ky kz la lb lc li lk lr ls lt lu lv ly ma mc md me mf mg mh mk ml mm mn mo mp mq mr ms ",
            "mt mu mv mw mx my mz na nc ne nf ng ni nl no np nr nu nz om pa pe pf pg ph pk pl pm pn pr ps pt pw py qa re ro rs ru ",
            "rw sa sb sc sd se sg sh si sj sk sl sm sn so sr ss st sv sx sy sz tc td tf tg th tj tk tl tm tn to tr tt tv tw tz ",
            "ua ug um us uy uz va vc ve vg vi vn vu wf ws ye yt za zm zw"
        );
        if let Some((_, region)) = s.rsplit_once('-')
            && region.len() == 2
            && !REGIONS.split_ascii_whitespace().any(|code| code == region)
        {
            return false;
        }
        const SCRIPTS: &str = concat!(
            "adlm afak aghb ahom arab aran armi armn avst bali bamu bass batk beng berf bhks blis bopo brah brai bugi buhd cakm ",
            "cans cari cham cher chis chrs cirt copt cpmn cprt cyrl cyrs deva diak dogr dsrt dupl egyd egyh egyp elba elym ethi ",
            "gara geok geor glag gong gonm goth gran grek gujr gukh guru hanb hang hani hano hans hant hatr hebr hira hluw hmng ",
            "hmnp hntl hrkt hung inds ital jamo java jpan jurc kali kana kawi khar khmr khoj kitl kits knda kore kpel krai kthi ",
            "lana laoo latf latg latn leke lepc limb lina linb lisu loma lyci lydi mahj maka mand mani marc maya medf mend merc ",
            "mero mlym modi mong moon mroo mtei mult mymr nagm nand narb nbat newa nkdb nkgb nkoo nshu ogam olck onao orkh orya ",
            "osge osma ougr palm pauc pcun pelm perm phag phli phlp phlv phnx plrd piqd prti psin ranj rjng rohg roro runr samr ",
            "sara sarb saur seal sgnw shaw shrd shui sidd sidt sind sinh sogd sogo sora soyo sund sunu sylo syrc syre syrj syrn ",
            "tagb takr tale talu taml tang tavt tayo telu teng tfng tglg thaa thai tibt tirh tnsa todr tols toto tutg ugar vaii ",
            "visp vith wara wcho wole xpeo xsux yezi yiii zanb zinh zmth zsye zsym zxxx zyyy zzzz"
        );
        if let Some(script) = s.split('-').skip(1).find(|subtag| subtag.len() == 4)
            && !SCRIPTS.split_ascii_whitespace().any(|code| code == script)
        {
            return false;
        }
    }
    let p = s.split('-').next().unwrap_or("");
    if p.len() != 2 {
        return true;
    }
    "aa ab ae af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik in io is it iu iw ja ji jv jw ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mo mr ms mt my na nb nd ne ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg sh si sk sl sm sn so sq sr ss st su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu".split_whitespace().any(|v|v==p)
}
fn annotations(c: &Context) -> Vec<(String, String)> {
    c.select("link[rel~='alternate' i][hreflang]")
        .iter()
        .map(|e| (attr(*e, "hreflang"), attr(*e, "href")))
        .collect()
}
fn has_hreflang_link_header(header: &str) -> bool {
    let links = re(
        r#"(?:^|,)\s*<[^>]+>\s*((?:;\s*[\w!#$%&'*+.^_`|~-]+(?:\s*=\s*(?:"(?:[^"\\]|\\.)*"|[^\s;,]+))?\s*)*)"#,
    );
    let parameter =
        re(r#";\s*([\w!#$%&'*+.^_`|~-]+)(?:\s*=\s*(?:"((?:[^"\\]|\\.)*)"|([^\s;,]+)))?"#);
    for link in links.captures_iter(header) {
        let mut alternate = None;
        let mut hreflang = false;
        for part in parameter.captures_iter(&link[1]) {
            let Some(value) = part.get(2).or_else(|| part.get(3)) else {
                continue;
            };
            if part[1].eq_ignore_ascii_case("rel") && alternate.is_none() {
                alternate = Some(
                    value
                        .as_str()
                        .split_ascii_whitespace()
                        .any(|relation| relation.eq_ignore_ascii_case("alternate")),
                );
            } else if part[1].eq_ignore_ascii_case("hreflang") {
                hreflang |= !value.as_str().trim().is_empty();
            }
        }
        if alternate == Some(true) && hreflang {
            return true;
        }
    }
    false
}

fn absolute_http_target(href: &str) -> bool {
    let href = href.trim();
    re(r"(?i)^https?://[^/?#\\]").is_match(href)
        && url::Url::parse(href).is_ok_and(|target| target.has_host())
}

fn same_document(a: &url::Url, b: &url::Url) -> bool {
    a.origin() == b.origin() && a.path() == b.path() && a.query() == b.query()
}

fn source_link_base(c: &Context) -> url::Url {
    let document = c.document_url();
    c.select("base[href]")
        .into_iter()
        .find(|base| base.value().name.ns.as_str() == "http://www.w3.org/1999/xhtml")
        .and_then(|base| base.value().attr("href"))
        .and_then(|href| document.join(href).ok())
        .filter(|base| !matches!(base.scheme(), "data" | "javascript"))
        .unwrap_or_else(|| document.into_owned())
}
fn localized_document_identity(mut url: url::Url) -> String {
    url.set_fragment(None);
    re(r"%[[:xdigit:]]{2}")
        .replace_all(url.as_str(), |escape: &regex::Captures<'_>| {
            let byte = u8::from_str_radix(&escape[0][1..], 16).expect("hex escape");
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .into_owned()
}
fn crawled_alternate(c: &Context, target: &url::Url) -> Option<Value> {
    c.lookup_peer(
        crate::peers::Identity::Document,
        &crate::peers::document(target.as_str()),
    )
}

fn return_links(
    c: &Context,
    tags: &[(String, String)],
    list: Vec<Value>,
    has_self_reference: bool,
) -> Value {
    const ID: &str = "i18n-hreflang-return-links";
    if tags.is_empty() {
        return if c.header("link").is_some_and(has_hreflang_link_header) {
            nm(
                ID,
                "This HTML comparison cannot verify return links for HTTP hreflang declarations",
                json!({"count":0,"method":"header"}),
                "could-not-verify",
            )
        } else {
            nm(
                ID,
                "No HTML hreflang annotations to compare",
                json!({"count":0}),
                "not-applicable",
            )
        };
    }
    let mut details =
        json!({"count":tags.len(),"hreflangUrls":list,"hasSelfReference":has_self_reference});
    if !has_self_reference {
        details["currentUrl"] = json!(c.url);
        details["recommendation"] = json!(
            "Add a <link rel=\"alternate\" hreflang=\"xx\" href=\"...\"> pointing to the current page URL"
        );
        return warn(
            ID,
            "Hreflang set does not include a self-referencing link for the current page",
            details,
        );
    }
    let mut missing = Vec::new();
    let mut unavailable = Vec::new();
    let mut seen = HashSet::new();
    let source = c.document_url();
    for (language, href) in tags {
        let Ok(mut target) = url::Url::parse(href.trim()) else {
            continue;
        };
        target.set_fragment(None);
        if !language_tag(language.trim(), true)
            || language.trim().eq_ignore_ascii_case("x-default")
            || !matches!(target.scheme(), "http" | "https")
            || same_document(&target, &source)
            || !seen.insert(target.clone())
        {
            continue;
        }
        let peer_row = crawled_alternate(c, &target);
        let peer = peer_row.as_ref();
        let document = peer
            .filter(|p| {
                p["statusCode"]
                    .as_u64()
                    .is_some_and(|status| (200..300).contains(&status))
                    && p["blocked"] != true
                    && p["error"].is_null()
            })
            .and_then(|p| c.peer_html(p))
            .filter(|html| !html.is_empty());
        let Some(document) = document else {
            unavailable.push(target);
            continue;
        };
        let document = Html::parse_document(&document);
        let selector = Selector::parse("head link[rel~=alternate i][hreflang][href]").unwrap();
        let reciprocal = document.select(&selector).any(|element| {
            let language = element.value().attr("hreflang").unwrap_or("");
            let href = element.value().attr("href").unwrap_or("");
            language_tag(language.trim(), true)
                && !language.trim().eq_ignore_ascii_case("x-default")
                && url::Url::parse(href.trim()).is_ok_and(|url| same_document(&url, &source))
        });
        if !reciprocal
            && peer
                .and_then(|page| page["headers"]["link"].as_str())
                .is_some_and(has_hreflang_link_header)
        {
            unavailable.push(target);
        } else if !reciprocal {
            missing.push(target);
        }
    }
    details["missingReturnUrls"] = json!(missing);
    details["unavailableReturnUrls"] = json!(unavailable);
    if !missing.is_empty() {
        details["recommendation"] = json!(
            "Declare a reciprocal hreflang link to the current page on each listed alternate."
        );
        warn(
            ID,
            "Crawled alternates are missing reciprocal HTML hreflang links",
            details,
        )
    } else if !unavailable.is_empty() {
        nm(
            ID,
            "The crawl could not verify every hreflang return link",
            details,
            "could-not-verify",
        )
    } else if seen.is_empty() {
        nm(
            ID,
            "No valid peer alternate requires a return link",
            details,
            "not-applicable",
        )
    } else {
        pass(
            ID,
            "Crawled hreflang alternates point back to the current page",
            details,
        )
    }
}

fn hreflang_canonical(c: &Context, tags: &[(String, String)], header_hreflang: bool) -> Value {
    let id = "i18n-hreflang-to-non-canonical";
    if tags.is_empty() {
        let details = json!({"hasHreflang":header_hreflang});
        return if header_hreflang {
            nm(
                id,
                "This HTML comparison cannot verify HTTP hreflang declarations",
                details,
                "could-not-verify",
            )
        } else {
            nm(
                id,
                "No HTML hreflang annotations to compare",
                details,
                "not-applicable",
            )
        };
    }
    let Some(canonical) = super::group1::observed_canonical(c) else {
        return nm(
            id,
            "No usable canonical URL was observed for comparison",
            json!({"hasHreflang":true,"hasCanonical":false,
                "canonicalHref":c.attr("link[rel=canonical]","href")}),
            "could-not-verify",
        );
    };
    let source = c.document_url();
    let self_references: Vec<_> = tags
        .iter()
        .filter(|(language, href)| {
            language_tag(language.trim(), true)
                && !language.trim().eq_ignore_ascii_case("x-default")
                && absolute_http_target(href)
                && url::Url::parse(href.trim()).is_ok_and(|url| same_document(&url, &source))
        })
        .collect();
    let details = json!({"hasHreflang":true,"hasCanonical":true,"canonicalUrl":canonical});
    if self_references.is_empty() {
        nm(
            id,
            "No valid hreflang self-reference was observed for comparison",
            details,
            "could-not-verify",
        )
    } else if same_document(&canonical, &source) {
        pass(id, "Hreflang self-reference matches canonical URL", details)
    } else {
        warn(
            id,
            "Hreflang self-reference URL differs from canonical URL",
            json!({"mismatches":self_references.iter().map(|(language,href)|json!({"hreflang":language,"href":href})).collect::<Vec<_>>(),
                "canonicalUrl":canonical,
                "recommendation":"Ensure hreflang URLs point to the canonical version of each page"}),
        )
    }
}

fn internationalization(c: &Context, out: &mut Vec<Value>) {
    out.push(super::language::comparison(c));
    let id = "i18n-lang-attribute";
    let lang = c.attr("html", "lang");
    out.push(if !c.has("html"){fail(id,"No <html> element found in the document",json!({"found":false}))}else if lang.as_deref().unwrap_or("").is_empty(){fail(id,"Missing lang attribute on <html> element",json!({"found":true,"hasLang":false,"recommendation":"Add lang attribute: <html lang=\"en\">"}))}else {let lang=lang.unwrap();let lang=lang.trim();if lang.is_empty(){fail(id,"The lang attribute on <html> is empty",json!({"found":true,"hasLang":true,"empty":true}))}else if !language_tag(lang,false){warn(id,format!("Lang attribute \"{lang}\" may not be valid BCP 47 format"),json!({"found":true,"lang":lang,"validFormat":false,"examples":["en","en-US","zh-Hans","pt-BR"]}))}else{pass(id,format!("HTML lang attribute set to \"{lang}\""),json!({"found":true,"lang":lang,"validFormat":true}))}});
    let tags = annotations(c);
    let count = tags.len();
    let list: Vec<_> = tags
        .iter()
        .map(|(l, h)| json!({"hreflang":l,"href":h}))
        .collect();
    let header = c.header("link").unwrap_or("");
    let header_hreflang = has_hreflang_link_header(header);
    let id = "i18n-hreflang";
    if tags.is_empty() {
        let parts: Vec<_> = c.url.path().split('/').filter(|v| !v.is_empty()).collect();
        let own_lang = c
            .attr("html", "lang")
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let mut trans = Vec::new();
        if parts.len() > 1 && parts[0].to_lowercase() == own_lang {
            for link in &c.links {
                if !link.is_internal {
                    continue;
                }
                if let Ok(target) = url::Url::parse(&link.href) {
                    let p: Vec<_> = target.path().split('/').filter(|v| !v.is_empty()).collect();
                    if p.len() > 1
                        && p[0].to_lowercase() != parts[0].to_lowercase()
                        && re(r"(?i)^[a-z]{2}(?:-[a-z0-9]{2,4})?$").is_match(p[0])
                        && p[1..].join("/") == parts[1..].join("/")
                    {
                        let u =
                            format!("{}{}", target.origin().ascii_serialization(), target.path());
                        if !trans.contains(&u) {
                            trans.push(u)
                        }
                    }
                }
            }
        }
        out.push(if header_hreflang{pass(id,"Hreflang is declared in the HTTP Link header, not in the HTML",json!({"count":0,"method":"header"}))}else if !trans.is_empty(){warn(id,format!("Page links to {} other-language version(s) of itself but declares no hreflang in the HTML or HTTP headers",trans.len()),json!({"count":0,"translationLinks":trans.iter().take(10).collect::<Vec<_>>(),"note":"Ignore if hreflang is declared in the XML sitemap, which this rule does not read","recommendation":"Add <link rel=\"alternate\" hreflang=\"...\"> for every language version, including this page itself"}))}else{pass(id,"No hreflang tags found, and no links to other-language versions of this page",json!({"count":0,"note":"Add hreflang tags if you have multi-language or regional versions"}))});
    } else {
        let mut issues = Vec::new();
        let mut self_ref = false;
        let mut default = false;
        let mut codes = HashSet::new();
        let mut languages = Vec::new();
        for (l, h) in &tags {
            let l = l.trim();
            if l.is_empty() {
                issues.push(json!({"issue":"Empty hreflang attribute","href":h}));
                continue;
            }
            if h.is_empty() {
                issues.push(json!({"issue":"Empty href attribute","hreflang":l}));
                continue;
            }
            if !language_tag(l, true) {
                issues.push(json!({"issue":format!("Invalid hreflang format: \"{l}\""),"hreflang":l,"href":h}))
            }
            if !codes.insert(l.to_lowercase()) {
                issues.push(json!({"issue":format!("Duplicate hreflang: \"{l}\""),"hreflang":l}))
            }
            if l.eq_ignore_ascii_case("x-default") {
                default = true;
            } else if !languages.contains(&l) {
                languages.push(l)
            }
            if !absolute_http_target(h) {
                issues.push(
                    json!({"issue":"Hreflang href should be absolute URL","hreflang":l,"href":h}),
                )
            }
            if !l.eq_ignore_ascii_case("x-default")
                && c.url.join(h).is_ok_and(|u| same_document(&u, &c.url))
            {
                self_ref = true
            }
        }
        if !self_ref {
            issues.push(json!({"issue":"Missing self-referencing hreflang for current page"}))
        }
        out.push(if issues.is_empty(){pass(id,format!("Found {count} valid hreflang tags"),json!({"count":count,"languages":languages,"hasXDefault":default,"hasSelfReference":self_ref}))}else{let critical=issues.iter().any(|v|["Empty","Invalid","Duplicate"].iter().any(|w|v["issue"].as_str().unwrap().contains(w)));emit(id,if critical{"fail"}else{"warn"},format!("Found {} hreflang {}(s)",issues.len(),if critical{"issue"}else{"recommendation"}),json!({"count":count,"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len()}))});
    }
    let source = c.document_url();
    let self_ref = tags.iter().any(|(language, href)| {
        language_tag(language.trim(), true)
            && !language.trim().eq_ignore_ascii_case("x-default")
            && absolute_http_target(href)
            && source
                .join(href)
                .is_ok_and(|url| same_document(&url, &source))
    });
    out.push(return_links(c, &tags, list, self_ref));
    let disallows_indexing = |tokens: Vec<String>| {
        tokens
            .iter()
            .any(|token| matches!(token.as_str(), "noindex" | "none"))
    };
    let source = c
        .select("meta[name='robots' i],meta[name='googlebot' i]")
        .into_iter()
        .rev()
        .find_map(|element| {
            let content = element.value().attr("content")?.to_lowercase();
            disallows_indexing(crate::engine::robots_directive_tokens(&content)).then(|| {
                format!(
                    "<meta name=\"{}\" content=\"{content}\">",
                    attr(element, "name")
                )
            })
        })
        .or_else(|| {
            c.header("x-robots-tag")?
                .lines()
                .find(|field| disallows_indexing(crate::engine::google_header_directives(field)))
                .map(|field| format!("X-Robots-Tag: {field}"))
        });
    out.push(if count==0{pass("i18n-hreflang-to-noindex","No hreflang tags found, no conflict possible",json!({"hasHreflang":false,"hasNoindex":source.is_some()}))}else if let Some(source)=source{fail("i18n-hreflang-to-noindex","Page has both hreflang annotations and noindex directive (conflicting signals)",json!({"hasHreflang":true,"hreflangCount":count,"hasNoindex":true,"noindexSource":source,"recommendation":"Remove noindex to allow search engines to index this language version, or remove hreflang if the page should not be indexed"}))}else{pass("i18n-hreflang-to-noindex","No conflict between hreflang and indexing directives",json!({"hasHreflang":true,"hasNoindex":false}))});
    out.push(hreflang_canonical(c, &tags, header_hreflang));
    let id = "i18n-hreflang-to-broken";
    let mut broken = Vec::new();
    let mut valid = Vec::new();
    let mut errors = Vec::new();
    let mut timeouts = Vec::new();
    for (l, h) in &tags {
        let trimmed = h.trim();
        let mut reason = None;
        if trimmed.is_empty() {
            reason = Some("Empty href attribute".to_owned())
        } else if trimmed.starts_with('#') {
            reason = Some("Fragment-only URL".to_owned())
        } else if trimmed.to_lowercase().starts_with("javascript:") {
            reason = Some("javascript: pseudo-protocol".to_owned())
        } else {
            match c.url.join(trimmed) {
                Ok(u) => {
                    if !["http", "https"].contains(&u.scheme()) {
                        reason = Some(format!("Non-HTTP protocol: {}:", u.scheme()))
                    } else {
                        valid.push(json!({"hreflang":l,"href":u}));
                        let status = if same_document(&u, &c.url) {
                            Some(u64::from(c.status))
                        } else {
                            crawled_alternate(c, &u)
                                .filter(|page| page["blocked"] != true && page["error"].is_null())
                                .and_then(|page| page["statusCode"].as_u64())
                        };
                        match status {
                            None | Some(0 | 408 | 429 | 500..=599) => {
                                timeouts.push(json!({"hreflang":l,"href":u,"statusCode":status}))
                            }
                            Some(status) if status >= 400 => {
                                errors.push(json!({"hreflang":l,"href":u,"statusCode":status}))
                            }
                            _ => {}
                        }
                    }
                }
                Err(_) => reason = Some("URL failed to parse".to_owned()),
            }
        }
        if let Some(reason) = reason {
            broken.push(
                json!({"hreflang":l,"href":if trimmed.is_empty(){h}else{trimmed},"reason":reason}),
            )
        }
    }
    out.push(if count == 0 {
        let details = json!({"count":0,"headerHreflang":header_hreflang});
        if header_hreflang {
            nm(id, "This HTML comparison cannot verify HTTP hreflang targets", details, "could-not-verify")
        } else {
            nm(id, "No HTML hreflang URLs to check", details, "not-applicable")
        }
    } else if !broken.is_empty() || !errors.is_empty() {
        fail(id, format!("Found {} broken hreflang URL(s)", broken.len() + errors.len()), json!({
            "totalHreflang": count, "brokenCount": broken.len() + errors.len(),
            "brokenUrls": broken.iter().take(10).collect::<Vec<_>>(),
            "errorCount": errors.len(), "errorUrls": errors.iter().take(10).collect::<Vec<_>>(),
            "timeoutUrls": timeouts.iter().filter(|target| target["statusCode"].is_number()).take(10).collect::<Vec<_>>(),
            "recommendation": "Ensure all hreflang href values are valid absolute HTTP(S) URLs that return a 200 status"
        }))
    } else if !timeouts.is_empty() {
        nm(id, &format!("{} hreflang target(s) could not be verified during collection", timeouts.len()), json!({
            "count": count, "timeoutCount": timeouts.len(), "timeoutUrls": timeouts.iter().take(10).collect::<Vec<_>>(),
            "recommendation": "Re-crawl or fetch these URLs manually to confirm they are reachable"
        }), "could-not-verify")
    } else {
        let message = format!("No broken URL among {} observed hreflang targets", valid.len());
        pass(id, message, json!({"count": valid.len(), "validUrls": valid}))
    });
    let id = "i18n-hreflang-to-redirect";
    let http: Vec<_> = tags
        .iter()
        .filter(|(_, h)| c.url.scheme() == "https" && h.trim().starts_with("http://"))
        .map(|(l, h)| json!({"hreflang":l,"href":h.trim()}))
        .collect();
    let mut redirects = Vec::new();
    let mut unverified_redirects = 0;
    let mut checked_redirects = 0;
    for (l, h) in &tags {
        if h.trim().is_empty() {
            continue;
        }
        if let Ok(u) = c.url.join(h.trim()) {
            let status = if same_document(&u, &c.url) {
                c.redirect_chain
                    .first()
                    .and_then(|hop| hop["statusCode"].as_u64())
                    .or(Some(u64::from(c.status)))
            } else {
                c.lookup_peer(crate::peers::Identity::Exact, u.as_str())
                    .filter(|page| page["blocked"] != true && page["error"].is_null())
                    .and_then(|page| {
                        page["redirectChain"][0]["statusCode"]
                            .as_u64()
                            .or_else(|| page["statusCode"].as_u64())
                    })
            };
            match status {
                Some(status @ (301 | 302 | 303 | 307 | 308)) => {
                    redirects.push(json!({"hreflang":l,"href":u,"statusCode":status}));
                }
                Some(200..=299 | 400..=407 | 409..=428 | 430..=499) => checked_redirects += 1,
                _ if matches!(u.scheme(), "http" | "https") => unverified_redirects += 1,
                _ => {}
            }
        }
    }
    out.push(if redirects.is_empty() {
        let details = json!({"count":count,"currentProtocol":format!("{}:",c.url.scheme()),
            "checkedTargets":checked_redirects,"uncheckedTargets":unverified_redirects,
            "httpCount":http.len(),"httpUrls":http.iter().take(10).collect::<Vec<_>>(),
            "redirectCount":0});
        if count == 0 && !header_hreflang {
            nm(id, "No HTML hreflang URLs to check for redirects", details, "not-applicable")
        } else if checked_redirects == 0 || unverified_redirects != 0 {
            nm(id, "Could not verify redirect behavior for all hreflang targets", details, "could-not-verify")
        } else {
            pass(id, "No hreflang target redirected in the observed responses", details)
        }
    } else {
        warn(id, format!("{} hreflang URL(s) returned redirects during the crawl", redirects.len()),
            json!({"totalHreflang":count,"httpCount":http.len(),
                "httpUrls":http.iter().take(10).collect::<Vec<_>>(),
                "redirectCount":redirects.len(),"redirectingUrls":redirects.iter().take(10).collect::<Vec<_>>(),
                "uncheckedTargets":unverified_redirects,
                "recommendation":"Update hreflang URLs to point at the final destination"}))
    });
    let id = "i18n-hreflang-conflicting";
    let current = localized_document_identity(c.document_url().into_owned());
    let mut langs: Vec<(String, Vec<String>)> = Vec::new();
    let mut urls: Vec<(String, Vec<String>)> = Vec::new();
    for (l, h) in &tags {
        let l = l.trim().to_lowercase();
        let h = h.trim();
        if !language_tag(&l, true) || !absolute_http_target(h) {
            continue;
        }
        let Ok(href) = url::Url::parse(h) else {
            continue;
        };
        let h = localized_document_identity(href);
        if let Some((_, v)) = langs.iter_mut().find(|(k, _)| k == &l) {
            if !v.contains(&h) {
                v.push(h.clone())
            }
        } else {
            langs.push((l.clone(), vec![h.clone()]))
        }
        if l == "x-default" {
            continue;
        }
        if let Some((_, v)) = urls.iter_mut().find(|(k, _)| k == &h) {
            if !v.contains(&l) {
                v.push(l)
            }
        } else {
            urls.push((h, vec![l]))
        }
    }
    let conflicts: Vec<_> = langs
        .iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(l, v)| json!({"hreflang":l,"urls":v}))
        .collect();
    let url_conflicts: Vec<_> = urls
        .iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(u, v)| json!({"url":u,"hreflangs":v}))
        .collect();
    let self_conflict = urls
        .iter()
        .find(|(u, _)| u == &current)
        .filter(|(_, v)| v.len() > 1)
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let n = conflicts.len();
    let mut details = json!({"count":count,"uniqueLanguages":langs.len(),"conflictCount":n,
        "conflicts":conflicts.iter().take(10).collect::<Vec<_>>(),
        "urlConflicts":url_conflicts.iter().take(10).collect::<Vec<_>>(),
        "selfReferencingLangs":self_conflict});
    out.push(if count == 0 && !header_hreflang {
        nm(
            id,
            "No HTML hreflang declarations to compare",
            details,
            "not-applicable",
        )
    } else if langs.is_empty() {
        nm(
            id,
            "No valid HTML hreflang declarations to compare",
            details,
            "could-not-verify",
        )
    } else if n == 0 {
        pass(
            id,
            "No locale declares conflicting hreflang targets",
            details,
        )
    } else {
        details["totalHreflang"] = json!(count);
        details["recommendation"] = json!("Declare one destination per language or region code.");
        fail(id, format!("Found {n} hreflang conflict(s)"), details)
    });
    let id = "i18n-hreflang-relative-url";
    let relative: Vec<_> = tags
        .iter()
        .filter(|(_, h)| !absolute_http_target(h))
        .map(|(l, h)| json!({"hreflang":l.trim(),"href":h.trim()}))
        .collect();
    out.push(if count==0{pass(id,"No hreflang tags found",json!({"count":0}))}else if relative.is_empty(){pass(id,format!("All {count} hreflang annotation(s) use absolute URLs"),json!({"count":count}))}else{fail(id,format!("Found {} hreflang annotation(s) using relative URLs",relative.len()),json!({"totalHreflang":count,"relativeCount":relative.len(),"relativeAnnotations":relative.iter().take(10).collect::<Vec<_>>(),"recommendation":"Hreflang targets must be absolute URLs including the protocol (e.g. https://example.com/fr/)."}))});
    let id = "i18n-hreflang-x-default";
    let defaults: Vec<_> = tags
        .iter()
        .filter(|(l, h)| l.trim().eq_ignore_ascii_case("x-default") && !h.trim().is_empty())
        .map(|(_, h)| {
            c.url
                .join(h.trim())
                .map(|u| u.to_string())
                .unwrap_or(h.clone())
        })
        .collect();
    let overlapping: Vec<_> = tags
        .iter()
        .filter(|(l, h)| {
            !l.trim().is_empty()
                && !l.trim().eq_ignore_ascii_case("x-default")
                && !h.trim().is_empty()
                && defaults.contains(
                    &c.url
                        .join(h.trim())
                        .map(|u| u.to_string())
                        .unwrap_or(h.clone()),
                )
        })
        .map(|(l, h)| json!({"hreflang":l.trim().to_lowercase(),"href":h.trim()}))
        .collect();
    out.push(if count==0{pass(id,"No hreflang tags found",json!({"count":0}))}else if defaults.is_empty(){pass(id,"No x-default hreflang annotation found",json!({"count":count,"hasXDefault":false}))}else if !overlapping.is_empty(){pass(id,format!("{} hreflang annotation(s) also target the x-default URL",overlapping.len()),json!({"count":count,"hasXDefault":true,"alsoXDefault":true,"overlapping":overlapping.iter().take(10).collect::<Vec<_>>()}))}else{pass(id,"No hreflang annotation duplicates the x-default target",json!({"count":count,"hasXDefault":true,"alsoXDefault":false}))});
    let id = "i18n-hreflang-lang-mismatch";
    let html_lang = c
        .attr("html", "lang")
        .or_else(|| c.attr("html", "xml:lang"))
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let document = c.document_url();
    let declared =
        crate::context::document_language(&c.document).filter(|_| language_tag(&html_lang, false));
    let primary = declared.as_ref().map(|id| id.language.as_str());
    let scripts_conflict = |language: &str| {
        declared
            .as_ref()
            .and_then(|id| id.script)
            .is_some_and(|script| {
                language
                    .parse::<icu_locale::LanguageIdentifier>()
                    .ok()
                    .and_then(|id| id.script)
                    .is_some_and(|target| target != script)
            })
    };
    let mut self_languages = tags
        .iter()
        .filter(|(l, h)| {
            !l.trim().is_empty()
                && !l.trim().eq_ignore_ascii_case("x-default")
                && !h.trim().is_empty()
                && language_tag(l.trim(), true)
                && absolute_http_target(h)
                && document
                    .join(h.trim())
                    .is_ok_and(|u| same_document(&u, &document))
        })
        .map(|(l, _)| l.trim().to_lowercase())
        .rev();
    let self_lang = self_languages
        .clone()
        .find(|l| l.split('-').next() != primary || scripts_conflict(l))
        .or_else(|| self_languages.next());
    out.push(if count == 0 {
        let details = json!({"hasHreflang":header_hreflang});
        if header_hreflang {
            nm(id, "This HTML comparison cannot verify HTTP hreflang declarations", details, "could-not-verify")
        } else {
            nm(id, "No HTML hreflang annotations to compare", details, "not-applicable")
        }
    } else if let Some((language, html_primary)) = self_lang.as_ref().zip(primary) {
        let hreflang_primary = language.split('-').next().unwrap();
        if html_primary == hreflang_primary && !scripts_conflict(language) {
            pass(id, format!("HTML lang \"{html_lang}\" matches hreflang self-reference \"{language}\""),
                json!({"htmlLang":html_lang,"hreflangLang":language,"primaryLanguage":html_primary,"match":true}))
        } else {
            warn(id, format!("HTML lang \"{html_lang}\" does not match hreflang self-reference \"{language}\""),
                json!({"htmlLang":html_lang,"hreflangLang":language,"langPrimary":html_primary,
                    "hreflangPrimary":hreflang_primary,"match":false,
                    "recommendation":if html_primary == hreflang_primary {
                        "Ensure the html lang attribute and hreflang self-reference agree on the explicitly declared script"
                    } else { "Ensure the html lang attribute and hreflang self-reference use the same primary language code" }}))
        }
    } else {
        nm(id, "The page needs a valid HTML lang and a hreflang self-reference to compare",
            json!({"hasHreflang":true,"hasLang":!html_lang.is_empty(),"htmlLang":html_lang,
                "hasSelfReference":self_lang.is_some()}), "could-not-verify")
    });
    let id = "i18n-hreflang-multiple-methods";
    out.push(match(count>0,header_hreflang){(false,false)=>pass(id,"No hreflang declarations found",json!({"htmlHreflang":false,"headerHreflang":false})),(true,false)=>pass(id,"Hreflang declared via HTML link tags only (consistent method)",json!({"htmlHreflang":true,"headerHreflang":false,"method":"html","htmlCount":count})),(false,true)=>pass(id,"Hreflang declared via HTTP Link header only (consistent method)",json!({"htmlHreflang":false,"headerHreflang":true,"method":"header"})),(true,true)=>warn(id,"Hreflang declared via both HTML link tags and HTTP Link header (risk of inconsistency)",json!({"htmlHreflang":true,"headerHreflang":true,"htmlCount":count,"linkHeader":header,"recommendation":"Use a single method for hreflang declaration to avoid conflicting annotations"}))});
    let id = "i18n-hreflang-incoming-invalid";
    if c.peer_count() == 0 {
        out.push(nm(id,"Validating incoming hreflang annotations needs per-page crawl state - run with --crawl to build it",Value::Null,"needs-crawl"))
    } else {
        let mut incoming = 0usize;
        let mut invalid = Vec::new();
        let mut invalid_count = 0usize;
        let current = c.document_url();
        let build = || {
            super::graph_store::GraphStore::build(|db| {
                db.execute_batch(
                    "CREATE TABLE tags(target TEXT,source TEXT,code TEXT,valid INTEGER);
                CREATE INDEX incoming ON tags(target);",
                )?;
                let mut insert = db.prepare("INSERT INTO tags VALUES(?1,?2,?3,?4)")?;
                for page in c.peer_rows() {
                    let Some(source) = page["url"].as_str() else {
                        continue;
                    };
                    let Some(source_url) = url::Url::parse(source).ok() else {
                        continue;
                    };
                    let document_url = page["redirectChain"]
                        .as_array()
                        .and_then(|chain| chain.last())
                        .and_then(|hop| hop["url"].as_str())
                        .and_then(|address| url::Url::parse(address).ok())
                        .unwrap_or(source_url);
                    let doc = c.peer_html(&page).unwrap_or_default().into_document();
                    for e in
                        doc.select(&Selector::parse("link[rel~='alternate' i][hreflang]").unwrap())
                    {
                        let code = attr(e, "hreflang");
                        let href = attr(e, "href");
                        if !href.trim().is_empty()
                            && let Ok(target) = document_url.join(&href)
                            && !same_document(&document_url, &target)
                        {
                            insert.execute(rusqlite::params![
                                crate::peers::document(target.as_str()),
                                source,
                                code,
                                language_tag(code.trim(), true)
                            ])?;
                        }
                    }
                }
                Ok(())
            })
        };
        let fallback;
        let index = if let Some(cache) = c.crawl_links.as_ref().filter(|cache| cache.matches(c)) {
            cache.international.get_or_init(build)
        } else {
            fallback = build();
            &fallback
        };
        index.read(|db|{
            let mut stmt=db.prepare_cached("SELECT source,code,valid FROM tags WHERE target=?1 ORDER BY rowid")?;
            let mut rows=stmt.query([crate::peers::document(current.as_str())])?;
            while let Some(row)=rows.next()?{
                incoming+=1;
                if !row.get::<_,bool>(2)?{
                    invalid_count+=1;
                    if invalid.len()<10{
                        invalid.push(json!({"source":row.get_ref(0)?.as_str()?,"hreflang":row.get_ref(1)?.as_str()?}));
                    }
                }
            }
            Ok(())
        });
        out.push(if invalid.is_empty(){pass(id,if incoming==0{"No other crawled page annotates this URL with hreflang"}else{"All incoming hreflang annotations use valid codes"},json!({"incomingCount":incoming}))}else{fail(id,format!("{} incoming hreflang annotation(s) use invalid language/region codes",invalid_count),json!({"invalid":invalid.iter().take(10).collect::<Vec<_>>(),"incomingCount":incoming,"impact":"Annotations with invalid codes are ignored by search engines, so this page loses the declared cluster membership.","recommendation":"Fix the annotations on the source pages to use valid ISO 639-1 language codes with optional ISO 3166-1 Alpha-2 region codes (e.g. \"en\", \"en-GB\")."}))})
    }
}

fn js_field(document: &Html, selector: &str, attribute: &str) -> String {
    if selector == "title" {
        return crate::context::document_title(document).unwrap_or_default();
    }
    let selector = Selector::parse(selector).expect("static selector");
    document
        .select(&selector)
        .next()
        .map(|element| {
            if attribute.is_empty() {
                text(element)
            } else {
                element
                    .value()
                    .attr(attribute)
                    .unwrap_or("")
                    .trim()
                    .to_owned()
            }
        })
        .unwrap_or_default()
}

pub(crate) fn dom_robots_directives(doc: &Html) -> [bool; 2] {
    let selector = Selector::parse("head meta[name=robots i],head meta[name=googlebot i]")
        .expect("static selector");
    let mut noindex = false;
    let mut nofollow = false;
    for token in doc
        .select(&selector)
        .filter_map(|meta| meta.value().attr("content"))
        .flat_map(crate::engine::robots_directive_tokens)
    {
        let none = token.eq_ignore_ascii_case("none");
        noindex |= none || token.eq_ignore_ascii_case("noindex");
        nofollow |= none || token.eq_ignore_ascii_case("nofollow");
    }
    [noindex, nofollow]
}

pub(crate) struct PrimaryText {
    pub(crate) blocks: Vec<String>,
    pub(crate) complete: bool,
}

impl PrimaryText {
    pub(crate) fn sample(document: &Html) -> Self {
        Self::filtered(document, |_| false)
    }

    pub(crate) fn filtered(
        document: &Html,
        skip: impl Fn(scraper::ElementRef<'_>) -> bool,
    ) -> Self {
        const MAX_BYTES: usize = 128 * 1024;
        const MAX_BLOCKS: usize = 512;
        let mut blocks = Vec::new();
        let mut block = String::new();
        let mut pending_space = false;
        let mut bytes = 0;
        let complete = Context::visit_filtered_primary_text(document, skip, |fragment| {
            let Some(fragment) = fragment else {
                if !block.is_empty() {
                    blocks.push(std::mem::take(&mut block));
                }
                pending_space = false;
                return true;
            };
            for character in fragment.chars() {
                if character.is_whitespace() {
                    pending_space = !block.is_empty();
                    continue;
                }
                bytes += character.len_utf8() + usize::from(pending_space);
                if blocks.len() == MAX_BLOCKS || bytes > MAX_BYTES {
                    return false;
                }
                if pending_space {
                    block.push(' ');
                    pending_space = false;
                }
                block.push(character);
            }
            true
        });
        if !block.is_empty() {
            blocks.push(block);
        }
        Self { blocks, complete }
    }

    fn len_utf16(&self) -> usize {
        self.blocks.iter().map(|block| len(block)).sum::<usize>()
            + self.blocks.len().saturating_sub(1)
    }

    fn bytes(&self) -> impl Iterator<Item = u8> + '_ {
        self.blocks
            .iter()
            .flat_map(|block| block.bytes().chain(*b" "))
    }
}

pub(crate) fn changed_blocks(source: &PrimaryText, other: &PrimaryText) -> (usize, Vec<String>) {
    let mut available = HashMap::<&str, usize>::new();
    for block in &other.blocks {
        *available.entry(block).or_default() += 1;
    }
    let mut added = 0;
    let mut examples = Vec::new();
    for block in &source.blocks {
        if let Some(count) = available
            .get_mut(block.as_str())
            .filter(|count| **count > 0)
        {
            *count -= 1;
        } else {
            added += 1;
            if examples.len() < 5 {
                examples.push(block.chars().take(160).collect());
            }
        }
    }
    (added, examples)
}

fn incomplete_capture(diagnostics: &Value) -> bool {
    diagnostics["renderError"].is_string()
        || matches!(
            diagnostics["captureState"].as_str(),
            Some("timeout" | "incomplete")
        )
}

fn content_provenance(
    c: &Context,
    raw_url: &url::Url,
    rendered_url: Option<&url::Url>,
    rendered: Option<&Html>,
    out: &mut Vec<Value>,
) {
    const CONTENT: &str = "js-rendered-content";
    const SSR: &str = "js-ssr-check";
    static BUSY: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
        Selector::parse(
            "body[aria-busy=true i],main[aria-busy=true i],[role=main][aria-busy=true i]",
        )
        .expect("static selector")
    });
    let raw = PrimaryText::sample(&c.document);
    let raw_length = raw.len_utf16();
    let raw_busy = c.document.select(&BUSY).next().is_some();
    let mut initial = json!({
        "bodyTextLength":raw_length,"documentUrl":raw_url,"frame":"top",
        "sourceTextPresent":raw_length != 0,"sourceSampleComplete":raw.complete,
        "sourceBusy":raw_busy
    });
    let unavailable = |details: Value| {
        nm(
            SSR,
            "The available evidence does not establish how the page was generated",
            details,
            "could-not-verify",
        )
    };
    let diagnostics = c
        .render_diagnostics
        .as_ref()
        .filter(|value| !value.is_null());
    let Some((rendered, rendered_url)) = rendered.zip(rendered_url) else {
        if let Some(diagnostics) = diagnostics {
            let mut details = json!({"rawDocumentUrl":raw_url,"renderedDocumentUrl":diagnostics["documentUrl"],
                "captureState":diagnostics["captureState"],"renderError":diagnostics["renderError"],
                "documentStatus":diagnostics["documentStatus"]});
            if let Some(frames) = diagnostics.get("frameEvidence") {
                details["frameEvidence"] = frames.clone();
            }
            out.push(nm(
                CONTENT,
                "A comparable Chromium document was not captured",
                details,
                "could-not-verify",
            ));
        } else {
            out.push(nm(
                CONTENT,
                "Rendered DOM not available - run with --cwv to enable JavaScript rendering checks",
                Value::Null,
                "",
            ));
        }
        out.push(unavailable(initial));
        return;
    };
    let after = PrimaryText::sample(rendered);
    let after_length = after.len_utf16();
    let rendered_busy = rendered.select(&BUSY).next().is_some();
    let same_text = raw.bytes().eq(after.bytes());
    let ((added, added_examples), (removed, removed_examples)) = if same_text {
        ((0, Vec::new()), (0, Vec::new()))
    } else {
        (changed_blocks(&after, &raw), changed_blocks(&raw, &after))
    };
    let reordered = !same_text && added == 0 && removed == 0;
    let ready = diagnostics.is_some_and(|d| d["readinessObserved"] == true);
    let mut details = json!({
        "rawContentLength":raw_length,"renderedContentLength":after_length,
        "ratio": if raw_length == 0 { "N/A".into() } else { format!("{:.2}", after_length as f64 / raw_length as f64) },
        "rawDocumentUrl":raw_url,"renderedDocumentUrl":rendered_url,"frame":"top",
        "rawSampleComplete":raw.complete,"renderedSampleComplete":after.complete,
        "rawBusy":raw_busy,"renderedBusy":rendered_busy,
        "samplesEqual":same_text,"blocksReordered":reordered,"readinessObserved":ready,
        "addedBlocks":added,"removedBlocks":removed,
        "addedExamples":added_examples,"removedExamples":removed_examples,
    });
    if let Some(diagnostics) = diagnostics {
        for field in [
            "frameEvidence",
            "renderingProfile",
            "renderError",
            "captureState",
        ] {
            if let Some(value) = diagnostics.get(field) {
                details[field] = value.clone();
            }
        }
    }
    if added > 0 || removed > 0 {
        let api_responses: Vec<_> = c
            .assets
            .iter()
            .flatten()
            .filter(|asset| matches!(asset["resourceType"].as_str(), Some("fetch" | "xhr")))
            .take(5)
            .map(|asset| json!({"url":asset["url"],"statusCode":asset["statusCode"]}))
            .collect();
        if !api_responses.is_empty() {
            details["observedApiResponses"] = json!(api_responses);
        }
    }
    let incomplete = !raw.complete
        || !after.complete
        || rendered_busy
        || diagnostics.is_some_and(|d| {
            incomplete_capture(d) || d["blockedRequestCount"].as_u64().unwrap_or(0) > 0
        });
    let comparable_text = !incomplete && (raw_length != 0 || after_length != 0);
    out.push(if !comparable_text {
        nm(
            CONTENT,
            if incomplete {
                "The primary text comparison is incomplete"
            } else {
                "Neither top-level document supplied primary text to compare"
            },
            details,
            "could-not-verify",
        )
    } else if !same_text {
        let mut result = warn(
            CONTENT,
            if reordered {
                "The rendered document reordered the sampled primary text blocks".into()
            } else {
                format!(
                    "The rendered document added {added} and removed {removed} primary text block(s)"
                )
            },
            details,
        );
        result["advisory"] = json!(true);
        result
    } else if ready {
        pass(
            CONTENT,
            "The primary text samples match after the configured readiness condition was observed",
            details,
        )
    } else {
        nm(
            CONTENT,
            "The primary text samples match, but readiness was not established",
            details,
            "could-not-verify",
        )
    });
    initial["renderedDocumentUrl"] = json!(rendered_url);
    out.push(unavailable(initial));
}

fn javascript(c: &Context, out: &mut Vec<Value>) {
    let raw_url = c.document_url();
    let rendered_url = c
        .rendered_document_url()
        .filter(|url| (200..300).contains(&c.status) && same_document(url, &raw_url));
    let snapshot = rendered_url
        .as_ref()
        .and_then(|_| c.rendered_html.as_deref().map(Html::parse_document));
    let rendered = snapshot.as_ref().filter(|_| {
        !c.render_diagnostics
            .as_ref()
            .is_some_and(incomplete_capture)
    });
    let presence = [
        (
            "title",
            "title",
            "",
            "renderedTitle",
            "Title tag",
            "Ensure your JavaScript framework injects the <title> tag during rendering",
        ),
        (
            "description",
            "meta[name=\"description\"]",
            "content",
            "renderedDescription",
            "Meta description",
            "Ensure your JavaScript framework injects <meta name=\"description\"> during rendering",
        ),
        (
            "h1",
            "h1",
            "",
            "renderedH1",
            "H1 heading",
            "Ensure your JavaScript framework renders an H1 heading element",
        ),
        (
            "canonical",
            "link[rel=\"canonical\"]",
            "href",
            "renderedCanonical",
            "Canonical link tag",
            "Ensure your JavaScript framework injects <link rel=\"canonical\"> during rendering",
        ),
    ];
    for (key, sel, a, field, label, recommendation) in presence {
        let id = format!("js-rendered-{key}");
        if let Some(r) = rendered {
            let val = js_field(r, sel, a);
            let mut d = json!({});
            d[field] = if val.is_empty() {
                Value::Null
            } else {
                json!(val)
            };
            if val.is_empty() {
                d["recommendation"] = json!(recommendation);
                out.push(fail(
                    &id,
                    format!(
                        "{label} is {} in the rendered DOM after JavaScript execution",
                        if key == "title" || key == "h1" {
                            "missing or empty"
                        } else {
                            "missing"
                        }
                    ),
                    d,
                ))
            } else {
                out.push(pass(
                    &id,
                    format!("{label} is present in the rendered DOM"),
                    d,
                ))
            }
        } else {
            out.push(nm(
                &id,
                "Rendered DOM not available - run with --cwv to enable JavaScript rendering checks",
                Value::Null,
                "",
            ))
        }
    }
    for (key, sel, a, field, label, missing, impact, recommendation) in [
        (
            "canonical-mismatch",
            "link[rel=\"canonical\"]",
            "href",
            "Canonical",
            "Canonical URL",
            "Canonical tag not present in either raw or rendered DOM (no mismatch)",
            "Search engines may see different canonical URLs depending on JS execution",
            "Ensure the canonical URL is consistent in both raw HTML and after JS rendering",
        ),
        (
            "title-modified",
            "title",
            "",
            "Title",
            "Title",
            "Title is not present in either raw or rendered DOM (no modification detected)",
            "Search engines primarily use the raw HTML title; the JS-modified title may not be indexed",
            "Set the correct title in server-side HTML rather than modifying it with JavaScript",
        ),
        (
            "description-modified",
            "meta[name=\"description\"]",
            "content",
            "Description",
            "Meta description",
            "Meta description is not present in either raw or rendered DOM (no modification detected)",
            "Search engines may use the raw HTML description for search result snippets",
            "Set the correct meta description in server-side HTML rather than modifying it with JavaScript",
        ),
        (
            "h1-modified",
            "h1",
            "",
            "H1",
            "H1 heading",
            "H1 is not present in either raw or rendered DOM (no modification detected)",
            "Search engines may index the raw HTML H1; the JS-modified heading may not be used",
            "Set the correct H1 heading in server-side HTML rather than modifying it with JavaScript",
        ),
    ] {
        let id = format!("js-{key}");
        if let Some(r) = rendered {
            let raw = js_field(&c.document, sel, a);
            let after = js_field(r, sel, a);
            let mut details = json!({});
            details[format!("raw{field}")] = if raw.is_empty() {
                Value::Null
            } else {
                json!(raw)
            };
            details[format!("rendered{field}")] = if after.is_empty() {
                Value::Null
            } else {
                json!(after)
            };
            let canonical = key == "canonical-mismatch";
            out.push(if raw.is_empty() && after.is_empty() {
                pass(&id, missing, details)
            } else if raw != after {
                details["impact"] = json!(impact);
                details["recommendation"] = json!(recommendation);
                if canonical {
                    fail(
                        &id,
                        "Canonical URL changed after JavaScript execution",
                        details,
                    )
                } else {
                    warn(
                        &id,
                        format!("{label} was modified by JavaScript execution"),
                        details,
                    )
                }
            } else {
                let message = if canonical {
                    "Canonical URL is consistent between raw and rendered DOM".to_owned()
                } else {
                    format!("{label} is unchanged after JavaScript execution")
                };
                pass(&id, message, details)
            });
        } else {
            out.push(nm(
                &id,
                "Rendered DOM not available - run with --cwv to enable JavaScript rendering checks",
                Value::Null,
                "",
            ));
        }
    }
    let id = "js-noindex-mismatch";
    if let Some(r) = rendered {
        let raw = dom_robots_directives(&c.document);
        let after = dom_robots_directives(r);
        let mut changes = Vec::new();
        for (key, removed, added) in [
            (
                0,
                "JavaScript removed the noindex directive (page becomes indexable after JS)",
                "JavaScript added a noindex directive (page becomes hidden after JS)",
            ),
            (
                1,
                "JavaScript removed the nofollow directive (page links become followed after JS)",
                "JavaScript added a nofollow directive (page links become unfollowed after JS)",
            ),
        ] {
            if raw[key] != after[key] {
                changes.push(if raw[key] { removed } else { added })
            }
        }
        let mut d = json!({"rawHasNoindex":raw[0],"renderedHasNoindex":after[0],"rawHasNofollow":raw[1],"renderedHasNofollow":after[1]});
        out.push(if changes.is_empty(){pass(id,"Noindex and nofollow status is consistent between raw and rendered DOM",d)}else{d["direction"]=json!(changes.join("; "));d["impact"]=json!("Search engines may index, de-index, or follow links inconsistently depending on JS execution");d["recommendation"]=json!("Set noindex/nofollow directives in server-side HTML, not via client-side JavaScript");fail(id,format!("Robots directives changed after JavaScript execution: {}",changes.join("; ")),d)})
    } else {
        out.push(nm(
            id,
            "Rendered DOM not available - run with --cwv to enable JavaScript rendering checks",
            Value::Null,
            "",
        ))
    }
    content_provenance(c, &raw_url, rendered_url.as_deref(), snapshot.as_ref(), out);
    let id = "js-rendered-links";
    if let Some(r) = rendered {
        let raw = c.count("a[href]");
        let after = r
            .select(&Selector::parse("a[href]").expect("static selector"))
            .count();
        let diff = after.saturating_sub(raw);
        let mut d = json!({"rawLinkCount":raw,"renderedLinkCount":after,"addedByJs":diff});
        out.push(if after>raw*2&&diff>10{d["impact"]=json!("Search engines may miss JS-rendered links during initial crawling");d["recommendation"]=json!("Include critical navigation and internal links in server-side HTML for reliable discovery");warn(id,format!("JavaScript adds {diff} links to the page; most links are not in raw HTML"),d)}else{pass(id,"Links are mostly present in raw HTML",d)})
    } else {
        out.push(nm(
            id,
            "Rendered DOM not available - run with --cwv to enable JavaScript rendering checks",
            Value::Null,
            "",
        ))
    }
    let id = "js-blocked-resources";
    let page_url = c.document_url();
    let scripts: Vec<_> = c
        .select("script[src]")
        .into_iter()
        .filter_map(|script| {
            let src = script.value().attr("src")?.trim();
            let target = page_url.join(src).ok()?;
            (!src.is_empty() && page_url.origin() == target.origin()).then_some((src, target))
        })
        .collect();
    if scripts.is_empty() {
        out.push(nm(
            id,
            "No same-origin script URLs to check against robots.txt",
            json!({"scriptCount":0}),
            "not-applicable",
        ));
    } else if let Some(robots) = c.robots_txt.as_deref() {
        let matcher = crate::crawler::RobotsMatcher::new(robots, "googlebot");
        let blocked: Vec<_> = scripts
            .iter()
            .filter(|(_, target)| !matcher.is_allowed(target.as_str()))
            .map(|(source, _)| source)
            .collect();
        out.push(if blocked.is_empty(){pass(id,"No JavaScript resources are blocked by robots.txt",json!({"totalScripts":scripts.len()}))}else{warn(id,format!("{} JavaScript resource(s) may be blocked by robots.txt",blocked.len()),json!({"blockedScripts":blocked,"totalScripts":scripts.len(),"impact":"Search engines cannot render the page properly if JS resources are blocked","recommendation":"Allow search engine access to JavaScript files in robots.txt"}))});
    } else {
        out.push(nm(
            id,
            "No robots.txt available to check for blocked JS resources",
            json!({"totalScripts":scripts.len()}),
            "could-not-verify",
        ));
    }
    let id = "js-document-write";
    let mut occurrences = Vec::new();
    let pat = re(r"document\s*\.\s*write(?:ln)?\s*\(");
    for e in c.select("script:not([src])") {
        let script_type = attr(e, "type").to_ascii_lowercase();
        let mime = script_type.split(';').next().unwrap_or("").trim();
        if ![
            "",
            "module",
            "text/javascript",
            "application/javascript",
            "text/ecmascript",
            "application/ecmascript",
        ]
        .contains(&mime)
        {
            continue;
        }
        let s = e.text().collect::<String>();
        let n = pat.find_iter(&s).count();
        if let Some(m) = pat.find(&s) {
            let begin = s[..m.start()]
                .char_indices()
                .rev()
                .nth(19)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let end = s[m.start()..]
                .char_indices()
                .nth(60)
                .map(|(i, _)| m.start() + i)
                .unwrap_or(s.len());
            occurrences.push(json!({"snippet":norm_ws(&s[begin..end]),"count":n}))
        }
    }
    let total: usize = occurrences
        .iter()
        .map(|v| v["count"].as_u64().unwrap_or(0) as usize)
        .sum();
    out.push(if total==0{pass(id,"No document.write() patterns in inline scripts",json!({"url":c.url,"occurrences":occurrences,"total":total}))}else{warn(id,format!("{total} possible document.write() call(s) found in {} inline script(s). Confirm that the source matches are executable calls before reviewing blocking behavior.",occurrences.len()),json!({"url":c.url,"occurrences":occurrences,"total":total}))});
    let id = "js-ajax-crawling-scheme";
    let hashbang = unique(
        c.links
            .iter()
            .filter(|l| l.is_internal && re(r"#!.").is_match(&l.href))
            .map(|l| l.href.clone()),
    );
    let meta = c
        .attr("meta[name=\"fragment\" i]", "content")
        .unwrap_or_default()
        .trim()
        == "!";
    out.push(if hashbang.is_empty()&&!meta{nm(id,"The page does not use the AJAX crawling scheme",Value::Null,"not-applicable")}else{let mut parts=Vec::new();let mut d=json!({"fragmentMeta":meta,"recommendation":"Give each view a real URL (the History API) and render its content on the server or at load."});if !hashbang.is_empty(){parts.push(format!("{} internal link(s) use #! URLs",hashbang.len()));d["hashBangLinks"]=json!(hashbang.iter().take(10).collect::<Vec<_>>());d["hashBangLinkCount"]=json!(hashbang.len())}
if meta{parts.push("the page declares <meta name=\"fragment\" content=\"!\">".to_owned())}fail(id,format!("{}; Google no longer supports the AJAX crawling scheme",parts.join(" and ")),d)});
    render_diagnostics(c, out);
}
fn render_diagnostics(c: &Context, out: &mut Vec<Value>) {
    let Some(d) = &c.render_diagnostics else {
        out.push(nm(
            "js-console-errors",
            "Rendered DOM not available - run with --cwv to capture JavaScript errors",
            Value::Null,
            "",
        ));
        out.push(nm(
            "js-failed-requests",
            "Rendered DOM not available - run with --cwv to capture failed resource requests",
            Value::Null,
            "",
        ));
        return;
    };
    let incomplete = incomplete_capture(d);
    let add_capture_evidence = |details: &mut Value| {
        if incomplete {
            details["renderError"] = d["renderError"].clone();
            details["captureState"] = d["captureState"].clone();
        }
        if let Some(profile) = d.get("renderingProfile") {
            details["renderingProfile"] = profile.clone();
        }
    };
    let empty = Vec::new();
    let summarize = |v: &Value| {
        let s = norm_ws(v.as_str().unwrap_or(""));
        if len(&s) > 160 {
            format!("{}...", short(&s, 157))
        } else {
            s
        }
    };
    let errors: Vec<_> = d["pageErrors"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .map(summarize)
        .collect();
    let console:Vec<_>=d["consoleMessages"].as_array().unwrap_or(&empty).iter().filter(|v|v["level"]=="error"&&!re(r"(?i)^Failed to load resource|chrome-extension://|moz-extension://|\[Intervention\]|was preloaded using link preload but not used|Tracking Prevention blocked|Third-party cookie will be blocked").is_match(v["text"].as_str().unwrap_or(""))).map(|v|summarize(&v["text"])).collect();
    let mut details = json!({"pageErrorCount":errors.len(),"consoleErrorCount":console.len(),"pageErrors":errors.iter().take(10).collect::<Vec<_>>(),"consoleErrors":console.iter().take(10).collect::<Vec<_>>()});
    add_capture_evidence(&mut details);
    let blocked = d["blockedRequestCount"].as_u64().unwrap_or(0);
    if blocked != 0 {
        details["blockedRequestCount"] = json!(blocked);
        details["attribution"] = json!("unresolved-with-resource-blocking");
    }
    out.push(if !errors.is_empty() {
        if blocked == 0 {
            details["impact"] = json!("An uncaught exception halts the script that threw it, so any content, structured data or meta tags it would have written never appear to a rendering crawler.");
        }
        let qualification = if blocked == 0 { "" } else { " with intentional resource blocking" };
        fail("js-console-errors", format!("{} uncaught JavaScript error(s) while rendering{qualification}: {}", errors.len(), errors[0]), details)
    } else if !console.is_empty() {
        let qualification = if blocked == 0 { "" } else { " with intentional resource blocking" };
        warn("js-console-errors", format!("{} console error(s) while rendering{qualification}: {}", console.len(), console[0]), details)
    } else if incomplete || !d["pageErrors"].is_array() || !d["consoleMessages"].is_array() {
        nm("js-console-errors", "Browser error capture was incomplete", details, "could-not-verify")
    } else if blocked != 0 {
        nm("js-console-errors", "No errors were observed under the resource-blocking profile", details, "could-not-verify")
    } else {
        pass("js-console-errors", "No JavaScript errors while rendering the page", details)
    });
    let failures = d["failedRequests"].as_array().unwrap_or(&empty);
    let critical: Vec<_> = failures
        .iter()
        .filter(|v| {
            ["script", "stylesheet", "document", "fetch", "xhr"]
                .contains(&v["resourceType"].as_str().unwrap_or(""))
        })
        .collect();
    let describe = |v: &Value| {
        format!(
            "{} {}: {}",
            v["resourceType"].as_str().unwrap_or(""),
            v["failure"].as_str().unwrap_or(""),
            v["url"].as_str().unwrap_or("")
        )
    };
    let mut by_type = json!({});
    for v in failures {
        let t = v["resourceType"].as_str().unwrap_or("");
        let n = by_type[t].as_u64().unwrap_or(0);
        by_type[t] = json!(n + 1)
    }
    let mut details = json!({"failedCount":failures.len(),"indexingCriticalCount":critical.len(),"byResourceType":by_type,"failures":failures.iter().take(10).map(describe).collect::<Vec<_>>()});
    add_capture_evidence(&mut details);
    if blocked != 0 {
        details["blockedRequestCount"] = json!(blocked);
        details["blockedRequests"] = d["blockedRequests"].clone();
    }
    out.push(if !critical.is_empty() {
        details["impact"] = json!("A script that never loads cannot render the content it is responsible for, and a missing stylesheet can leave content hidden from a rendering crawler.");
        fail("js-failed-requests", format!("{} script/stylesheet request(s) failed while rendering: {}", critical.len(), describe(critical[0])), details)
    } else if !failures.is_empty() {
        warn("js-failed-requests", format!("{} non-critical resource request(s) failed while rendering: {}", failures.len(), describe(&failures[0])), details)
    } else if incomplete || !d["failedRequests"].is_array() {
        nm("js-failed-requests", "Browser request capture was incomplete", details, "could-not-verify")
    } else if blocked != 0 {
        nm("js-failed-requests", "No request failures were recorded among resources allowed by the rendering profile", details, "could-not-verify")
    } else {
        pass("js-failed-requests", "All page resources loaded successfully", details)
    });
}

pub(super) fn explicit_aria_name(c: &Context, e: ElementRef<'_>) -> Option<String> {
    if let Some(references) = e.value().attr("aria-labelledby") {
        let ids = c.select("[id]");
        let name = references
            .split_ascii_whitespace()
            .filter_map(|id| {
                ids.iter()
                    .find(|target| target.value().attr("id") == Some(id))
            })
            .map(|target| {
                target
                    .value()
                    .attr("aria-label")
                    .or_else(|| target.value().attr("alt"))
                    .filter(|value| !value.trim().is_empty())
                    .map_or_else(|| text(*target), |value| value.trim().to_owned())
            })
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !name.is_empty() {
            return Some(name);
        }
    }
    e.value()
        .attr("aria-label")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
fn has_name(c: &Context, e: ElementRef<'_>, form: bool) -> bool {
    if has(e, "title") || explicit_aria_name(c, e).is_some() {
        return true;
    }
    if let Some(id) = e.value().attr("id")
        && c.select("label[for]")
            .iter()
            .any(|l| l.value().attr("for") == Some(id) && !text(*l).is_empty())
    {
        return true;
    }
    if let Some(label) = closest(e, "label") {
        let label_text: String = label
            .descendants()
            .filter_map(|n| {
                let value = n.value().as_text()?;
                if form
                    && n.ancestors()
                        .filter_map(ElementRef::wrap)
                        .take_while(|a| a.id() != label.id())
                        .any(|a| {
                            ["input", "select", "textarea", "button"].contains(&a.value().name())
                        })
                {
                    return None;
                }
                Some(value.to_string())
            })
            .collect();
        if !label_text.trim().is_empty() {
            return true;
        }
    }
    if form {
        return false;
    }
    if !text(e).is_empty() {
        return true;
    }
    if e.value().name() == "input" {
        match e
            .value()
            .attr("type")
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "image" if has(e, "alt") => return true,
            "submit" | "reset" if e.value().attr("value").is_none() => return true,
            "submit" | "reset" | "button" if has(e, "value") => return true,
            _ => (),
        }
    }
    find(e, "img[alt]").first().is_some_and(|v| has(*v, "alt"))
        || find(e, "svg title")
            .first()
            .is_some_and(|v| !text(*v).is_empty())
}

// aria-hidden alone does not hide a label from sighted voice-control users.
fn hides_label_text(ancestor: ElementRef<'_>) -> bool {
    let element = ancestor.value();
    element.attr("hidden").is_some()
        || matches!(element.name(), "script" | "style" | "template")
        || element.attr("style").is_some_and(|style| {
            style_property(style, "display").is_some_and(|value| value.eq_ignore_ascii_case("none"))
        })
}

fn visible_control_label(control: ElementRef<'_>) -> String {
    let mut label = String::new();
    for node in control.descendants() {
        if let Some(fragment) = node.value().as_text()
            && !node
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(hides_label_text)
        {
            label.push_str(fragment);
        }
    }
    label.trim().to_owned()
}

#[test]
fn label_in_name_ignores_hidden_shortcuts_but_keeps_visible_text() {
    let context = Context::from_html(
        "https://example.test/",
        r#"
        <button aria-label="Search docs">Search docs<kbd style="display: none"><kbd>Ctrl</kbd>K</kbd></button>
        <button aria-label="Save">Save<span hidden>Saving</span></button>
        <button aria-label="Open"><span aria-hidden="true">Download</span></button>
    "#,
    );
    let mut rows = Vec::new();
    accessibility(&context, &mut rows);
    let finding = rows
        .iter()
        .find(|row| row["ruleId"] == "a11y-label-name-mismatch")
        .unwrap();
    assert_eq!(
        finding["details"]["mismatched"],
        json!([{"tag":"button","visible":"Download","accessible":"Open"}])
    );
}

fn accessibility(c: &Context, out: &mut Vec<Value>) {
    let url = c.url.as_str();
    // Lightweight checks preserve each upstream evidence shape rather than hiding unmeasured inputs.
    for (id, selector, kind) in [
        ("a11y-iframe-title", "iframe,frame", "frame"),
        ("a11y-object-alt", "object", "object"),
        ("a11y-input-image-alt", "input[type=image]", "input"),
        (
            "a11y-svg-img-alt",
            "svg[role=img],svg[role=graphics-document],svg[role=graphics-symbol]",
            "svg",
        ),
    ] {
        let elements = c.select(selector);
        let total = elements.len();
        let mut missing = Vec::new();
        for e in elements {
            if closest(e, "[hidden],[inert],[aria-hidden=true i]").is_some() {
                continue;
            }
            let named = (kind != "svg" && has(e, "title"))
                || explicit_aria_name(c, e).is_some()
                || (kind == "object" && !text(e).is_empty())
                || (kind == "input" && has(e, "alt"))
                || (kind == "svg"
                    && children(e).into_iter().any(|child| {
                        child.value().name() == "title"
                            && child.value().name.ns.as_str() == "http://www.w3.org/2000/svg"
                            && !text(child).is_empty()
                    }));
            if named {
                continue;
            }
            missing.push(match kind{"frame"=>json!({"src":e.value().attr("src").map(|v|short(v,200)).unwrap_or("(no src)".into()),"hidden":e.value().attr("hidden").is_some()}),"object"=>json!({"type":e.value().attr("type").unwrap_or("(no type)"),"data":e.value().attr("data").map(|v|short(v,200)).unwrap_or("(no data)".into())}),"input"=>json!({"src":e.value().attr("src").map(|v|short(v,200)).unwrap_or("(no src)".into()),"name":e.value().attr("name").unwrap_or("(unnamed)")}),_=>json!({"role":e.value().attr("role").unwrap_or("img"),"classes":e.value().attr("class").map(|v|short(v,80)).unwrap_or("(no class)".into())})});
        }
        let mut d = json!({"url":url,"total":total});
        d[if kind == "frame" {
            "untitled"
        } else {
            "missing"
        }] = json!(missing);
        let msg = if total == 0 {
            match kind {
                "frame" => "No frames on the page",
                "object" => "No <object> elements on the page",
                "input" => "No image buttons on the page",
                _ => "No SVGs with an image role on the page",
            }
            .to_owned()
        } else if !missing.is_empty() {
            match kind {
                "frame" => format!("{} of {total} frame(s) have no title", missing.len()),
                "object" => format!(
                    "{} of {total} <object> element(s) have no text alternative",
                    missing.len()
                ),
                "input" => format!(
                    "{} of {total} image button(s) have no alt text",
                    missing.len()
                ),
                _ => format!(
                    "{} of {total} SVG image(s) have no accessible name",
                    missing.len()
                ),
            }
        } else {
            match kind {
                "frame" => format!("All {total} frame(s) have a title"),
                "object" => format!("All {total} <object> element(s) have alternatives"),
                "input" => format!("All {total} image button(s) have alt text"),
                _ => format!("All {total} SVG image(s) have accessible names"),
            }
        };
        out.push(emit(
            id,
            if missing.is_empty() { "pass" } else { "fail" },
            msg,
            d,
        ));
    }
    let headings = c.select("h1,h2,h3,h4,h5,h6");
    let exposed: Vec<_> = headings
        .iter()
        .copied()
        .filter(|heading| closest(*heading, "[hidden],[inert],[aria-hidden=true i]").is_none())
        .collect();
    let empty: Vec<_> = exposed
        .iter()
        .filter(|e| {
            text(**e).is_empty()
                && explicit_aria_name(c, **e).is_none()
                && !find(**e, "img[alt]").iter().any(|i| has(*i, "alt"))
        })
        .map(|e| json!({"tag":e.value().name(),"reason":"no text, labelled image, or ARIA label"}))
        .collect();
    out.push(emit(
        "a11y-empty-heading",
        if empty.is_empty() { "pass" } else { "fail" },
        if !empty.is_empty() {
            format!("{} empty heading(s) found", empty.len())
        } else if headings.is_empty() {
            "No headings on the page".to_owned()
        } else if exposed.is_empty() {
            "No headings are exposed".to_owned()
        } else if exposed.len() < headings.len() {
            format!("All {} exposed heading(s) contain content", exposed.len())
        } else {
            format!("All {} heading(s) contain content", headings.len())
        },
        json!({"url":url,"total":headings.len(),"empty":empty}),
    ));
    let count = c
        .select("main,[role=main]")
        .into_iter()
        .filter(|element| closest(*element, "[hidden],[aria-hidden=true i],[inert]").is_none())
        .count();
    out.push(emit(
        "a11y-main-landmark",
        if count == 0 {
            "fail"
        } else if count > 1 {
            "warn"
        } else {
            "pass"
        },
        if count == 0 {
            "No main landmark found. Add <main> so users can skip directly to the content.".into()
        } else if count > 1 {
            format!(
                "{count} main landmarks found. Exactly one should identify the primary content."
            )
        } else {
            "Page has one main landmark".into()
        },
        json!({"url":url,"count":count}),
    ));
    let mut issues = Vec::new();
    for e in c.select("ul,ol") {
        for child in children(e) {
            let tag = child.value().name();
            if !["li", "script", "template"].contains(&tag) {
                issues.push(json!({"problem":"non-list-child","detail":format!("<{tag}> directly inside <{}>",e.value().name())}))
            }
        }
    }
    for e in c.select("li") {
        let p = parent(e)
            .map(|e| e.value().name().to_owned())
            .unwrap_or_default();
        if !["ul", "ol", "menu"].contains(&p.as_str()) {
            issues.push(json!({"problem":"orphan-li","detail":format!("<li> inside <{}>",if p.is_empty(){"nothing"}else{&p})}))
        }
    }
    for e in c.select("dt,dd") {
        if closest(e, "dl").is_none() {
            issues.push(json!({"problem":"orphan-definition","detail":format!("<{}> outside any <dl>",e.value().name())}))
        }
    }
    out.push(emit(
        "a11y-list-structure",
        if issues.is_empty() { "pass" } else { "fail" },
        if issues.is_empty() {
            "List markup is well-formed".into()
        } else {
            format!("{} list structure problem(s) found", issues.len())
        },
        json!({"url":url,"issues":issues.iter().take(25).collect::<Vec<_>>(),"total":issues.len(),
            "inspectedLists":c.count("ul,ol,dl,menu")}),
    ));
    let mut counts: Vec<(String, usize, bool)> = Vec::new();
    for e in c.select("[id]") {
        let id = attr(e, "id").trim().to_owned();
        if id.is_empty() {
            continue;
        }
        let svg = closest(e, "svg").is_some();
        if let Some((_, n, s)) = counts.iter_mut().find(|(i, _, _)| i == &id) {
            *n += 1;
            *s &= svg
        } else {
            counts.push((id, 1, svg))
        }
    }
    let refs: HashSet<_> = c
        .select("[aria-labelledby],[aria-describedby],[aria-controls],label[for]")
        .iter()
        .flat_map(|e| {
            [
                "aria-labelledby",
                "aria-describedby",
                "aria-controls",
                "for",
            ]
            .iter()
            .flat_map(|a| e.value().attr(a).unwrap_or("").split_whitespace())
            .map(str::to_owned)
            .collect::<Vec<_>>()
        })
        .collect();
    let duplicates: Vec<_> = counts
        .iter()
        .filter(|(_, n, _)| *n > 1)
        .map(|(id, n, s)| json!({"id":id,"count":n,"referenced":refs.contains(id),"svgInternal":s}))
        .collect();
    let breaking: Vec<_> = duplicates
        .iter()
        .filter(|d| d["referenced"] == true)
        .collect();
    let document: Vec<_> = duplicates
        .iter()
        .filter(|duplicate| duplicate["referenced"] == false)
        .collect();
    let svg_n = document
        .iter()
        .filter(|duplicate| duplicate["svgInternal"] == true)
        .count();
    out.push(emit("a11y-duplicate-id",if !breaking.is_empty(){"fail"}else if !document.is_empty(){"warn"}else{"pass"},if !breaking.is_empty(){format!("{} duplicated ID(s) are targeted by ARIA or label references: {}",breaking.len(),breaking.iter().map(|d|d["id"].as_str().unwrap()).collect::<Vec<_>>().join(", "))}else if !document.is_empty(){format!("{} duplicated ID(s) found: {}",document.len(),document.iter().map(|d|d["id"].as_str().unwrap()).collect::<Vec<_>>().join(", "))}else{"All element IDs are unique".into()},json!({"url":url,"duplicates":duplicates,"breakingCount":breaking.len(),"svgInternalCount":svg_n})));
    let offenders: Vec<_> = c
        .select("[tabindex]")
        .iter()
        .filter_map(|e| {
            let v = attr(*e, "tabindex").parse::<f64>().ok()?;
            if !v.is_finite() || v <= 0.0 {
                return None;
            }
            let mut d = json!({"tag":e.value().name(),"tabindex":if v.fract()==0.0 {json!(v as i64)}else{json!(v)}});
            if has(*e, "id") {
                d["id"] = json!(attr(*e, "id"))
            }
            Some(d)
        })
        .collect();
    out.push(emit(
        "a11y-tabindex-positive",
        if offenders.is_empty() { "pass" } else { "warn" },
        if offenders.is_empty() {
            "No positive tabindex values".into()
        } else {
            format!(
                "{} element(s) use a positive tabindex, overriding the natural tab order",
                offenders.len()
            )
        },
        json!({"url":url,"offenders":offenders}),
    ));
    let mut keys: Vec<(String, usize)> = Vec::new();
    for e in c.select("[accesskey]") {
        let hints = unique(
            attr(e, "accesskey")
                .split_ascii_whitespace()
                .filter(|hint| hint.chars().count() == 1)
                .map(str::to_lowercase),
        );
        for hint in hints {
            if let Some((_, count)) = keys.iter_mut().find(|(key, _)| key == &hint) {
                *count += 1;
            } else {
                keys.push((hint, 1));
            }
        }
    }
    let dups: Vec<_> = keys
        .iter()
        .filter(|(_, n)| *n > 1)
        .map(|(k, n)| json!({"key":k,"count":n}))
        .collect();
    out.push(emit(
        "a11y-accesskey-unique",
        if dups.is_empty() { "pass" } else { "warn" },
        if !dups.is_empty() {
            format!(
                "Access key(s) reused: {}",
                dups.iter()
                    .map(|d| format!("\"{}\" ({}x)", d["key"].as_str().unwrap(), d["count"]))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else if keys.is_empty() {
            "No access keys in use".into()
        } else {
            format!("All {} access key(s) are unique", keys.len())
        },
        json!({"url":url,"total":keys.len(),"duplicates":dups}),
    ));
    let mut targets = HashMap::new();
    for element in c.select("[id]") {
        if let Some(id) = element.value().attr("id") {
            targets.entry(id).or_insert(element);
        }
    }
    let mut labels: Vec<(String, usize)> = Vec::new();
    for e in c.select("label[for]") {
        let target = attr(e, "for");
        let labelable = targets.get(target.as_str()).is_some_and(|element| {
            let value = element.value();
            match value.name() {
                "button" | "meter" | "output" | "progress" | "select" | "textarea" => true,
                "input" => !value
                    .attr("type")
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("hidden")),
                _ => false,
            }
        });
        if target.is_empty() || !labelable {
            continue;
        }
        if let Some((_, n)) = labels.iter_mut().find(|(k, _)| k == &target) {
            *n += 1
        } else {
            labels.push((target, 1))
        }
    }
    let multiple: Vec<_> = labels
        .iter()
        .filter(|(_, n)| *n > 1)
        .map(|(id, n)| json!({"id":id,"labels":n}))
        .collect();
    out.push(emit(
        "a11y-form-multiple-labels",
        if multiple.is_empty() { "pass" } else { "warn" },
        if multiple.is_empty() {
            "No form control has multiple labels".into()
        } else {
            format!(
                "{} form control(s) have multiple labels: {}",
                multiple.len(),
                multiple
                    .iter()
                    .map(|m| format!("#{} ({})", m["id"].as_str().unwrap(), m["labels"]))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
        json!({"url":url,"multiple":multiple}),
    ));
    let id = "a11y-aria-hidden-focusable";
    let mut issues = Vec::new();
    if c.has("body[aria-hidden=true i]") {
        issues.push(json!({"problem":"aria-hidden-body","detail":"aria-hidden=\"true\" on <body>"}))
    }
    for e in c.select("[aria-hidden=true i]") {
        if e.value().name() == "body" {
            continue;
        }
        if focusable(e, true) {
            issues.push(json!({"problem":"focusable-self","detail":format!("<{}> is keyboard-focusable",e.value().name())}));
        }
        let n = find(
            e,
            "a[href],button,input:not([type=hidden i]),select,textarea,iframe,[tabindex]",
        )
        .into_iter()
        .filter(|descendant| focusable(*descendant, true))
        .count();
        if n > 0 {
            issues.push(json!({"problem":"focusable-descendant","detail":format!("<{}> hides {n} focusable element(s)",e.value().name())}))
        }
    }
    out.push(emit(id,if issues.is_empty(){"pass"}else{"fail"},if issues.is_empty(){"aria-hidden is not hiding focusable content".into()}else{format!("{} aria-hidden problem(s): content is hidden from screen readers but still reachable by keyboard",issues.len())},json!({"url":url,"issues":issues})));
    let globals = [
        "aria-label",
        "aria-labelledby",
        "aria-describedby",
        "aria-current",
        "aria-live",
        "aria-atomic",
        "aria-busy",
        "aria-controls",
        "aria-details",
        "aria-flowto",
        "aria-keyshortcuts",
        "aria-owns",
        "aria-relevant",
        "aria-roledescription",
    ];
    let mut conflicts = Vec::new();
    for e in c.select("[role=none],[role=presentation]") {
        let global: Vec<_> = globals
            .iter()
            .filter(|a| e.value().attr(a).is_some())
            .copied()
            .collect();
        if !global.is_empty() {
            conflicts.push(
                json!({"tag":e.value().name(),"reason":format!("carries {}",global.join(", "))}),
            )
        }
        if focusable(e, false) {
            let reason = e.value().attr("tabindex").map_or_else(
                || "natively focusable".to_owned(),
                |index| format!("focusable via tabindex=\"{index}\""),
            );
            conflicts.push(json!({"tag":e.value().name(),"reason":reason}));
        }
    }
    out.push(emit("a11y-presentation-role-conflict",if conflicts.is_empty(){"pass"}else{"warn"},if conflicts.is_empty(){"No presentation role conflicts".into()}else{format!("{} element(s) with role=\"none\"/\"presentation\" are still exposed to assistive technology",conflicts.len())},json!({"url":url,"conflicts":conflicts})));
    let elements = c.select("[lang]:not(html)");
    let invalid: Vec<_> = elements
        .iter()
        .filter_map(|element| {
            let value = element.value().attr("lang")?;
            (!value.is_empty() && !language_tag(value, false))
                .then(|| json!({"tag":element.value().name(),"lang":value}))
        })
        .collect();
    let n = elements.len();
    out.push(emit(
        "a11y-valid-lang-element",
        if invalid.is_empty() { "pass" } else { "warn" },
        if n == 0 {
            "No element-level lang attributes to validate".into()
        } else if invalid.is_empty() {
            format!("All {n} element lang attribute(s) are valid")
        } else {
            format!(
                "{} of {n} element lang attribute(s) are not valid BCP 47: {}",
                invalid.len(),
                invalid
                    .iter()
                    .map(|i| format!(
                        "{}=\"{}\"",
                        i["tag"].as_str().unwrap(),
                        i["lang"].as_str().unwrap()
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
        json!({"url":url,"total":n,"invalid":invalid}),
    ));
    let mut redundant = Vec::new();
    for e in c.select("img[alt]") {
        let alt = attr(e, "alt").trim().to_owned();
        if alt.is_empty() {
            continue;
        }
        if let Some(container) = closest(e, "a,figure") {
            let surrounding = text(container);
            if !surrounding.is_empty() && normalize(&surrounding) == normalize(&alt) {
                redundant.push(json!({"alt":short(&alt,80),"context":short(&surrounding,80)}))
            }
        }
    }
    out.push(emit("a11y-redundant-alt",if redundant.is_empty(){"pass"}else{"warn"},if redundant.is_empty(){"No redundant alt text found".into()}else{format!("{} image(s) have alt text identical to their surrounding text, so it is announced twice",redundant.len())},json!({"url":url,"redundant":redundant})));
    let mut ambiguous: Vec<(String, Vec<String>)> = Vec::new();
    let document = c.document_url();
    let link_base = source_link_base(c);
    for e in c.select("a[href]") {
        let name = e
            .value()
            .attr("aria-label")
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.trim().to_owned())
            .unwrap_or_else(|| {
                let t = text(e);
                if t.is_empty() {
                    attr(e, "title").trim().to_owned()
                } else {
                    t
                }
            });
        let href = attr(e, "href").trim().to_owned();
        if name.is_empty() || href.is_empty() {
            continue;
        }
        let Ok(mut dest) = link_base.join(&href) else {
            continue;
        };
        if href.starts_with('#') && same_document(&dest, &document) {
            continue;
        }
        dest.set_fragment(None);
        let dest = dest.to_string();
        let key = normalize(&name);
        if key.is_empty() {
            continue;
        }
        if let Some((_, v)) = ambiguous.iter_mut().find(|(k, _)| k == &key) {
            if !v.contains(&dest) {
                v.push(dest)
            }
        } else {
            ambiguous.push((key, vec![dest]))
        }
    }
    let ambiguous:Vec<_>=ambiguous.into_iter().filter(|(_,v)|v.len()>1).map(|(text,v)|json!({"text":text,"destinations":v.iter().take(5).collect::<Vec<_>>(),"count":v.len()})).collect();
    out.push(emit(
        "a11y-identical-links-purpose",
        if ambiguous.is_empty() { "pass" } else { "warn" },
        if ambiguous.is_empty() {
            "Links with identical text share a destination".into()
        } else {
            format!(
                "{} link text(s) point to different destinations: {}",
                ambiguous.len(),
                ambiguous
                    .iter()
                    .map(|a| format!(
                        "\"{}\" ({} targets)",
                        a["text"].as_str().unwrap(),
                        a["count"]
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
        json!({"url":url,"ambiguous":ambiguous}),
    ));
    let mismatched: Vec<_> = c
        .select("button,a[href],[role=button]")
        .into_iter()
        .filter(|element| closest(*element, "[hidden],[inert],[aria-hidden=true i]").is_none())
        .filter_map(|element| {
            let accessible = explicit_aria_name(c, element)?;
            let visible = visible_control_label(element);
            let label = normalize(&visible);
            (!label.is_empty() && !normalize(&accessible).contains(&label)).then(|| {
                json!({"tag":element.value().name(),"visible":short(&visible,60),"accessible":short(&accessible,60)})
            })
        })
        .collect();
    out.push(emit("a11y-label-name-mismatch",if mismatched.is_empty(){"pass"}else{"warn"},if mismatched.is_empty(){"Accessible names contain their visible labels".into()}else{format!("{} control(s) have an accessible name that omits their visible text, breaking voice control",mismatched.len())},json!({"url":url,"mismatched":mismatched})));
    let buttons =
        c.select("button,[role=button],input[type=button],input[type=submit],input[type=reset]");
    let mut inspected_buttons = 0;
    let mut unnamed = Vec::new();
    for element in buttons {
        if closest(element, "[aria-hidden=true i],[hidden],[inert]").is_some() {
            continue;
        }
        inspected_buttons += 1;
        if unnamed.len() < 8 && !has_name(c, element, false) {
            let e = element;
            unnamed.push(
                e.value()
                    .attr("id")
                    .filter(|v| !v.is_empty())
                    .or_else(|| e.value().attr("class").filter(|v| !v.is_empty()))
                    .map(str::to_owned)
                    .unwrap_or_else(|| e.value().name().to_uppercase()),
            );
        }
    }
    out.push(if unnamed.is_empty(){pass("a11y-button-name","Buttons have accessible names, or the page has none",json!({"unnamed":[],"inspectedButtons":inspected_buttons}))}else{warn("a11y-button-name",format!("{} button(s) have no accessible name",unnamed.len()),json!({"unnamed":unnamed,"inspectedButtons":inspected_buttons,"recommendation":"Give the button text, an aria-label, or an img alt. An icon alone is not a name."}))});
    let inputs = c.select("input[type=email],input[type=tel]");
    let missing: Vec<_> = inputs
        .iter()
        .filter_map(|e| {
            let t = attr(*e, "type").to_lowercase();
            let tokens = attr(*e, "autocomplete").to_lowercase();
            if tokens.split_ascii_whitespace().any(|token| {
                token == t
                    || (t == "tel"
                        && matches!(
                            token,
                            "tel-country-code"
                                | "tel-national"
                                | "tel-area-code"
                                | "tel-local"
                                | "tel-local-prefix"
                                | "tel-local-suffix"
                                | "tel-extension"
                        ))
            }) {
                None
            } else {
                let mut d = json!({"type":t});
                if has(*e, "name") {
                    d["name"] = json!(attr(*e, "name"))
                }
                Some(d)
            }
        })
        .collect();
    out.push(if missing.is_empty(){pass("a11y-autocomplete","Email and telephone inputs set autocomplete, or the page has none",json!({"missing":[],"inspectedInputs":inputs.len()}))}else{warn("a11y-autocomplete",format!("{} email or telephone input(s) are missing the matching autocomplete token",missing.len()),json!({"missing":missing,"inspectedInputs":inputs.len(),"recommendation":"Set autocomplete=\"email\" on email fields and autocomplete=\"tel\" on telephone fields."}))});
    let lang = c.attr("html", "lang").map(|v| v.trim().to_lowercase());
    let xml = c.attr("html", "xml:lang").map(|v| v.trim().to_lowercase());
    out.push(if lang.as_deref().unwrap_or("").is_empty()||xml.as_deref().unwrap_or("").is_empty(){pass("a11y-xml-lang-mismatch","html does not set both lang and xml:lang",json!({"lang":lang,"xmlLang":xml}))}else if lang==xml{pass("a11y-xml-lang-mismatch",format!("lang and xml:lang are both {}",lang.as_deref().unwrap()),json!({"lang":lang,"xmlLang":xml}))}else{warn("a11y-xml-lang-mismatch",format!("lang=\"{}\" disagrees with xml:lang=\"{}\"",lang.as_deref().unwrap(),xml.as_deref().unwrap()),json!({"lang":lang,"xmlLang":xml,"recommendation":"Set lang and xml:lang to the same language tag, or drop xml:lang."}))});
    let hidden: Vec<_> = c
        .select("html,body")
        .iter()
        .filter(|e| e.value().attr("aria-hidden") == Some("true"))
        .map(|e| e.value().name().to_owned())
        .collect();
    out.push(if hidden.is_empty(){pass("a11y-aria-hidden-body","html and body are not aria-hidden",json!({"hidden":[]}))}else{fail("a11y-aria-hidden-body",format!("aria-hidden=\"true\" on {} hides the page from assistive technology",hidden.join(" and ")),json!({"hidden":hidden,"recommendation":"Remove aria-hidden from html and body. Hide a widget, not the document."}))});
    aria_valid(c, out);
    aria_structure(c, out);
    accessibility_complex(c, out);
    axe_groups(c, out);
}

fn aria_valid(c: &Context, out: &mut Vec<Value>) {
    let valid_roles = [
        "alert",
        "alertdialog",
        "application",
        "article",
        "banner",
        "blockquote",
        "button",
        "caption",
        "cell",
        "checkbox",
        "code",
        "columnheader",
        "combobox",
        "complementary",
        "contentinfo",
        "definition",
        "deletion",
        "dialog",
        "document",
        "emphasis",
        "feed",
        "figure",
        "form",
        "generic",
        "grid",
        "gridcell",
        "group",
        "heading",
        "img",
        "insertion",
        "link",
        "list",
        "listbox",
        "listitem",
        "log",
        "main",
        "marquee",
        "math",
        "menu",
        "menubar",
        "menuitem",
        "menuitemcheckbox",
        "menuitemradio",
        "meter",
        "navigation",
        "none",
        "note",
        "option",
        "paragraph",
        "presentation",
        "progressbar",
        "radio",
        "radiogroup",
        "region",
        "row",
        "rowgroup",
        "rowheader",
        "scrollbar",
        "search",
        "searchbox",
        "separator",
        "slider",
        "spinbutton",
        "status",
        "strong",
        "subscript",
        "superscript",
        "switch",
        "tab",
        "table",
        "tablist",
        "tabpanel",
        "term",
        "textbox",
        "time",
        "timer",
        "toolbar",
        "tooltip",
        "tree",
        "treegrid",
        "treeitem",
    ];
    let deprecated_roles = ["directory", "doc-biblioentry", "doc-endnote"];
    let valid_aria_attrs = [
        "aria-activedescendant",
        "aria-atomic",
        "aria-autocomplete",
        "aria-braillelabel",
        "aria-brailleroledescription",
        "aria-busy",
        "aria-checked",
        "aria-colcount",
        "aria-colindex",
        "aria-colindextext",
        "aria-colspan",
        "aria-controls",
        "aria-current",
        "aria-describedby",
        "aria-description",
        "aria-details",
        "aria-disabled",
        "aria-dropeffect",
        "aria-errormessage",
        "aria-expanded",
        "aria-flowto",
        "aria-grabbed",
        "aria-haspopup",
        "aria-hidden",
        "aria-invalid",
        "aria-keyshortcuts",
        "aria-label",
        "aria-labelledby",
        "aria-level",
        "aria-live",
        "aria-modal",
        "aria-multiline",
        "aria-multiselectable",
        "aria-orientation",
        "aria-owns",
        "aria-placeholder",
        "aria-posinset",
        "aria-pressed",
        "aria-readonly",
        "aria-relevant",
        "aria-required",
        "aria-roledescription",
        "aria-rowcount",
        "aria-rowindex",
        "aria-rowindextext",
        "aria-rowspan",
        "aria-selected",
        "aria-setsize",
        "aria-sort",
        "aria-valuemax",
        "aria-valuemin",
        "aria-valuenow",
        "aria-valuetext",
    ];
    let boolean_aria = [
        "aria-atomic",
        "aria-busy",
        "aria-disabled",
        "aria-hidden",
        "aria-modal",
        "aria-multiline",
        "aria-multiselectable",
        "aria-readonly",
        "aria-required",
    ];
    let mut issues = Vec::new();
    for e in c.select("[role]") {
        for role in attr(e, "role").trim().to_lowercase().split_whitespace() {
            if deprecated_roles.contains(&role) {
                issues.push(json!({"problem":"deprecated-role","detail":role}))
            } else if !valid_roles.contains(&role) {
                issues.push(json!({"problem":"invalid-role","detail":role}))
            }
        }
    }
    for e in c.select("*") {
        for (name, value) in e.value().attrs() {
            if !name.starts_with("aria-") {
                continue;
            }
            if !valid_aria_attrs.contains(&name) {
                issues.push(json!({"problem":"invalid-attribute","detail":name}));
                continue;
            }
            if boolean_aria.contains(&name)
                && !["true", "false", ""].contains(&value.trim().to_lowercase().as_str())
            {
                issues
                    .push(json!({"problem":"invalid-value","detail":format!("{name}=\"{value}\"")}))
            }
        }
    }
    out.push(emit("a11y-aria-valid",if issues.is_empty(){"pass"}else{"fail"},if issues.is_empty(){"ARIA roles and attributes are valid".into()}else{format!("{} invalid ARIA role(s) or attribute(s) found — these are ignored by assistive technology",issues.len())},json!({"url":c.url,"issues":issues.iter().take(25).collect::<Vec<_>>(),"total":issues.len()})));
}
fn aria_structure(c: &Context, out: &mut Vec<Value>) {
    let parents: [(&str, &[&str]); 7] = [
        ("listitem", &["list"]),
        ("tab", &["tablist"]),
        ("menuitem", &["menu", "menubar"]),
        ("menuitemcheckbox", &["menu", "menubar"]),
        ("menuitemradio", &["menu", "menubar"]),
        ("option", &["listbox"]),
        ("treeitem", &["tree"]),
    ];
    let children: [(&str, &[&str]); 6] = [
        ("tablist", &["tab"]),
        ("menu", &["menuitem", "menuitemcheckbox", "menuitemradio"]),
        (
            "menubar",
            &["menuitem", "menuitemcheckbox", "menuitemradio"],
        ),
        ("listbox", &["option"]),
        ("list", &["listitem"]),
        ("tree", &["treeitem"]),
    ];
    let role_of = |element: ElementRef<'_>| {
        element.value().attr("role").map_or_else(
            || match element.value().name() {
                "ul" | "ol" | "menu" => "list".into(),
                "li" => "listitem".into(),
                "option" => "option".into(),
                "select" if element.value().attr("multiple").is_some() => "listbox".into(),
                _ => String::new(),
            },
            |role| role.trim().to_ascii_lowercase(),
        )
    };
    let mut issues = Vec::new();
    for e in c.select("[role]") {
        let role = attr(e, "role").trim().to_lowercase();
        if let Some((_, roles)) = parents.iter().find(|(r, _)| *r == role)
            && !e
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|a| roles.contains(&role_of(a).as_str()))
        {
            issues.push(format!("{role} is outside {}", roles.join(" or ")))
        }
        if let Some((_, expected)) = children.iter().find(|(r, _)| *r == role)
            && !find(e, "[role],li,option")
                .into_iter()
                .any(|child| expected.contains(&role_of(child).as_str()))
        {
            issues.push(format!("{role} contains no {}", expected[0]))
        }
    }
    out.push(if issues.is_empty(){pass("a11y-aria-required","Explicit ARIA widgets have their required roles",json!({"issues":[]}))}else{warn("a11y-aria-required",issues.iter().take(5).cloned().collect::<Vec<_>>().join("; "),json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"total":issues.len(),"recommendation":"Put tab inside tablist, menuitem inside menu, option inside listbox, and give each of those widgets at least one child of the required role."}))});
}
fn axe_groups(c: &Context, out: &mut Vec<Value>) {
    let groups: [(&str, &str, &[&str]); 10] = [
        (
            "names",
            "names and labels",
            &[
                "area-alt",
                "role-img-alt",
                "summary-name",
                "label-title-only",
                "aria-dialog-name",
                "aria-meter-name",
                "aria-progressbar-name",
                "aria-tooltip-name",
                "aria-treeitem-name",
                "aria-tab-name",
            ],
        ),
        (
            "landmarks",
            "landmarks",
            &[
                "region",
                "landmark-banner-is-top-level",
                "landmark-contentinfo-is-top-level",
                "landmark-main-is-top-level",
                "landmark-no-duplicate-banner",
                "landmark-no-duplicate-contentinfo",
                "landmark-no-duplicate-main",
                "landmark-unique",
            ],
        ),
        (
            "keyboard",
            "keyboard and focus",
            &[
                "scrollable-region-focusable",
                "nested-interactive",
                "frame-focusable-content",
            ],
        ),
        (
            "tables",
            "tables",
            &[
                "empty-table-header",
                "scope-attr-valid",
                "table-duplicate-name",
            ],
        ),
        ("lists", "lists", &["definition-list", "dlitem"]),
        (
            "media",
            "media and motion",
            &["no-autoplay-audio", "blink", "marquee"],
        ),
        ("frames", "frames", &["frame-tested", "frame-title-unique"]),
        (
            "aria",
            "ARIA validity",
            &[
                "aria-allowed-attr",
                "aria-allowed-role",
                "aria-braille-equivalent",
                "aria-conditional-attr",
                "aria-deprecated-role",
                "aria-prohibited-attr",
                "aria-required-attr",
                "aria-valid-attr-value",
                "aria-text",
            ],
        ),
        ("language", "document language", &["html-lang-valid"]),
        ("other", "other", &[]),
    ];
    let axe = c
        .probes
        .as_ref()
        .and_then(|p| p.get("axe"))
        .filter(|a| a["violations"].is_array());
    let static_ids = axe_static_ids();
    let trusted_render = local_render_observation(c);
    for (key, area, ids) in groups {
        let id = format!("a11y-axe-{key}");
        let options = crate::config::read_rule_options(c, &id);
        let disabled: Vec<_> = options["disable_axe_rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if let Some(axe) = axe {
            let belongs_to_group = |name: &str| {
                !disabled.contains(&name)
                    && if key == "other" {
                        !groups.iter().any(|(_, _, ids)| ids.contains(&name))
                            && !static_ids.contains(&name)
                    } else {
                        ids.contains(&name)
                    }
            };
            let violations: Vec<_> = axe["violations"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|finding| finding["id"].as_str().is_some_and(belongs_to_group))
                .collect();
            let review: serde_json::Map<String, Value> = axe["incomplete"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|finding| {
                    let name = finding["id"].as_str()?;
                    belongs_to_group(name).then(|| (name.to_owned(), finding.clone()))
                })
                .collect();
            if !review.is_empty() && violations.is_empty() {
                out.push(nm(
                    &id,
                    &format!("Some rendered {area} checks require manual review"),
                    json!({"engine":axe["version"],"review":review}),
                    "could-not-verify",
                ));
                continue;
            }
            let mut verdict = axe_verdict(
                &id,
                axe["version"].as_str().unwrap_or(""),
                area,
                &violations,
            );
            if !review.is_empty() {
                verdict["details"]["review"] = json!(review);
            }
            verdict["details"]["renderedEvidence"] = json!(if trusted_render {
                rendered_check_evidence(axe, belongs_to_group, !violations.is_empty())
            } else {
                "unmeasured"
            });
            out.push(verdict);
        } else {
            out.push(nm(
                &id,
                "The accessibility engine did not run in this render",
                Value::Null,
                "probe-failed",
            ))
        }
    }
}
fn axe_static_ids() -> Vec<&'static str> {
    vec![
        "accesskeys",
        "aria-hidden-body",
        "aria-hidden-focus",
        "aria-required-children",
        "aria-required-parent",
        "aria-roles",
        "aria-valid-attr",
        "aria-command-name",
        "aria-input-field-name",
        "aria-toggle-field-name",
        "link-name",
        "autocomplete-valid",
        "button-name",
        "input-button-name",
        "color-contrast",
        "duplicate-id-aria",
        "empty-heading",
        "form-field-multiple-labels",
        "heading-order",
        "identical-links-same-purpose",
        "frame-title",
        "input-image-alt",
        "label",
        "select-name",
        "label-content-name-mismatch",
        "landmark-one-main",
        "list",
        "listitem",
        "object-alt",
        "presentation-role-conflict",
        "image-redundant-alt",
        "skip-link",
        "bypass",
        "svg-img-alt",
        "th-has-data-cells",
        "td-headers-attr",
        "target-size",
        "valid-lang",
        "video-caption",
        "html-xml-lang-mismatch",
        "meta-viewport",
        "meta-viewport-large",
        "image-alt",
        "document-title",
        "html-has-lang",
        "page-has-heading-one",
        "meta-refresh",
        "meta-refresh-no-exceptions",
        "tabindex",
    ]
}
fn axe_verdict(id: &str, version: &str, area: &str, violations: &[&Value]) -> Value {
    if violations.is_empty() {
        return pass(
            id,
            format!("axe {version} found no {area} problems in the rendered page"),
            json!({"engine":format!("axe-core {version}")}),
        );
    }
    let findings:Vec<_>=violations.iter().map(|v|json!({"axeRule":v["id"],"impact":v["impact"],"wcag":v["tags"],"help":v["help"],"helpUrl":v["helpUrl"],"elements":v["nodes"],"examples":v["targets"]})).collect();
    let message = format!(
        "axe found {area} problems: {}",
        violations
            .iter()
            .map(|v| format!(
                "{} ({}, {} element{})",
                v["id"].as_str().unwrap_or(""),
                v["impact"].as_str().unwrap_or("unrated"),
                v["nodes"],
                if v["nodes"] == 1 { "" } else { "s" }
            ))
            .collect::<Vec<_>>()
            .join("; ")
    );
    emit(
        id,
        if violations
            .iter()
            .any(|v| ["serious", "critical"].contains(&v["impact"].as_str().unwrap_or("")))
        {
            "fail"
        } else {
            "warn"
        },
        message,
        json!({"engine":format!("axe-core {version}"),"violations":findings}),
    )
}
fn local_render_observation(c: &Context) -> bool {
    c.rendered_document_url()
        .is_some_and(|url| url.origin() == c.document_url().origin())
}
fn rendered_check_evidence(
    probe: &Value,
    matches_rule: impl Fn(&str) -> bool,
    has_violation: bool,
) -> &'static str {
    let includes = |key| {
        probe[key]
            .as_array()
            .is_some_and(|ids| ids.iter().filter_map(Value::as_str).any(&matches_rule))
    };
    if has_violation {
        "fail"
    } else if probe["incomplete"].as_array().is_none_or(|rows| {
        rows.iter()
            .filter_map(|row| row["id"].as_str())
            .any(&matches_rule)
    }) {
        "unmeasured"
    } else if includes("passes") {
        "pass"
    } else if includes("inapplicable") {
        "not-applicable"
    } else {
        "unmeasured"
    }
}
fn static_axe(c: &Context, id: &str, axe_id: &str, area: &str) -> Option<Value> {
    let a = c.probes.as_ref()?.get("axe")?;
    let v: Vec<_> = a["violations"]
        .as_array()?
        .iter()
        .filter(|v| v["id"] == axe_id)
        .collect();
    if v.is_empty()
        && let Some(review) = a["incomplete"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == axe_id))
    {
        return Some(nm(
            id,
            &format!(
                "axe could not verify {area} for every element. Review the affected elements manually."
            ),
            json!({"engine":a["version"],"renderedEvidence":"unmeasured","review":review}),
            "could-not-verify",
        ));
    }
    let mut result = axe_verdict(id, a["version"].as_str().unwrap_or(""), area, &v);
    result["details"]["renderedEvidence"] = json!(if local_render_observation(c) {
        rendered_check_evidence(a, |name| name == axe_id, !v.is_empty())
    } else {
        "unmeasured"
    });
    Some(result)
}
fn accessibility_complex(c: &Context, out: &mut Vec<Value>) {
    let id = "a11y-aria-labels";
    let mut missing = Vec::new();
    let mut checked = 0;
    let mut additional = 0;
    let mut unnamed_additional = 0;
    for e in c.select(concat!(
        "button,a[href],input:not([type=hidden]),select,textarea,",
        "[role=button],[role=link],[role=checkbox],[role=radio],",
        "[role=tab],[role=menuitem],[role=option]"
    )) {
        if closest(e, "[aria-hidden=true i],[hidden]").is_some() {
            continue;
        }
        checked += 1;
        let tag = e.value().name();
        let bare_widget = !matches!(tag, "button" | "input" | "select" | "textarea" | "a")
            && !matches!(e.value().attr("role"), Some("button" | "link"))
            && closest(e, "[inert]").is_none();
        additional += usize::from(bare_widget);
        if !has_name(c, e, false) {
            unnamed_additional += usize::from(bare_widget);
            let role = e.value().attr("role");
            let reason = if let Some(role) = role {
                format!("Elements with role=\"{role}\" need accessible names for screen readers")
            } else {
                match tag {
                    "button" => "Buttons need accessible names for screen readers",
                    "a" => "Links need accessible names to describe their destination",
                    "input" => "Form inputs need labels for screen readers",
                    "select" => "Select elements need labels to describe their purpose",
                    "textarea" => "Textareas need labels to describe their purpose",
                    _ => "Interactive elements need accessible names",
                }
                .to_owned()
            };
            let mut d = json!({"tag":tag,"reason":reason});
            optional(&mut d, "type", e.value().attr("type"));
            optional(&mut d, "id", e.value().attr("id"));
            if let Some(cl) = e.value().attr("class") {
                d["class"] = json!(cl.split(' ').next().unwrap_or(""))
            }
            missing.push(d)
        }
    }
    let mut result = if missing.is_empty() {
        pass(
            id,
            "All interactive elements have accessible names",
            json!({"checkedElements":checked}),
        )
    } else {
        emit(
            id,
            if missing.len() > 5 { "fail" } else { "warn" },
            format!(
                "Found {} interactive element(s) without accessible names",
                missing.len()
            ),
            json!({"missingLabels":missing.iter().take(10).collect::<Vec<_>>(),"totalMissing":missing.len(),"checkedElements":checked}),
        )
    };
    result["details"]["inspectedAdditionalControls"] = json!(additional);
    result["details"]["unnamedAdditionalControls"] = json!(unnamed_additional);
    out.push(result);
    let id = "a11y-form-labels";
    let mut unlabeled = Vec::new();
    let mut total = 0;
    for sel in [
        "input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=reset]):not([type=image])",
        "select",
        "textarea",
    ] {
        for e in c.select(sel) {
            total += 1;
            if !has_name(c, e, true) {
                let tag = e.value().name();
                let mut d = json!({"type":if tag=="input"{e.value().attr("type").unwrap_or("text")}else{tag}});
                optional(&mut d, "name", e.value().attr("name"));
                optional(&mut d, "id", e.value().attr("id"));
                if tag != "select" {
                    optional(&mut d, "placeholder", e.value().attr("placeholder"));
                }
                unlabeled.push(d)
            }
        }
    }
    out.push(if total==0{pass(id,"No form inputs found on page",json!({"totalInputs":0}))}else if unlabeled.is_empty(){pass(id,"All form inputs have associated labels",json!({"totalInputs":total}))}else{let failed=((unlabeled.len()as f64/total as f64)*100.0).round()>30.0||unlabeled.len()>3;let mut d=json!({"unlabeledInputs":if failed{unlabeled.iter().take(10).collect::<Vec<_>>()}else{unlabeled.iter().collect::<Vec<_>>()},"totalInputs":total,"note":"Placeholder text is not a substitute for labels"});if failed{d["totalUnlabeled"]=json!(unlabeled.len())}emit(id,if failed{"fail"}else{"warn"},format!("{} of {total} form inputs lack proper labels",unlabeled.len()),d)});
    let id = "a11y-heading-order";
    let headings: Vec<_> = c
        .select("h1,h2,h3,h4,h5,h6")
        .iter()
        .map(|e| {
            (
                e.value().name()[1..].parse::<usize>().unwrap(),
                short(&text(*e), 50),
            )
        })
        .collect();
    let mut skips = Vec::new();
    let mut previous = 0;
    for (i, (level, t)) in headings.iter().enumerate() {
        if previous > 0 && *level > previous + 1 {
            skips.push(json!({"from":previous,"to":level,"text":t,"position":i+1}))
        }
        previous = *level
    }
    let first_not_h1 = headings.first().is_some_and(|(n, _)| *n != 1);
    let mut issues = Vec::new();
    if first_not_h1 {
        issues.push(format!("First heading is H{}, should be H1", headings[0].0))
    }
    for s in &skips {
        issues.push(format!(
            "H{} → H{} (skipped H{}): \"{}\"",
            s["from"],
            s["to"],
            s["from"].as_u64().unwrap() + 1,
            s["text"].as_str().unwrap()
        ))
    }
    out.push(if headings.is_empty(){warn(id,"No headings found on page",json!({"recommendation":"Add heading structure for accessibility and SEO"}))}else if issues.is_empty(){pass(id,"Heading hierarchy is correct",json!({"totalHeadings":headings.len(),"levels":unique(headings.iter().map(|(n,_)|format!("H{n}"))).join(", ")}))}else{let failed=skips.len()>3||(!skips.is_empty()&&first_not_h1);emit(id,if failed{"fail"}else{"warn"},format!("Found {} heading hierarchy issue(s)",issues.len()),json!({"issues":issues.iter().take(if failed{10}else{usize::MAX}).collect::<Vec<_>>(),"totalHeadings":headings.len(),"skips":skips.iter().take(if failed{5}else{usize::MAX}).collect::<Vec<_>>()}))});
    let id = "a11y-landmark-regions";
    let mut landmarks = json!({});
    let mut missing = Vec::new();
    let mut warnings = Vec::new();
    for (key, element, missing_name) in [
        ("main", "main", "main"),
        ("navigation", "nav", "navigation"),
        ("banner", "header", "banner/header"),
        ("contentinfo", "footer", "contentinfo/footer"),
    ] {
        let matches = c
            .select(&format!("{element},[role={key}]"))
            .into_iter()
            .filter(|region| {
                if closest(*region, "[hidden],[inert],[aria-hidden=true i]").is_some() {
                    return false;
                }
                if let Some(role) = region.value().attr("role").filter(|role| !role.trim().is_empty()) {
                    return role.split_ascii_whitespace().next() == Some(key);
                }
                !matches!(key, "banner" | "contentinfo")
                    || closest(*region, "article,aside,main,nav,section,blockquote,details,dialog,fieldset,figure,td,[role=article],[role=complementary],[role=main],[role=navigation],[role=region]").is_none()
            })
            .collect::<Vec<_>>();
        let n = matches.len();
        if n == 0 {
            missing.push(missing_name)
        } else {
            landmarks[key] = json!({"type":key,"count":n});
            if key == "main" && n > 1 {
                warnings.push("Multiple <main> landmarks found (should be only one)".to_owned())
            }
            if key == "navigation" && n > 1 {
                let labels = matches
                    .iter()
                    .filter(|e| has(**e, "title") || explicit_aria_name(c, **e).is_some())
                    .count();
                if labels < n {
                    warnings.push(format!(
                        "{n} nav landmarks found; {} lack labels",
                        n - labels
                    ))
                }
            }
        }
    }
    for (key, sel) in [
        ("complementary", "aside,[role=complementary]"),
        ("search", "[role=search]"),
    ] {
        let n = c.count(sel);
        if n > 0 {
            landmarks[key] = json!({"type":key,"count":n})
        }
    }
    out.push(if missing.is_empty()&&warnings.is_empty(){pass(id,"All essential landmark regions present",json!({"landmarks":landmarks,"recommendation":"Consider adding role=\"search\" to search forms"}))}else if missing.contains(&"main"){let others:Vec<_>=missing.iter().copied().filter(|m|*m!="main").collect();warn(id,format!("Missing essential landmark: <main>{}",if others.is_empty(){String::new()}else{format!(". Also missing: {}",others.join(", "))}),json!({"missing":missing,"landmarks":landmarks,"warnings":warnings,"recommendation":"Add <main> landmark to wrap primary content"}))}else{let mut problems=Vec::new();if !missing.is_empty(){problems.push(format!("missing: {}",missing.join(", ")))}problems.extend(warnings.clone());warn(id,format!("Landmark issues: {}",problems.join("; ")),json!({"missing":missing,"landmarks":landmarks,"warnings":warnings,"recommendation":"Add landmark regions for better screen reader navigation"}))});
    let id = "a11y-link-text";
    let mut generic = Vec::new();
    let mut links: Vec<(String, Vec<String>)> = Vec::new();
    let mut total = 0;
    let mut wording_unverified = false;
    for e in c.select("a[href]") {
        let h = attr(e, "href");
        if h.starts_with('#') || h.starts_with("javascript:") {
            continue;
        }
        total += 1;
        let aria = explicit_aria_name(c, e).unwrap_or_default();
        let mut t = aria.clone();
        if t.is_empty() {
            t = text(e)
        }
        if t.is_empty() {
            t = find(e, "img")
                .first()
                .map(|e| attr(*e, "alt"))
                .unwrap_or_default()
        }
        if t.is_empty() {
            t = find(e, "svg title")
                .first()
                .map(|e| text(*e))
                .unwrap_or_default()
        }
        let t = t.trim();
        if t.is_empty() {
            if aria.trim().is_empty() {
                generic.push(
                    json!({"text":"(empty)","href":short(&h,50),"issue":"Link text is empty"}),
                )
            }
            continue;
        }
        let english =
            crate::context::declared_language(e).is_some_and(|id| id.language.as_str() == "en");
        wording_unverified |= !english && aria.trim().is_empty();
        let key = crate::context::fold_text(t);
        let compact = key.split_whitespace().collect::<String>();
        if [
            "clickhere",
            "here",
            "readmore",
            "more",
            "learnmore",
            "seemore",
            "viewmore",
            "details",
            "link",
            "this",
            "thislink",
            "go",
            "continue",
            "info",
            "information",
            "download",
            "pdf",
        ]
        .contains(&compact.as_str())
            && aria.trim().is_empty()
            && english
        {
            generic.push(
                json!({"text":t,"href":short(&h,50),"issue":"Generic link text - not descriptive"}),
            )
        }
        if re(r"(?i)^https?://|^www\.").is_match(t) {
            generic.push(
                json!({"text":short(t,40),"href":short(&h,50),"issue":"URL used as link text"}),
            )
        }
        if let Some((_, v)) = links.iter_mut().find(|(k, _)| k == &key) {
            v.push(h)
        } else {
            links.push((key, vec![h]))
        }
    }
    let duplicates: Vec<_> = links
        .iter()
        .filter(|(_, v)| {
            unique(v.iter().map(|h| {
                c.document_url()
                    .join(h)
                    .map(|mut target| {
                        target.set_fragment(None);
                        target.to_string()
                    })
                    .unwrap_or_else(|_| h.to_owned())
            }))
            .len()
                > 1
                && v.len() > 1
        })
        .map(|(t, v)| json!({"text":t,"count":v.len()}))
        .collect();
    let n = generic.len() + duplicates.len();
    let mut issues: Vec<_> = generic
        .iter()
        .take(5)
        .map(|l| {
            format!(
                "\"{}\" - {}",
                l["text"].as_str().unwrap(),
                l["issue"].as_str().unwrap()
            )
        })
        .collect();
    issues.extend(duplicates.iter().take(3).map(|d| {
        format!(
            "\"{}\" used {} times for different destinations",
            d["text"].as_str().unwrap(),
            d["count"]
        )
    }));
    let mut result = if n == 0 {
        pass(
            id,
            if wording_unverified {
                "No empty link names or supported structural issues found; localized wording was not assessed"
            } else {
                "All links have descriptive text"
            },
            json!({"totalLinks":total}),
        )
    } else {
        let failed = n > 5 || generic.len() > 3;
        emit(
            id,
            if failed { "fail" } else { "warn" },
            format!("Found {n} link text accessibility issue(s)"),
            json!({"genericLinks":generic.iter().take(if failed{10}else{usize::MAX}).collect::<Vec<_>>(),"duplicates":duplicates.iter().take(if failed{5}else{usize::MAX}).collect::<Vec<_>>(),"totalLinks":total,"issues":issues}),
        )
    };
    if let Some((axe, violations)) = c
        .probes
        .as_ref()
        .and_then(|probes| probes.get("axe"))
        .and_then(|axe| Some((axe, axe["violations"].as_array()?)))
        .filter(|_| local_render_observation(c))
    {
        let evidence = rendered_check_evidence(
            axe,
            |name| name == "link-name",
            violations.iter().any(|entry| entry["id"] == "link-name"),
        );
        result["details"]["renderedEvidence"] = json!(evidence);
    }
    out.push(result);
    let id = "a11y-skip-link";
    let document = c.document_url();
    let link_base = source_link_base(c);
    let pat = re(
        r"(?i)skip\s*(to)?\s*(main)?\s*content|skip\s*(to)?\s*navigation|skip\s*nav|skip\s*to\s*main|jump\s*to\s*content|jump\s*to\s*main|go\s*to\s*(main)?\s*content",
    );
    let main_targets = c.select("main[id],[role=main][id]");
    let mut skip = None;
    for e in c.select("a[href^=\"#\"]").into_iter().take(15) {
        if closest(e, "[aria-hidden=true i],[hidden],[inert]").is_some()
            || attr(e, "tabindex")
                .trim()
                .parse::<i64>()
                .is_ok_and(|index| index < 0)
        {
            continue;
        }
        let h = attr(e, "href");
        let t = text(e).to_lowercase();
        let aria = attr(e, "aria-label").to_lowercase();
        let fragment = link_base
            .join(&h)
            .ok()
            .filter(|target| same_document(target, &document))
            .and_then(|target| crate::rules::group1::percent_decode(target.fragment()?));
        if pat.is_match(&t)
            || pat.is_match(&aria)
            || (closest(e, "main,[role=main],footer,[role=contentinfo]").is_none()
                && fragment.as_deref().is_some_and(|id| {
                    !id.is_empty()
                        && main_targets
                            .iter()
                            .any(|target| target.value().attr("id") == Some(id))
                }))
            || [
                "#main",
                "#main-content",
                "#maincontent",
                "#content",
                "#page-content",
                "#primary",
                "#skip-target",
            ]
            .contains(&h.to_lowercase().as_str())
        {
            let found = fragment.as_deref().is_some_and(|id| {
                !id.is_empty()
                    && c.select("[id]").iter().any(|target| {
                        target.value().attr("id") == Some(id)
                            && closest(*target, "[aria-hidden=true i],[hidden],[inert]").is_none()
                    })
            });
            if found {
                let style = attr(e, "style");
                let classes = attr(e, "class");
                let hidden = style.contains("position: absolute")
                    || style.contains("left: -")
                    || ["sr-only", "visually-hidden", "skip-link"]
                        .iter()
                        .any(|v| classes.contains(v));
                skip =
                    Some(json!({"text":if t.is_empty(){aria}else{t},"href":h,"isVisible":!hidden}));
                break;
            }
        }
    }
    let has_main = c.has("main,[role=main]");
    let nav = c.count("nav,[role=navigation]");
    let header_size: usize = c
        .select("header")
        .iter()
        .map(|e| text(*e))
        .collect::<String>()
        .trim()
        .encode_utf16()
        .count();
    out.push(if let Some(skip)=skip{pass(id,"Skip link is present",json!({"skipLink":skip,"hasMainLandmark":has_main}))}else if nav==0&&header_size<100{pass(id,"Page is simple enough that skip link may not be needed",json!({"hasMainLandmark":has_main,"navElements":nav,"note":"Simple pages without navigation may not require skip links"}))}else{warn(id,"No skip link found for keyboard navigation",json!({"hasMainLandmark":has_main,"recommendation":if has_main{"Add a skip link pointing to your <main> element"}else{"Add <main> landmark and a skip link at the top of the page"},"example":"<a href=\"#main\" class=\"skip-link\">Skip to content</a>"}))});
    focus_visible(c, out);
    contrast(c, out);
    touch_targets(c, out);
    table_checks(c, out);
    media_captions(c, out);
    zoom(c, out);
}
fn focusable(element: ElementRef<'_>, sequential: bool) -> bool {
    let value = element.value();
    let name = value.name();
    if closest(element, "[hidden],[inert]").is_some()
        || (["button", "input", "select", "textarea"].contains(&name)
            && value.attr("disabled").is_some())
        || (name == "input"
            && value
                .attr("type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("hidden")))
    {
        return false;
    }
    if let Some(index) = value.attr("tabindex").and_then(parse_int) {
        return !sequential || index >= 0;
    }
    matches!(name, "button" | "input" | "select" | "textarea" | "iframe")
        || (name == "a" && value.attr("href").is_some())
}

fn interactive(e: ElementRef<'_>) -> bool {
    ["a", "button", "input", "select", "textarea"].contains(&e.value().name())
        || ["button", "link", "checkbox", "radio", "tab", "menuitem"]
            .contains(&e.value().attr("role").unwrap_or(""))
        || e.value()
            .attr("tabindex")
            .is_some_and(|s| !s.is_empty() && s != "-1")
}
fn focus_visible(c: &Context, out: &mut Vec<Value>) {
    let id = "a11y-focus-visible";
    let mut issues = Vec::new();
    let mut support = false;
    for e in c.select("[style*=outline]") {
        if interactive(e) && re(r"(?i)outline\s*:\s*(none|0)").is_match(&attr(e, "style")) {
            issues.push(format!(
                "{}{} has outline:none inline style",
                e.value().name(),
                e.value()
                    .attr("id")
                    .map(|i| format!("#{i}"))
                    .unwrap_or_default()
            ))
        }
    }
    for e in c.select("style") {
        let css = e.text().collect::<String>();
        for block in re(r"(?i):focus\s*\{([^}]*)}").captures_iter(&css) {
            if re(r"(?i)(?:^|;)\s*outline\s*:\s*(?:none|0)(?:\s|;|$)").is_match(&block[1])
                && !re(r"(?i)(?:^|;)\s*(?:box-shadow|border(?:-color)?|background(?:-color)?)\s*:\s*([^;}]+)")
                    .captures_iter(&block[1])
                    .any(|capture| !matches!(capture[1].trim(), "none" | "0" | "transparent"))
            {
                issues.push("Stylesheet removes focus outline without alternative".into())
            }
        }
        if re(r"(?i):focus-visible").is_match(&css) {
            support = true
        }
        if re(r"(?i)\*\s*\{[^}]*outline\s*:\s*(none|0)").is_match(&css) {
            issues.push("Global selector removes all outlines".into())
        }
        if re(r"(?i)(a|button|input|select|textarea)\s*\{[^}]*outline\s*:\s*(none|0)")
            .is_match(&css)
        {
            issues.push("Interactive element styles remove focus outline".into())
        }
    }
    out.push(if issues.is_empty(){let n=c.count("link[rel=stylesheet]");let mut d=json!({"hasFocusVisibleSupport":support,"customTabindexElements":c.count("[tabindex]:not([tabindex=\"-1\"])") ,"externalStylesheets":n});if n>0{d["note"]=json!("External stylesheets not analyzed")}pass(id,"No focus indicator issues detected",d)}else if support&&issues.len()<=1{warn(id,"Focus outline removed but :focus-visible detected",json!({"issues":issues,"hasFocusVisibleSupport":true,"recommendation":"Ensure :focus-visible provides clear focus indicators"}))}else if issues.len()>3{fail(id,format!("Found {} focus indicator issues",issues.len()),json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len()}))}else{warn(id,format!("Found {} potential focus indicator issue(s)",issues.len()),json!({"issues":issues,"recommendation":"Ensure all interactive elements have visible focus indicators"}))});
}
fn contrast(c: &Context, out: &mut Vec<Value>) {
    let id = "a11y-color-contrast";
    if let Some(v) = static_axe(c, id, "color-contrast", "colour contrast") {
        out.push(v);
        return;
    }
    if !c.has("[style*=color],[style*=background-image]") {
        out.push(nm(
            id,
            "No inline colours to check; contrast set in stylesheets needs a rendered check",
            Value::Null,
            "needs-render",
        ));
        return;
    }
    let mut issues = Vec::new();
    for e in c.select("[style*=color]") {
        let s = attr(e, "style");
        if let (Some(fg), Some(bg)) = (
            re(r"(?i)(?:^|;)\s*color\s*:\s*([^;]+)").captures(&s),
            re(r"(?i)background(?:-color)?\s*:\s*([^;]+)").captures(&s),
        ) {
            let fg = fg[1].trim().to_lowercase();
            let bg = bg[1].trim().to_lowercase();
            let a = fg.replace(char::is_whitespace, "");
            let b = bg.replace(char::is_whitespace, "");
            if [
                ("white", "white"),
                ("black", "black"),
                ("gray", "gray"),
                ("lightgray", "white"),
                ("silver", "white"),
                ("yellow", "white"),
                ("cyan", "white"),
                ("lime", "white"),
                ("darkgray", "black"),
                ("navy", "black"),
                ("darkblue", "black"),
            ]
            .iter()
            .any(|(x, y)| (a.contains(x) && b.contains(y)) || (a.contains(y) && b.contains(x)))
            {
                issues.push(json!({"element":format!("{}{}",e.value().name(),e.value().attr("id").map(|id|format!("#{id}")).unwrap_or_default()),"issue":format!("Potential low contrast: {fg} on {bg}")}))
            }
        }
    }
    for e in c.select("[style*=color]") {
        let s = attr(e, "style");
        if let Some(col) = re(r"(?i)(?:^|;)\s*color\s*:\s*([^;]+)").captures(&s) {
            let col = col[1].trim().to_lowercase();
            let light = ["lightgray", "lightgrey", "silver", "gainsboro"].contains(&col.as_str())
                || re(r"(?i)^#[a-f]{3}$|^#[a-f]{6}$").is_match(&col)
                || re(r"rgb\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)")
                    .captures(&col)
                    .is_some_and(|m| {
                        let r = m[1].parse::<i32>().unwrap_or(0);
                        let g = m[2].parse::<i32>().unwrap_or(0);
                        let b = m[3].parse::<i32>().unwrap_or(0);
                        (r - g).abs() < 20 && (g - b).abs() < 20 && r > 150
                    });
            let t = text(e);
            if light && !t.is_empty() && len(&t) < 100 {
                issues.push(json!({"element":format!("Text: \"{}...\"",short(&t,30)),"issue":format!("Light gray text ({col}) may have insufficient contrast")}))
            }
        }
    }
    for e in c.select("[style*=background-image]") {
        if !text(e).is_empty() && !attr(e, "style").contains("background-color") {
            issues.push(json!({"element":e.value().name(),"issue":"Text on background image without fallback background-color"}))
        }
    }
    out.push(if issues.is_empty(){pass(id,"No obvious color contrast issues detected",json!({"note":"Full WCAG contrast checking requires visual rendering"}))}else{warn(id,format!("Found {} potential contrast issue(s)",issues.len()),json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len(),"note":"These are heuristic detections; verify with a visual contrast checker"}))});
}
fn px(value: f64, unit: &str) -> f64 {
    match unit.to_lowercase().as_str() {
        "rem" | "em" => value * 16.0,
        "pt" => value * 1.333,
        "%" => value / 100.0 * 16.0,
        _ => value,
    }
}
fn touch_targets(c: &Context, out: &mut Vec<Value>) {
    let id = "a11y-touch-targets";
    if let Some(v) = static_axe(c, id, "target-size", "touch target size") {
        out.push(v);
        return;
    }
    let mut issues = Vec::new();
    for e in c.select("a[href],button,input:not([type=hidden]),select,textarea,[role=button],[role=link],[tabindex]:not([tabindex=\"-1\"])") {
        let style = attr(e, "style");
        let dimension = |name: &str| {
            re(&format!(r"(?i)(?:^|;)\s*{name}\s*:\s*(\d+(?:\.\d+)?)(px|em|rem)\s*(?:!important\s*)?(?:;|$)"))
                .captures(&style)
                .and_then(|capture| capture[1].parse().ok().map(|value| px(value, &capture[2])))
        };
        let width = dimension("width");
        let height = dimension("height");
        if width.is_some() || height.is_some() {
            let width = width.unwrap_or(44.0);
            let height = height.unwrap_or(44.0);
            if width < 44.0 || height < 44.0 {
                let label = short(&text(e), 20);
                let element = if let Some(id) = e.value().attr("id") {
                    format!("{}#{id}", e.value().name())
                } else if !label.is_empty() {
                    format!("{}: \"{label}\"", e.value().name())
                } else {
                    e.value().name().to_owned()
                };
                issues.push(json!({
                    "element": element,
                    "issue": format!("Small dimensions: {}x{}px (min 44x44)", width.round(), height.round())
                }));
            }
        }
        let icon_only = text(e).is_empty()
            && (!find(e, "svg,i,.icon,[class*=icon]").is_empty() || !find(e, "img").is_empty());
        let minimal_padding = re(r"(?i)padding\s*:\s*(\d+)").captures(&style)
            .is_some_and(|m| m[1].parse::<u32>().unwrap_or(0) < 10);
        if icon_only && minimal_padding {
            issues.push(json!({
                "element": format!("{} ({})", e.value().name(), e.value().attr("aria-label").filter(|s|!s.is_empty()).unwrap_or("unlabeled")),
                "issue": "Icon-only button with minimal padding may have small touch target"
            }));
        }
    }
    for e in c.select("style") {
        let css = e.text().collect::<String>();
        for rule in re(r"([^{}]+)\{([^{}]*)\}").captures_iter(&css) {
            let target = rule[1].split(',').map(str::trim).find(|s| {
                let subject = re(r"[\s>+~]+")
                    .split(s)
                    .filter(|v| !v.is_empty())
                    .last()
                    .unwrap_or("");
                !re(r"(?i)::?(before|after|placeholder|marker|selection|first-line|first-letter)\b")
                    .is_match(subject)
                    && (re(r#"(?i)^(a|button)(?:[^\w-]|$)|\.btn(?:[^\w-]|$)|\[role=["']?button"#)
                        .is_match(subject))
            });
            if let Some(target) = target {
                for m in re(r"(?i)(?:^|[^-\w])(width|height)\s*:\s*(\d+)px").captures_iter(&rule[2])
                {
                    let n = m[2].parse::<u32>().unwrap_or(0);
                    if n > 0 && n < 44 {
                        issues.push(json!({"element":target,"issue":format!("CSS sets small {} ({n}px) on interactive elements",m[1].to_lowercase())}));
                        break;
                    }
                }
            }
        }
    }
    for e in c.select("a img,button img") {
        if let (Some(w), Some(h)) = (e.value().attr("width"), e.value().attr("height"))
            && let (Ok(w), Ok(h)) = (w.parse::<i64>(), h.parse::<i64>())
            && ((w > 0 && w < 44) || (h > 0 && h < 44))
        {
            issues.push(json!({"element":format!("img: {}",e.value().attr("alt").filter(|s|!s.is_empty()).unwrap_or("image")),"issue":format!("Image link/button is {w}x{h}px (min 44x44)")}))
        }
    }
    out.push(if issues.is_empty(){pass(id,"No obvious touch target size issues detected",json!({"note":"Full touch target analysis requires visual rendering"}))}else{warn(id,format!("Found {} potential touch target sizing issue(s)",issues.len()),json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len(),"recommendation":"Ensure interactive elements are at least 44x44 CSS pixels","wcagReference":"WCAG 2.2 SC 2.5.5 Target Size (Enhanced, Level AAA): 44x44; SC 2.5.8 (Level AA): 24x24"}))});
}
fn table_checks(c: &Context, out: &mut Vec<Value>) {
    let mut issues = Vec::new();
    let mut data = 0;
    let mut layout = 0;
    let mut headers = 0;
    let mut caption_issues = Vec::new();
    let mut caption_data = 0;
    for (i, e) in c.select("table").into_iter().enumerate() {
        let role = attr(e, "role");
        let rows = find(e, "tr")
            .into_iter()
            .filter(|row| closest(*row, "table").is_some_and(|table| table.id() == e.id()))
            .collect::<Vec<_>>();
        let first = rows.first().copied();
        let cells = |row| {
            children(row)
                .into_iter()
                .filter(|cell| matches!(cell.value().name(), "td" | "th"))
        };
        let span = |cell: ElementRef<'_>| {
            cell.value()
                .attr("colspan")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 1_000)
        };
        let cols = rows
            .iter()
            .map(|row| cells(*row).map(span).sum::<usize>())
            .max()
            .unwrap_or(0);
        let table_id = e
            .value()
            .attr("id")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("table-{}", i + 1));
        let is_layout = role == "presentation"
            || role == "none"
            || attr(e, "class").split_whitespace().any(|v| v == "layout");
        if is_layout {
            layout += 1
        } else if rows.len() > 1 && cols > 1 {
            data += 1;
            let ths = rows
                .iter()
                .flat_map(|row| cells(*row))
                .filter(|cell| cell.value().name() == "th")
                .collect::<Vec<_>>();
            if ths.is_empty() {
                issues.push(json!({"table":table_id,"issue":"No header cells (<th>) found","rows":rows.len(),"cols":cols}))
            } else {
                headers += 1;
                let no_scope = ths
                    .iter()
                    .filter(|e| {
                        !["col", "row", "colgroup", "rowgroup"]
                            .contains(&e.value().attr("scope").unwrap_or(""))
                    })
                    .count();
                if no_scope > 0 && rows.len() > 2 {
                    issues.push(json!({"table":table_id,"issue":format!("{no_scope} header(s) missing scope attribute"),"rows":rows.len(),"cols":cols}))
                }
                if find(e, "caption").is_empty()
                    && !has(e, "aria-label")
                    && !has(e, "aria-labelledby")
                    && rows.len() > 5
                {
                    issues.push(json!({"table":table_id,"issue":"Large table without caption or aria-label","rows":rows.len(),"cols":cols}))
                }
                if !find(e, "[colspan],[rowspan]").is_empty() && find(e, "[headers]").is_empty() {
                    issues.push(json!({"table":table_id,"issue":"Complex table (colspan/rowspan) may need id/headers attributes","rows":rows.len(),"cols":cols}))
                }
            }
        }
        if is_layout || rows.len() < 2 || cols < 2 {
            continue;
        }
        caption_data += 1;
        let caption = children(e)
            .iter()
            .filter(|e| e.value().name() == "caption")
            .map(|e| text(*e))
            .collect::<String>();
        let has_caption = !caption.trim().is_empty();
        let row_cells = first.into_iter().flat_map(cells).collect::<Vec<_>>();
        let spanning = row_cells.len() == 1 && span(row_cells[0]) > 1;
        if !has_caption && spanning {
            caption_issues.push(json!({"problem":"fake-caption","detail":"first row spans the table instead of using <caption>"}))
        } else if !has_caption {
            caption_issues.push(json!({"problem":"no-caption","detail":format!("{}x{cols} data table has no <caption>",rows.len())}))
        }
        let summary = attr(e, "summary").trim().to_owned();
        if !summary.is_empty()
            && has_caption
            && norm_ws(&summary.to_lowercase()) == norm_ws(&caption.to_lowercase())
        {
            caption_issues.push(json!({"problem":"duplicate-summary","detail":"summary attribute repeats the caption"}))
        }
    }
    let id = "a11y-table-headers";
    let no_headers = issues
        .iter()
        .filter(|v| v["issue"].as_str().unwrap().contains("No header"))
        .count();
    out.push(if data == 0 {
        pass(
            id,
            "No data tables found on page",
            json!({"dataTables":data,"layoutTables":layout}),
        )
    } else if issues.is_empty() {
        pass(
            id,
            "All data tables have proper headers",
            json!({"dataTables":data,"tablesWithHeaders":headers}),
        )
    } else if no_headers > 0 {
        fail(
            id,
            format!("{no_headers} table(s) missing header cells"),
            json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"dataTables":data}),
        )
    } else {
        warn(
            id,
            format!("Found {} table accessibility issue(s)", issues.len()),
            json!({"issues":issues,"dataTables":data,"tablesWithHeaders":headers}),
        )
    });
    let id = "a11y-table-caption";
    out.push(emit(
        id,
        if caption_issues.is_empty() {
            "pass"
        } else {
            "warn"
        },
        if !caption_issues.is_empty() {
            format!(
                "{} of {caption_data} data table(s) have caption problems",
                caption_issues.len()
            )
        } else if caption_data > 0 {
            format!("All {caption_data} data table(s) are captioned")
        } else {
            "No data tables on the page".into()
        },
        json!({"url":c.url,"dataTables":caption_data,"issues":caption_issues}),
    ));
}
fn transcript(e: ElementRef<'_>) -> bool {
    parent(e).is_some_and(|p| {
        find(p, "video,audio,iframe").len() == 1
            && (!find(p, "a[href*=transcript i]").is_empty()
                || text(p).to_lowercase().contains("transcript"))
    })
}
fn media_captions(c: &Context, out: &mut Vec<Value>) {
    let mut issues = Vec::new();
    let mut valid = Vec::new();
    for (i, e) in c.select("video").into_iter().enumerate() {
        let id = e
            .value()
            .attr("id")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("video-{}", i + 1));
        let src = e
            .value()
            .attr("src")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| find(e, "source").first().map(|e| attr(*e, "src")))
            .unwrap_or("unknown".into());
        let caption_track = find(e, "track").into_iter().any(|track| {
            let kind = track.value().attr("kind").unwrap_or("subtitles");
            (kind.eq_ignore_ascii_case("captions") || kind.eq_ignore_ascii_case("subtitles"))
                && has(track, "src")
        });
        if caption_track || transcript(e) {
            valid.push(id)
        } else {
            issues.push(json!({"video":id,"issue":"No captions track or transcript found","src":short(&src,50)}))
        }
    }
    for (i, e) in c.select("iframe").into_iter().enumerate() {
        let src = attr(e, "src");
        let youtube = re(r"(?i)youtube\.com|youtu\.be").is_match(&src);
        let vimeo = re(r"(?i)vimeo\.com").is_match(&src);
        if !youtube && !vimeo && !re(r"(?i)video|player").is_match(&src) {
            continue;
        }
        let id = e
            .value()
            .attr("id")
            .filter(|s| !s.is_empty())
            .or_else(|| e.value().attr("title").filter(|s| !s.is_empty()))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("embed-{}", i + 1));
        let video = if youtube {
            format!("YouTube: {id}")
        } else if vimeo {
            format!("Vimeo: {id}")
        } else {
            id
        };
        if youtube && (src.contains("cc_load_policy=1") || transcript(e))
            || vimeo && src.contains("texttrack=")
        {
            valid.push(video)
        } else {
            issues.push(json!({"video":video,"issue":if youtube{"YouTube embed without cc_load_policy=1 parameter"}else if vimeo{"Vimeo embed - verify captions are enabled in video settings"}else{"Video embed without detectable captions"},"src":short(&src,60)}))
        }
    }
    for (i, e) in c.select("audio").into_iter().enumerate() {
        let id = e
            .value()
            .attr("id")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("audio-{}", i + 1));
        if transcript(e) {
            valid.push(format!("Audio: {id}"));
        } else {
            issues.push(json!({"video":format!("Audio: {id}"),"issue":"Audio element without transcript link"}))
        }
    }
    let total = issues.len() + valid.len();
    let mut result = if total == 0 {
        pass(
            "a11y-video-captions",
            "No video or audio elements found on page",
            json!({"note":"If adding video content, include captions or transcripts"}),
        )
    } else if issues.is_empty() {
        pass(
            "a11y-video-captions",
            "All video/audio elements have captions or transcripts",
            json!({"mediaWithCaptions":valid.len()}),
        )
    } else {
        let failed = issues.len() > valid.len();
        emit(
            "a11y-video-captions",
            if failed { "fail" } else { "warn" },
            format!(
                "{} video/audio element(s) {} captions",
                issues.len(),
                if failed { "missing" } else { "may need" }
            ),
            json!({"issues":issues.iter().take(if failed{10}else{usize::MAX}).collect::<Vec<_>>(),"totalMedia":total,"validMedia":valid.len()}),
        )
    };
    if let Some(probe) = c
        .probes
        .as_ref()
        .and_then(|probes| probes.get("captionAudio"))
        && local_render_observation(c)
    {
        let checked = probe["checked"].as_u64();
        let missing = probe["missing"].as_u64();
        let unknown = probe["unknown"].as_u64();
        result["details"]["observedCaptionAvailability"] =
            json!(match (checked, missing, unknown) {
                (Some(checked), Some(missing), Some(_)) if missing > 0 && missing <= checked =>
                    "fail",
                (Some(1..), Some(0), Some(0)) => "pass",
                (Some(0), Some(0), Some(0)) if total == 0 => "not-applicable",
                _ => "unmeasured",
            });
        result["details"]["observedCaptionAudio"] = probe.clone();
    }
    out.push(result);
}
fn viewport_directives(content: &str, semicolon: bool) -> HashMap<String, String> {
    content
        .split(|ch| ch == ',' || (semicolon && ch == ';'))
        .filter_map(|s| {
            let mut p = s.split('=');
            let key = p.next()?.trim().to_lowercase();
            let value = p.next().unwrap_or("").trim().to_lowercase();
            if key.is_empty() {
                None
            } else {
                Some((key, value))
            }
        })
        .collect()
}
fn zoom(c: &Context, out: &mut Vec<Value>) {
    let id = "a11y-zoom-disabled";
    if !c.has("meta[name=viewport]") {
        out.push(pass(
            id,
            "No viewport meta tag found",
            json!({"note":"Consider adding viewport meta tag for mobile optimization"}),
        ));
        return;
    }
    let content = c.attr("meta[name=viewport]", "content").unwrap_or_default();
    let dirs = viewport_directives(&content, true);
    let mut issues = Vec::new();
    if dirs
        .get("user-scalable")
        .is_some_and(|v| v == "no" || v == "0")
    {
        issues.push("user-scalable=no prevents zooming".to_owned())
    }
    if let Some(max) = parse_float(
        dirs.get("maximum-scale")
            .map(String::as_str)
            .unwrap_or("10"),
    ) && max < 2.0
    {
        issues.push(format!("maximum-scale={max} prevents zoom to 200%"))
    }
    out.push(if issues.is_empty(){pass(id,"Viewport allows user zoom",json!({"viewport":content,"userScalable":dirs.get("user-scalable").filter(|s|!s.is_empty()).map(String::as_str).unwrap_or("yes (default)"),"maximumScale":dirs.get("maximum-scale").filter(|s|!s.is_empty()).map(String::as_str).unwrap_or("not set")}))}else{fail(id,"Viewport meta tag prevents user zoom",json!({"viewport":content,"issues":issues,"wcagReference":"WCAG 2.1 SC 1.4.4 Resize Text (Level AA)","recommendation":"Remove user-scalable=no and ensure maximum-scale is at least 2 (or remove it entirely)","fixedViewport":"width=device-width, initial-scale=1"}))});
}
fn mobile(c: &Context, out: &mut Vec<Value>) {
    let view = c.attr("meta[name=viewport]", "content").unwrap_or_default();
    let id = "mobile-viewport-width";
    out.push(if view.is_empty(){pass(id,"No viewport meta tag present; skipping width check (handled by viewport-present rule)",json!({"viewportFound":false}))}else if let Some(value)=viewport_directives(&view,true).get("width"){let width=value.to_ascii_lowercase();if width=="device-width"{pass(id,"Viewport width is set to device-width (responsive)",json!({"viewportContent":view,"widthValue":width}))}else if let Some(n)=re(r"^[+-]?\d+").find(&width).and_then(|m|m.as_str().parse::<i64>().ok()){fail(id,format!("Viewport sets a fixed width of {n}px instead of device-width; mobile browsers will scale the page down"),json!({"viewportContent":view,"widthValue":width,"fixedWidth":n,"recommendation":"Change width to device-width: <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"}))}else{pass(id,format!("Viewport width is set to \"{width}\""),json!({"viewportContent":view,"widthValue":width}))}}else{pass(id,"Viewport meta tag does not specify a width directive",json!({"viewportContent":view}))});
    let tags = c.select("meta[name=viewport]");
    let n = tags.len();
    out.push(if n<=1{pass("mobile-multiple-viewports",if n==0{"No viewport meta tags found (handled by viewport-present rule)"}else{"Single viewport meta tag found (correct)"},json!({"viewportCount":n}))}else{fail("mobile-multiple-viewports",format!("Found {n} viewport meta tags; browsers use the last one, which can cause unexpected behavior"),json!({"viewportCount":n,"viewportContents":tags.iter().map(|e|e.value().attr("content").filter(|s|!s.is_empty()).unwrap_or("(empty)")).collect::<Vec<_>>(),"recommendation":"Remove duplicate viewport meta tags; keep only one with content=\"width=device-width, initial-scale=1\""}))});
    let maps = c.count("map");
    let areas = c.count("area");
    out.push(if maps==0&&areas==0{pass("mobile-image-maps","No image map tags found",json!({"mapCount":0,"areaCount":0}))}else{warn("mobile-image-maps",format!("Page uses image maps ({maps} <map>, {areas} <area>); their fixed-coordinate tap targets do not adapt to mobile screens"),json!({"mapCount":maps,"areaCount":areas,"recommendation":"Replace image maps with SVG links or positioned anchors over a fluid image"}))});
    let id = "mobile-viewport-content";
    if view.is_empty() {
        out.push(nm(id,"No viewport meta tag present; content directives cannot be checked (handled by viewport-present rule)",json!({"viewportFound":false}),"not-applicable"))
    } else {
        let dirs: HashMap<_, _> = view
            .split(',')
            .filter_map(|s| {
                let (k, v) = s.split_once('=').unwrap_or((s, ""));
                let k = k.trim().to_lowercase();
                if k.is_empty() {
                    None
                } else {
                    Some((k, v.trim().to_owned()))
                }
            })
            .collect();
        let mut issues = Vec::new();
        if !dirs.contains_key("width") {
            issues.push("width directive is missing".to_owned())
        }
        if let Some(s) = dirs.get("initial-scale") {
            if !parse_float(s).is_some_and(|n| n == 1.0) {
                issues.push(format!("initial-scale is set to \"{s}\" instead of 1"))
            }
        } else {
            issues.push("initial-scale directive is missing".into())
        }
        if dirs.contains_key("minimum-scale") {
            issues.push("minimum-scale is set, limiting how far users can zoom out".into())
        }
        out.push(if issues.is_empty(){pass(id,"Viewport meta tag sets width and initial-scale=1, with no minimum-scale",json!({"viewportContent":view}))}else{warn(id,format!("Viewport meta tag has {} content issue(s): {}",issues.len(),issues.join("; ")),json!({"viewportContent":view,"issues":issues,"recommendation":"Use <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"}))})
    }
    font_size(c, out);
    horizontal_scroll(c, out);
    interstitials(c, out);
    mobile_parity(c, out);
    let id = "mobile-separate-urls";
    let link = c
        .select("link[rel~=\"alternate\" i][media][href]")
        .into_iter()
        .filter(|_| c.rule_enabled("mobile-separate-urls"))
        .find(|e| {
            re(r"(?i)max-width\s*:\s*(\d+(?:\.\d+)?)px")
                .captures_iter(&attr(*e, "media"))
                .any(|m| m[1].parse::<f64>().is_ok_and(|n| n <= 640.0))
        });
    out.push(if let Some(link) = link {
        let raw = attr(link, "href");
        if let Ok(mobile_url) = c.url.join(&raw) {
            let same_origin = mobile_url.origin() == c.url.origin();
            match c.fetch_url(mobile_url.as_str()) {
                Err(error) => {
                    let description = format!("{error:#}").to_lowercase();
                    let why = if description.contains("private-address") { "private-address" }
                        else if description.contains("dns") { "dns" }
                        else if description.contains("timed out") || description.contains("timeout") { "timeout" }
                        else if description.contains("refused") { "refused" }
                        else if description.contains("tls") || description.contains("certificate") { "tls" }
                        else { "unknown" };
                    nm(id, &format!("The mobile page could not be checked: {why}"), json!({"mobileUrl": mobile_url}), "could-not-verify")
                }
                Ok(page) => {
                    let broken = [404,410].contains(&page.status) || ((500..=599).contains(&page.status) && page.status != 503);
                    if [429,503].contains(&page.status) {
                        nm(id, &format!("The mobile page could not be checked: rate-limited (HTTP {})",page.status), json!({"mobileUrl":mobile_url}), "could-not-verify")
                    } else if (same_origin && page.status != 200) || (!same_origin && broken) {
                        fail(id, format!("The mobile page {mobile_url} does not load (HTTP {})",page.status), json!({"mobileUrl":mobile_url,"status":page.status}))
                    } else if page.status >= 400 {
                        nm(id, &format!("The mobile page could not be checked: refused (HTTP {})",page.status), json!({"mobileUrl":mobile_url}), "could-not-verify")
                    } else {
                        let Ok(_lease) = c.admit_probe(&page) else { return };
                        let doc = Html::parse_document(&page.html);
                        let raw_canonical = doc.select(&Selector::parse("link[rel=canonical]").unwrap()).next().and_then(|el|el.value().attr("href"));
                        let canonical = if let Some(raw) = raw_canonical { page.url.join(raw).ok() } else {
                            page.headers.get("link").and_then(|header| {
                                for part in re(r",\s*<").split(header) {
                                    let part = if part.trim_start().starts_with('<') {part.to_owned()}else{format!("<{part}")};
                                    let pattern = re(r#"(?i)^\s*<([^>]*)>\s*.*(?:^|;)\s*rel\s*=\s*"?([^";]+)"?"#);
                                    if let Some(m) = pattern.captures(&part)
                                        && m[2].to_lowercase().split_whitespace().any(|rel|rel=="canonical") { return page.url.join(&m[1]).ok(); }
                                }
                                None
                            })
                        };
                        let same = canonical.as_ref().is_some_and(|canon|canon.origin()==c.url.origin() && canon.path().trim_end_matches('/')==c.url.path().trim_end_matches('/') && canon.query()==c.url.query());
                        if same {
                            pass(id, "The mobile page loads and names this page as its canonical", json!({"mobileUrl":mobile_url}))
                        } else {
                            warn(id,format!("The mobile page {mobile_url} does not name this page as its canonical"),json!({"mobileUrl":mobile_url,"mobileCanonical":canonical,"recommendation":format!("Add <link rel=\"canonical\" href=\"{}\"> to the mobile page.",c.url)}))
                        }
                    }
                }
            }
        } else { fail(id,format!("The mobile alternate URL cannot be resolved: {raw}"),Value::Null) }
    } else { nm(id,"No separate mobile URL declared",Value::Null,"not-applicable") });
}
fn font_size(c: &Context, out: &mut Vec<Value>) {
    let id = "mobile-font-size";
    let mut issues = Vec::new();
    let mut small = 0;
    let mut tight = 0;
    for e in c.select("p,span,div,li,td,th,label,a,button") {
        let style = attr(e, "style");
        if let Some(m) =
            re(r"(?i)font-size\s*:\s*(\d+(?:\.\d+)?)(px|em|rem|pt|%)?").captures(&style)
        {
            let n = m[1].parse::<f64>().unwrap_or(0.0);
            let unit = m
                .get(2)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or("px".into());
            let p = px(n, &unit);
            if p < 16.0 {
                small += 1;
                let t = short(&text(e), 20);
                issues.push(json!({"location":if t.is_empty(){e.value().name().to_owned()}else{format!("{}: \"{t}...\"",e.value().name())},"issue":if p<12.0{"Font size below 12px is too small for mobile"}else{"Font size below 16px may require zooming on mobile"},"value":format!("{n}{unit}")}))
            }
        }
        if let Some(m) = re(r"(?i)line-height\s*:\s*(\d+(?:\.\d+)?)(px|em|rem|%)?").captures(&style)
        {
            let n = m[1].parse::<f64>().unwrap_or(0.0);
            let unit = m
                .get(2)
                .map(|v| v.as_str().to_lowercase())
                .unwrap_or_default();
            if (unit.is_empty() || unit == "em" || unit == "rem") && n < 1.2 {
                tight += 1;
                issues.push(json!({"location":e.value().name(),"issue":"Line height below 1.2 reduces readability","value":m[0].to_owned()}))
            }
        }
    }
    for e in c.select("style") {
        let css = e.text().collect::<String>();
        for m in re(r"(?i)font-size\s*:\s*(\d+(?:\.\d+)?)(px|pt)\s*[;}\n]").captures_iter(&css) {
            let n = m[1].parse::<f64>().unwrap_or(0.0);
            let unit = m[2].to_lowercase();
            if px(n, &unit) < 12.0 {
                small += 1;
                issues.push(json!({"location":"CSS stylesheet","issue":"CSS declares font size below 12px","value":format!("{n}{unit}")}))
            }
        }
        for m in re(r"(?i)font-size\s*:\s*(\d+)(px|pt)\s*!important").captures_iter(&css) {
            let n = m[1].parse::<u64>().unwrap_or(0);
            if n < 12 {
                issues.push(json!({"location":"CSS stylesheet","issue":"Small font size with !important cannot be overridden","value":format!("{n}{} !important",&m[2])}))
            }
        }
        for m in re(r"(?i)line-height\s*:\s*(0\.\d+|1(?:\.[0-4])?)\s*[;}\n]").captures_iter(&css) {
            if m[1].parse::<f64>().is_ok_and(|n| n < 1.2) {
                tight += 1;
                issues.push(json!({"location":"CSS stylesheet","issue":"Line height below 1.2 reduces mobile readability","value":m[1].to_owned()}))
            }
        }
    }
    let base = format!(
        "{}{}",
        c.attr("body", "style").unwrap_or_default(),
        c.attr("html", "style").unwrap_or_default()
    );
    if let Some(m) = re(r"(?i)font-size\s*:\s*(\d+(?:\.\d+)?)(px|pt)").captures(&base)
        && px(m[1].parse().unwrap_or(0.0), &m[2]) < 14.0
    {
        issues.push(json!({"location":"Base font size (body/html)","issue":"Base font size below 14px affects all text","value":m[0].to_owned()}))
    }
    let critical = issues
        .iter()
        .filter(|v| {
            v["issue"].as_str().unwrap().contains("below 12px")
                || v["issue"].as_str().unwrap().contains("!important")
        })
        .count();
    out.push(if issues.is_empty(){pass(id,"No mobile font size issues detected",json!({"note":"Static analysis - verify on actual mobile device"}))}else{emit(id,if critical>0{"fail"}else{"warn"},if critical>0{format!("Found {critical} critical font size issue(s) below 12px")}else{format!("Found {} mobile font size issue(s)",issues.len())},json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len(),"smallFontCount":small,"tightLineHeightCount":tight,"recommendation":if critical>0{"Use minimum 16px for body text, 12px absolute minimum"}else{"Use 16px or larger for body text; prefer relative units (rem, em)"}}))});
}

fn style_property<'a>(style: &'a str, property: &str) -> Option<&'a str> {
    style.rsplit(';').find_map(|declaration| {
        let (key, value) = declaration.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(property)
            .then(|| value.split('!').next().unwrap_or_default().trim())
    })
}

// Only unconditional, matching rules can qualify an image's HTML dimensions.
// Source selection (srcset/sizes) says nothing about the CSS box.
fn image_width_rules(c: &Context) -> Vec<(Selector, String)> {
    let mut rules = Vec::new();
    if !c.has("img") {
        return rules;
    }
    for sheet in c.select("style:not([media]),style[media=all i],style[media=screen i]") {
        let css = sheet.text().collect::<String>();
        let css = re(r"(?s)/\*.*?\*/").replace_all(&css, "");
        let mut depth = 0usize;
        let mut selector = "";
        for part in css.split_inclusive(['{', '}']) {
            if let Some(header) = part.strip_suffix('{') {
                if depth == 0 {
                    selector = header.trim();
                }
                depth += 1;
            } else if let Some(body) = part.strip_suffix('}') {
                depth = depth.saturating_sub(1);
                // Limit static matching to simple selectors with at most one ancestor.
                if depth == 0
                    && !selector.contains(['@', '(', ':', '~', '+', '>'])
                    && selector
                        .split(',')
                        .all(|s| s.split_whitespace().count() <= 2)
                    && (style_property(body, "width").is_some()
                        || style_property(body, "max-width").is_some())
                    && let Ok(target) = Selector::parse(selector)
                {
                    rules.push((target, body.to_owned()));
                }
            }
        }
    }
    rules
}

fn fluid_width(value: &str) -> bool {
    value
        .strip_suffix('%')
        .is_some_and(|n| n.parse::<f64>().is_ok_and(|n| (0.0..=100.0).contains(&n)))
}

fn horizontal_scroll(c: &Context, out: &mut Vec<Value>) {
    let id = "mobile-horizontal-scroll";
    let mut issues = Vec::new();
    let mut critical = 0;
    let image_rules = image_width_rules(c);
    // A single DOM traversal gives each element at most one vote, even if its
    // style, width attribute and element-specific checks all indicate risk.
    for e in c.select("[style], [width], img, pre") {
        let name = e.value().name();
        let style = e.value().attr("style").unwrap_or_default();
        let mut width = style_property(style, "width");
        if name == "img" {
            let mut max_width = style_property(style, "max-width");
            for (selector, body) in image_rules.iter().rev() {
                if width.is_some() && max_width.is_some() {
                    break;
                }
                if selector.matches(&e) {
                    width = width.or_else(|| style_property(body, "width"));
                    max_width = max_width.or_else(|| style_property(body, "max-width"));
                }
            }
            if max_width.is_some_and(fluid_width) {
                continue;
            }
        }
        let width = width.unwrap_or_default().to_ascii_lowercase();
        let pixels = width.strip_suffix("px").unwrap_or(&width).parse::<f64>();
        let w = e.value().attr("width").unwrap_or_default();
        let issue = if let Ok(n) = pixels
            && n > 400.0
        {
            let ident = if let Some(id) = e.value().attr("id") {
                format!("{name}#{id}")
            } else if let Some(cl) = e
                .value()
                .attr("class")
                .and_then(|s| s.split_whitespace().next())
            {
                format!("{name}.{cl}")
            } else {
                name.to_owned()
            };
            json!({"element":ident,"issue":"Fixed width exceeds mobile viewport","cause":format!("width: {n}px")})
        } else if width == "100vw" {
            json!({"element":name,"issue":"100vw may cause horizontal scroll due to scrollbar","cause":"width: 100vw (use 100% instead)"})
        } else if pixels.is_err()
            && !fluid_width(&width)
            && !w.is_empty()
            && !w.contains('%')
            && parse_int(w).is_some_and(|n| n > 400)
        {
            let ident = if has(e, "alt") {
                format!("{name}: {}", attr(e, "alt"))
            } else if has(e, "src") {
                format!(
                    "{name}: {}",
                    attr(e, "src").rsplit('/').next().unwrap_or("")
                )
            } else {
                name.to_owned()
            };
            json!({"element":ident,"issue":"Width attribute exceeds mobile viewport","cause":format!("width=\"{w}\"")})
        } else if name == "pre"
            && !style.contains("overflow")
            && !style.contains("word-wrap")
            && !style.contains("white-space: pre-wrap")
            && !parent(e).is_some_and(|p| attr(p, "style").contains("overflow"))
            && len(&e.text().collect::<String>()) > 100
        {
            json!({"element":"pre","issue":"Pre-formatted block may cause horizontal scroll","cause":"No overflow-x: auto or white-space: pre-wrap"})
        } else {
            continue;
        };
        if matches!(name, "img" | "iframe") {
            critical += 1;
        }
        issues.push(issue);
    }
    let failed = critical >= 3 || issues.len() >= 5;
    let mut result = if issues.is_empty() {
        pass(
            id,
            "No elements likely to cause horizontal scrolling detected",
            json!({"note":"Static analysis - test on actual mobile devices"}),
        )
    } else {
        emit(
            id,
            if failed { "fail" } else { "warn" },
            if failed {
                format!(
                    "{} element(s) may overflow the screen sideways",
                    issues.len()
                )
            } else {
                format!(
                    "Found {} potential horizontal scroll issue(s)",
                    issues.len()
                )
            },
            json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len(),"recommendation":if failed{"Use max-width: 100% on images, overflow-x: auto on tables, responsive iframes"}else{"Add max-width: 100% to images, wrap tables in overflow containers"}}),
        )
    };
    if let Some(layout) = c.trusted_mobile_layout()
        && let (Some(viewport), Some(document), Some(clipped)) = (
            layout["viewportWidth"].as_u64(),
            layout["documentWidth"].as_u64(),
            layout["clipped"].as_bool(),
        )
    {
        let overflow = document > viewport;
        let blocked = c
            .render_diagnostics
            .as_ref()
            .and_then(|d| d["mobileBlockedRequestCount"].as_u64())
            .is_some_and(|count| count > 0);
        if viewport > 0 && document >= viewport && !blocked && (!overflow || !clipped) {
            let mut details = std::mem::take(&mut result["details"]);
            details["staticStatus"] = std::mem::take(&mut result["status"]);
            details["renderedOverflow"] = json!(overflow);
            details["mobileLayout"] = json!({"viewportWidth":viewport,"documentWidth":document});
            result = if overflow {
                fail(
                    id,
                    "The rendered document scrolls horizontally in the measured mobile viewport",
                    details,
                )
            } else {
                pass(
                    id,
                    "No horizontal document overflow in the measured mobile viewport",
                    details,
                )
            };
        }
    }
    out.push(result);
}
fn interstitials(c: &Context, out: &mut Vec<Value>) {
    let id = "mobile-interstitials";
    let mut issues = Vec::new();
    let popup = [
        "popup",
        "modal",
        "overlay",
        "lightbox",
        "interstitial",
        "newsletter",
        "subscribe",
        "exit-intent",
        "welcome-mat",
        "splash",
    ];
    let acceptable = [
        "cookie",
        "consent",
        "gdpr",
        "privacy",
        "age-verification",
        "age-gate",
        "login",
        "auth",
    ];
    for e in c.select("[class],[id]") {
        let class = attr(e, "class").to_lowercase();
        let ident = attr(e, "id").to_lowercase();
        let combined = format!("{class} {ident}");
        if acceptable.iter().any(|p| combined.contains(p)) {
            continue;
        }
        if let Some(pattern) = popup.iter().find(|p| combined.contains(**p)) {
            let s = attr(e, "style");
            let full = s.contains("position: fixed")
                || s.contains("position:fixed")
                || class.contains("fixed")
                || class.contains("fullscreen")
                || class.contains("full-screen");
            let overlay =
                s.contains("z-index") || class.contains("overlay") || class.contains("backdrop");
            if full || overlay {
                issues.push(json!({"element":if !ident.is_empty(){format!("{}#{ident}",e.value().name())}else{format!("{}.{}",e.value().name(),class.split(' ').next().unwrap_or(""))},"type":"Popup/Modal overlay","evidence":pattern}))
            }
        }
    }
    for e in c.select("form") {
        let action = attr(e, "action").to_lowercase();
        let class = attr(e, "class").to_lowercase();
        let t = text(e).to_lowercase();
        let newsletter = ["subscribe", "newsletter", "mailchimp", "convertkit"]
            .iter()
            .any(|p| action.contains(p))
            || class.contains("subscribe")
            || class.contains("newsletter");
        if newsletter && closest(e, "[class*=modal],[class*=popup],[class*=overlay]").is_some() {
            issues.push(json!({"element":"Newsletter signup form","type":"Newsletter popup","evidence":"Form inside modal/overlay container"}))
        }
        if !find(e, "input[type=email]").is_empty()
            && ["subscribe", "sign up", "get updates"]
                .iter()
                .any(|s| t.contains(s))
        {
            let ps = parent(e).map(|p| attr(p, "style")).unwrap_or_default();
            if ps.contains("position: fixed") || ps.contains("z-index: 9") {
                issues.push(json!({"element":"Email signup form","type":"Fixed position opt-in","evidence":"Fixed position email signup may be intrusive"}))
            }
        }
    }
    for e in c.select("script") {
        let s = e.text().collect::<String>();
        if s.contains("exitIntent")
            || s.contains("exit-intent")
            || (s.contains("mouseout") && s.contains("document"))
        {
            issues.push(json!({"element":"script","type":"Exit-intent popup","evidence":"Exit-intent script detected"}))
        }
        if (s.contains("showModal") || s.contains("showPopup"))
            && ["DOMContentLoaded", "$(document).ready", "window.onload"]
                .iter()
                .any(|p| s.contains(p))
        {
            issues.push(json!({"element":"script","type":"On-load popup","evidence":"Script shows popup on page load"}))
        }
    }
    for e in c.select("[style*=\"position: fixed\"],[style*=\"position:fixed\"]") {
        let s = attr(e, "style");
        let class = attr(e, "class").to_lowercase();
        if ["nav", "header", "cookie", "consent"]
            .iter()
            .any(|p| class.contains(p))
        {
            continue;
        }
        let top = s.contains("top: 0") || s.contains("top:0") || !s.contains("bottom");
        if let Some(m) = re(r"(?i)height\s*:\s*(\d+)(vh|%|px)?").captures(&s) {
            let n = m[1].parse::<u64>().unwrap_or(0);
            let unit = m
                .get(2)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            if top && (unit == "vh" || unit == "%") && n > 50 {
                issues.push(json!({"element":e.value().name(),"type":"Full-screen fixed element","evidence":format!("Fixed element covers {n}{unit} of viewport")}))
            }
        }
    }
    for e in c.select("[class*=splash],[id*=splash]") {
        let s = attr(e, "style");
        if s.contains("position: fixed")
            || s.contains("position: absolute")
            || s.contains("z-index")
        {
            let ident = attr(e, "id");
            let class = attr(e, "class");
            issues.push(json!({"element":if ident.is_empty(){format!(".{}",class.split(' ').next().unwrap_or(""))}else{format!("#{ident}")},"type":"Splash screen","evidence":"Splash screen may delay content access"}))
        }
    }
    let critical = issues
        .iter()
        .filter(|v| {
            [
                "Exit-intent popup",
                "On-load popup",
                "Full-screen fixed element",
            ]
            .contains(&v["type"].as_str().unwrap())
        })
        .count();
    out.push(if issues.is_empty(){pass(id,"No intrusive interstitials detected",json!({"note":"Static analysis - JavaScript-triggered popups may not be detected"}))}else if critical>0{fail(id,format!("Found {} potentially intrusive interstitial(s)",issues.len()),json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len(),"criticalCount":critical,"recommendation":"Remove popups that cover main content on mobile. Use compact banners instead.","googleGuideline":"https://developers.google.com/search/docs/appearance/avoid-intrusive-interstitials"}))}else{warn(id,format!("Found {} potential interstitial issue(s)",issues.len()),json!({"issues":issues.iter().take(10).collect::<Vec<_>>(),"totalIssues":issues.len(),"recommendation":"Review detected popups to ensure they don't cover main content on mobile"}))});
}
fn mobile_parity(c: &Context, out: &mut Vec<Value>) {
    let Some((desktop, mobile)) = c.rendered_html.as_ref().zip(c.mobile_html.as_ref()) else {
        let reason = if c.rendered_html.is_some() {
            "could-not-verify"
        } else {
            ""
        };
        let diagnostics = c.render_diagnostics.as_ref().unwrap_or(&Value::Null);
        let message = match diagnostics["mobileCaptureState"].as_str() {
            Some("ineligible") => "Mobile parity not measured - no usable desktop HTML",
            Some("budget") => "Mobile parity not measured - mobile attempt budget reached",
            Some("deadline") => "Mobile parity not measured - crawl deadline reached",
            _ if diagnostics["mobileRenderError"] == crate::browser::MOBILE_VERSION_ERROR => {
                crate::browser::MOBILE_VERSION_ERROR
            }
            _ if diagnostics["mobileRenderError"].is_string() => {
                "Mobile parity not measured - mobile capture failed"
            }
            _ => {
                "Mobile parity not measured - run with --cwv --mobile to render desktop and mobile and compare them"
            }
        };
        for key in ["content", "title", "canonical", "structured-data", "links"] {
            out.push(nm(
                &format!("mobile-parity-{key}"),
                message,
                Value::Null,
                reason,
            ));
        }
        return;
    };
    let desktop = Context::from_html(c.url.as_str(), desktop);
    let mobile = Context::from_html(c.url.as_str(), mobile);
    let words = |page: &Context| page.main_text().unicode_words().count();
    let dw = words(&desktop);
    let mw = words(&mobile);
    let ratio = if dw > 0 { mw as f64 / dw as f64 } else { 1.0 };
    let mut d = json!({"desktopWords":dw,"mobileWords":mw,"ratio":js_number((ratio*100.0).round()/100.0),"missingWords":dw.saturating_sub(mw)});
    let id = "mobile-parity-content";
    out.push(if dw<100{nm(id,"Too little content to assess parity",d,"not-applicable")}else if ratio<0.5{d["impact"]=json!("Under mobile-first indexing, the thinner mobile page is what gets indexed and ranked. Content hidden from mobile is effectively invisible to search.");fail(id,format!("Mobile shows {mw} words vs {dw} on desktop ({}%) - Google indexes the mobile version",(ratio*100.0).round()),d)}else if ratio<0.8{warn(id,format!("Mobile shows {}% of the desktop content ({mw} vs {dw} words)",(ratio*100.0).round()),d)}else{pass(id,format!("Mobile and desktop content are in parity ({mw} vs {dw} words)"),d)});
    let dt = norm_ws(&desktop.document_title().unwrap_or_default());
    let mt = norm_ws(&mobile.document_title().unwrap_or_default());
    let dd = desktop
        .attr("meta[name=description]", "content")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let md = mobile
        .attr("meta[name=description]", "content")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let d = json!({"titleMatches":dt==mt,"descMatches":dd==md,"desktopTitle":dt,"mobileTitle":mt,"desktopDescription":dd,"mobileDescription":md});
    out.push(if dt != mt {
        fail(
            "mobile-parity-title",
            format!(
                "Title differs between mobile and desktop - mobile: \"{mt}\" vs desktop: \"{dt}\""
            ),
            d,
        )
    } else if dd != md {
        warn(
            "mobile-parity-title",
            "Meta description differs between mobile and desktop renders",
            d,
        )
    } else {
        pass(
            "mobile-parity-title",
            "Title and description match on mobile and desktop",
            d,
        )
    });
    let dc = desktop
        .attr("link[rel=canonical]", "href")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let mc = mobile
        .attr("link[rel=canonical]", "href")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let mut d = json!({"desktopCanonical":dc,"mobileCanonical":mc});
    out.push(if dc!=mc{d["impact"]=json!("Google uses the mobile canonical. A mismatch can point indexing at the wrong URL or undo a deliberate canonical.");fail("mobile-parity-canonical",format!("Canonical differs - mobile: \"{}\" vs desktop: \"{}\"",if mc.is_empty(){"(none)"}else{&mc},if dc.is_empty(){"(none)"}else{&dc}),d)}else{pass("mobile-parity-canonical","Canonical URL matches on mobile and desktop",d)});
    let db = desktop.count("script[type=\"application/ld+json\"]");
    let mb = mobile.count("script[type=\"application/ld+json\"]");
    let mut d = json!({"desktopBlocks":db,"mobileBlocks":mb});
    out.push(if db>0&&mb<db{d["impact"]=json!("Structured data missing from the mobile render will not produce rich results, regardless of what desktop carries.");fail("mobile-parity-structured-data",format!("Mobile has {mb} JSON-LD block(s) vs {db} on desktop - rich results are built from the mobile page"),d)}else if db==0&&mb==0{pass("mobile-parity-structured-data","No structured data on either render",d)}else{pass("mobile-parity-structured-data",format!("Structured data present on mobile ({mb} block(s)) matches desktop"),d)});
    let count = |c: &Context| {
        c.select("a[href]")
            .iter()
            .filter(|e| {
                e.value().attr("href").is_some_and(|h| {
                    !h.is_empty() && !h.starts_with('#') && !h.starts_with("javascript:")
                })
            })
            .count()
    };
    let dl = count(&desktop);
    let ml = count(&mobile);
    let ratio = if dl > 0 { ml as f64 / dl as f64 } else { 1.0 };
    let mut d = json!({"desktopLinks":dl,"mobileLinks":ml,"ratio":js_number((ratio*100.0).round()/100.0),"missingLinks":dl.saturating_sub(ml)});
    out.push(if dl<10{nm("mobile-parity-links","Too few links to assess parity",d,"not-applicable")}else if ratio<0.5{d["recommendation"]=json!("Ensure navigation and in-content links render on mobile - hiding them behind a collapsed menu is fine, but they must be in the DOM.");warn("mobile-parity-links",format!("Mobile exposes {ml} links vs {dl} on desktop ({}%)",(ratio*100.0).round()),d)}else{pass("mobile-parity-links",format!("Mobile and desktop expose a comparable number of links ({ml} vs {dl})"),d)});
}

#[cfg(test)]
mod hreflang_measurement_tests {
    use super::*;

    fn by_id<'a>(rows: &'a [Value], id: &str) -> &'a Value {
        rows.iter().find(|row| row["ruleId"] == id).unwrap()
    }

    #[test]
    fn hreflang_requires_peer_and_comparison_evidence() {
        let mut context = Context::from_html(
            "https://example.test/en",
            concat!(
                "<link rel=alternate hreflang=en href='https://example.test/en'>",
                "<link rel=alternate hreflang=fr href='https://example.test/fr'>"
            ),
        );
        let mut rows = Vec::new();
        internationalization(&context, &mut rows);
        for id in [
            "i18n-hreflang-return-links",
            "i18n-hreflang-to-non-canonical",
            "i18n-hreflang-to-redirect",
            "i18n-hreflang-lang-mismatch",
        ] {
            assert_eq!(by_id(&rows, id)["reason"], "could-not-verify", "{id}");
        }
        assert_eq!(by_id(&rows, "i18n-hreflang")["status"], "pass");
        assert_eq!(
            by_id(&rows, "i18n-hreflang-return-links")["details"]["unavailableReturnUrls"],
            json!(["https://example.test/fr"])
        );
        context.site_pages = std::sync::Arc::new(vec![json!({
            "url":"https://example.test/fr","statusCode":200,
            "html":"<title>Observé</title>",
            "headers":{"link":"<https://example.test/en>; rel=alternate; hreflang=en"}
        })]);
        rows.clear();
        internationalization(&context, &mut rows);
        assert_eq!(
            by_id(&rows, "i18n-hreflang-return-links")["reason"],
            "could-not-verify"
        );
        assert_eq!(by_id(&rows, "i18n-hreflang-to-redirect")["status"], "pass");
    }

    #[test]
    fn hreflang_canonical_uses_declared_target_and_valid_self_reference() {
        let mut context = Context::from_html(
            "https://example.test/en",
            "<link rel=alternate hreflang=en href='https://example.test/en'>",
        );
        context
            .headers
            .insert("link".into(), "</en>; rel=canonical".into());
        let result = hreflang_canonical(&context, &annotations(&context), false);
        assert_eq!(result["status"], "pass");
        assert_eq!(result["details"]["canonicalUrl"], "https://example.test/en");
        let wrong_language = vec![("zz".into(), "https://example.test/en".into())];
        assert_eq!(
            hreflang_canonical(&context, &wrong_language, false)["reason"],
            "could-not-verify"
        );
        let absent_self = vec![("fr".into(), "https://example.test/fr".into())];
        assert_eq!(
            hreflang_canonical(&context, &absent_self, false)["reason"],
            "could-not-verify"
        );
        context
            .headers
            .insert("link".into(), "</another>; rel=canonical".into());
        assert_eq!(
            hreflang_canonical(&context, &annotations(&context), false)["status"],
            "warn"
        );
    }
}
