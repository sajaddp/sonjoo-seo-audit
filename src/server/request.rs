use super::*;

pub(super) fn bounded(
    q: &[(String, String)],
    key: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, Box<Response>> {
    let Some(raw) = field(q, key).filter(|s| !s.is_empty()) else {
        return Ok(default);
    };
    let raw_trim = raw.trim();
    let number = if raw_trim.is_empty() {
        0.
    } else if let Some(hex) = raw_trim
        .strip_prefix("0x")
        .or_else(|| raw_trim.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16)
            .map(|n| n as f64)
            .unwrap_or(f64::NAN)
    } else if let Some(binary) = raw_trim
        .strip_prefix("0b")
        .or_else(|| raw_trim.strip_prefix("0B"))
    {
        u64::from_str_radix(binary, 2)
            .map(|n| n as f64)
            .unwrap_or(f64::NAN)
    } else if let Some(octal) = raw_trim
        .strip_prefix("0o")
        .or_else(|| raw_trim.strip_prefix("0O"))
    {
        u64::from_str_radix(octal, 8)
            .map(|n| n as f64)
            .unwrap_or(f64::NAN)
    } else {
        raw_trim.parse::<f64>().unwrap_or(f64::NAN)
    };
    if !number.is_finite() || number.fract() != 0. || number < min as f64 || number > max as f64 {
        return Err(Box::new(api_error(
            StatusCode::BAD_REQUEST,
            "invalid-option",
            format!("\"{key}\" must be an integer between {min} and {max}."),
            None,
            Some(json!({"option":key,"allowed":format!("{min}–{max}"),"received":raw})),
        )));
    }
    Ok(number as usize)
}
pub(super) const RUN_OPTIONS: [&str; 21] = [
    "landingPages",
    "urlList",
    "listFormat",
    "question",
    "crawl",
    "sitemapOnly",
    "discoverSitemaps",
    "maxPages",
    "maxDepth",
    "concurrency",
    "measureCwv",
    "mobile",
    "mobileBudget",
    "simulateInteraction",
    "categories",
    "timeout",
    "save",
    "staging",
    "refresh",
    "ignoreCrawlDelay",
    "maxDuration",
];
pub(super) fn invalid_run_option(option: &str, allowed: Value, received: &Value) -> Box<Response> {
    Box::new(api_error(
        StatusCode::BAD_REQUEST,
        "invalid-option",
        format!("\"{option}\" is not valid."),
        None,
        Some(json!({"option":option,"allowed":allowed,"received":received})),
    ))
}
pub(super) fn parse_run_args(body: &Value) -> Result<AuditOptions, Box<Response>> {
    let object = body
        .as_object()
        .ok_or_else(|| Box::new(option_error("The request body must be a JSON object.")))?;
    let nested = object.get("options").and_then(Value::as_object);
    let raw = nested.unwrap_or(object);
    if raw.get("sitemapOnly") == Some(&Value::Bool(true))
        && raw.get("maxDepth").is_some_and(|v| !v.is_null())
    {
        return Err(Box::new(option_error(
            "A sitemap-only audit does not use a linked crawl depth.",
        )));
    }
    let list = if let Some(input) = raw.get("urlList") {
        let input = input
            .as_str()
            .ok_or_else(|| invalid_run_option("urlList", json!("URL list text"), input))?;
        let csv = match raw.get("listFormat") {
            None => false,
            Some(format) if format == "text" => false,
            Some(format) if format == "csv" => true,
            Some(format) => {
                return Err(invalid_run_option(
                    "listFormat",
                    json!(["text", "csv"]),
                    format,
                ));
            }
        };
        let (valid, invalid) =
            crate::explorer::parse_seeds(input, csv).map_err(|e| Box::new(option_error(e)))?;
        if valid.is_empty() {
            return Err(Box::new(api_error(
                StatusCode::BAD_REQUEST,
                "invalid-option",
                "The list has no valid URLs.",
                None,
                Some(json!({"invalidRows":invalid})),
            )));
        }
        Some((valid, invalid))
    } else {
        None
    };
    let url = list
        .as_ref()
        .map(|(seeds, _)| seeds[0].as_str())
        .or_else(|| {
            object
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        })
        .ok_or_else(|| {
            Box::new(api_error(
                StatusCode::BAD_REQUEST,
                "invalid-option",
                "A \"url\" is required.",
                Some("POST { \"url\": \"https://example.com\" }"),
                Some(json!({"option":"url"})),
            ))
        })?;
    if url.encode_utf16().count() > 2048 {
        return Err(invalid_run_option(
            "url",
            json!("at most 2048 characters"),
            &json!(format!("{} characters", url.encode_utf16().count())),
        ));
    }
    for (k, v) in raw {
        if nested.is_none() && k == "url" {
            continue;
        }
        if !RUN_OPTIONS.contains(&k.as_str()) {
            return Err(invalid_run_option(k, json!(RUN_OPTIONS), v));
        }
    }
    for k in [
        "crawl",
        "sitemapOnly",
        "discoverSitemaps",
        "measureCwv",
        "mobile",
        "simulateInteraction",
        "save",
        "staging",
        "refresh",
        "ignoreCrawlDelay",
    ] {
        if let Some(v) = raw.get(k)
            && !v.is_boolean()
        {
            return Err(invalid_run_option(k, json!("true or false"), v));
        }
    }
    let mut merged = Value::Object(raw.clone());
    if let Some(value) = raw.get("maxPages") {
        merged["maxPages"] =
            json!(
                crate::config::page_budget(value).map_err(|_| invalid_run_option(
                    "maxPages",
                    json!("a positive integer that fits in a page count"),
                    value
                ))?
            );
    }
    for (k, min, max) in [
        ("maxDepth", 0, crate::crawler::MAX_CRAWL_DEPTH),
        ("concurrency", 1, 20),
        ("timeout", 1000, 120000),
        ("maxDuration", 10, 3600),
    ] {
        if let Some(v) = raw.get(k) {
            if k == "maxDepth" && v.is_null() {
                continue;
            }
            if !v.as_f64().is_some_and(|n| {
                n.is_finite() && n.fract() == 0. && n >= min as f64 && n <= max as f64
            }) {
                return Err(invalid_run_option(
                    k,
                    json!(format!("an integer between {min} and {max}")),
                    v,
                ));
            }
            merged[k] = json!(v.as_f64().unwrap() as u64);
        }
    }
    if let Some(v) = raw.get("categories")
        && !v.as_array().is_some_and(|a| a.iter().all(Value::is_string))
    {
        return Err(invalid_run_option(
            "categories",
            json!("an array of category ids"),
            v,
        ));
    }
    merged.as_object_mut().unwrap().remove("urlList");
    merged.as_object_mut().unwrap().remove("listFormat");
    merged["url"] = json!(url);
    if let Some((valid, invalid)) = list.as_ref() {
        merged["crawl"] = json!(true);
        merged["maxPages"] = json!(valid.len());
        merged["seedUrls"] = json!(valid);
        merged["invalidSeeds"] = json!(invalid);
    }
    let mut opts: AuditOptions = {
        merged
            .as_object_mut()
            .expect("audit options object")
            .remove("maxDepth");
        serde_json::from_value(merged).map_err(|e| Box::new(option_error(e)))?
    };
    if !raw.contains_key("measureCwv") {
        opts.measure_cwv = crate::config::DEFAULT_AUDIT_RENDER;
    }
    if !opts.measure_cwv {
        opts.mobile = false;
    }
    if !opts.measure_cwv || opts.crawl {
        opts.simulate_interaction = false;
    }
    opts.url = crate::context::validate_url(&opts.url)
        .map_err(|e| Box::new(option_error(e)))?
        .to_string();
    Ok(opts)
}

