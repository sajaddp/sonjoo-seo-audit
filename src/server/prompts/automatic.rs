//! One explicitly approved, non-replayable review of new page captures.
use super::*;
use crate::context::Context as Page;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::server) struct Automatic {
    connection_id: String,
    plan: Plan,
    path: String,
    authorized: bool,
}

pub(super) struct Review {
    endpoint: String,
    cancel: Arc<AtomicBool>,
    data: Arc<Mutex<Value>>,
}
impl Drop for Review {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Automatic {
    pub(in crate::server) fn parse(app: &App, input: Value, job: &DashboardRun) -> Result<Self> {
        let review: Self = serde_json::from_value(input)
            .ok()
            .context("Incomplete audit review settings.")?;
        let plan = &review.plan;
        ensure!(
            review.authorized
                && plan.audit == job.options.url
                && job.options.crawl
                && !job.options.staging
                && job.options.seed_urls.is_empty()
                && !job.options.sitemap_only
                && job.config["crawler"]["network_profile"].is_null()
                && job.config["_runtime"]["signIn"].is_null()
                && job.config["crawler"]["record_text"] == true,
            "Authorize visible text for this website crawl only."
        );
        ensure!(
            review.path.starts_with('/')
                && review.path.len() <= 256
                && !review.path.contains(['?', '#'])
                && (1..=100).contains(&plan.request_limit)
                && (1..=1_000_000).contains(&plan.token_limit)
                && (1..=4).contains(&plan.questions.len())
                && plan
                    .questions
                    .iter()
                    .all(|q| !q.trim().is_empty() && q.len() <= 1024 && !sensitive(q))
                && (!plan.provider.metered() || (1..=10000).contains(&plan.cost_cents)),
            "Check the path, questions and spending limits."
        );
        let session = app.ai.try_lock().ok().context("AI settings busy.")?;
        ensure!(
            session
                .connection
                .as_ref()
                .is_some_and(|c| c.connection_id == review.connection_id
                    && c.provider == plan.provider
                    && c.model.as_deref() == Some(&plan.model)
                    && c.rate_per_million == plan.rate_per_million),
            "Check the connected provider and model in Settings."
        );
        Ok(review)
    }

    pub(in crate::server) fn start(
        self,
        app: &App,
        run: &str,
        audit_cancel: Arc<AtomicBool>,
        saved: bool,
    ) -> Option<engine::pipeline::PageObserver> {
        let start = url::Url::parse(&self.plan.audit).ok()?;
        let data = Arc::new(Mutex::new(self.initial()));
        let cancel = Arc::new(AtomicBool::new(false));
        app.ai.blocking_lock().review = Some(Review {
            endpoint: run.into(),
            cancel: cancel.clone(),
            data: data.clone(),
        });
        let app = app.clone();
        let limit = self.plan.request_limit;
        let (tx, rx) = std::sync::mpsc::sync_channel(limit);
        let results = data.clone();
        let id = run.to_owned();
        let stop = cancel.clone();
        tokio::task::spawn_blocking(move || {
            let stopped = || {
                if stop.load(Ordering::Acquire)
                    || audit_cancel.load(Ordering::Acquire)
                    || *app.stream_shutdown.borrow()
                {
                    return true;
                }
                if saved {
                    return false;
                }
                let session = app.inner.lock().unwrap();
                session.state["runId"] != id
                    || session
                        .finished
                        .is_some_and(|t| t.elapsed() > Duration::from_secs(900))
            };
            let state = match sender(&app, Some(json!(self.connection_id)), &stopped) {
                Ok(send) => {
                    process(rx, self.plan, &results, &stopped, send);
                    if stopped() { "cancelled" } else { "complete" }
                }
                Err(_) => "interrupted",
            };
            results.lock().unwrap()["state"] = json!(state);
        });
        let mut queue = Queue::default();
        Some(Box::new(move |page| {
            if !cancel.load(Ordering::Acquire)
                && let Some(sample) = queue.add(page, &start, &self.path, limit, &data)
            {
                // Capacity equals the total authorized request count, so crawling never waits for a model.
                let _ = tx.try_send(sample);
            }
        }))
    }

