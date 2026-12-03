//! Candidate scoring for captured search eligibility and on-page signals.
use super::{google_directives, robots_allowed, AuditOptions, RuleDefinition};
use crate::context::Context;
use serde_json::{json, Map, Value};

const SIGNALS: [&str; 4] = [
    "core-title-present",
    "core-canonical-valid",
    "core-canonical-conflicting",
    "core-canonical-multiple",
];
const FULL: u64 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Eligibility {
    Observed,
    Blocked(Blocker),
    Unmeasured,
    UnknownApplicability,
    Excluded,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Blocker {
    Noindex,
    Robots,
    HttpStatus,
}

pub(super) struct ScientificScore {
    selected: [bool; SIGNALS.len()],
    page_weight: u64,
    measured_pages: u64,
    blocked: [u64; 3],
    unmeasured_pages: u64,
    unknown_pages: u64,
    excluded_pages: u64,
    earned: u64,
    possible: u64,
    gains: [u64; SIGNALS.len()],
}

pub(super) struct PageScore {
    eligibility: Eligibility,
    observations: [Option<u64>; SIGNALS.len()],
}

impl ScientificScore {
    pub(super) fn new(rules: &[&RuleDefinition]) -> Self {
        let selected = SIGNALS.map(|id| rules.iter().any(|rule| rule.id == id));
        let dimensions = u64::from(selected[0]) + u64::from(selected[1..].contains(&true));
        Self {
            selected,
            page_weight: dimensions * FULL,
            measured_pages: 0,
            blocked: [0; 3],
            unmeasured_pages: 0,
            unknown_pages: 0,
            excluded_pages: 0,
            earned: 0,
            possible: 0,
            gains: [0; SIGNALS.len()],
        }
    }

    pub(super) fn page(&self, context: &Context, options: &AuditOptions) -> PageScore {
        let eligibility = if self.page_weight == 0 {
            Eligibility::Excluded
        } else {
            eligibility(context, options)
        };
        PageScore {
            eligibility,
            observations: [None; SIGNALS.len()],
        }
    }

    pub(super) fn record(&mut self, page: PageScore) {
        match page.eligibility {
            Eligibility::Excluded => self.excluded_pages += 1,
            Eligibility::UnknownApplicability => {
                self.unknown_pages += 1;
                self.possible += self.page_weight;
            }
            Eligibility::Unmeasured => {
                self.unmeasured_pages += 1;
                self.possible += self.page_weight;
            }
            Eligibility::Blocked(blocker) => self.blocked[blocker as usize] += 1,
            Eligibility::Observed => {
                let observed: [_; SIGNALS.len()] = std::array::from_fn(|i| {
                    if self.selected[i] {
                        page.observations[i]
                    } else {
                        Some(FULL)
                    }
                });
                if self.selected[0] {
                    self.earned += observed[0].unwrap_or(0);
                    self.possible += observed[0].unwrap_or(FULL);
                }
                if self.selected[1..].contains(&true) {
                    self.earned += minimum(&observed[1..], 0);
                    self.possible += minimum(&observed[1..], FULL);
                }
                if observed.iter().all(Option::is_some) {
                    self.measured_pages += 1;
                    self.gains[0] += FULL - observed[0].unwrap_or(FULL);
                    let before = minimum(&observed[1..], FULL);
                    for i in 1..SIGNALS.len() {
                        let mut repaired = observed;
                        repaired[i] = Some(FULL);
                        self.gains[i] += minimum(&repaired[1..], FULL) - before;
                    }
                } else {
                    self.unmeasured_pages += 1;
                }
            }
        }
    }

    pub(super) fn score(&self) -> Option<u64> {
        (self.unmeasured_pages == 0 && self.unknown_pages == 0)
            .then(|| points(self.earned, self.denominator()))
            .flatten()
            .map(|score| score.round() as u64)
    }

    fn denominator(&self) -> u64 {
        (self.measured_pages
            + self.blocked.iter().sum::<u64>()
            + self.unmeasured_pages
            + self.unknown_pages)
            * self.page_weight
    }

    pub(super) fn publish(mut self, result: &mut Value, uncaptured_pages: usize) {
        if self.page_weight != 0 {
            self.unmeasured_pages += uncaptured_pages as u64;
            self.possible += uncaptured_pages as u64 * self.page_weight;
        }
        let score = self.score();
        let denominator = self.denominator();
        let blocked_pages = self.blocked.iter().sum::<u64>();
        result["overallScore"] = json!(score);
        result["run"]["scoringRulesSelected"] = json!(self.page_weight != 0);
        result["scoreReliability"] = json!({
            "state": if score.is_some() {
                "measured"
            } else if self.measured_pages + blocked_pages > 0 {
                "incomplete"
            } else {
                "unavailable"
            },
            "measuredPages": self.measured_pages,
            "blockedPages": blocked_pages,
            "blockedBy": {"noindex": self.blocked[0], "robots": self.blocked[1], "httpStatus": self.blocked[2]},
            "unmeasuredPages": self.unmeasured_pages,
            "unknownApplicabilityPages": self.unknown_pages,
            "notApplicablePages": self.excluded_pages,
            "lowerBound": points(self.earned, denominator),
            "upperBound": points(self.possible, denominator),
        });
        let mut impacts = Map::new();
        if score.is_some() {
            for (id, gain) in SIGNALS.into_iter().zip(self.gains) {
                if gain != 0 {
                    impacts.insert(id.into(), json!(points(gain, denominator)));
                }
            }
        }
        result["scoringImpact"] = Value::Object(impacts);
        if let Some(categories) = result["categoryResults"].as_array_mut() {
            for category in categories {
                category["score"] = if category["categoryId"] == "core" {
                    json!(score)
                } else {
                    Value::Null
                };
            }
        }
    }
}

impl PageScore {
    // Keep diagnostic statuses and evidence available even where the score does not use them.
    pub(super) fn record(&mut self, id: &str, row: &mut Value) {
        if self.eligibility == Eligibility::Observed {
            if let Some(i) = SIGNALS.iter().position(|&signal| signal == id) {
                self.observations[i] = match row["status"].as_str() {
                    Some("pass") => Some(FULL),
                    Some("warn") if i == 3 && row["details"]["match"] == true => Some(FULL),
                    Some("warn") => Some(1),
                    Some("fail") => Some(0),
                    // This fixed construct asks whether a misleading declaration exists.
                    // Absence and a valid optional declaration carry identical credit.
                    Some("not-measured") if i == 1 && row["reason"] == "not-applicable" => {
                        Some(FULL)
                    }
                    _ => None,
                };
                if matches!(row["status"].as_str(), Some("pass" | "warn" | "fail")) {
                    row["weight"] = json!(1);
                    return;
                }
            }
        }
        advisory(row);
    }
}

fn minimum(observations: &[Option<u64>], missing: u64) -> u64 {
    observations
        .iter()
        .map(|value| value.unwrap_or(missing))
        .min()
        .unwrap_or(FULL)
}

pub(super) fn advisory(row: &mut Value) {
    row["advisory"] = json!(true);
    row["weight"] = json!(0);
    row["score"] = Value::Null;
}

fn points(earned: u64, possible: u64) -> Option<f64> {
    (possible != 0).then(|| 100. * earned as f64 / possible as f64)
}

fn eligibility(context: &Context, options: &AuditOptions) -> Eligibility {
    if context.header("content-type").is_some_and(|header| {
        let mime = header.split(';').next().unwrap_or("").trim();
        !mime.is_empty()
            && !mime.eq_ignore_ascii_case("text/html")
            && !mime.eq_ignore_ascii_case("application/xhtml+xml")
    }) {
        return Eligibility::Excluded;
    }
    let directives = google_directives(context);
    let excluded = directives.iter().any(|d| d == "noindex" || d == "none");
    // The sitemap can be large. Most observed HTML pages need no intent lookup.
    let public = || !options.staging && crate::rules::group1::sitemap_contains_page(context);
    if excluded {
        return if public() {
            Eligibility::Blocked(Blocker::Noindex)
        } else {
            Eligibility::Excluded
        };
    }
    if context.status != 200 {
        return match context.status {
            429 | 0 => Eligibility::Unmeasured,
            400..=599 if public() => Eligibility::Blocked(Blocker::HttpStatus),
            401 | 403 | 404 | 410 => Eligibility::UnknownApplicability,
            _ => Eligibility::Unmeasured,
        };
    }
    let robots = match (context.robots_response_status, &context.robots_txt) {
        (Some(status), _) if (400..500).contains(&status) && status != 429 => Some(true),
        (None | Some(200), Some(text)) => Some(robots_allowed(text, &context.url, "googlebot")),
        _ => None,
    };
    match robots {
        Some(false) if options.staging => return Eligibility::Excluded,
        Some(false) if public() => return Eligibility::Blocked(Blocker::Robots),
        Some(false) => return Eligibility::UnknownApplicability,
        None => return Eligibility::Unmeasured,
        Some(true) => {}
    }
    if context.html.trim().is_empty() || (options.measure_cwv && context.rendered_html.is_none()) {
        return Eligibility::Unmeasured;
    }
    Eligibility::Observed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accumulator() -> ScientificScore {
        let rules: Vec<_> = super::super::rule_definitions().iter().collect();
        ScientificScore::new(&rules)
    }

    fn publish(observations: &[[Option<u64>; SIGNALS.len()]]) -> Value {
        let mut score = accumulator();
        for &observations in observations {
            score.record(PageScore {
                eligibility: Eligibility::Observed,
                observations,
            });
        }
        let mut result = json!({});
        score.publish(&mut result, 0);
        result
    }

    #[test]
    fn model_10_weighted_outcomes_are_bounded_order_invariant_and_monotone() {
        let healthy = [Some(FULL); SIGNALS.len()];
        assert_eq!(publish(&[healthy])["overallScore"], 100);
        for case in 0..3_u64.pow(SIGNALS.len() as u32) {
            let observations = std::array::from_fn(|i| Some(case / 3_u64.pow(i as u32) % 3));
            let report = publish(&[observations, healthy]);
            let score = report["overallScore"].as_u64().unwrap();
            assert!(score <= 100);
            assert_eq!(report, publish(&[healthy, observations]));
            let replicated = publish(&[observations, healthy, observations, healthy]);
            assert_eq!(report["overallScore"], replicated["overallScore"]);
            assert_eq!(report["scoringImpact"], replicated["scoringImpact"]);
            assert_eq!(replicated["scoreReliability"]["measuredPages"], 4);
            for i in 0..observations.len() {
                let mut repaired = observations;
                repaired[i] = Some(FULL);
                let after = publish(&[repaired, healthy]);
                assert!(after["overallScore"].as_u64().unwrap() >= score);
                let before_points = report["scoreReliability"]["lowerBound"].as_f64().unwrap();
                let after_points = after["scoreReliability"]["lowerBound"].as_f64().unwrap();
                let marginal = report["scoringImpact"][SIGNALS[i]].as_f64().unwrap_or(0.);
                assert!((after_points - before_points - marginal).abs() < 1e-10);

                let mut hidden = observations;
                hidden[i] = None;
                let partial = publish(&[hidden, healthy]);
                assert_eq!(partial["overallScore"], Value::Null);
                let bounds = &partial["scoreReliability"];
                assert!(bounds["lowerBound"].as_f64().unwrap() <= before_points);
                assert!(bounds["upperBound"].as_f64().unwrap() >= before_points);
            }
        }
    }

    #[test]
    fn model_10_staged_and_in_memory_reports_agree() {
        use crate::engine::{
            analyze_contexts_configured, analyze_spooled_contexts, pipeline::PageSpool, Collected,
            SpoolCollected, APPLICABILITY_SCORING_VERSION,
        };
        use std::sync::Arc;

        let url = "https://example.test/";
        let options = AuditOptions {
            url: url.into(),
            crawl: true,
            ..Default::default()
        };
        let mut config = crate::config::default_config();
        config["_runtime"]["scoringVersion"] = json!(APPLICABILITY_SCORING_VERSION);
        config["rules"]["enable"] = json!(SIGNALS);
        let contexts = || {
            [
                ("<title>Guide</title>", url),
                ("", "https://example.test/next"),
            ]
            .map(|(title, url)| {
                let mut page = Context::from_html(
                    url,
                    &format!("<html><head>{title}</head><body>Market guide</body></html>"),
                );
                page.robots_txt = Some("User-agent: *\nDisallow:".into());
                page
            })
        };
        let mut expected = analyze_contexts_configured(
            &options,
            &config,
            Collected {
                attempted: 2,
                pages: contexts().into(),
                ..Default::default()
            },
            Arc::default(),
            |_| {},
        )
        .unwrap();
        let mut pages = PageSpool::new().unwrap();
        for page in contexts() {
            pages.append(page).unwrap();
        }
        let staged = analyze_spooled_contexts(
            &options,
            &config,
            SpoolCollected {
                pages,
                attempted: 2,
                failures: 0,
                crawl_report: Value::Null,
                page_records: Vec::new(),
                crawl_snapshot: None,
            },
            Arc::default(),
            |_| {},
        )
        .unwrap();
        expected["timestamp"] = staged.header["timestamp"].clone();
        assert_eq!(expected["overallScore"], 75);
        assert_eq!(expected["scoringImpact"]["core-title-present"], 25.);
        assert_eq!(staged.to_value().unwrap(), expected);
        crate::reports::summary::prepare(&mut expected);
        assert_eq!(staged.report_summary, expected["reportSummary"]);
    }
}