// A decimal just below 2.5 can round to exactly 2.5 in binary64.
// Only at that boundary, inspect the original JSON number. Its first
// significant digit is 2, so the second distinguishes 2.499… from 2.5…
// even with a decimal point or exponent in a different position.
pub(super) fn check_memory_minimum(body: &Value, bytes: &[u8]) -> Result<(), Box<Response>> {
    let settings = body.get("options").unwrap_or(body);
    if settings["memoryGiB"].as_f64() != Some(2.5) {
        return Ok(());
    }
    #[derive(serde::Deserialize)]
    struct Fields<'a> {
        #[serde(borrow, rename = "memoryGiB")]
        memory: Option<&'a serde_json::value::RawValue>,
        #[serde(borrow)]
        options: Option<&'a serde_json::value::RawValue>,
    }
    let raw = serde_json::from_slice::<Fields>(bytes)
        .and_then(|fields| match fields.options {
            Some(options) => serde_json::from_str::<Fields>(options.get()),
            None => Ok(fields),
        })
        .map_err(|_| Box::new(option_error("Invalid memory options.")))?;
    let second = raw.memory.and_then(|number| {
        number
            .get()
            .bytes()
            .filter(u8::is_ascii_digit)
            .skip_while(|&b| b == b'0')
            .nth(1)
    });
    if !matches!(second, Some(b'5'..=b'9')) {
        return Err(invalid_run_option(
            "memoryGiB",
            json!("at least 2.5 GiB"),
            &settings["memoryGiB"],
        ));
    }
    Ok(())
}

