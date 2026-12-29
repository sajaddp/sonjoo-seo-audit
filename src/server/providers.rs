use super::*;
use anyhow::{Context as _, bail, ensure};
use search_console::Session;
use serde_json::Map;

pub(super) async fn request(app: &App, input: Value) -> Response {
    let Ok(permit) = app.extraction_preview_slots.clone().try_acquire_owned() else {
        return option_error("Busy. Try again shortly.");
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let _stop = CancelOnDrop(cancel.clone());
    let app = app.clone();
    match tokio::task::spawn_blocking(move || {
        let _slot = permit;
        match input["action"].as_str().unwrap_or_default() {
            "connect" | "disconnect" | "analytics" | "status" => analytics(&app, &input),
            "backlinks" => backlinks(&input),
            "reporting" => reporting(&input, &app.store),
            "organic-text" => organic_text(&input, cancel),
            "rank" => rankings(&input),
            "local-check" => crate::browser::lighthouse::run(None, cancel),
            "local" => local(&input, &app.store, cancel),
            "audit-review" => prompts::automatic::status(&app, &input),
            "report-chat" => prompts::chat(&app, input, &cancel),
            "prompt" => prompts::review(&app, input, &cancel),
            "prompt-accounts" | "prompt-connect" | "prompt-select" | "prompt-status"
            | "prompt-disconnect" => prompts::configure(&app, input),
            "psi" => pagespeed(&input, &app.store),
            _ => bail!("Choose a measurement."),
        }
    })
    .await
    {
        Ok(Ok(value)) => good(value),
        Ok(Err(e)) if e.downcast_ref::<StatusCode>() == Some(&StatusCode::TOO_MANY_REQUESTS) => {
            fail(
                StatusCode::TOO_MANY_REQUESTS,
                "provider-quota",
                e.to_string(),
            )
        }
        Ok(Err(e)) => option_error(e),
        Err(_) => option_error("Measurement interrupted."),
    }
}

pub(super) fn response(request: reqwest::blocking::RequestBuilder) -> Result<Value> {
    serde_json::from_slice(&response_bytes(request)?)
        .ok()
        .context("Invalid provider response.")
}

pub(super) fn response_bytes(request: reqwest::blocking::RequestBuilder) -> Result<Vec<u8>> {
    let reply = request
        .send()
        .ok()
        .context("Provider unavailable or timed out.")?;
    let status = reply.status().as_u16();
    let mut bytes = Vec::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    reply
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()
        .context("Incomplete response.")?;
    ensure!(bytes.len() <= LIMIT as usize, "Response too large.");
    match status {
        429 | 403
            if status == 429
                || serde_json::from_slice(&bytes)
                    .is_ok_and(|data| search_console::quota_exceeded(&data)) =>
        {
            return Err(anyhow::Error::msg(StatusCode::TOO_MANY_REQUESTS)
                .context("Quota reached. Retry later."));
        }
        401 | 403 => bail!("Permission denied. Check authorization and property access."),
        200..=299 => (),
        _ => bail!("Provider rejected the request. Check settings and API access."),
    }
    Ok(bytes)
}

fn analytics(app: &App, input: &Value) -> Result<Value> {
    let mut session = app
        .analytics
        .try_lock()
        .ok()
        .context("Analytics is busy.")?;
    session.expire();
    match input["action"].as_str() {
        Some("connect") => {
            return session.connect(
                serde_json::from_value(input["installed"].clone())
                    .ok()
                    .context("Choose a Desktop app client JSON.")?,
                app.port,
                search_console::GA_SCOPE,
            );
        }
        Some("disconnect") => {
            return session.run(
                search_console::Action::Disconnect,
                app.port,
                &app.store,
                "",
                &|| false,
            );
        }
        Some("status") => {
            return Ok(json!({"connected":matches!(*session,Session::Connected{..})}));
        }
        _ => (),
    }
    let Session::Connected { token, .. } = &*session else {
        bail!("Connect Google Analytics first.")
    };
    let property = input["property"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()))
        .context("Use a numeric GA4 property ID.")?;
    let date = |key: &str| {
        input[key]
            .as_str()
            .filter(|s| s.len() == 10 && s.parse::<jiff::civil::Date>().is_ok())
            .context("Choose a valid date.")
    };
    let (start, end) = (date("start")?, date("end")?);
    ensure!(start <= end, "The start must precede the end.");
    let offset = input
        .get("offset")
        .map_or(Some(0), Value::as_u64)
        .filter(|offset| *offset < 20_000 && offset.is_multiple_of(1000))
        .context("Invalid Analytics page offset.")?;
    let data=response(search_console::client()?.post(format!("https://analyticsdata.googleapis.com/v1beta/properties/{property}:runReport")).bearer_auth(token)
        .json(&json!({"dateRanges":[{"startDate":start,"endDate":end}],
            "dimensions":[{"name":"hostName"},{"name":"landingPagePlusQueryString"}],
            "metrics":[{"name":"sessions"},{"name":"keyEvents"}],
            "dimensionFilter":{"filter":{"fieldName":"sessionDefaultChannelGroup","stringFilter":{"matchType":"EXACT","value":"Organic Search"}}},
            "orderBys":[{"metric":{"metricName":"sessions"},"desc":true},
                {"dimension":{"dimensionName":"hostName"}},
                {"dimension":{"dimensionName":"landingPagePlusQueryString"}}],"limit":"1000","offset":offset.to_string()})))?;
    Ok(
        json!({"rows":data["rows"],"total":data["rowCount"],"thresholded":data["metadata"]["subjectToThresholding"],"loss":data["metadata"]["dataLossFromOtherRow"]}),
    )
}

