use super::*;
use super::{core_checks::*, crawl_checks::*, technical_checks::*};

#[test]
fn contract_fixture_dispatch_preserves_category_order_and_evidence() {
    let c = Context::from_html(
        "https://example.test/Some-Page",
        "<title>Sample</title><h1>Sample</h1>",
    );
    let names = ["core", "url", "redirect"];
    let expected: Vec<_> = names
        .into_iter()
        .flat_map(|name| run_filtered(&c, &[name.into()]))
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(
        run_filtered(&c, &["redirect".into(), "url".into(), "core".into()]),
        expected
    );
    assert_eq!(
        fail("sample", "Issue", json!({"url":"https://example.test/"})),
        json!({"ruleId":"sample","status":"fail","message":"Issue","score":0,"details":{"url":"https://example.test/"}})
    );
    assert_eq!(
        not_measured("sample", "Gap", Value::Null, "missing"),
        json!({"ruleId":"sample","status":"not-measured","message":"Gap","score":50,"weight":0,"reason":"missing"})
    );
}

#[test]
fn robots_syntax_reports_invalid_product_tokens_with_values_and_lines() {
    let row = robots_file_valid(
        "https://example.test/robots.txt",
        "User-agent: Good-Bot\r\nDisallow: /private\r\nUser-agent: Other2\r\nUser-agent: Good-Bot/1.0\r\n",
    );
    assert_eq!(row["status"], "warn");
    assert_eq!(row["details"]["userAgents"], json!(["Good-Bot"]));
    assert_eq!(
        row["details"]["issues"],
        json!([
            "Line 3: Invalid User-agent product token \"Other2\"",
            "Line 4: Invalid User-agent product token \"Good-Bot/1.0\""
        ])
    );
}

#[test]
fn canonical_validates_declared_targets_only() {
    let valid = |html, header: Option<&str>| {
        let mut context = Context::from_html("https://example.test/guide/page", html);
        if let Some(header) = header {
            context.headers.insert("link".into(), header.into());
        }
        let mut rows = Vec::new();
        core(&context, &mut rows);
        get(&rows, "core-canonical-valid")
    };
    assert_eq!(
        valid("<title>Guide</title>", None)["reason"],
        "not-applicable"
    );
    let relative = valid("<link rel=canonical href='../guide'>", None);
    assert_eq!(relative["status"], "pass");
    assert_eq!(
        relative["details"]["canonicalUrl"],
        "https://example.test/guide"
    );
    assert_eq!(relative["details"]["isAbsolute"], false);
    let header = valid("<title>Guide</title>", Some("</guide>; rel=canonical"));
    assert_eq!(header["status"], "pass");
    assert_eq!(header["details"]["source"], "header");
    for html in [
        "<link rel=canonical>",
        "<link rel=canonical href='mailto:support@example.test'>",
    ] {
        assert_eq!(valid(html, None)["status"], "fail");
    }
}

#[test]
fn canonical_conflicts_include_all_http_link_declarations() {
    let mut context = Context::from_html(
        "https://example.test/guide",
        "<main>Guide</main><link rel=canonical href='/misplaced'>",
    );
    context.headers.insert(
        "link".into(),
        "</guide>; rel=canonical, </another>; rel=canonical".into(),
    );
    let mut rows = Vec::new();
    core(&context, &mut rows);
    assert_eq!(
        get(&rows, "core-canonical-valid")["details"]["source"],
        "header"
    );
    assert_eq!(get(&rows, "core-canonical-outside-head")["status"], "fail");
    let conflict = get(&rows, "core-canonical-conflicting");
    assert_eq!(conflict["status"], "fail");
    assert_eq!(
        conflict["details"]["headerCanonicalTargets"],
        json!(["https://example.test/guide", "https://example.test/another"])
    );
    context
        .headers
        .insert("link".into(), "</guide>; rel=canonical".into());
    rows.clear();
    core(&context, &mut rows);
    assert_eq!(get(&rows, "core-canonical-conflicting")["status"], "pass");
}