pub(super) fn landing_preview(store: &Store, input: &Value) -> Response {
    use crate::url_filter::{UrlFilter, UrlFilterOptions};
    let Some(urls) = input["urls"].as_array().filter(|urls| urls.len() <= 500) else {
        return option_error("Preview at most 500 URLs per batch.");
    };
    let request = json!({"url":input["url"], "sourceAuditId":input["sourceAuditId"],
        "crawl":true, "staging":false});
    let job = match resolve_dashboard_run(store, &request) {
        Ok(job) => job,
        Err(error) => return *error,
    };
    if job.config["crawler"]["robots_simulation"].is_object() {
        return option_error("Choose a saved audit without a robots.txt simulation.");
    }
    let Ok(start) = crate::context::validate_url(&job.options.url) else {
        return option_error("Invalid start URL.");
    };
    let options = UrlFilterOptions::from_crawler_config(&job.config["crawler"]);
    let filter = match UrlFilter::new(options) {
        Ok(filter) => filter,
        Err(error) => return option_error(error),
    };
    let normalized = urls.iter().map(|value| {
        let raw = value.as_str()?;
        let url = filter.normalize_url(raw);
        let parsed = crate::context::validate_url(&url).ok()?;
        (url.len() <= 2048
            && parsed.origin() == start.origin()
            && crate::crawler::eligible_resource(&url, start.host_str()?)
            && filter.should_crawl(&url))
        .then_some(url)
    });
    good(json!(normalized.collect::<Vec<_>>()))
}