pub(super) fn public_page(raw: &Value) -> Result<url::Url> {
    let url = crate::context::validate_url(raw.as_str().unwrap_or_default())
        .ok()
        .context("Choose an HTTP or HTTPS URL.")?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.domain().is_some_and(|host| {
                let host = host.trim_end_matches('.');
                host.contains('.')
                    && !host.ends_with(".local")
                    && !host.ends_with(".localhost")
                    && host.parse::<std::net::IpAddr>().is_err()
            }),
        "Choose a public URL without credentials."
    );
    Ok(url)
}

fn public_url(raw: &Value) -> Result<url::Url> {
    let url = public_page(raw)?;
    ensure!(
        url.fragment().is_none(),
        "Remove the fragment from the URL."
    );
    Ok(url)
}

fn backlinks(input: &Value) -> Result<Value> {
    let targets = input["urls"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 50)
        .context("Select 1–50 URLs.")?;
    let key = std::env::var("SONJOO_MAJESTIC_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .context("Set SONJOO_MAJESTIC_KEY and restart Sonjoo.")?;
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.append_pair("app_api_key", &key)
        .append_pair("cmd", "GetIndexItemInfo")
        .append_pair("datasource", "fresh")
        .append_pair("items", &targets.len().to_string());
    for (i, u) in targets.iter().enumerate() {
        body.append_pair(&format!("item{i}"), public_url(u)?.as_str());
    }
    let data = response(
        search_console::client()?
            .post("https://api.majestic.com/api/json")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body.finish()),
    )?;
    ensure!(
        data["Code"] == "OK",
        "Majestic could not return metrics. Check permissions and remaining units."
    );
    let entries = data["DataTables"]["Results"]["Data"]
        .as_array()
        .context("No link evidence available.")?;
    let rows: Vec<_> = targets
        .iter()
        .map(|u| {
            let entry = entries
                .iter()
                .find(|r| r["Item"] == *u && r["ResultCode"] == "OK")
                .unwrap_or(&Value::Null);
            json!([
                u,
                entry["ExtBackLinks"],
                entry["RefDomains"],
                entry["TrustFlow"]
            ])
        })
        .collect();
    Ok(json!(rows))
}

fn reporting_key(name: &str) -> Result<String> {
    std::env::var(format!("SONJOO_LOOKER_{name}")).ok().filter(|s|!s.trim().is_empty())
        .context("Configure the Looker Sheets client ID, secret and refresh token before enabling delivery.")
}

