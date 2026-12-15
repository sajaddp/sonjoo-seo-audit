use super::*;

fn by_id<'a>(rows: &'a [Value], id: &str) -> &'a Value {
    rows.iter().find(|row| row["ruleId"] == id).unwrap()
}

#[test]
fn partial_hreflang_crawl_retains_uncertainty_and_verified_defects() {
    let url = "https://example.test/en";
    let mut page = Context::from_html(
        url,
        concat!(
            "<link rel=alternate hreflang=fr href='https://example.test/fr'>",
            "<link rel=alternate hreflang=de href='https://example.test/de'>"
        ),
    );
    page.site_pages = Arc::new(vec![json!({"url":"https://example.test/fr",
        "statusCode":200,"html":"<link rel=alternate hreflang=en href='https://example.test/en'>"})]);
    let mut rows = Vec::new();
    crawl_cross(&page, &CrawlLinks::default(), &mut rows);
    for id in ["crawl-hreflang-to-noindex", "crawl-hreflang-reciprocity"] {
        let rule = by_id(&rows, id);
        assert_eq!(rule["reason"], "could-not-verify");
        assert_eq!(rule["details"]["uncheckedTargets"], 1);
    }
    Arc::get_mut(&mut page.site_pages).unwrap()[0]["html"] =
        json!("<meta name=robots content=noindex>");
    rows.clear();
    crawl_cross(&page, &CrawlLinks::default(), &mut rows);
    let noindex = by_id(&rows, "crawl-hreflang-to-noindex");
    let reciprocity = by_id(&rows, "crawl-hreflang-reciprocity");
    assert_eq!(noindex["status"], "fail");
    assert_eq!(reciprocity["status"], "warn");
    assert_eq!(noindex["details"]["uncheckedTargets"], 1);
    assert_eq!(reciprocity["details"]["uncheckedTargets"], 1);
}

#[test]
fn canonical_peer_needs_html_or_explicit_noindex_evidence() {
    let mut page = Context::from_html(
        "https://example.test/source",
        "<link rel=canonical href='/target'>",
    );
    page.site_pages = Arc::new(vec![
        json!({"url":"https://example.test/target","statusCode":200}),
    ]);
    let mut rows = Vec::new();
    crawl_cross(&page, &CrawlLinks::default(), &mut rows);
    assert_eq!(
        by_id(&rows, "crawl-canonical-to-noindex")["reason"],
        "could-not-verify"
    );
    Arc::get_mut(&mut page.site_pages).unwrap()[0]["headers"] =
        json!({"x-robots-tag":"googlebot: noindex"});
    rows.clear();
    crawl_cross(&page, &CrawlLinks::default(), &mut rows);
    assert_eq!(by_id(&rows, "crawl-canonical-to-noindex")["status"], "fail");
}

#[test]
fn incoming_annotations_preserve_source_order_count_and_unicode_aliases() {
    let target = "https://example.test/a";
    let mut page = Context::from_html(target, "<html></html>");
    page.robots_txt = Some("User-agent: Googlebot\nDisallow: /a".into());
    let make = |url: String, code: &str| {
        let html = format!(
            "<link rel=alternate hreflang={code} href='https://example.test/%61#fragment'>"
        );
        json!({"url":url,"html":html,"statusCode":200})
    };
    let mut records = vec![make(target.into(), "de")];
    records.push(make("https://example.test/x-default".into(), "x-default"));
    records.push(make("https://example.test/z".into(), "en"));
    records.push(make("https://example.test/y".into(), "fr"));
    records.push(make("https://example.test/z".into(), "en"));
    for index in 0..15 {
        records.push(make(format!("https://example.test/p{index:02}"), "en"));
    }
    page.site_pages = Arc::new(records);
    page.crawl_links = Some(Arc::new(CrawlLinksCache::new(&page.site_pages)));
    let mut rows = Vec::new();
    cross_incoming(&page, &CrawlLinks::default(), &mut rows);
    let conflict = by_id(&rows, "crawl-hreflang-incoming-conflict");
    let disallowed = by_id(&rows, "crawl-hreflang-disallowed-target");
    assert_eq!(
        conflict["details"]["conflicts"],
        json!([
            {"hreflang":"en","sources":["https://example.test/z","https://example.test/p00","https://example.test/p01","https://example.test/p02","https://example.test/p03"]},
            {"hreflang":"fr","sources":["https://example.test/y"]}
        ])
    );
    assert_eq!(disallowed["details"]["referringCount"], 19);
    assert_eq!(
        disallowed["details"]["referringPages"],
        json!([
            "https://example.test/x-default",
            "https://example.test/z",
            "https://example.test/y",
            "https://example.test/z",
            "https://example.test/p00",
            "https://example.test/p01",
            "https://example.test/p02",
            "https://example.test/p03",
            "https://example.test/p04",
            "https://example.test/p05"
        ])
    );
    page.crawl_links = None;
    let mut uncached = Vec::new();
    cross_incoming(&page, &CrawlLinks::default(), &mut uncached);
    assert_eq!(rows, uncached);
}