    fn initial(&self) -> Value {
        json!({"plan":self.plan,"path":self.path,"state":"running","presetVersion":1,
            "reservedCents":0,"reservedTokens":0,"results":[], "excluded":0,"duplicates":0,"unassessed":0,"failed":0,"budgetExhausted":0})
    }
}
pub(in crate::server) fn status(app: &App, input: &Value) -> Result<Value> {
    let session = app.ai.blocking_lock();
    let Some(review) = session
        .review
        .as_ref()
        .filter(|r| input["audit"] == r.endpoint)
    else {
        return Ok(Value::Null);
    };
    if input["cancel"] == true {
        review.cancel.store(true, Ordering::Release);
    }
    let data = review.data.clone();
    drop(session);
    let mut result = data.lock().unwrap();
    if input["cancel"] == true && result["state"] == "running" {
        result["state"] = json!("cancelled");
    }
    Ok(result.clone())
}

fn sensitive(text: &str) -> bool {
    static SECRET: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)(?:bearer\s+|-----BEGIN .*PRIVATE KEY|(?:password|(?:access[_-]?)?token|api[_-]?key|secret|cookie|authorization)["']?\s*[:=]|(?:sk-|AIza|gh[pousr]_)[a-zA-Z0-9_-]{12,})"#,
        ).unwrap()
    });
    SECRET.is_match(text)
}

#[derive(Default)]
struct Queue {
    seen: HashSet<[u8; 32]>,
    urls: HashSet<String>,
}
impl Queue {
    fn add(
        &mut self,
        page: &Page,
        start: &url::Url,
        path: &str,
        limit: usize,
        data: &Mutex<Value>,
    ) -> Option<Sample> {
        let count = |key: &str| {
            let mut out = data.lock().unwrap();
            out[key] = json!(out[key].as_u64().unwrap() + 1);
        };
        let url = &page.url;
        if url.origin() != start.origin()
            || !url.path().starts_with(path)
            || page.redirect_chain.len() > 1
            || page.document_url().as_ref() != url
            || page.private_response()
            || !(200..300).contains(&page.status)
            || page.status == 206
            || !crate::explorer::is_html(
                page,
                page.header("content-type")
                    .unwrap_or_default()
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim(),
            )
            || !url.username().is_empty()
            || url.password().is_some()
        {
            count("excluded");
            return None;
        }
        let mut text = page
            .first("body")
            .map(Page::analysis_sample)
            .unwrap_or_default();
        let limited = text.len() > MAX_BYTES;
        if text.trim().is_empty() || sensitive(&text) {
            count("unassessed");
            return None;
        }
        text.truncate(text.floor_char_boundary(MAX_BYTES.min(text.len())));
        text.shrink_to_fit();
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        if self.urls.contains(url.as_str()) || self.seen.contains(&digest) {
            count("duplicates");
            return None;
        }
        if self.seen.len() >= limit {
            count("budgetExhausted");
            return None;
        }
        self.seen.insert(digest);
        self.urls.insert(url.to_string());
        count("unassessed");
        Some(Sample {
            url: url.to_string(),
            source: "body".into(),
            origin: Some("visible-blocks".into()),
            limited,
            text,
        })
    }
}