fn reporting(input: &Value, store: &Store) -> Result<Value> {
    use rusqlite::OptionalExtension;
    let db = store.connection()?;
    let audit = input["audit"].as_str().context("Select a saved audit.")?;
    let schedule: i64 = db
        .query_row(
            "SELECT id FROM crawl_schedules WHERE source_audit_id=?1 OR id IN
        (SELECT schedule_id FROM crawl_schedule_runs WHERE audit_id=?1)",
            [audit],
            |r| r.get(0),
        )
        .optional()?
        .context("Open the source audit of a saved schedule, or create a schedule here first.")?;
    if input["disable"] == true {
        db.execute(
            "DELETE FROM schedule_delivery WHERE schedule_id=?",
            [schedule],
        )?;
    } else if input["authorize"] == true {
        let sheet = input["sheet"]
            .as_str()
            .filter(|s| {
                (10..=150).contains(&s.len())
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            })
            .context("Use the destination spreadsheet ID.")?;
        ensure!(
            input["score"] == true || input["issues"] == true,
            "Select at least one metric."
        );
        for key in ["CLIENT_ID", "CLIENT_SECRET", "REFRESH_TOKEN"] {
            reporting_key(key)?;
        }
        db.execute("INSERT OR REPLACE INTO schedule_delivery(schedule_id,sheet,score,issues,status) VALUES(?,?,?,?,?)",
            rusqlite::params![schedule,sheet,input["score"]==true,input["issues"]==true,"Waiting for next crawl"])?;
    }
    Ok(db.query_row("SELECT sheet,score,issues,status FROM schedule_delivery WHERE schedule_id=?", [schedule], |r|
        Ok(json!({"sheet":r.get::<_,String>(0)?,"score":r.get::<_,bool>(1)?,"issues":r.get::<_,bool>(2)?,"status":r.get::<_,String>(3)?}))).optional()?.unwrap_or(Value::Null))
}

