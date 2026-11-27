use super::*;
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
fn links_matching(ctx: &Context, file: &str, key: &str, about: bool) -> Vec<Value> {
    let pats = constants(file, key);
    let mut found = vec![];
    for e in ctx.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let t = text(e);
        if about && !internal_about_destination(ctx, href) {
            continue;
        }
        let combined = if about {
            t.clone()
        } else {
            format!(
                "{} {} {}",
                t,
                e.value().attr("aria-label").unwrap_or(""),
                e.value().attr("title").unwrap_or("")
            )
        };
        if first_match(&pats["linkText"], &combined).is_some()
            || first_match(&pats["urlPaths"], href).is_some()
            || strings(&pats["urls"])
                .iter()
                .any(|p| href.to_lowercase().contains(p))
        {
            found.push(json!({"href":href,"text":if t.is_empty()&&about{"About".to_owned()}else{truncate(&t,50)},"location":location(e,about)}))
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
    let mut about = links_matching(ctx, "eeat/about-page.ts", "ABOUT_PATTERNS", true);
    if about.is_empty() {
        for e in ctx.select("nav a,header a,[role=navigation] a") {
            let href = e.value().attr("href").unwrap_or("");
            let t = text(e);
            if internal_about_destination(ctx, href)
                && (t.to_lowercase().contains("about") || href.to_lowercase().contains("/about"))
            {
                about.push(json!({"href":href,"text":t,"location":"navigation"}))
            }
        }
    }
    let nav = about
        .iter()
        .any(|v| v["location"] == "navigation" || v["location"] == "header");
    let mut out = vec![if about.is_empty() {
        warn(
            "eeat-about-page",
            "No about page link found - important for trust and E-E-A-T",
            json!({"hasAboutPage":false,"recommendation":"Add an \"About\" or \"About Us\" page explaining who you are and link to it from your navigation"}),
        )
    } else {
        pass(
            "eeat-about-page",
            format!(
                "About page link found{}",
                if nav { " in navigation" } else { "" }
            ),
            json!({"hasAboutPage":true,"inNavigation":nav,"links":about.into_iter().take(3).collect::<Vec<_>>()}),
        )
    }];
    let privacy = links_matching(ctx, "eeat/privacy-policy.ts", "PRIVACY_PATTERNS", false);
    let footer = privacy.iter().any(|v| v["location"] == "footer");
    out.push(if privacy.is_empty(){warn("eeat-privacy-policy","No privacy policy link found - important for trust and legal compliance",json!({"hasPrivacyPolicy":false,"recommendation":"Add a link to your privacy policy in the footer of every page"}))}else{let schema=ctx.select("script[type='application/ld+json']").iter().any(|e|re("(?i)privacyPolicy|privacy.?policy").is_match(&e.inner_html()));pass("eeat-privacy-policy",format!("Privacy policy link found{} ({} link{})",if footer{" in footer"}else{""},privacy.len(),if privacy.len()>1{"s"}else{""}),json!({"hasPrivacyPolicy":true,"inFooter":footer,"hasSchemaMarkup":schema,"links":privacy.into_iter().take(3).collect::<Vec<_>>()}))});
    let tos = links_matching(ctx, "eeat/terms-of-service.ts", "TOS_PATTERNS", false);
    let footer = tos.iter().any(|v| v["location"] == "footer");
    out.push(if !tos.is_empty(){pass("eeat-terms-of-service",format!("Terms of service link found{} ({} link{})",if footer{" in footer"}else{""},tos.len(),if tos.len()>1{"s"}else{""}),json!({"hasTermsOfService":true,"inFooter":footer,"links":tos.into_iter().take(3).collect::<Vec<_>>()}))}else if let Some(kind)=site_type(ctx){warn("eeat-terms-of-service","No terms of service link found - recommended for this site type",json!({"hasTermsOfService":false,"siteType":kind,"recommendation":"Add a link to your terms of service in the footer of every page"}))}else{pass("eeat-terms-of-service","No terms of service link found (may not be required for this site type)",json!({"hasTermsOfService":false}))});
    out.push(contact(ctx));
    let kind = page_type(ctx);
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
    out.push(affiliate(ctx));
    out.push(editorial(ctx));
    out.push(physical(ctx));
    out.push(trust(ctx));
    let ymyl = detect_ymyl(ctx);
    out.push(if !ymyl["isYMYL"].as_bool().unwrap(){pass("eeat-ymyl-detection","No YMYL content detected",json!({"isYMYL":false,"categories":[],"confidence":"none"}))}else{pass("eeat-ymyl-detection",format!("YMYL content detected: {} ({} confidence)",strings(&ymyl["categories"]).join(", "),ymyl["confidence"].as_str().unwrap()),json!({"isYMYL":true,"categories":ymyl["categories"],"confidence":ymyl["confidence"],"categoryDetails":ymyl["details"],"recommendation":"YMYL content requires strong E-E-A-T signals: author credentials, citations, disclaimers"}))});
    out.push(disclaimers(ctx, &ymyl));
    let local = !by_type(
        &items(ctx),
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
        .filter(|s| ctx.count(&format!("meta[name=\"{s}\" i]")) > 0)
        .collect();
    out.push(if !local{pass("eeat-geo-meta","No local-business schema, so geo meta tags are not required",json!({"local":false,"present":present}))}else if !present.is_empty(){pass("eeat-geo-meta",format!("Geo meta present: {}",present.join(", ")),json!({"local":true,"present":present}))}else{warn("eeat-geo-meta","Local-business schema is present and no geo meta tag was found",json!({"local":true,"present":[],"recommendation":"Add meta tags for geo.region, geo.placename, or geo.position on pages that describe a place."}))});
    out.push(nap(ctx));
    out.push(cookie(ctx));
    out
}
fn page_type(ctx: &Context) -> &'static str {
    let entities = items(ctx);
    if !by_type(
        &entities,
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
        || ctx.count("meta[property='og:type'][content='article']") > 0
    {
        "article"
    } else if !by_type(&entities, &["Product"]).is_empty() {
        "product"
    } else if !by_type(&entities, &["HowTo"]).is_empty() {
        "guide"
    } else if !by_type(&entities, &["FAQPage", "QAPage"]).is_empty() {
        "faq"
    } else if ctx.count("article, [rel=author], .byline, .author-bio, meta[name=author]") > 0 {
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
    if ctx.count("[class*=cart],[class*=checkout],[class*=add-to-cart],[class*=buy-now],[class*=product-price],form[action*=checkout]")>0||ctx.select("button").iter().any(|e|text(*e).contains("Add to Cart")||text(*e).contains("Buy Now")){Some("e-commerce")}else if ctx.count("form[action*=login],form[action*=signup],form[action*=register],[class*=login],[class*=signup],[class*=register]")>0||ctx.select("button,a").iter().any(|e|["Sign Up","Log In","Create Account"].iter().any(|s|text(*e).contains(s))){Some("SaaS/membership")}else if ctx.count("[class*=comment],[class*=review],form[action*=comment],textarea[name*=comment],[class*=user-content]")>0{Some("user-generated content")}else{None}
}
fn contact(ctx: &Context) -> Value {
    let links = links_matching(ctx, "eeat/contact-page.ts", "CONTACT_PATTERNS", false);
    let mut methods = vec![];
    let body = ctx.body_text();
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
        if ctx.count(selector) > 0 {
            methods.push(kind.to_owned())
        } else if re(pattern).is_match(&body) {
            methods.push(format!("{kind} (visible)"))
        }
    }
    for(kind,s)in [("contact form","form[action*=contact],form[id*=contact],form[class*=contact],form:has(textarea)"),("address (structured)","[itemtype*=PostalAddress],[itemprop=address]"),("live chat","[class*=chat],[id*=chat],[class*=intercom],[class*=zendesk],[class*=crisp],[class*=drift]")]{if ctx.count(s)>0{methods.push(kind.to_owned())}}
    if ctx
        .select("script[type='application/ld+json']")
        .iter()
        .any(|e| re("(?i)ContactPoint").is_match(&e.inner_html()))
    {
        methods.push("Schema.org ContactPoint".to_owned())
    }
    let has = !links.is_empty();
    let n = methods.len();
    let d = json!({"hasContactPage":has,"contactMethods":methods,"links":links.into_iter().take(3).collect::<Vec<_>>()});
    if has && n >= 2 {
        pass(
            "eeat-contact-page",
            format!("Contact page found with {n} contact methods"),
            d,
        )
    } else if has || n >= 2 {
        pass(
            "eeat-contact-page",
            if has {
                format!(
                    "Contact page found{}",
                    if n > 0 {
                        format!(
                            " ({n} contact method{} visible)",
                            if n > 1 { "s" } else { "" }
                        )
                    } else {
                        String::new()
                    }
                )
            } else {
                format!("{n} contact methods found on page")
            },
            d,
        )
    } else if n == 1 {
        warn(
            "eeat-contact-page",
            format!(
                "Only 1 contact method found ({}) - add more for better trust signals",
                methods[0]
            ),
            json!({"hasContactPage":false,"contactMethods":methods,"recommendation":"Add a contact page with multiple ways to reach you: email, phone, form, and/or physical address"}),
        )
    } else {
        warn(
            "eeat-contact-page",
            "No contact page or contact methods found - important for trust",
            json!({"hasContactPage":false,"contactMethods":[],"recommendation":"Add a contact page with multiple ways to reach you: email, phone, contact form, and physical address"}),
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
    for v in json_scripts(ctx).into_iter().flatten() {
        shallow_walk(&v, &mut |v| {
            if let Some(s) = v["author"].as_str().or(v["author"]["name"].as_str()) {
                schema = Some(s.to_owned())
            }
        })
    }
    if let Some(s) = schema {
        signals.push(format!("Schema.org author: \"{s}\""))
    }
    if ctx.count("a[rel=author]") > 0 {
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
            "No author byline found",
            json!({"signals":[],"recommendation":"Add author attribution using Schema.org Person markup, meta author tag, or visible byline","impact":"Missing author info can negatively impact E-E-A-T signals, especially for YMYL content"}),
        )
    } else {
        pass(
            "eeat-author-byline",
            format!(
                "Author byline found ({} signal{})",
                signals.len(),
                if signals.len() > 1 { "s" } else { "" }
            ),
            json!({"signals":signals,"impact":"A named author is one of the clearest E-E-A-T signals a page can give"}),
        )
    }
}
fn expertise(ctx: &Context) -> Value {
    let selectors = [
        ".author",
        ".byline",
        ".post-author",
        ".article-author",
        ".author-bio",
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
        if let Some(e) = ctx.select(s).first() {
            let t = text(*e);
            if length(&t) > 10 {
                author_text = t.clone();
                if length(&t) > 100 {
                    bio = t.clone();
                    signals.push(format!("Author bio found ({} chars)", length(&t)))
                }
                if !select_in(*e, "a[href*=author],a[href*=team],a[href*=about]").is_empty() {
                    has_link = true;
                    signals.push("Author page link found".to_owned())
                }
                break;
            }
        }
    }
    for v in json_scripts(ctx).into_iter().flatten() {
        shallow_walk(&v, &mut |v| {
            let a = &v["author"];
            if !a.is_object() {
                return;
            }
            if let Some(s) = a["description"].as_str().filter(|s| length(s) > 50) {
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
    for e in ctx.select("a[href]") {
        if inside(e, "[class*=author],[class*=bio],.byline") {
            if let Some(o) = pats.as_object() {
                for (k, p) in o {
                    if rx(p).is_match(e.value().attr("href").unwrap_or("")) && !social.contains(k) {
                        social.push(k.clone())
                    }
                }
            }
        }
    }
    if !social.is_empty() {
        signals.push(format!("Social profiles: {}", social.join(", ")))
    }
    let expertise = !credentials.is_empty() || length(&bio) > 100 || social.len() >= 2;
    let n = signals.len();
    let mut d = json!({"signals":signals,"credentials":credentials,"socialLinks":social,"hasAuthorBio":length(&bio)>100,"hasAuthorLink":has_link});
    if !check.is_empty() {
        d["credentialEvidence"] = json!(truncate(check, 300));
    }
    if credentials.is_empty()
        && !signals
            .iter()
            .any(|signal| signal.starts_with("Schema.org jobTitle:"))
    {
        d["manualReview"] = json!("Verify the author's expertise for this subject. The page does not provide clear credentials or a professional role.");
        not_measured(
            "eeat-author-expertise",
            "Author expertise needs manual review",
            d,
            "manual-review",
        )
    } else if n >= 3 || (expertise && n >= 2) {
        pass(
            "eeat-author-expertise",
            format!("Strong author expertise signals found ({n} indicators)"),
            d,
        )
    } else {
        d["recommendation"] = json!(
            "Consider adding more expertise indicators: credentials, detailed bio, social profiles"
        );
        pass(
            "eeat-author-expertise",
            format!(
                "Author expertise signals found ({n} indicator{})",
                if n > 1 { "s" } else { "" }
            ),
            d,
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
    let patterns = constants("eeat/citations.ts", "AUTHORITATIVE_DOMAINS");
    let mut found = vec![];
    let mut sources = vec![];
    let mut external = 0;
    for e in ctx.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let Ok(u) = ctx.document_url().join(href) else {
            continue;
        };
        if crate::context::validate_url(u.as_str()).is_err() {
            continue;
        }
        let domain = u.host_str().unwrap_or("");
        if Some(domain) != ctx.url.host_str() {
            external += 1
        }
        if inside(
            e,
            "nav,header,footer,aside,[role=navigation],[role=banner],[role=contentinfo]",
        ) || site_of(domain) == site_of(ctx.url.host_str().unwrap_or(""))
        {
            continue;
        }
        if sources.len() < 8 {
            sources.push(json!({"url":u.as_str(),"label":truncate(&text(e),120)}));
        }
        if let Some(obj) = patterns.as_object() {
            if let Some((kind, _)) = obj.iter().find(|(_, p)| first_match(p, domain).is_some()) {
                found.push(json!({"href":truncate(href,100),"domain":domain,"type":kind,"hasNofollow":e.value().attr("rel").unwrap_or("").contains("nofollow")}));
            }
        }
    }
    let markup = strings(&constants("eeat/citations.ts", "CITATION_SELECTORS"))
        .iter()
        .any(|s| ctx.count(s) > 0);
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
    let mut d = json!({"citationCount":n,"hasCitationMarkup":markup,"hasReferencesSection":refs,"sources":sources,
        "manualReview":"Verify that the linked sources substantiate the relevant claims. The link and domain alone cannot establish source quality."});
    if n > 0 {
        d["citationsByType"] = by;
        d["citations"] = json!(found.iter().take(5).collect::<Vec<_>>());
        if n >= 3 {
            d["nofollowedCount"] = json!(nofollow);
            if nofollow > 0 {
                d["recommendation"] =
                    json!("Consider removing nofollow from citations to authoritative sources")
            }
            pass(
                "eeat-citations",
                format!("Strong citation profile: {n} authoritative sources cited"),
                d,
            )
        } else {
            d["recommendation"]=json!("Consider adding more citations to authoritative sources (.gov, .edu, research papers)");
            pass(
                "eeat-citations",
                format!(
                    "{n} authoritative source{} cited",
                    if n > 1 { "s" } else { "" }
                ),
                d,
            )
        }
    } else if external > 0 {
        d["externalLinkCount"] = json!(external);
        d["recommendation"]=json!("Consider linking to authoritative sources like .gov, .edu, or peer-reviewed publications");
        not_measured(
            "eeat-citations",
            format!(
                "{external} external links found, but none to recognized authoritative sources"
            ),
            d,
            "manual-review",
        )
    } else {
        d["recommendation"] = json!(
            "For content making claims, consider citing authoritative sources to build credibility"
        );
        not_measured(
            "eeat-citations",
            "No supporting sources found. Review which claims need citations.",
            d,
            "manual-review",
        )
    }
}
fn content_dates(ctx: &Context) -> Value {
    let mut signals = vec![];
    for v in json_scripts(ctx).into_iter().flatten() {
        shallow_walk(&v, &mut |v| {
            for key in ["datePublished", "dateModified"] {
                if let Some(s) = v[key].as_str() {
                    signals.push(json!({"type":format!("Schema.org {key}"),"value":s}))
                }
            }
        })
    }
    for e in ctx.select("time[datetime]") {
        if inside(e, "nav,footer,aside,[role=navigation],[role=contentinfo]") {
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
fn affiliate(ctx: &Context) -> Value {
    let pats = constants("eeat/affiliate-disclosure.ts", "AFFILIATE_PATTERNS");
    let dp = constants("eeat/affiliate-disclosure.ts", "DISCLOSURE_PATTERNS");
    let locations = strings(&constants(
        "eeat/affiliate-disclosure.ts",
        "DISCLOSURE_LOCATIONS",
    ));
    let mut links = vec![];
    for e in ctx.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let kind = if first_match(&pats["urlParams"], href).is_some() {
            Some("url-param")
        } else if first_match(&pats["networks"], href).is_some() {
            Some("network")
        } else {
            None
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
    let body = ctx.body_text();
    if disclosures.is_empty() {
        if let Some(m) = first_match(&dp["explicit"], &body) {
            disclosures.push(json!({"location":"body","text":truncate(&m,80)}))
        }
    }
    let ftc = first_match(&dp["ftcCompliant"], &body).is_some();
    let page = ctx
        .select("a[href*=disclosure],a[href*=affiliate],a[href*=sponsored]")
        .iter()
        .any(|e| {
            let t = text(*e).to_lowercase();
            t.contains("disclosure") || t.contains("affiliate")
        });
    let has = !disclosures.is_empty() || page;
    let n = links.len();
    if n == 0 {
        if has {
            pass(
                "eeat-affiliate-disclosure",
                "Disclosure found (no affiliate links detected on this page)",
                json!({"hasAffiliateLinks":false,"hasDisclosure":true,"disclosures":disclosures.iter().take(3).collect::<Vec<_>>()}),
            )
        } else {
            pass(
                "eeat-affiliate-disclosure",
                "No affiliate or sponsored content detected",
                json!({"hasAffiliateLinks":false,"hasDisclosure":false}),
            )
        }
    } else if has {
        let prominent = disclosures
            .iter()
            .any(|v| v["location"] != "body" && v["location"] != "aside");
        let mut d = json!({"hasAffiliateLinks":true,"affiliateLinkCount":n,"hasDisclosure":true,"hasFtcMention":ftc,"hasDisclosurePage":page,"isProminentDisclosure":prominent,"disclosures":disclosures.iter().take(3).collect::<Vec<_>>(),"affiliateLinks":links.iter().take(5).collect::<Vec<_>>()});
        if !prominent {
            d["recommendation"] =
                json!("Consider making disclosure more prominent (near top of content)")
        }
        pass(
            "eeat-affiliate-disclosure",
            format!(
                "Affiliate disclosure found{}",
                if ftc { " (FTC compliant language)" } else { "" }
            ),
            d,
        )
    } else {
        warn(
            "eeat-affiliate-disclosure",
            format!(
                "{n} affiliate link{} found without disclosure - FTC requires clear disclosure",
                if n > 1 { "s" } else { "" }
            ),
            json!({"hasAffiliateLinks":true,"affiliateLinkCount":n,"hasDisclosure":false,"affiliateLinks":links.iter().take(5).collect::<Vec<_>>(),"recommendation":"Add a clear affiliate disclosure near the top of content. Example: \"This post contains affiliate links. We may earn a commission at no extra cost to you.\""}),
        )
    }
}
fn editorial(ctx: &Context) -> Value {
    let pats = constants("eeat/editorial-policy.ts", "EDITORIAL_PATTERNS");
    let mut links = vec![];
    for e in ctx.select("a[href]") {
        let t = text(e);
        let href = e.value().attr("href").unwrap_or("");
        if first_match(&pats["linkText"], &t).is_some()
            || first_match(&pats["urlPaths"], href).is_some()
        {
            links.push(json!({"href":href,"text":if t.is_empty(){"Editorial Policy".to_owned()}else{truncate(&t,50)}}))
        }
    }
    let mut signals = vec![];
    let body = ctx.body_text();
    if let Some(p) = constants("eeat/editorial-policy.ts", "EDITORIAL_SIGNALS").as_object() {
        for (k, v) in p {
            if first_match(v, &body).is_some() {
                signals.push(k.clone())
            }
        }
    }
    let mut schema = false;
    for v in json_scripts(ctx).into_iter().flatten() {
        shallow_walk(&v, &mut |v| {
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
    let content =
        ctx.count("article,.post,.blog-post,[class*=article],[class*=blog],[class*=news]") > 0;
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
            json!({"hasEditorialPolicy":true,"links":links.iter().take(3).collect::<Vec<_>>(),"signals":signals}),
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
            "No editorial policy found - recommended for content-focused sites",
            json!({"hasEditorialPolicy":false,"signals":[],"isContentSite":true,"recommendation":"Add an editorial policy page explaining your content creation, review, and correction processes"}),
        )
    } else {
        pass(
            "eeat-editorial-policy",
            "No editorial policy (may not be applicable for this site type)",
            json!({"hasEditorialPolicy":false,"signals":[],"isContentSite":false}),
        )
    }
}
fn physical(ctx: &Context) -> Value {
    let mut addresses = vec![];
    for v in json_scripts(ctx).into_iter().flatten() {
        shallow_walk(&v, &mut |v| {
            if v["@type"].as_str().is_some_and(|s| {
                ["PostalAddress", "Place", "LocalBusiness", "Organization"]
                    .iter()
                    .any(|k| s.contains(k))
            }) {
                let parts: Vec<_> = [
                    "streetAddress",
                    "addressLocality",
                    "addressRegion",
                    "postalCode",
                    "addressCountry",
                ]
                .iter()
                .filter_map(|k| v["address"][*k].as_str().map(str::trim))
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
    for s in strings(&constants("eeat/physical-address.ts", "ADDRESS_SELECTORS")) {
        for e in ctx.select(&s) {
            let t = text(e);
            if length(&t) > 10 && length(&t) < 200 {
                if let Some(config) = pats.as_object() {
                    if let Some(m) = config
                        .values()
                        .find_map(|p| rx(p).find(&t).map(|m| m.as_str().to_owned()))
                    {
                        addresses
                            .push(json!({"source":format!("HTML ({s})"),"value":truncate(&m,100)}));
                    }
                }
            }
        }
    }
    let footer = ctx
        .select("footer,[role=contentinfo],.footer")
        .iter()
        .map(|e| text(*e))
        .collect::<String>();
    if addresses.is_empty() {
        if let Some(pats) = pats.as_object() {
            if let Some(m) = pats
                .values()
                .find_map(|p| rx(p).find(&footer).map(|m| m.as_str().to_owned()))
            {
                addresses.push(json!({"source":"Footer","value":truncate(&m,100)}))
            }
        }
    }
    let maps = ctx.count("iframe[src*='google.com/maps'],iframe[src*='maps.google']") > 0;
    if maps {
        addresses.push(json!({"source":"Google Maps embed","value":"Map embedded on page"}))
    }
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
    if !addresses.is_empty(){let schema=addresses.iter().any(|v|v["source"]=="Schema.org");pass("eeat-physical-address",format!("Physical address found{}",if schema{" with structured data"}else{""}),json!({"hasAddress":true,"hasSchemaMarkup":schema,"hasGoogleMaps":maps,"addresses":addresses.iter().take(3).collect::<Vec<_>>()}))}else if ctx.count("[class*=cart],[class*=shop],[class*=store],[class*=product],form[action*=checkout],[class*=booking],[class*=appointment]")>0||ctx.select("script[type='application/ld+json']").iter().any(|e|re("(?i)LocalBusiness|Store|Restaurant|Hotel|MedicalBusiness").is_match(&e.inner_html())){warn("eeat-physical-address","No physical address found - important for business trust signals",json!({"hasAddress":false,"isBusinessSite":true,"recommendation":"Add your business address using Schema.org PostalAddress and display it visibly on the page"}))}else{pass("eeat-physical-address","No physical address found (may not be required for this site type)",json!({"hasAddress":false,"isBusinessSite":false,"recommendation":"Consider adding a physical address if you operate a business to build trust"}))}
}
fn trust(ctx: &Context) -> Value {
    let mut found: Vec<(String, String)> = vec![];
    let body = ctx.body_text();
    if let Some(config) = constants("eeat/trust-signals.ts", "TRUST_BADGES").as_object() {
        for (kind, p) in config {
            if let Some(m) = first_match(&p["patterns"], &body) {
                found.push((kind.clone(), format!("Text: \"{}\"", truncate(&m, 50))));
            } else if let Some(s) = strings(&p["selectors"]).iter().find(|s| ctx.count(s) > 0) {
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
    if !found.iter().any(|(k, _)| k == "media") {
        if let Some(m)=re(r"(?i)(\d{1,3}(,\d{3})*|\d+[kKmM]?)\+?\s*(customers?|users?|clients?|subscribers?|downloads?|reviews?)").find(&body){found.push(("social-proof".to_owned(),format!("Text: \"{}\"",truncate(m.as_str(),50))))}
    }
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
    if n >= 3 {
        pass(
            "eeat-trust-signals",
            format!("Strong trust signals: {n} types of social proof found"),
            d,
        )
    } else if n == 2 {
        d["recommendation"] =
            json!("Consider adding more trust signals: reviews, certifications, media mentions");
        pass(
            "eeat-trust-signals",
            format!("Trust signals found: {}", types.join(", ")),
            d,
        )
    } else if n == 1 {
        d["recommendation"]=json!("Add more types of trust signals: customer reviews, certifications, security badges, media mentions");
        pass(
            "eeat-trust-signals",
            format!("Trust signal found: {}", types[0]),
            d,
        )
    } else {
        d["recommendation"]=json!("Add trust signals: customer reviews/testimonials, certifications, security badges, media mentions, or client logos");
        pass(
            "eeat-trust-signals",
            "No trust signals detected (may not be required for this site type)",
            d,
        )
    }
}
fn detect_ymyl(ctx: &Context) -> Value {
    let main = ctx.text("main,article,[role=main],.content,.post-content,.entry-content");
    let body = if main.is_empty() {
        ctx.body_text()
    } else {
        main
    };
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
    let mut maximum = 0;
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
            maximum = maximum.max(matches);
            details[k] = json!({"matches":matches,"threshold":threshold});
            if matches >= threshold {
                cats.push(p["name"].as_str().unwrap_or("").to_owned())
            }
        }
    }
    let confidence = if cats.len() >= 2 || maximum >= 15 {
        "high"
    } else if cats.len() == 1 && maximum >= 8 {
        "medium"
    } else if cats.len() == 1 {
        "low"
    } else {
        "none"
    };
    json!({"isYMYL":!cats.is_empty(),"categories":cats,"confidence":confidence,"details":details})
}
fn disclaimers(ctx: &Context, ymyl: &Value) -> Value {
    let pats = constants("eeat/disclaimers.ts", "DISCLAIMER_PATTERNS");
    let sels = strings(&constants("eeat/disclaimers.ts", "DISCLAIMER_SELECTORS"));
    let mut area = String::new();
    for s in &sels {
        for e in ctx.select(s) {
            area.push(' ');
            area.push_str(&text(e))
        }
    }
    let body = ctx.body_text();
    let t = if area.is_empty() { &body } else { &area };
    let cats = strings(&ymyl["categories"]);
    let mut found = vec![];
    let mut required = 0;
    for category in &cats {
        let key = match category.as_str() {
            "Health & Medical" => "medical",
            "Financial" => "financial",
            "Legal" => "legal",
            _ => continue,
        };
        required += 1;
        if let Some(m) = first_match(&pats[key], t) {
            found.push(json!({"type":key,"text":truncate(&m,100)}))
        }
    }
    if let Some(m) = first_match(&pats["general"], t) {
        found.push(json!({"type":"general","text":truncate(&m,100)}))
    }
    let section = sels.iter().any(|s| ctx.count(s) > 0);
    let is = ymyl["isYMYL"] == true;
    let mut d = json!({"isYMYL":is,"disclaimers":found});
    if !is {
        return if found.is_empty() {
            pass(
                "eeat-disclaimers",
                "Non-YMYL content - disclaimers not required",
                d,
            )
        } else {
            d["hasDisclaimerSection"] = json!(section);
            pass(
                "eeat-disclaimers",
                "Disclaimer found (not required for non-YMYL content)",
                d,
            )
        };
    }
    d["ymylCategories"] = json!(cats);
    if !found.is_empty() {
        d["hasDisclaimerSection"] = json!(section);
        let categories = found.iter().filter(|v| v["type"] != "general").count();
        if categories >= required {
            pass(
                "eeat-disclaimers",
                format!(
                    "Appropriate disclaimers found for YMYL content ({})",
                    cats.join(", ")
                ),
                d,
            )
        } else {
            d["recommendation"] = json!(format!(
                "Consider adding specific disclaimers for {} content",
                cats.join(", ")
            ));
            pass(
                "eeat-disclaimers",
                format!(
                    "Disclaimer found, but may need category-specific disclaimer for {} content",
                    cats.join(", ")
                ),
                d,
            )
        }
    } else {
        d["confidence"] = ymyl["confidence"].clone();
        let mut rec = vec![];
        for c in &cats {
            match c.as_str(){"Health & Medical"=>rec.push("Add medical disclaimer: \"This content is for informational purposes only and is not a substitute for professional medical advice\""),"Financial"=>rec.push("Add financial disclaimer: \"This is not financial advice. Consult a qualified financial advisor\""),"Legal"=>rec.push("Add legal disclaimer: \"This is not legal advice. Consult a licensed attorney\""),_=>{}}
        }
        d["recommendation"] = json!(if rec.is_empty() {
            "Add appropriate disclaimers for sensitive content".to_owned()
        } else {
            rec.join(". ")
        });
        warn(
            "eeat-disclaimers",
            format!(
                "YMYL content ({}) without appropriate disclaimers",
                cats.join(", ")
            ),
            d,
        )
    }
}
fn nap(ctx: &Context) -> Value {
    ctx.crawl_result("eeat-nap-consistency", || nap_site(ctx))
}

fn nap_site(ctx: &Context) -> Value {
    let id = "eeat-nap-consistency";
    if ctx.site_pages.len() < 2 {
        return not_measured(
            id,
            "Schema identity across pages needs a crawl of at least two pages — run with --crawl",
            Value::Null,
            "needs-crawl",
        );
    }
    let mut all = vec![];
    for p in ctx.site_pages.iter() {
        all.extend(summary_items(&Context::from_html(
            p["url"].as_str().unwrap_or(ctx.url.as_str()),
            p["html"].as_str().unwrap_or(""),
        )))
    }
    if all.is_empty() {
        return not_measured(
            id,
            "No structured data on the crawled pages to compare",
            Value::Null,
            "not-applicable",
        );
    }
    let mut groups: Vec<(String, String, HashSet<String>, HashSet<String>)> = vec![];
    for i in all {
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
        let idx = if let Some(idx) = groups.iter().position(|(k, _, _, _)| *k == key) {
            idx
        } else {
            groups.push((key, name.to_owned(), HashSet::new(), HashSet::new()));
            groups.len() - 1
        };
        groups[idx].1 = name.to_owned();
        if let Some(phone) = i.data["telephone"].as_str() {
            let digits = re(r"\D").replace_all(phone, "");
            if !digits.is_empty() {
                let normalized = digits
                    .strip_prefix('1')
                    .filter(|suffix| suffix.chars().count() == 10)
                    .unwrap_or(&digits);
                groups[idx].2.insert(normalized.to_owned());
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
            groups[idx].3.insert(a);
        }
    }
    let mut issues = vec![];
    for (_, label, phones, _) in &groups {
        if phones.len() > 1 {
            issues.push(format!("{label} has {} phone numbers", phones.len()))
        }
    }
    for (_, label, _, addresses) in &groups {
        if addresses.len() > 1 {
            issues.push(format!("{label} has {} addresses", addresses.len()))
        }
    }
    if issues.is_empty() {
        pass(
            id,
            "Organization names agree on phone and address",
            json!({"issues":[]}),
        )
    } else {
        warn(
            id,
            issues
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join("; "),
            json!({"issues":issues,"recommendation":"Publish one phone number and one postal address for each organization name."}),
        )
    }
}
fn cookie(ctx: &Context) -> Value {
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
        length(&s) < 50000
            && re("(?i)cookie.?consent|gdpr.?consent|accept.?cookies|cookie.?banner").is_match(&s)
    }) {
        detected.push("Inline consent script".to_owned())
    }
    let mut seen = HashSet::new();
    detected.retain(|s| seen.insert(s.clone()));
    let n = detected.len();
    if n>0{pass("legal-cookie-consent",format!("Cookie consent mechanism detected ({n} indicator{})",if n>1{"s"}else{""}),json!({"detected":detected.iter().take(5).collect::<Vec<_>>(),"hasConsent":true}))}else if ctx.count("script[src*=googletagmanager],script[src*=google-analytics],script[src*=analytics],script[src*=facebook],script[src*=hotjar],script[src*=mixpanel]")>0{warn("legal-cookie-consent","No cookie consent mechanism detected (tracking scripts present)",json!({"hasConsent":false,"hasTracking":true,"issues":["Tracking scripts detected but no cookie consent mechanism found"]}))}else{pass("legal-cookie-consent","No cookie consent mechanism detected (may not be required if no tracking cookies used)",json!({"hasConsent":false,"hasTracking":false}))}
}