#[test]
fn sitemap_caches_fall_back_for_different_document_origins_and_url_filters() {
    let url = "https://example.test/a";
    let mut page = Context::from_html(url, "<title>Observed</title>");
    page.robots_txt = Some("User-agent: Googlebot\nDisallow: /a".into());
    page.sitemap_urls = Arc::new(vec!["https://example.test/a?utm_source=feed".into()]);
    page.site_pages = Arc::new(vec![
        json!({"url":url,"html":"<title>Observed</title>","statusCode":200}),
    ]);
    page.crawl_links = Some(Arc::new(CrawlLinksCache::new(&page.site_pages)));
    let graph = CrawlLinks::default();
    assert!(sitemap_contains_page(&page));
    let mut rows = Vec::new();
    sitemap_cross(&page, &graph, &mut rows);
    assert_eq!(by_id(&rows, "crawl-sitemap-disallowed")["status"], "fail");

    // Sharing the inventory does not imply sharing URL normalization policy.
    page.url_filter_options.allow_query_params = vec!["utm_source".into()];
    assert!(!sitemap_contains_page(&page));
    // A redirect places the same request URL's document on a different origin.
    page.redirect_chain = vec![
        json!({"url":url,"statusCode":302}),
        json!({"url":"https://other.example/a","statusCode":200}),
    ];
    let mut rows = Vec::new();
    sitemap_cross(&page, &graph, &mut rows);
    let disallowed = by_id(&rows, "crawl-sitemap-disallowed");
    // The policy for the redirected document origin cannot prove that the
    // original origin allows the separately listed sitemap URL.
    assert_eq!(disallowed["status"], "not-measured");
    assert_eq!(disallowed["details"]["uncheckedRobotsCount"], 1);
}

#[test]
fn isolation_worklist_matches_the_fixed_point_for_reverse_chains_and_cycles() {
    let node = |i| format!("https://example.test/{i}");
    let mut incoming = HashMap::<String, Vec<String>>::new();
    let mut ordered = Vec::new();
    for i in (1..=512).rev() {
        let page = node(i);
        ordered.push(page.clone());
        // Repeated linkers are preserved by the output graph.
        incoming.insert(page, vec![node(i - 1), node(i - 1)]);
    }
    let cycle_a = node(513);
    let cycle_b = node(514);
    incoming.insert(cycle_a.clone(), vec![node(0), cycle_b.clone()]);
    incoming.insert(cycle_b.clone(), vec![cycle_a.clone()]);
    let external = node(515);
    incoming.insert(external.clone(), vec!["https://outside.test/".into()]);
    let missing = node(516);
    ordered.extend([cycle_a, cycle_b, external, missing]);
    let mut expected = HashSet::from([node(0)]);
    loop {
        let mut changed = false;
        for page in &ordered {
            if incoming.get(page).is_some_and(|sources| {
                sources
                    .iter()
                    .all(|source| expected.contains(&resource_key(source)))
            }) {
                changed |= expected.insert(page.clone());
            }
        }
        if !changed {
            break;
        }
    }
    let db = GraphStore::build(|db| {
        CrawlLinks::schema(db)?;
        CrawlLinks::candidate(db, &node(0), true)?;
        for target in ordered {
            CrawlLinks::candidate(db, &target, false)?;
            for source in incoming.get(&target).into_iter().flatten() {
                CrawlLinks::add(db, &target, source, &resource_key(source))?;
            }
        }
        CrawlLinks::propagate(db)
    });
    db.check().unwrap();
    let graph = CrawlLinks {
        db,
        targets: incoming.len(),
        has_discovery: true,
    };
    assert_eq!(graph.isolated(), expected);
    assert_eq!(graph.isolated().len(), 513);
}