#[test]
fn captured_robots_access_error_cannot_prove_absent_policy() {
    let mut context = Context::from_html("https://example.test/guide", "<title>Guide</title>");
    context.active_rule_ids = Some(HashSet::from(["crawl-indexability-conflict".into()]));
    let mut rows = Vec::new();
    context.robots_response_status = Some(403);
    crawl_robots(&context, &mut rows);
    let response = get(&rows, "crawl-indexability-conflict");
    assert_eq!(response["status"], "pass");
    assert_eq!(response["details"]["robotsHttpStatus"], 403);
    context.robots_response_status = Some(429);
    rows.clear();
    crawl_robots(&context, &mut rows);
    let response = get(&rows, "crawl-indexability-conflict");
    assert_eq!(response["reason"], "could-not-verify");
    assert!(response["details"]["isDisallowedByRobotsTxt"].is_null());
}

#[test]
fn only_direct_public_not_found_evidence_is_reused_within_an_origin() {
    use std::io::{BufRead, BufReader, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for (status, headers) in [
            (429, ""),
            (200, ""),
            (404, "Cache-Control: private\r\n"),
            (404, "Vary: *\r\n"),
            (404, "Vary: Accept-Language\r\n"),
            (302, "Location: /redirected\r\n"),
            (404, ""),
            (404, ""),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 {status} Test\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    let mut c = Context::from_html(&url, "");
    c.active_rule_ids = Some(HashSet::from(["technical-404-page".into()]));
    c.crawl_links = Some(Arc::new(CrawlLinksCache::new(&c.site_pages)));
    let probe = |c: &Context| {
        let mut rows = Vec::new();
        technical(c, &mut rows);
        get(&rows, "technical-404-page")
    };
    for code in [429, 200, 404, 404, 404, 302] {
        assert_eq!(probe(&c)["details"]["statusCode"], code);
        assert!(c.site_analysis_cache.lock().unwrap().is_empty());
    }
    let saved = probe(&c);
    assert_eq!(saved["details"]["statusCode"], 404);
    server.join().unwrap();
    c.url.set_path("/next");
    assert_eq!(probe(&c), saved);
    c.headers.insert("cache-control".into(), "no-store".into());
    assert_ne!(probe(&c)["details"]["testUrl"], saved["details"]["testUrl"]);
    c.headers.clear();
    c.url.set_scheme("https").unwrap();
    assert_ne!(probe(&c)["details"]["testUrl"], saved["details"]["testUrl"]);
}

#[test]
fn not_found_probe_retains_transport_error_as_unmeasured() {
    let mut context = Context::from_html("https://example.test/", "<title>Guide</title>");
    context.active_rule_ids = Some(HashSet::from(["technical-404-page".into()]));
    let mut rows = Vec::new();
    technical(&context, &mut rows);
    let probe = get(&rows, "technical-404-page");
    assert_eq!(probe["status"], "not-measured");
    assert_eq!(probe["reason"], "could-not-verify");
    assert!(
        probe["details"]["testUrl"]
            .as_str()
            .unwrap()
            .starts_with("https://example.test/seo-audit-test-nonexistent-page-")
    );
    assert!(!probe["details"]["error"].as_str().unwrap().is_empty());
}

fn get(o: &[Value], id: &str) -> Value {
    o.iter().find(|v| v["ruleId"] == id).unwrap().clone()
}

#[test]
fn sitemap_date_drift_compares_authored_calendar_days() {
    let url = "https://example.test/guide";
    let date = "2025-12-31T23:10:00-05:00";
    let mut context = Context::from_html(
        url,
        &format!(r#"<script type="application/ld+json">{{"dateModified":"{date}"}}</script>"#),
    );
    context.sitemap_content = Some(std::sync::Arc::from("<urlset/>"));
    context.sitemap_entries = std::sync::Arc::new(vec![json!({"loc":url,"lastmod":date})]);
    let rows = run_filtered(&context, &["crawl".into()]);
    let result = get(&rows, "crawl-sitemap-date-drift");
    assert_eq!(result["status"], "pass");
    assert_eq!(result["details"]["lastmod"], "2025-12-31");
    assert_eq!(result["details"]["modified"], "2025-12-31");
}

#[test]
fn presence_and_lengths() {
    let c = Context::from_html(
        "https://example.com/page",
        "<html><head><title>Short</title><meta name=description content='Hello'><link rel=canonical href='https://example.com/page'></head><body><h1>Hello</h1></body></html>",
    );
    let mut o = vec![];
    core(&c, &mut o);
    assert_eq!(get(&o, "core-title-present")["status"], "pass");
    assert_eq!(get(&o, "core-title-length")["status"], "warn");
    assert_eq!(get(&o, "core-title-length")["details"]["length"], 5);
    assert_eq!(get(&o, "core-title-unique")["reason"], "needs-crawl");
    assert_eq!(get(&o, "core-canonical-valid")["status"], "pass");
}
#[test]
fn canonical_conflicts_and_attributes() {
    let mut c = Context::from_html(
        "https://example.com/page",
        "<head><link rel=canonical href='https://example.com/page' type='text/html'><link rel=canonical href='https://example.com/other'></head>",
    );
    c.headers.insert(
        "link".into(),
        "<https://example.com/different>; rel=\"canonical\"".into(),
    );
    let mut o = vec![];
    core(&c, &mut o);
    for id in [
        "core-canonical-conflicting",
        "core-canonical-attributes",
        "core-canonical-multiple",
    ] {
        assert_eq!(get(&o, id)["status"], "fail", "{id}");
    }
}
#[test]
fn canonical_uses_html_base_only_for_the_html_declaration() {
    for (base, expected) in [
        ("<base href='/manual/'><base href='/catalog/'>", false),
        (
            "<base href='javascript:void(0)'><base href='/manual/'>",
            true,
        ),
        ("", true),
    ] {
        let mut c = Context::from_html(
            "https://example.com/start",
            &format!("<head>{base}<link rel=canonical href=record></head>"),
        );
        c.redirect_chain = vec![json!({"url":"https://example.com/catalog/source"})];
        c.headers
            .insert("link".into(), "<record>; rel=canonical".into());

        let mut rules = vec![];
        core(&c, &mut rules);
        let header = get(&rules, "core-canonical-header");
        let conflicting = get(&rules, "core-canonical-conflicting");
        assert_eq!(header["details"]["match"], expected, "{base}");
        assert_eq!(header["status"], if expected { "pass" } else { "warn" });
        assert_eq!(
            conflicting["status"],
            if expected { "pass" } else { "fail" }
        );
        if !expected {
            assert!(
                header["message"]
                    .as_str()
                    .unwrap()
                    .contains("/manual/record")
            );
            assert!(
                header["message"]
                    .as_str()
                    .unwrap()
                    .contains("/catalog/record")
            );
        }
    }
}

#[test]
fn canonical_link_header_recognizes_relation_lists_and_parameters() {
    for (value, expected) in [
        (r#"</wrong>; rel="canonical index""#, Some("/wrong")),
        (
            r#"</asset,a>; rel=preload, </wrong>; title="a \"quoted\"; title, rel=preload"; ReL = "index CANONICAL""#,
            Some("/wrong"),
        ),
        (
            r#"</matching>; title="title"; rel=canonical"#,
            Some("/matching"),
        ),
        (r#"</wrong>; rel="canonicalized index""#, None),
        (
            r#"</wrong>; title="; rel=canonical, </fake>"; rel=preload"#,
            None,
        ),
        (r#"</wrong>; rel=alternate; rel=canonical"#, None),
    ] {
        let mut c = Context::from_html(
            "https://example.com/source",
            "<head><link rel=canonical href='/matching'></head>",
        );
        c.headers.insert("link".into(), value.into());

        let mut rules = vec![];
        core(&c, &mut rules);
        let header = get(&rules, "core-canonical-header");
        let conflicting = get(&rules, "core-canonical-conflicting");
        assert_eq!(
            header["details"]["headerCanonical"],
            json!(expected),
            "{value}"
        );
        let disagrees = expected == Some("/wrong");
        assert_eq!(header["status"], if disagrees { "warn" } else { "pass" });
        assert_eq!(
            conflicting["status"],
            if disagrees { "fail" } else { "pass" }
        );
    }
}

#[test]
fn title_length_counts_graphemes() {
    let title = "🦀".repeat(20);
    let c = Context::from_html("https://example.com/", &format!("<title>{title}</title>"));
    let mut o = vec![];
    core(&c, &mut o);
    assert_eq!(get(&o, "core-title-length")["details"]["length"], 20);
    assert_eq!(get(&o, "core-title-length")["status"], "warn");
}

#[test]
fn unicode_text_equivalence_does_not_change_url_identity() {
    let composed = Url::parse("https://例.example/café").unwrap();
    let decomposed = Url::parse("https://例.example/café").unwrap();
    assert_eq!(composed.host_str(), decomposed.host_str());
    assert!(!same_page(&composed, &decomposed));
    assert_eq!(
        crate::context::fold_text("café"),
        crate::context::fold_text("café")
    );
}
#[test]
fn robots_preserves_conflicting_sources_and_agent_scopes() {
    let mut c = Context::from_html(
        "https://example.com/",
        "<meta name=robots content=index><meta name=robots content=noindex><meta name=googlebot content=follow>",
    );
    c.headers.insert(
        "x-robots-tag".into(),
        "bingbot: follow\ngooglebot: nofollow".into(),
    );
    let mut rows = vec![];
    robots(&c, &mut rows);
    let details = &get(&rows, "core-robots-directive-mismatch")["details"];
    assert_eq!(details["sources"].as_array().unwrap().len(), 5);
    assert_eq!(details["sources"][1]["value"], "noindex");
    assert_eq!(details["sources"][4]["source"], "X-Robots-Tag");
    assert_eq!(
        details["mismatches"],
        json!(["noindex", "googlebot: nofollow"])
    );
}

#[test]
fn robots_conflict_and_bot_scope() {
    let mut c = Context::from_html(
        "https://example.com/",
        "<meta name=robots content='noindex,follow'>",
    );
    c.headers
        .insert("x-robots-tag".into(), "index,nofollow".into());
    let mut o = vec![];
    robots(&c, &mut o);
    assert_eq!(get(&o, "core-robots-directive-mismatch")["status"], "fail");
    assert_eq!(get(&o, "core-robots-meta")["status"], "warn");
}
#[test]
fn persian_slug_uses_the_same_word_boundaries_for_eligibility_and_evidence() {
    let c = Context::from_html("https://example.com/fa/برای_یک_کتاب", "<html lang=fa>");
    let mut rows = vec![];
    url_rules(&c, &mut rows);
    let result = get(&rows, "url-stop-words");
    assert_eq!(result["status"], "warn");
    assert_eq!(result["details"]["words"], json!(["برای", "یک", "کتاب"]));
}

#[test]
fn url_malformed_query_and_session() {
    let c = Context::from_html("https://example.com/a//a_A?sid=abc&x=1&x=2", "");
    let mut o = vec![];
    url_rules(&c, &mut o);
    for id in ["url-double-slash", "url-session-ids"] {
        assert_eq!(get(&o, id)["status"], "fail");
    }
    for id in ["url-parameters", "url-uppercase", "url-underscores"] {
        assert_eq!(get(&o, id)["status"], "warn");
    }
}
#[test]
fn soft404_requires_error_page_evidence() {
    let c = Context::from_html(
        "https://example.com/",
        "<title>404 | Brand</title><h1>Not found</h1><p>This page does not exist.</p>",
    );
    let mut o = vec![];
    soft404(&c, &mut o);
    assert_eq!(get(&o, "technical-soft-404")["status"], "fail");
    let c = Context::from_html(
        "https://example.com/",
        "<title>Page not found</title><main><div>Store / Products</div><h1>Page not found</h1><p>The requested page could not be found.</p></main>",
    );
    let mut o = vec![];
    soft404(&c, &mut o);
    let result = get(&o, "technical-soft-404");
    assert_eq!(result["status"], "fail");
    assert_eq!(
        result["details"]["indicators"][2],
        "primary text says \"the requested page could not be found\""
    );
    let article = format!(
        "<html lang=en><title>How to fix 404 errors</title><p>{}</p>",
        "word ".repeat(300)
    );
    let c = Context::from_html("https://example.com/", &article);
    let mut o = vec![];
    soft404(&c, &mut o);
    assert_eq!(get(&o, "technical-soft-404")["status"], "pass");
}
#[test]
fn soft404_accepts_short_primary_content_and_ignores_boilerplate() {
    for html in [
        "<title>Contact</title><main><h1>Contact</h1><a href='mailto:support@example.com'>Email</a></main>",
        "<title>FAQ</title><main><h1>FAQ</h1><p>What if my receipt does not exist? Ask our team.</p></main>",
        "<title>Gallery</title><main><img src='/landscape.jpg' alt='Mountain trail'></main>",
        "<title>Pricing</title><main><p>Starter is free.</p></main>",
        "<title>Legal</title><main><p>A contract does not exist until both parties sign it.</p></main>",
        "<title>Orders</title><header><h1>Not found</h1></header><nav>Page not found</nav><main><h1>Orders</h1><p>Track deliveries.</p><div hidden>The requested page could not be found.</div></main><footer>This page does not exist.</footer>",
        "<title>Guide</title><main><h1>Examples</h1><pre>This page does not exist.</pre></main>",
    ] {
        let c = Context::from_html("https://example.com/", &format!("<html lang=en>{html}"));
        let mut out = vec![];
        soft404(&c, &mut out);
        let result = get(&out, "technical-soft-404");
        assert_eq!(result["status"], "pass", "{html}: {result}");
        assert_eq!(result["details"]["contentSource"], "response");
    }
}

#[test]
fn soft404_distinguishes_uncertain_rendered_and_actual_errors() {
    let html = "<title>Catalog</title><main><header><h1><span>Page</span> <span>not found</span></h1></header><p>The requested page could not be found.</p></main>";
    let mut c = Context::from_html(
        "https://example.com/",
        "<title>Catalog</title><main></main>",
    );
    let assess = |c: &Context| {
        let mut out = vec![];
        soft404(c, &mut out);
        out.pop().unwrap()
    };
    assert_eq!(assess(&c)["status"], "not-measured");
    c.rendered_html = Some(html.to_owned());
    let result = assess(&c);
    assert_eq!(result["status"], "fail", "{result}");
    assert_eq!(result["details"]["contentSource"], "rendered");
    assert_eq!(result["details"]["h1"], "Page not found");
    c.render_diagnostics =
        Some(json!({"documentUrl":"https://example.com/another","documentStatus":200}));
    assert_eq!(assess(&c)["reason"], "could-not-verify");
    c.rendered_html = None;
    c.render_diagnostics = Some(json!({"renderError":"navigation failed"}));
    assert_eq!(assess(&c)["status"], "not-measured");
    c.render_diagnostics = None;
    c.expects_rendered_document = true;
    assert_eq!(assess(&c)["details"]["contentSource"], "rendered");
    for status in [404, 410] {
        c.status = status;
        let result = assess(&c);
        assert_eq!(result["status"], "pass");
        assert_eq!(result["details"]["statusCode"], status);
    }

    let c = Context::from_html(
        "https://example.com/",
        "<main><h1>Page not found</h1></main>",
    );
    let result = assess(&c);
    assert_eq!(result["status"], "not-measured");
    assert_eq!(result["details"]["indicators"].as_array().unwrap().len(), 1);

    let c = Context::from_html(
        "https://example.com/",
        "<title>404 Not Found | HTTP status guide</title><main><h1>404 Not Found</h1><p>Use this status to report a missing resource.</p><blockquote>The requested page could not be found.</blockquote></main>",
    );
    assert_eq!(assess(&c)["status"], "not-measured");
}
#[test]
fn soft404_localized_evidence_requires_meaningful_opening_text() {
    // Both headings are tested without a generic 404 title masking a missed translation.
    let cases = [
        (
            "en",
            "Page not found",
            "The requested page could not be found.",
            "We can't find that page",
            "Sorry, we couldn't find the page you were looking for.",
            "Home",
            "HTTP status guide",
            "Product temporarily unavailable",
        ),
        (
            "fa",
            "صفحه یافت نشد",
            "صفحه مورد نظر یافت نشد.",
            "صفحه پیدا نشد",
            "صفحه مورد نظر پیدا نشد.",
            "خانه",
            "راهنمای خطای ۴۰۴",
            "این محصول فعلا موجود نیست",
        ),
        (
            "ar",
            "الصفحة غير موجودة",
            "الصفحة المطلوبة غير موجودة.",
            "لم يتم العثور على الصفحة",
            "عذرًا، لم نتمكن من العثور على الصفحة المطلوبة.",
            "الرئيسية",
            "دليل الخطأ ٤٠٤",
            "هذا المنتج غير متوفر مؤقتًا",
        ),
        (
            "he",
            "הדף לא נמצא",
            "הדף המבוקש לא נמצא.",
            "העמוד לא נמצא",
            "העמוד שחיפשת אינו קיים.",
            "בית",
            "מדריך שגיאה 404",
            "המוצר אינו זמין זמנית",
        ),
        (
            "de",
            "Seite nicht gefunden",
            "Die angeforderte Seite wurde nicht gefunden.",
            "Seite nicht verfügbar",
            "Die gesuchte Seite existiert nicht.",
            "Startseite",
            "Leitfaden zu Fehler 404",
            "Produkt vorübergehend nicht verfügbar",
        ),
        (
            "fr",
            "Page introuvable",
            "La page demandée est introuvable.",
            "Page non trouvée",
            "La page que vous recherchez est introuvable.",
            "Accueil",
            "Guide des erreurs 404",
            "Produit temporairement indisponible",
        ),
        (
            "es",
            "Página no encontrada",
            "No se ha encontrado la página solicitada.",
            "Página no disponible",
            "La página que buscas no existe.",
            "Inicio",
            "Guía del error 404",
            "Producto temporalmente no disponible",
        ),
        (
            "pt",
            "Página não encontrada",
            "A página solicitada não foi encontrada.",
            "Página não localizada",
            "A página que você procura não existe.",
            "Início",
            "Guia do erro 404",
            "Produto temporariamente indisponível",
        ),
        (
            "ru",
            "Страница не найдена",
            "Запрошенная страница не найдена.",
            "Страница не существует",
            "К сожалению, такой страницы нет.",
            "Главная",
            "Руководство по ошибке 404",
            "Товар временно недоступен",
        ),
        (
            "tr",
            "Sayfa bulunamadı",
            "Aradığınız sayfa bulunamadı.",
            "Sayfa mevcut değil",
            "Aradığınız sayfa mevcut değil.",
            "Ana sayfa",
            "404 hatası rehberi",
            "Ürün geçici olarak mevcut değil",
        ),
        (
            "zh-Hans",
            "页面未找到",
            "您请求的页面不存在。",
            "找不到页面",
            "您访问的页面不存在。",
            "首页",
            "404 错误指南",
            "商品暂时缺货",
        ),
        (
            "ja",
            "ページが見つかりません",
            "お探しのページが見つかりません。",
            "ページが見つかりませんでした",
            "お探しのページは見つかりませんでした。",
            "ホーム",
            "404エラーの解説",
            "この商品は一時的に在庫切れです",
        ),
    ];
    for (lang, heading, prose, alternative, other, home, guide, product) in cases {
        let html = format!(
            "<html lang='{lang}'><title>404 | Store</title><main><h1>{heading}</h1><p>{prose}</p></main>"
        );
        let mut context = Context::from_html("https://example.com/", &html);
        let mut out = vec![];
        soft404(&context, &mut out);
        assert_eq!(out[0]["status"], "fail", "{lang}: {}", out[0]);

        context.rendered_html = Some(format!(
            "<html lang='{lang}'><title>Catalogue</title><main><p>✓</p></main><footer>{heading}</footer>"
        ));
        out.clear();
        soft404(&context, &mut out);
        assert_eq!(out[0]["status"], "pass", "{lang}: {}", out[0]);
        assert_eq!(out[0]["details"]["contentSource"], "rendered");

        let check = |title: &str, h1: &str, body: &str, expected: &str| {
            let html = format!(
                "<html lang='{lang}'><title>{title}</title><main><h1>{h1}</h1>{body}</main>"
            );
            let mut c = Context::from_html("https://example.com/", &html);
            let mut out = vec![];
            soft404(&c, &mut out);
            c.rendered_html = Some(html.clone());
            soft404(&c, &mut out);
            assert_eq!(out.len(), 2);
            for (result, source) in out.iter().zip(["response", "rendered"]) {
                assert_eq!(result["status"], expected, "{html}: {result}");
                assert_eq!(result["details"]["contentSource"], source);
                if expected == "fail" {
                    let evidence = result["details"]["indicators"].as_array().unwrap();
                    let has = |label: &str| {
                        evidence
                            .iter()
                            .any(|s| s.as_str().unwrap().starts_with(label))
                    };
                    assert_eq!(has("title reads"), !title.is_empty(), "{html}");
                    assert_eq!(has("primary H1 reads"), !h1.is_empty(), "{html}");
                    let text = evidence
                        .last()
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .strip_prefix("primary text says ")
                        .unwrap();
                    assert!(
                        text.chars().any(char::is_alphabetic) && !text.contains("404"),
                        "{text}"
                    );
                }
            }
        };
        for (label, sentence) in [(heading, prose), (heading, other), (alternative, other)] {
            let body = format!("<p>{sentence}</p>");
            check(label, label, &body, "fail");
            check(label, "", &body, "fail");
            check("", label, &body, "fail");
        }
        for prefix in ["404 - ", "404 – ", "404 — ", "404: ", "۴۰۴: ", "٤٠٤ - "] {
            check(heading, heading, &format!("<p>{prefix}{prose}</p>"), "fail");
        }
        check(home, home, &format!("<p>{home}</p>"), "pass");
        check(product, product, &format!("<p>{product}</p>"), "pass");
        check(heading, heading, "", "not-measured");
        check(
            heading,
            heading,
            &format!("<blockquote>{prose}</blockquote>"),
            "not-measured",
        );
        check(
            heading,
            heading,
            &format!("<p>“{other}”</p>"),
            "not-measured",
        );
        let title = format!("404 | {guide}");
        check(
            &title,
            &title,
            &format!("<p>404: {guide}.</p>"),
            "not-measured",
        );
    }
}

#[test]
fn soft404_prefixes_and_configured_phrases_are_independent_signals() {
    let assess = |title: &str, body: &str, options: Value| {
        let mut c = Context::from_html(
            "https://example.com/",
            &format!("<title>{title}</title><h1>{title}</h1><p>{body}</p>"),
        );
        c.rule_options = options;
        let mut out = vec![];
        soft404(&c, &mut out);
        out.pop().unwrap()
    };
    for body in [
        "404",
        "404:",
        "404: How to handle a missing resource.",
        "404: Not Found: How to configure HTTP responses.",
    ] {
        let result = assess("404 | HTTP status guide", body, Value::Null);
        assert_eq!(result["status"], "not-measured");
        assert_eq!(result["details"]["indicators"].as_array().unwrap().len(), 2);
    }
    for body in [
        "Sorry, this page does not exist.",
        "404 - Sorry, this page does not exist.",
        "Sorry, we couldn’t find the page you’re looking for.",
    ] {
        assert_eq!(
            assess("Page not found", body, Value::Null)["status"],
            "fail"
        );
    }
    for body in [
        "صفحه مورد نظر شما یافت نشد.",
        "۴۰۴ – صفحه‌ی موردنظر شما وجود ندارد.",
        "صفحه  مورد‌نظر   شما پيدا نشد.",
        "صفحه مورد نظر شما يافت نشد.",
    ] {
        assert_eq!(
            assess("صفحه پيدا نشد", body, Value::Null)["status"],
            "fail",
            "{body}"
        );
    }
    let compound = json!({"technical-soft-404":{"extra_body_phrases":["آگهی"]}});
    assert_eq!(assess("404", "آگهی‌ها", compound)["status"], "not-measured");
    let numeric = json!({"technical-soft-404":{"extra_body_phrases":["404"]}});
    assert_eq!(
        assess("404", "404: HTTP status guide.", numeric)["status"],
        "not-measured"
    );
    let custom = json!({"technical-soft-404":{"extra_title_phrases":["Lost map"],"extra_body_phrases":["This map has vanished"]}});
    assert_eq!(
        assess("Lost map", "This map has vanished.", custom.clone())["status"],
        "fail"
    );
    assert_eq!(
        assess("Lost map", "This map has vanishedd.", custom)["status"],
        "not-measured"
    );
}

#[test]
fn unsupported_language_is_not_evidence_of_a_healthy_200() {
    for (lang, label) in [
        ("lang=hi", "संपर्क"),
        ("lang=bn", "যোগাযোগ"),
        ("lang=ko", "연락처"),
        ("lang=th", "ติดต่อเรา"),
        ("", "Contact"),
        ("lang=en_US", "Contact"),
        ("lang=en", "<span lang=th>ติดต่อเรา</span>"),
    ] {
        let context = Context::from_html(
            "https://example.com/",
            &format!("<html {lang}><title>Catalogue</title><main><p>{label}</p></main>"),
        );
        let mut out = vec![];
        soft404(&context, &mut out);
        assert_eq!(out[0]["status"], "not-measured", "{lang}: {}", out[0]);
        assert_eq!(out[0]["reason"], "could-not-verify");
    }
}

#[test]
fn canonical_chain_loop_and_unfetched() {
    let mut c = Context::from_html("https://example.com/a", "<link rel=canonical href='/b'>");
    c.site_pages = vec![
        json!({"url":"https://example.com/a","html":"<link rel=canonical href='/b'>"}),
        json!({"url":"https://example.com/b","html":"<link rel=canonical href='/a'>"}),
    ]
    .into();
    let mut o = vec![];
    crawl_cross(&c, &crawl_links(&c), &mut o);
    assert_eq!(get(&o, "crawl-canonical-loop")["status"], "fail");
    assert_eq!(get(&o, "crawl-canonical-chain")["status"], "pass");
    std::sync::Arc::make_mut(&mut c.site_pages).pop();
    let mut o = vec![];
    crawl_cross(&c, &crawl_links(&c), &mut o);
    assert_eq!(get(&o, "crawl-canonical-loop")["status"], "not-measured");
}
#[test]
fn redirect_loops_and_refresh() {
    let mut c = Context::from_html(
        "https://example.com/a",
        "<meta http-equiv=refresh content='0;url=/b'>",
    );
    c.redirect_chain = vec![
        json!({"url":"https://example.com/a","statusCode":301}),
        json!({"url":"https://example.com/a","statusCode":200}),
    ];
    let mut o = vec![];
    redirects(&c, &mut o);
    assert_eq!(get(&o, "redirect-loop")["status"], "fail");
    assert_eq!(get(&o, "redirect-meta-refresh")["status"], "fail");
}
#[test]
fn differential_core_url_redirect_fixtures() {
    let fixtures: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/group1-reference.json"
    ))
    .unwrap();
    let mut differences = Vec::new();
    for case in fixtures["cases"].as_array().unwrap() {
        let mut c = Context::from_html(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
        );
        for (k, v) in case["headers"].as_object().unwrap() {
            c.headers.insert(k.clone(), v.as_str().unwrap().into());
        }
        let mut actual = vec![];
        core(&c, &mut actual);
        url_rules(&c, &mut actual);
        redirects(&c, &mut actual);
        let captured = case["expected"].as_array().unwrap();
        let model_10 = &case["model10Expected"];
        if let Some(overrides) = model_10.as_object() {
            for (id, expected) in overrides {
                assert_eq!(expected["ruleId"], id.as_str());
                assert!(captured.iter().any(|row| row["ruleId"] == id.as_str()));
            }
        }
        for reference in captured {
            let id = reference["ruleId"].as_str().unwrap();
            let expected = model_10.get(id).unwrap_or(reference);
            let found = actual.iter().find(|r| r["ruleId"] == id).expect(id);
            if expected != found {
                differences.push(format!(
                    "{} {id}\nexpected: {expected}\nactual: {found}",
                    case["name"].as_str().unwrap()
                ));
            }
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences:\n{}",
        differences.len(),
        differences.join("\n\n")
    );
}
#[test]
fn unavailable_dates_preserve_rfc_commas_and_bot_scope() {
    for value in [
        "Thu, 25 Jun 2026 15:00:00 PST",
        "Thursday, 25-Jun-26 15:00:00 PST",
    ] {
        assert_eq!(
            unavailable_stamp(parse_unavailable(value).unwrap()),
            "2026-06-25T23:00:00+00:00"
        );
    }
    assert_eq!(
        unavailable_values(
            "noarchive, unavailable_after: Thu, 25 Jun 2026 15:00:00 PST, nosnippet"
        ),
        vec!["Thu, 25 Jun 2026 15:00:00 PST"]
    );
    let mut c = Context::from_html("https://example.com/", "");
    c.headers.insert(
        "x-robots-tag".into(),
        "bingbot: unavailable_after: 2020-01-01".into(),
    );
    let mut o = vec![];
    unavailable(&c, &mut o);
    assert_eq!(o[0]["status"], "not-measured");
    c.headers.insert(
        "x-robots-tag".into(),
        "googlebot: unavailable_after: 2020-01-01".into(),
    );
    let mut o = vec![];
    unavailable(&c, &mut o);
    assert_eq!(o[0]["status"], "fail");
    assert_eq!(o[0]["details"]["declared"][0]["source"], "header");
}
#[test]
fn duplicate_titles_exclude_nonindexable_pages() {
    let mut c = Context::from_html("https://example.com/a", "<title>Same Title</title>");
    c.site_pages = vec![
        json!({"url":"https://example.com/a","title":"Same Title","html":"<title>Same Title</title>","statusCode":200}),
        json!({"url":"https://example.com/b","title":"same  title","html":"<meta name=robots content=noindex>","statusCode":200}),
    ].into();
    assert_eq!(title_unique(&c, "Same Title")["status"], "pass");
    std::sync::Arc::make_mut(&mut c.site_pages)[1]["html"] = json!("<title>same  title</title>");
    assert_eq!(title_unique(&c, "Same Title")["status"], "warn");
    std::sync::Arc::make_mut(&mut c.site_pages)[0]["html"] =
        json!("<meta name=robots content=noindex>");
    assert_eq!(title_unique(&c, "Same Title")["reason"], "not-compared");
}
