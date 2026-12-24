use serde_json::{Value, json};
use sonjoo::{
    config,
    context::Context,
    custom::{self, CustomRunner},
};
const HTML: &str = r#"<html><head><meta name="x" content="Acme Old"></head><body><h1>Shop</h1><p>Price: <span itemprop="price">9.99</span></p><span class="sku">A1</span><span class="sku">B2</span></body></html>"#;
#[test]
fn regex_is_ecmascript_and_time_bounded() {
    assert_eq!(
        custom::regex_test(r"(?<=Price: )\d+(\.\d+)?", "Price: 9.99"),
        Some(true)
    );
    let start = std::time::Instant::now();
    assert_eq!(
        custom::regex_test("^(a+)+$", &format!("{}!", "a".repeat(40))),
        None
    );
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
    assert!(custom::regex_problem("(unclosed").is_some());
}
#[test]
fn searches_cover_every_subject_and_scope() {
    let searches = json!([{ "name":"text","where":"text","text":"Price:"},{"name":"html","where":"html","text":"itemprop=\"price\""},{"name":"head","where":"head","text":"Acme Old","expect":"absent"},{"name":"body","where":"body","text":"<h1>"},{"name":"selector","where":"selector","selector":"[itemprop=price]"},{"name":"rx","where":"selector","selector":"[itemprop=price]","text":"^\\d+\\.\\d\\d$","match":"regex"},{"name":"scope","text":"Price","scope":"/blog/"}]);
    let mut runner = CustomRunner::new(&json!({"search":searches})).unwrap();
    runner.run_page(&Context::from_html("https://example.com/products/a", HTML));
    for (index, result) in runner.results()["searches"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(result["failing"], usize::from(index == 2));
        assert_eq!(result["checked"], usize::from(index != 6));
    }
}
#[test]
fn extraction_order_and_control_cleaning() {
    let mut runner=CustomRunner::new(&json!({"extract":[{"name":"SKU","selector":".sku"},{"name":"SKUs","selector":".sku","multiple":true},{"name":"Price","selector":"[itemprop=price]","attribute":"itemprop"}]})).unwrap();
    runner.run_page(&Context::from_html("https://example.com/products/a", HTML));
    let result = runner.results();
    assert_eq!(
        result["extractions"][0]["pages"][0]["values"],
        json!(["A1"])
    );
    assert_eq!(
        result["extractions"][1]["pages"][0]["values"],
        json!(["A1", "B2"])
    );
    assert_eq!(
        custom::clean_value("a\u{001b}[31mred\u{0007}\nnext"),
        "a [31mred next"
    );
}
#[test]
fn strict_gate_keys_and_unknown_ordinary_keys() {
    assert!(config::validate_config(&json!({"other":{"future":true}}), false).valid);
    let result = config::validate_config(
        &json!({"ci":{"failunder":95},"rules":{"override":{"core-canonical-presnt":{"fail_ci":true}}},"custom":{"search":[{"name":"brand","text":"old","failci":true}]}}),
        false,
    );
    assert!(!result.valid);
    assert_eq!(result.errors.len(), 3);
    let text = config::format_validation_result(&result);
    assert!(text.contains("fail_under"));
    assert!(text.contains("core-canonical-present"));
    assert!(text.contains("fail_ci"));
}
#[test]
fn rule_options_use_valid_declared_values_and_run_warnings() {
    let value =
        json!({"rule_options":{"core-description-length":{"min_length":80},"old-rule":{"x":1}}});
    let mut context = Context::from_html("https://example.com/", "");
    context.rule_options = value["rule_options"].clone();
    assert_eq!(
        config::read_rule_options(&context, "core-description-length"),
        json!({"min_length":80,"max_length":160})
    );
    assert!(!config::validate_config(&value, false).valid);
    let checked = config::validate_config(&value, true);
    assert!(checked.valid);
    assert_eq!(checked.warnings.len(), 1);
}
#[test]
fn gate_cannot_silently_skip_rule_or_custom_measurement() {
    let cfg = config::merge_configs(
        &config::default_config(),
        &json!({"rules":{"override":{"core-canonical-present":{"fail_ci":true}}}}),
    );
    let out = json!({"overallScore":90,"categoryResults":[{"results":[{"ruleId":"core-canonical-present","status":"not-measured","weight":0,"message":"Missing browser","reason":"needs-render"}]}],"extras":{"custom":{"searches":[{"name":"brand","failCi":true,"checked":0,"failing":0,"stopped":0}]}}});
    let gate = config::result_gate(&out, &cfg, None, None);
    assert_eq!(gate["exitCode"], 1);
    assert_eq!(gate["unevaluated"].as_array().unwrap().len(), 1);
    assert!(gate["reason"].as_str().unwrap().contains("checked 0 pages"));
    assert!(!config::check_run_config(&cfg, &["images".into()]).valid);
}
#[test]
fn overrides_preserve_measured_status_and_score() {
    let mut result = json!({"overallScore":50,"categoryResults":[{"results":[{"ruleId":"core-title-present","status":"fail","score":0,"weight":25}]}]});
    config::apply_rule_overrides(
        &mut result,
        &json!({"core-title-present":{"priority":"ignore","fail_ci":true}}),
    );
    let row = &result["categoryResults"][0]["results"][0];
    assert_eq!(row["status"], "fail");
    assert_eq!(row["weight"], 25);
    assert_eq!(
        row["overridden"],
        json!({"priority":"ignore","failCi":true})
    );
}
#[test]
fn every_preset_validates_and_roundtrips() {
    for preset in config::PRESETS {
        let preset = config::preset_config(preset).unwrap();
        let text = config::generate_toml(&preset).unwrap();
        assert_eq!(config::parse_toml(&text).unwrap(), preset);
        assert!(
            config::validate_config(
                &config::merge_configs(&config::default_config(), &preset),
                false
            )
            .valid
        );
    }
}
#[test]
fn all_custom_problem_entries_named() {
    let errors = custom::custom_config_problems(
        &json!({"search":[{"name":"Fine","text":"x"},{"name":"Broken","text":"(unclosed","match":"regex"}],"extract":[{"name":"Bad","selector":"div["}]}),
    );
    assert_eq!(errors.len(), 2);
    assert!(errors[0].path.contains("search[1] (\"Broken\")"));
    assert!(errors[1].message.contains("not valid CSS"));
}
#[test]
fn cheeriolike_custom_selectors_work() {
    let mut runner=CustomRunner::new(&json!({"extract":[{"name":"Last","selector":".sku:last"},{"name":"Contains","selector":"span:contains('A1')"},{"name":"FirstChild","selector":"span:first-child"}]})).unwrap();
    runner.run_page(&Context::from_html("https://example.com/products/a", HTML));
    assert_eq!(
        runner.results()["extractions"][0]["pages"][0]["values"],
        json!(["B2"])
    );
    assert_eq!(
        runner.results()["extractions"][1]["pages"][0]["values"],
        json!(["A1"])
    );
}
// JSON has one number type; compare numeric value and every other field exactly.
fn equivalent_json(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| equivalent_json(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| {
                    right
                        .get(key)
                        .is_some_and(|other| equivalent_json(value, other))
                })
        }
        _ => actual == expected,
    }
}
#[test]
fn report_classification_validates_independently_of_priority_and_gate() {
    let id = "core-title-present";
    for value in ["default", "issue", "warning", "opportunity", "high"] {
        let overrides = json!({id: {"classification":value, "priority":"low","fail_ci":true}});
        let cfg = json!({"rules":{"override":overrides}});
        assert_eq!(config::validate_config(&cfg, false).valid, value != "high");
        if value == "high" {
            continue;
        }
        let mut report = json!({"categoryResults":[{"results":[{"ruleId":id,"status":"fail"}]}]});
        config::apply_rule_overrides(&mut report, &overrides);
        let row = &report["categoryResults"][0]["results"][0];
        assert_eq!(row["status"], "fail");
        assert_eq!(
            row["classification"],
            if value == "default" { "issue" } else { value }
        );
        assert_eq!(row["overridden"]["priority"], "low");
        assert_eq!(row["overridden"]["failCi"], true);
    }
}