pub(super) fn resolve_dashboard_run(
    store: &Store,
    body: &Value,
) -> Result<DashboardRun, Box<Response>> {
    let object = body
        .as_object()
        .ok_or_else(|| Box::new(option_error("The request body must be a JSON object.")))?;
    let use_profile = match object.get("useSiteProfile") {
        None | Some(Value::Bool(true)) => true,
        Some(Value::Bool(false)) => false,
        Some(value) => {
            return Err(invalid_run_option(
                "useSiteProfile",
                json!("true or false"),
                value,
            ));
        }
    };
    let profile_id = object
        .get("profileId")
        .map(|value| {
            value.as_i64().filter(|id| *id > 0).ok_or_else(|| {
                invalid_run_option("profileId", json!("a positive profile ID"), value)
            })
        })
        .transpose()?;
    let replayed_from = object
        .get("sourceAuditId")
        .map(|value| {
            value.as_str().filter(|id| valid_id(id)).ok_or_else(|| {
                invalid_run_option("sourceAuditId", json!("a saved audit ID"), value)
            })
        })
        .transpose()?;
    if replayed_from.is_some() && profile_id.is_some() {
        return Err(Box::new(option_error(
            "Choose recorded audit settings or a saved site profile.",
        )));
    }
    if !use_profile && profile_id.is_some() {
        return Err(Box::new(option_error(
            "Choose a saved profile or app defaults.",
        )));
    }
    let raw = object
        .get("options")
        .and_then(Value::as_object)
        .unwrap_or(object);
    let mut overrides = raw.clone();
    if object.contains_key("options") && object.contains_key("memoryGiB") {
        return Err(Box::new(option_error("Put memoryGiB inside options.")));
    }
    // A temporary dashboard choice belongs to the run configuration, never
    // to the site's saved crawl profile. Null explicitly clears a replay cap.
    let capture = overrides.remove("captureMiB");
    let warc = match overrides.remove("warc") {
        Some(Value::Bool(true)) if capture.is_some() => true,
        None | Some(Value::Bool(false)) => false,
        _ => {
            return Err(Box::new(option_error(
                "WARC capture requires an explicit captureMiB budget.",
            )));
        }
    };
    let memory = match overrides.remove("memoryGiB") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => {
            let bytes = value
                .as_f64()
                .filter(|gib| *gib >= 2.5)
                .map(|gib| gib * 1073741824.0)
                .filter(|bytes| *bytes < 2_f64.powi(usize::BITS as i32))
                .ok_or_else(|| {
                    invalid_run_option(
                        "memoryGiB",
                        json!("at least 2.5 GiB and representable in bytes"),
                        &value,
                    )
                })?;
            // A maximum must never round up to the next whole byte.
            Some(Some(bytes as u64))
        }
    };
    if object.get("options").and_then(Value::as_object).is_none() {
        for key in [
            "url",
            "profileId",
            "useSiteProfile",
            "config",
            "sourceAuditId",
        ] {
            overrides.remove(key);
        }
    }
    let clears = ["urlList", "maxDuration", "question"]
        .into_iter()
        .filter(|key| overrides.get(*key).is_some_and(Value::is_null))
        .collect::<Vec<_>>();
    for key in &clears {
        overrides.remove(*key);
    }
    let input = |options: &serde_json::Map<String, Value>| json!({"url":object.get("url"), "options":options});
    if let Some(value) = &capture
        && !value.as_u64().is_some_and(|n| (1..=256).contains(&n))
    {
        return Err(Box::new(option_error("Capture budget must be 1–256 MiB.")));
    }
    let requested = parse_run_args(&input(&overrides))?;
    let origin = profiles::origin(&requested.url).map_err(option_error)?;
    let single_origin = requested
        .seed_urls
        .iter()
        .all(|url| profiles::origin(url).is_ok_and(|value| value == origin));
    if profile_id.is_some() && !single_origin {
        return Err(Box::new(option_error(
            "A saved profile applies only to URLs from its own website origin.",
        )));
    }
    let profile = if replayed_from.is_none() && use_profile && single_origin {
        let lookup = match profile_id {
            Some(id) => store
                .connection()
                .and_then(|connection| profiles::select(&connection, &requested.url, Some(id))),
            None => profiles::default_for(store, &requested.url),
        };
        lookup.map_err(|error| {
            eprintln!("Could not read crawl profiles: {error}");
            Box::new(fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Saved crawl profiles could not be read.",
            ))
        })?
    } else {
        None
    };
    if profile_id.is_some() && profile.is_none() {
        return Err(Box::new(fail(
            StatusCode::NOT_FOUND,
            "profile-not-found",
            "This crawl profile is unavailable for that website.",
        )));
    }

    let merge_options = |mut settings: serde_json::Map<String, Value>| {
        if overrides.contains_key("crawl") || overrides.contains_key("urlList") {
            settings.remove("sitemapOnly");
        }
        if overrides.get("sitemapOnly") == Some(&Value::Bool(true)) {
            settings.remove("discoverSitemaps");
            settings.remove("maxDepth");
        }
        if overrides.contains_key("crawl") && !overrides.contains_key("urlList") {
            settings.remove("urlList");
        }
        if overrides.contains_key("urlList") || overrides.get("crawl") == Some(&Value::Bool(false))
        {
            settings.remove("discoverSitemaps");
        }
        for key in &clears {
            settings.remove(*key);
        }
        if settings.get("maxDuration").is_some_and(Value::is_null) {
            settings.remove("maxDuration");
        }
        settings.extend(overrides.clone());
        let depth = settings.get("maxDepth").cloned();
        let options = parse_run_args(&input(&settings))?;
        Ok::<_, Box<Response>>((options, depth))
    };
    let apply_limits = |config: &mut Value, depth: Option<Value>| {
        if let Some(value) = &capture {
            config["_runtime"]["captureMiB"] = value.clone();
            config["_runtime"]["warc"] = json!(warc);
        }
        match memory {
            Some(Some(bytes)) => config["crawler"]["memory_budget_bytes"] = json!(bytes),
            Some(None) => {
                if let Some(fields) = config["crawler"].as_object_mut() {
                    fields.remove("memory_budget_bytes");
                }
            }
            None => (),
        }
        if let Some(depth) = depth {
            config["crawler"]["max_depth"] = if depth.is_null() {
                Value::Null
            } else {
                json!(depth.as_f64().expect("validated maximum depth") as u64)
            };
        }
    };
    let empty = json!({});
    let temporary = object.get("config").unwrap_or(&empty);
    if let Some(id) = replayed_from {
        let Some((url, run)) = store.audit_run_snapshot(id).map_err(|error| {
            eprintln!("Could not read the recorded audit settings: {error}");
            Box::new(fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Recorded audit settings could not be read.",
            ))
        })?
        else {
            return Err(Box::new(fail(
                StatusCode::NOT_FOUND,
                "not-found",
                "The source audit was not found.",
            )));
        };
        if profiles::origin(&url).map_err(option_error)? != origin {
            return Err(Box::new(option_error(
                "Recorded audit settings apply only to the same website origin.",
            )));
        }
        let Some(recorded) = run["effectiveOptions"].as_object() else {
            return Err(Box::new(fail(
                StatusCode::UNPROCESSABLE_ENTITY,
                "snapshot-unavailable",
                "This audit does not contain a complete settings snapshot.",
            )));
        };
        let mut config = run["effectiveConfig"].clone();
        let Some(fields) = config.as_object_mut() else {
            return Err(Box::new(fail(
                StatusCode::UNPROCESSABLE_ENTITY,
                "snapshot-unavailable",
                "This audit does not contain a complete settings snapshot.",
            )));
        };
        fields.remove("_runtime");
        let mut settings: serde_json::Map<_, _> = recorded
            .iter()
            .filter(|(key, value)| RUN_OPTIONS.contains(&key.as_str()) && !value.is_null())
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        settings.remove("landingPages");
        settings.entry("measureCwv").or_insert(json!(false));
        if let Some(seeds) = recorded
            .get("seedUrls")
            .and_then(Value::as_array)
            .filter(|seeds| !seeds.is_empty())
        {
            let list = seeds
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n");
            settings.insert("urlList".into(), json!(list));
        }
        let (options, depth) = merge_options(settings)?;
        let replay_crosses_origin = options
            .seed_urls
            .iter()
            .any(|url| !profiles::origin(url).is_ok_and(|value| value == origin));
        if replay_crosses_origin
            && (run["siteProfile"].is_object()
                || recorded.get("seedUrls") != Some(&json!(options.seed_urls)))
        {
            return Err(Box::new(option_error(
                "Recorded site settings cannot be used with a different mixed-origin URL list.",
            )));
        }
        let mut config = profiles::merge_config(&config, &empty, temporary, &options.categories)
            .map_err(option_error)?;
        apply_limits(&mut config, depth);
        let mut job = DashboardRun::new(options, config);
        job.replayed_from = Some(id.into());
        job.site_profile = run
            .get("siteProfile")
            .filter(|value| value.is_object())
            .cloned();
        return Ok(job);
    }
    let (options, depth) = if let Some(profile) = &profile {
        merge_options(profile.options.as_object().cloned().unwrap_or_default())?
    } else {
        (requested, overrides.get("maxDepth").cloned())
    };
    let mut config = profiles::merge_config(
        &crate::config::default_config(),
        profile.as_ref().map_or(&empty, |profile| &profile.config),
        temporary,
        &options.categories,
    )
    .map_err(option_error)?;
    apply_limits(&mut config, depth);
    let mut job = DashboardRun::new(options, config);
    job.site_profile = profile.as_ref().map(profiles::Profile::provenance);
    Ok(job)
}

pub(super) fn field<'a>(q: &'a [(String, String)], key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}