fn process(
    pages: impl IntoIterator<Item = Sample>,
    plan: Plan,
    data: &Mutex<Value>,
    stopped: &dyn Fn() -> bool,
    mut send: impl FnMut(&Plan, &str) -> Result<Value>,
) {
    let mut reserved = 0;
    for page in pages {
        if stopped() {
            break;
        }
        let input = prompt_input(&plan, &page);
        let next = reserved + token_estimate(&input);
        let cents = estimate_cost(&plan, next);
        let budget = next > plan.token_limit || cents > plan.cost_cents;
        let reply = if budget {
            Err(anyhow::anyhow!("Budget exhausted"))
        } else {
            send(&plan, &input)
        };
        let mut row = outcome(&page, &plan, reply.as_ref());
        let mut out = data.lock().unwrap();
        if !budget {
            reserved = next;
            out["reservedTokens"] = json!(reserved);
            out["reservedCents"] = json!(cents);
        }
        let outcome = if budget {
            "budgetExhausted"
        } else if row["error"].is_string() {
            "failed"
        } else if row["observations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["state"] == "unassessed")
        {
            "unassessed"
        } else {
            "reviewed"
        };
        if outcome != "unassessed" {
            out["unassessed"] = json!(out["unassessed"].as_u64().unwrap() - 1);
        }
        if matches!(outcome, "failed" | "budgetExhausted") {
            out[outcome] = json!(out[outcome].as_u64().unwrap() + 1);
        }
        row["outcome"] = json!(outcome);
        out["results"].as_array_mut().unwrap().push(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn review() -> Automatic {
        serde_json::from_value(json!({"connectionId":"test","path":"/part","authorized":true,
            "plan":{"provider":"lmstudio","model":"test","audit":"https://example.test/","questions":["Intent?"],
            "requestLimit":14,"tokenLimit":100000,"ratePerMillion":0,"costCents":0}})).unwrap()
    }
    fn row(id: usize) -> Page {
        let mut page = Page::from_html(
            &format!("https://example.test/part{id}"),
            &format!("<body>Full sample {id}</body>"),
        );
        page.redirect_chain
            .push(json!({"url":page.url.as_str(),"statusCode":200}));
        page
    }

    #[test]
    fn one_approved_queue_tracks_partial_results_and_skips_sensitive_text() {
        let review = review();
        let start = url::Url::parse(&review.plan.audit).unwrap();
        let mut queue = Queue::default();
        let data = Mutex::new(review.initial());
        let limit = review.plan.request_limit;
        let pages = (0..15)
            .map(row)
            .chain([
                row(0),
                Page::from_html("https://example.test/part16", "<body>Full sample 1</body>"),
                Page::from_html(
                    "https://example.test/part17",
                    r#"<body>{"password":"secret-fixture"}</body>"#,
                ),
                Page::from_html("https://example.test/part18", "<body></body>"),
                Page::from_html("https://example.test/part19", r#"{"record":"private"}"#),
                Page::from_html("https://example.test/help", "Other"),
                Page::from_html("https://other.test/part0", "Other"),
            ])
            .filter_map(|page| queue.add(&page, &start, &review.path, limit, &data));
        let mut calls = 0;
        process(pages, review.plan, &data, &|| false, |_, text| {
            calls += 1;
            assert!(!text.contains("secret-fixture") && !text.contains("example.test"));
            if calls == 1 {
                anyhow::bail!("timeout")
            }
            let content = if calls == 2 {
                "invalid".into()
            } else {
                json!({"observations":[{"id":1,"state":"supported","answer":"Supported","excerpt":"Full sample"}]}).to_string()
            };
            Ok(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
        });
        let result = data.into_inner().unwrap();
        assert_eq!(calls, 14);
        assert_eq!(result["duplicates"], 2);
        assert_eq!(result["excluded"], 3);
        assert_eq!(result["budgetExhausted"], 1);
        assert_eq!(result["failed"], 1);
        assert_eq!(result["unassessed"], 3);
        assert_eq!(result["results"][13]["outcome"], "reviewed");
    }

    #[test]
    fn shutdown_after_one_response_keeps_evidence_and_stops_dispatch() {
        let review = review();
        let start = url::Url::parse(&review.plan.audit).unwrap();
        let data = Mutex::new(review.initial());
        let mut queue = Queue::default();
        let pages = (0..3)
            .filter_map(|i| queue.add(&row(i), &start, "/", 3, &data))
            .collect::<Vec<_>>();
        let stop = AtomicBool::new(false);
        process(
            pages,
            review.plan,
            &data,
            &|| stop.load(Ordering::Acquire),
            |_, _| {
                assert!(!stop.swap(true, Ordering::Release));
                Ok(json!({}))
            },
        );
        assert_eq!(data.lock().unwrap()["results"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn cancellation_and_budgets_prevent_dispatch() {
        for (cancel, tokens, rate) in [(true, 100000, 0), (false, 1, 0), (false, 100000, 100)] {
            let mut review = review();
            review.plan.token_limit = tokens;
            if rate > 0 {
                review.plan.provider = Provider::Openai;
                review.plan.rate_per_million = rate;
                review.plan.cost_cents = 1;
            }
            let data = Mutex::new(review.initial());
            let page = Queue::default().add(
                &row(0),
                &url::Url::parse(&review.plan.audit).unwrap(),
                "/",
                1,
                &data,
            );
            process(page, review.plan, &data, &|| cancel, |_, _| {
                panic!("unexpected dispatch")
            });
            assert_eq!(
                data.into_inner().unwrap()["budgetExhausted"],
                usize::from(!cancel)
            );
        }
    }
}