pub(super) fn deliver(store: Store, run: i64, audit: String, header: &Value) -> Result<()> {
    use rusqlite::OptionalExtension;
    let db = store.connection()?;
    let Some((id, sheet, score, issues)) = db
        .query_row(
            "SELECT d.schedule_id,d.sheet,d.score,d.issues FROM schedule_delivery d
        JOIN crawl_schedule_runs r ON r.schedule_id=d.schedule_id WHERE r.id=?1 AND r.audit_id=?2",
            rusqlite::params![run, audit],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(());
    };
    let scope = header
        .pointer("/extras/crawlIndex/scope/mode")
        .and_then(Value::as_str)
        .unwrap_or(if header["run"]["sitemapOnly"] == true {
            "sitemap"
        } else {
            "linked"
        });
    let (failed, warnings) = db.query_row(
        "SELECT failed_count,warning_count FROM audits WHERE audit_id=?",
        [&audit],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let values = json!([
        audit,
        header["timestamp"],
        scope,
        header["coverage"]["measured"],
        header["coverage"]["attempted"],
        header["completionState"],
        header["run"]["scoringVersion"],
        if score && storage::has_comparable_score_scope(header) {
            &header["overallScore"]
        } else {
            &Value::Null
        },
        issues.then_some(failed),
        issues.then_some(warnings)
    ]);
    db.execute(
        "UPDATE schedule_delivery SET status=? WHERE schedule_id=?",
        rusqlite::params![format!("Sending {audit}"), id],
    )?;
    tokio::task::spawn_blocking(move || {
        let send = || -> Result<()> {
            let client = search_console::client()?;
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("grant_type", "refresh_token")
                .append_pair("client_id", &reporting_key("CLIENT_ID")?)
                .append_pair("client_secret", &reporting_key("CLIENT_SECRET")?)
                .append_pair("refresh_token", &reporting_key("REFRESH_TOKEN")?)
                .finish();
            let auth = response(
                client
                    .post("https://oauth2.googleapis.com/token")
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .body(body),
            )?;
            let token = auth["access_token"]
                .as_str()
                .context("Refresh access was denied.")?;
            let data=response(client.post(format!("https://sheets.googleapis.com/v4/spreadsheets/{sheet}/values/Sonjoo!A:J:append?valueInputOption=RAW&insertDataOption=INSERT_ROWS")).bearer_auth(token)
                .json(&json!({"values":[values]})))?;
            ensure!(
                data["updates"]["updatedRows"] == 1,
                "Google did not confirm delivery."
            );
            Ok(())
        };
        let status = match send() {
            Ok(()) => "Delivered".to_string(),
            Err(e) => format!("Failed · {e}"),
        };
        if let Err(e)=store.connection().and_then(|db|Ok(db.execute("UPDATE schedule_delivery SET status=? WHERE schedule_id=? AND sheet=? AND status=?",
            rusqlite::params![format!("{} · {audit} · {status}",engine::now()),id,sheet,format!("Sending {audit}")])?)){
            eprintln!("Could not record delivery outcome: {e}");
        }
    });
    Ok(())
}

fn device(input: &Value) -> Result<&str> {
    input["device"]
        .as_str()
        .filter(|s| matches!(*s, "mobile" | "desktop"))
        .context("Choose mobile or desktop.")
}

// Importing HTML never loads subresources. A network read requires a separate,
// explicit choice for this URL and cannot follow a redirect outside the preview.
fn organic_text(input: &Value, cancel: Arc<AtomicBool>) -> Result<Value> {
    use crate::context::{Context, Fetcher, RequestOptions};
    let url = public_url(&input["url"])?;
    let html = if let Some(html) = input["html"].as_str() {
        ensure!(html.len() <= 1024 * 1024, "HTML exceeds 1 MiB.");
        html.to_owned()
    } else {
        ensure!(input["fetch"] == true, "No captured HTML.");
        let client = Fetcher::new(&url, 10000)
            .with_network_mode("strict", vec![])
            .restrict_origins(vec![url.origin()])
            .with_cancel(cancel);
        let read = |address: &url::Url| {
            client
                .request(
                    address.as_str(),
                    RequestOptions {
                        follow_redirects: false,
                        retry_rate_limits: false,
                        max_bytes: 1024 * 1024,
                        ..Default::default()
                    },
                )
                .ok()
                .context("Page unavailable, oversized or blocked.")
        };
        let policy = read(&url.join("/robots.txt")?)?;
        match policy.status {
            404 | 410 => (),
            200..=299 => {
                let rules =
                    crate::crawler::RobotsMatcher::new(&policy.html, crate::AUDIT_USER_AGENT);
                ensure!(rules.is_allowed(url.as_str()), "Blocked by robots.txt.");
                let delay = rules.crawl_delay_seconds.unwrap_or_default();
                ensure!(
                    delay <= 5.,
                    "Crawl delay exceeds 5 seconds. Import HTML instead."
                );
                if delay > 0. {
                    std::thread::sleep(std::time::Duration::from_secs_f64(delay));
                }
            }
            _ => bail!("Could not verify robots.txt."),
        }
        let page = read(&url)?;
        ensure!(
            page.status == 200,
            "HTTP {}. Redirects are not followed.",
            page.status
        );
        ensure!(
            page.header("content-type").is_some_and(|s| s
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("text/html")),
            "Expected HTML."
        );
        page.html
    };
    let document = scraper::Html::parse_document(&html);
    let lang = document.root_element().value().attr("lang").unwrap_or("");
    let mut text = String::new();
    let complete = Context::visit_primary_text(&document, |fragment| {
        text.push_str(fragment.unwrap_or("\n"));
        text.len() <= 32000
    });
    text.truncate(text.floor_char_boundary(32000));
    Ok(json!({"text": text, "language":lang, "limited":!complete}))
}

fn rankings(input: &Value) -> Result<Value> {
    let site = public_url(&input["url"])?;
    let param = |name: &str| {
        input[name]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 300)
            .context("Choose a keyword and location.")
    };
    let key = std::env::var("SONJOO_SERPAPI_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .context("Set SONJOO_SERPAPI_KEY and restart Sonjoo.")?;
    let mut url = url::Url::parse("https://serpapi.com/search.json")?;
    url.query_pairs_mut().extend_pairs([
        ("engine", "google"),
        ("q", param("keyword")?),
        ("location", param("location")?),
        ("device", device(input)?),
        ("api_key", &key),
    ]);
    let data = response(search_console::client()?.get(url))?;
    organic_position(&site, &data)
}

fn organic_position(site: &url::Url, data: &Value) -> Result<Value> {
    let rows = data["organic_results"]
        .as_array()
        .filter(|r| {
            !r.is_empty() && r.len() <= 100 && data["search_metadata"]["status"] == "Success"
        })
        .context("No verified results. Check location and quota.")?;
    let mut range = 0;
    for row in rows {
        let mut link = public_page(&row["link"])?;
        link.set_fragment(None);
        let position = row["position"]
            .as_u64()
            .filter(|v| *v > 0)
            .context("Missing ranking position.")?;
        range = range.max(position);
        if site.host_str() == link.host_str() {
            return Ok(
                json!({"position":position,"landing":link,"time":data["search_metadata"]["created_at"]}),
            );
        }
    }
    Ok(json!({"outside":range,"time":data["search_metadata"]["created_at"]}))
}

fn selected_page(input: &Value, store: &Store, section: Section) -> Result<(url::Url, Value)> {
    let url = public_url(&input["url"])?;
    let id = input["audit"].as_str().context("Select a saved audit.")?;
    let (page, _) = store.crawl_url_detail(
        id,
        url_detail::Request {
            url: url.as_str(),
            section,
            offset: 0,
            limit: 1,
        },
    )?;
    let row = page.row.context("Page outside this crawl.")?;
    ensure!(
        row["measurement"] == "measured",
        "Choose a measured page in this crawl."
    );
    Ok((url, page.evidence))
}

fn local(input: &Value, store: &Store, cancel: Arc<AtomicBool>) -> Result<Value> {
    let (url, evidence) = selected_page(input, store, Section::Overview)?;
    let strategy = device(input)?;
    let (entry, run) = store
        .audit_run_snapshot(input["audit"].as_str().unwrap_or_default())?
        .context("Audit unavailable.")?;
    ensure!(
        url.origin() == url::Url::parse(&entry)?.origin(),
        "Select a URL on the audit origin."
    );
    let filters = crate::url_filter::UrlFilter::new(serde_json::from_value(
        run.get("crawlFilters")
            .cloned()
            .unwrap_or_else(|| json!({})),
    )?)?;
    ensure!(
        filters.should_crawl(url.as_str()),
        "URL outside crawl filters."
    );
    // A fresh browser must not follow a new navigation outside the reviewed crawl.
    let mut documents = vec![url.as_str()];
    if let Some(hops) = evidence
        .pointer("/response/redirects")
        .and_then(Value::as_array)
    {
        documents.extend(
            hops.iter()
                .filter(|hop| hop["queryRedacted"] != true)
                .filter_map(|hop| hop["url"].as_str())
                .filter(|s| filters.should_crawl(s)),
        );
    }
    let output = crate::browser::lighthouse::run(Some((&url, strategy, &documents)), cancel)?;
    let mut result = lab(&output["result"], &url, strategy)?;
    for key in ["browser", "runtime", "unavailableRequests"] {
        result[key] = output[key].clone();
    }
    Ok(result)
}

fn pagespeed(input: &Value, store: &Store) -> Result<Value> {
    let (url, _) = selected_page(input, store, Section::Outlinks)?;
    let key = std::env::var("SONJOO_PSI_API_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .context("Set SONJOO_PSI_API_KEY and restart Sonjoo.")?;
    let mut endpoint =
        url::Url::parse("https://www.googleapis.com/pagespeedonline/v5/runPagespeed")?;
    endpoint.query_pairs_mut().extend_pairs([("url",url.as_str()),("strategy",device(input)?),
        ("fields","lighthouseResult(requestedUrl,finalUrl,fetchTime,lighthouseVersion,categories/performance/score,audits,runtimeError)")]);
    let data = response(
        search_console::client()?
            .get(endpoint)
            .timeout(Duration::from_secs(90))
            .header("X-Goog-Api-Key", key),
    )?;
    lab(&data["lighthouseResult"], &url, device(input)?)
}

fn lab(result: &Value, url: &url::Url, strategy: &str) -> Result<Value> {
    ensure!(
        result["runtimeError"].is_null()
            && result["lighthouseVersion"].is_string()
            && result["fetchTime"].is_string(),
        "Lighthouse measurement unavailable."
    );
    ensure!(
        result["requestedUrl"]
            .as_str()
            .and_then(|s| url::Url::parse(s).ok())
            .as_ref()
            == Some(url),
        "Measurement URL does not match."
    );
    let mut diagnostics = Map::new();
    for key in [
        "largest-contentful-paint",
        "cumulative-layout-shift",
        "first-contentful-paint",
        "total-blocking-time",
        "speed-index",
        "server-response-time",
    ] {
        if let Some(value) = result["audits"][key]["numericValue"]
            .as_f64()
            .filter(|n| *n >= 0.)
        {
            diagnostics.insert(key.into(), json!(value));
        }
    }
    let mut scores = Map::new();
    for name in ["performance", "accessibility", "best-practices", "seo"] {
        if let Some(score) = result["categories"][name]["score"].as_f64() {
            scores.insert(name.into(), json!(score));
        }
    }
    Ok(
        json!({"url":url,"final":result["finalUrl"],"device":strategy,"at":result["fetchTime"],
        "version":result["lighthouseVersion"],"scores":scores,"metrics":diagnostics}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reporting_requires_a_schedule_and_explicit_metric_selection() -> Result<()> {
        let home = tempfile::tempdir()?;
        let store = Store::at(home.path().join("audits.db"))?;
        let id = store.save(&json!({"url":"https://example.org/", "crawledPages":1, "categoryResults":[], "run":{"crawl":true}}), "dashboard")?;
        let query = json!({"audit":id});
        assert!(reporting(&query, &store).is_err());
        let db = store.connection()?;
        db.execute("INSERT INTO crawl_schedules(domain,origin,url,options,source_audit_id,interval_hours,next_at)
            VALUES('example.org','https://example.org','https://example.org/','{}',?,24,1)", [&id])?;
        assert!(reporting(&query, &store)?.is_null());
        let mut options = json!({"audit":id,"authorize":true,"sheet":"bad/sheet","score":true});
        assert!(reporting(&options, &store).is_err());
        options["sheet"] = json!("sample_destination");
        options["score"] = json!(false);
        assert!(reporting(&options, &store).is_err());
        db.execute(
            "INSERT INTO schedule_delivery VALUES(1,'sample_destination',1,0,'Delivered')",
            [],
        )?;
        assert_eq!(reporting(&query, &store)?["status"], "Delivered");
        assert!(reporting(&json!({"audit":id,"disable":true}), &store)?.is_null());
        Ok(())
    }

    #[test]
    fn lab_summaries_keep_sources_times_and_units() {
        let url = url::Url::parse("https://a.org/").unwrap();
        let data = json!({"requestedUrl":url,"finalUrl":"https://a.org/b","fetchTime":"2026-12-24T05:23:00Z","lighthouseVersion":"13","audits":{"cumulative-layout-shift":{"numericValue":0.0},"total-blocking-time":{"numericValue":-1}},"categories":{"performance":{"score":0.6}}});
        let row = lab(&data, &url, "desktop").unwrap();
        assert_eq!(row["metrics"]["cumulative-layout-shift"], 0.0);
        assert!(row["metrics"].get("total-blocking-time").is_none());
        assert_eq!(row["final"], "https://a.org/b");
        assert_eq!(row["scores"]["performance"], 0.6);
        assert!(lab(&data, &url.join("/different").unwrap(), "mobile").is_err());
    }
    #[test]
    fn organic_import_reads_only_visible_main_text_without_fetching() {
        let read = |input| organic_text(&input, Arc::new(AtomicBool::new(false)));
        let result = read(json!({"url":"https://example.test/","html":"<html lang='fa'><body>Other<main>متن<script>ignore</script></main>"})).unwrap();
        assert_eq!(result["text"].as_str().unwrap().trim(), "متن");
        assert_eq!(result["language"], "fa");
        assert!(read(json!({"url":"https://example.test/"})).is_err());
        assert!(read(json!({"url":"http://127.0.0.1/","fetch":true})).is_err());
    }

    #[test]
    fn rank_accepts_result_fragments_without_sending_them_to_providers() {
        let data = json!({"search_metadata":{"status":"Success"},"organic_results":[
            {"position":1,"link":"https://other.org/#section"},
            {"position":2,"link":"https://a.org/item#price"}
        ]});
        let site = url::Url::parse("https://a.org/").unwrap();
        let rank = organic_position(&site, &data).unwrap();
        assert_eq!(rank["position"], 2);
        assert_eq!(rank["landing"], "https://a.org/item");
        assert!(public_url(&data["organic_results"][1]["link"]).is_err());
    }

    #[test]
    fn reject_credentialed_or_local_provider_urls() {
        for value in [
            "https://user:pass@a.org",
            "https://127.0.0.1/",
            "http://host.local",
            "http://host.local.",
            "http://docs.localhost",
            "https://docs.localhost.",
            "file:///tmp/test",
        ] {
            assert!(public_url(&json!(value)).is_err());
        }
    }
}