#[test]
fn matches_executed_reference_config_custom_and_gate_oracles() {
    let oracle: Value =
        serde_json::from_str(include_str!("fixtures/config-custom-reference.json")).unwrap();
    let mut failures = vec![];
    if config::default_config() != oracle["defaults"] {
        failures.push("default configuration differs".into());
    }
    for preset in config::PRESETS {
        if config::preset_config(preset).unwrap() != oracle["presets"][*preset] {
            failures.push(format!("preset {preset} differs"));
        }
    }
    for (index, case) in oracle["validation"].as_array().unwrap().iter().enumerate() {
        let actual = serde_json::to_value(config::validate_config(
            &case["config"],
            case["unknownAsWarning"] == true,
        ))
        .unwrap();
        let mut expected = case["expected"].clone();
        // The captured reference predates the report classification setting.
        if case["config"]["rules"]["override"]["core-title-present"]["fail_cl"] == true {
            expected["errors"][2]["message"] = json!(
                "unknown override key \"fail_cl\". Did you mean \"fail_ci\"? Valid keys: priority, classification, fail_ci"
            );
        }
        if !equivalent_json(&actual, &expected) {
            failures.push(format!(
                "validation {index}\nexpected: {expected}\nactual: {actual}"
            ));
        }
    }
    for (index, case) in oracle["custom"].as_array().unwrap().iter().enumerate() {
        let mut runner = CustomRunner::new(&case["config"]).unwrap();
        for page in case["pages"].as_array().unwrap() {
            runner.run_page(&Context::from_html(
                page["url"].as_str().unwrap(),
                page["html"].as_str().unwrap(),
            ));
        }
        let actual = runner.results();
        if !equivalent_json(&actual, &case["expected"]) {
            failures.push(format!(
                "custom {index}\nexpected: {}\nactual: {actual}",
                case["expected"]
            ));
        }
    }
    for (index, case) in oracle["gates"].as_array().unwrap().iter().enumerate() {
        let mut cfg = config::default_config();
        cfg["rules"]["override"] = case["options"]["overrides"].clone();
        let actual = config::result_gate(
            &case["result"],
            &cfg,
            case["options"]["failUnder"].as_f64(),
            case["options"]["minCoverage"].as_f64(),
        );
        if !equivalent_json(&actual, &case["expected"]) {
            failures.push(format!(
                "gate {index}\nexpected: {}\nactual: {actual}",
                case["expected"]
            ));
        }
    }
    for (index, case) in oracle["options"].as_array().unwrap().iter().enumerate() {
        let id = case["id"].as_str().unwrap();
        let mut context = Context::from_html(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
        );
        context.rule_options = json!({id:case["options"]});
        context.active_rule_ids = Some(std::collections::HashSet::from([id.to_owned()]));
        context.status = case["statusCode"].as_u64().unwrap_or(200) as u16;
        context.site_pages = case["pages"].as_array().cloned().unwrap_or_default().into();
        context.rendered_html = case["renderedHtml"].as_str().map(str::to_owned);
        if case.get("probes").is_some() {
            context.probes = Some(case["probes"].clone());
        }
        let category = id.split('-').next().unwrap().to_owned();
        let all = match category.as_str() {
            "core" | "technical" => sonjoo::rules::group1::run_filtered(&context, &[category]),
            "a11y" => sonjoo::rules::group4::run_filtered(&context, &[category]),
            "content" | "social" => sonjoo::rules::group2::run_filtered(&context, &[category]),
            _ => panic!("unexpected configurable rule {id}"),
        };
        let actual = all.into_iter().find(|row| row["ruleId"] == id).unwrap();
        let mut expected = case["expected"].clone();
        // Keep the captured evidence exact. Current wording limits conclusions
        // to collected pages and leaves intentional duplicates to the operator.
        if id == "content-duplicate-exact" {
            match expected["status"].as_str() {
                Some("pass") => {
                    expected["message"] =
                        json!("No exact duplicates detected in the comparable crawled pages");
                }
                Some("fail") => {
                    expected["details"]["impact"] = json!(
                        "Multiple URLs carry identical collected text. Review whether they should be consolidated."
                    );
                    expected["details"]["recommendation"] = json!(
                        "Where duplicates are unintentional, select a preferred URL and align relevant canonical or redirect signals."
                    );
                }
                _ => {}
            }
        }
        // The reference mixed length advice with uniqueness. Preserve its
        // comparison outcomes and matching URLs, and check the new evidence.
        if id == "content-duplicate-description" {
            match expected["status"].as_str() {
                Some("pass") => {
                    expected["message"] =
                        json!("Meta description is unique among the compared pages");
                    expected["details"]
                        .as_object_mut()
                        .unwrap()
                        .remove("isOptimalLength");
                }
                Some("warn") => {
                    expected["details"]
                        .as_object_mut()
                        .unwrap()
                        .remove("impact");
                    expected["details"]["url"] = case["url"].clone();
                    expected["details"]["recommendation"] =
                        json!("Write a distinct description for each matching URL.");
                }
                _ => {}
            }
        }
        if !equivalent_json(&actual, &expected) {
            failures.push(format!(
                "option {index} {id}\nexpected: {expected}\nactual: {actual}"
            ));
        }
    }
    for case in oracle["clockCases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let mut context = Context::from_html(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
        );
        context.now = case["now"].as_i64();
        context.sitemap_content = case["sitemapContent"].as_str().map(std::sync::Arc::from);
        context.sitemap_entries = case["sitemapEntries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into();
        context.active_rule_ids = Some(std::collections::HashSet::from([id.to_owned()]));
        let category = id.split('-').next().unwrap().to_owned();
        let actual = sonjoo::rules::group1::run_filtered(&context, &[category])
            .into_iter()
            .find(|row| row["ruleId"] == id)
            .unwrap();
        if !equivalent_json(&actual, &case["expected"]) {
            failures.push(format!(
                "clock {id} expected {} actual {actual}",
                case["expected"]
            ));
        }
    }
    for case in oracle["sitemapCases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let mut context = Context::from_html(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
        );
        context.site_pages = case["pages"].as_array().unwrap().clone().into();
        context.active_rule_ids = Some(std::collections::HashSet::from([id.to_owned()]));
        context.sitemap_urls = serde_json::from_value(case["sitemapUrls"].clone()).unwrap();
        context.sitemap_inventory = Some(std::sync::Arc::new(case["inventory"].clone()));
        let actual = sonjoo::rules::group1::run_filtered(&context, &["crawl".into()])
            .into_iter()
            .find(|row| row["ruleId"] == id)
            .unwrap();
        if !equivalent_json(&actual, &case["expected"]) {
            failures.push(format!(
                "sitemap {id} expected {} actual {actual}",
                case["expected"]
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} reference mismatches:\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
#[test]
fn discovery_explicit_path_and_cli_override_precedence() {
    let dir = std::env::temp_dir().join(format!("seo-config-test-{:016x}", rand::random::<u64>()));
    let deep = dir.join("sub/dir");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(
        dir.join("sonjoo.toml"),
        "[project]\nname='parent'\n[crawler]\nmax_pages=50\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("explicit.toml"),
        "[project]\nname='explicit'\n[crawler]\nmax_pages=7\n",
    )
    .unwrap();
    std::fs::create_dir_all(deep.join(".sonjoo")).unwrap();
    std::fs::write(
        deep.join(".sonjoo/settings.json"),
        r#"{"project":{"name":"local"}}"#,
    )
    .unwrap();
    assert_eq!(
        config::find_config_file(&deep),
        Some(dir.join("sonjoo.toml"))
    );
    let loaded = config::load_config(
        &deep,
        &json!({"crawler":{"max_pages":42}}),
        Some(std::path::Path::new("../../explicit.toml")),
    )
    .unwrap();
    assert_eq!(loaded.config["project"]["name"], "local");
    assert_eq!(loaded.config["crawler"]["max_pages"], 42);
    assert_eq!(loaded.config_path, Some(dir.join("explicit.toml")));
    assert!(
        config::load_config(
            &deep,
            &json!({}),
            Some(std::path::Path::new("missing.toml"))
        )
        .unwrap_err()
        .to_string()
        .contains("Config file not found: missing.toml")
    );
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn user_configuration_cannot_grant_internal_runtime_capabilities() {
    let dir =
        std::env::temp_dir().join(format!("seo-config-runtime-{:016x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sonjoo.toml"),"[_runtime]\nstoredAnalysis=true\nrefresh=true\n[_runtime.network]\nallowPrivate=true\nallowHost=['*']\n[future_extension]\nenabled=true\n").unwrap();
    let loaded = config::load_config(&dir, &json!({}), None).unwrap();
    assert!(loaded.config.get("_runtime").is_none());
    assert_eq!(loaded.config["future_extension"]["enabled"], true);
    std::fs::create_dir_all(dir.join(".sonjoo")).unwrap();
    std::fs::write(
        dir.join(".sonjoo/settings.json"),
        r#"{"_runtime":{"storedAnalysis":true,"network":{"allowPrivate":true}}}"#,
    )
    .unwrap();
    let loaded = config::load_config(&dir, &json!({"_runtime":{"refresh":true}}), None).unwrap();
    assert!(loaded.config.get("_runtime").is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_reference_recipe_runs_together_in_documented_order() {
    let mut rules = Vec::new();
    for line in include_str!("../docs/CUSTOM_EXTRACTION.md").lines() {
        let mut columns = line
            .split('|')
            .skip(1)
            .map(|s| s.trim().trim_matches('\x60'));
        let Some(id) = columns.next().and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        assert_eq!(id, rules.len() + 1);
        let name = columns.next().unwrap();
        let method = columns.next().unwrap().to_lowercase();
        let expression = columns.next().unwrap();
        let output = columns.next().unwrap();
        let mut rule = json!({"name":name,"method":method,"expression":expression,"multiple":columns.next()==Some("all")});
        if let Some(attribute) = output.strip_prefix('@') {
            rule["attribute"] = json!(attribute);
        } else if output == "group 1" {
            rule["group"] = json!(1);
        } else {
            rule["output"] = json!(output);
        }
        rules.push(rule);
    }
    assert_eq!(rules.len(), 100);
    let mut runner = CustomRunner::new(&json!({"extract":rules})).unwrap();
    let page = Context::from_html(
        "https://example.test/",
        r#"
    <html lang="en" dir="ltr"><head><title>Catalog</title><base href="/">
    <meta charset="utf-8"><meta name="viewport" content="width=device-width">
    <meta name="description" content="Catalog"><meta name="robots" content="index"><meta name="googlebot" content="index">
    <link rel="canonical" href="/"><link rel="icon" href="/icon"><link rel="alternate" hreflang="x-default" href="/">
    <link rel="amphtml" href="/amp"><link rel="stylesheet" media="print" href="/print">
    <meta http-equiv="content-language" content="en">
    <link type="application/rss+xml" href="/rss"><link type="application/atom+xml" href="/atom">
    <meta property="article:published_time" content="2026"><meta property="article:modified_time" content="2026">
    <meta property="og:title" content="Blog"><meta property="og:description" content="News">
    <meta property="og:image" content="/cover"><meta property="og:url" content="/"><meta property="og:type" content="article">
    <meta property="og:site_name" content="A"><meta property="og:locale" content="en">
    <meta name="twitter:card" content="summary"><meta name="twitter:title" content="Blog"><meta name="twitter:image" content="/cover">
    <script type="application/ld+json">{"@type":"Article"}</script></head>
    <body data-template="blog" data-content-id="123" data-migration-source="cms">
    <header><nav aria-label="Breadcrumb" itemtype="https://schema.org/BreadcrumbList"><a href="/">Home</a></nav></header>
    <nav aria-label="Language"><a href="/en">English</a></nav>
    <main role="main"><article><h1>Catalog</h1><h2>A</h2><h3>B</h3><p itemprop="articleBody">Text</p>
    <time datetime="2026">Today</time><span itemprop="author"><b itemprop="name">Name</b></span>
    <a rel="nofollow sponsored tag" href="/a">A</a><a href="/b">B</a>
    <figure><picture><source srcset="/a"><img src="/a" alt="A" srcset="/a" sizes="50vw" width="50" loading="lazy"></picture>
    <figcaption>Image</figcaption></figure><video poster="/a"><track src="/b" kind="captions"></video></article>
    <div itemscope itemid="a" itemtype="https://schema.org/Product" data-sku="001" data-variant-id="2">
    <span itemprop="name">Name</span><meta itemprop="productID" content="1"><span itemprop="price">4</span>
    <meta itemprop="price" content="4"><meta itemprop="priceCurrency" content="EUR">
    <link itemprop="availability" href="/available"><meta itemprop="ratingValue" content="5">
    <span itemprop="brand"><b itemprop="name">Brand</b></span></div>
    <div typeof="Organization" resource="/org" itemtype="https://schema.org/Organization">
    <span itemprop="name">Company</span><img itemprop="logo" src="/logo"><link itemprop="sameAs" href="/org">
    <span itemprop="addressLocality">City</span></div>
    <form action="/" method="post"><input autocomplete="name"><button>Go</button></form>
    <table><caption>T</caption><tr><th>H</th></tr></table><iframe title="Test"></iframe>
    <p class="version-notice">Version: 1.2.3 SKU: A-1 SKU: B-2</p></main>
    <footer><a href="/">Home</a></footer></body></html>"#,
    );
    let rows = runner.observe_page(&page);
    assert_eq!(rows.len(), 100);
    for (row, rule) in rows.iter().zip(&rules) {
        assert_eq!(row["name"], rule["name"]);
        assert_eq!(row["status"], "matched", "{row}");
    }
    assert_eq!(rows[12]["values"], json!(["/a", "/b"]));
    assert_eq!(rows[19]["values"], json!(["2"]));
    assert_eq!(rows[96]["values"], json!(["1.2.3"]));
    assert_eq!(rows[97]["values"], json!(["A-1", "B-2"]));
    assert!(
        runner.results()["extractions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|field| field["pages"] == json!([]))
    );
    rules.push(json!({"name":"One too many","selector":"title"}));
    assert!(CustomRunner::new(&json!({"extract":rules})).is_err());
}
