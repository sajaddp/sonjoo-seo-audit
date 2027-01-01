use super::{array, category_name, is_evidence_only_category, n, s, scoring_impacts, severity};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn rule_coverage(result: &Value, catalog: usize, selected: Option<usize>) -> Value {
    let mut coverage = RuleCoverage::new(catalog, selected);
    for row in array(result, "categoryResults")
        .iter()
        .flat_map(|c| array(c, "results"))
    {
        coverage.record(row);
    }
    coverage.finish()
}

pub(crate) struct RuleCoverage {
    catalog: usize,
    selected: Option<usize>,
    ids: BTreeSet<String>,
    reasons: BTreeMap<String, u64>,
    measured: u64,
    advisory: u64,
    diagnostics: u64,
    not_applicable: u64,
    unknown_applicability: u64,
    explicit_scoring_roles: bool,
}

impl RuleCoverage {
    pub(crate) fn new(catalog: usize, selected: Option<usize>) -> Self {
        Self {
            catalog,
            selected,
            ids: BTreeSet::new(),
            reasons: BTreeMap::new(),
            measured: 0,
            advisory: 0,
            diagnostics: 0,
            not_applicable: 0,
            unknown_applicability: 0,
            explicit_scoring_roles: false,
        }
    }

    pub(crate) fn record(&mut self, row: &Value) {
        if self.selected.is_none() {
            let id = s(row, "ruleId");
            if !self.ids.contains(id) {
                self.ids.insert(id.to_owned());
            }
        }
        let role = row["scoringRole"].as_str();
        self.explicit_scoring_roles |= role.is_some();
        // Advisory rules keep their advisory scoring role even when out of scope.
        let role = if role == Some("advisory") && row["status"] == "not-measured" {
            match row["reason"].as_str() {
                Some("not-applicable" | "needs-render" | "needs-crawl") => Some("not-applicable"),
                Some("unknown-applicability") => Some("unknown-applicability"),
                _ => role,
            }
        } else {
            role
        };
        match role {
            Some("not-applicable") => {
                self.not_applicable += 1;
                return;
            }
            Some("unknown-applicability") => {
                self.unknown_applicability += 1;
                return;
            }
            Some("diagnostic") if row["status"] != "not-measured" => {
                self.diagnostics += 1;
                return;
            }
            _ => {}
        }
        if super::status(row) == "not-measured" || role == Some("unmeasured") {
            let reason = row["reason"].as_str().unwrap_or("unspecified");
            if let Some(count) = self.reasons.get_mut(reason) {
                *count += 1;
            } else {
                self.reasons.insert(reason.to_owned(), 1);
            }
        } else if row["advisory"] == true {
            self.advisory += 1;
        } else {
            self.measured += 1;
        }
    }

    pub(crate) fn finish(&self) -> Value {
        let mut coverage = json!({"catalogSize":self.catalog,"selectedRules":self.selected.unwrap_or(self.ids.len()),
            "measuredResults":self.measured,"advisoryResults":self.advisory,
            "notMeasuredResults":self.reasons.values().sum::<u64>(),"unmeasuredReasons":self.reasons,
            "inferred":self.selected.is_none()});
        if self.explicit_scoring_roles {
            coverage["diagnosticResults"] = json!(self.diagnostics);
            coverage["notApplicableResults"] = json!(self.not_applicable);
            coverage["unknownApplicabilityResults"] = json!(self.unknown_applicability);
        }
        coverage
    }
}

#[derive(Default)]
struct Fix {
    severity: u8,
    pages: AffectedPages,
    example: Option<Value>,
}

// Repeated site observations describe one inventory, not each page hosting the result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TargetScope {
    pub affected: Option<u64>,
    pub checked: Option<u64>,
}

impl TargetScope {
    pub fn record(current: &mut Option<Self>, row: &Value) {
        if let Some(scope) = target_scope(row) {
            *current = Some(match *current {
                Some(previous) if previous != scope => Self {
                    affected: None,
                    checked: None,
                },
                _ => scope,
            });
        }
    }

    pub fn apply(self, action: &mut Value) {
        action["affectedUrls"] = json!(self.affected);
        action["checkedUrls"] = json!(self.checked);
        action["targetScope"] = json!("site");
    }
}

pub(crate) fn target_scope(row: &Value) -> Option<TargetScope> {
    if !matches!(s(row, "status"), "warn" | "fail") {
        return None;
    }
    site_targets(s(row, "ruleId"), &row["details"])
}

pub(crate) fn site_targets(rule: &str, d: &Value) -> Option<TargetScope> {
    let count = |key: &str| d[key].as_u64();
    let (affected, checked) = match rule {
        "crawl-sitemap-non-200" => (
            ["clientErrorCount", "serverErrorCount", "redirectCount"]
                .into_iter()
                .try_fold(0_u64, |total, key| total.checked_add(count(key)?)),
            count("checkedCount"),
        ),
        "crawl-sitemap-non-canonical" => {
            (count("canonicalisedCount"), count("canonicalCheckedCount"))
        }
        "crawl-sitemap-disallowed" => (
            count("disallowedCount"),
            count("sitemapUrlCount").and_then(|n| n.checked_sub(count("uncheckedRobotsCount")?)),
        ),
        "crawl-sitemap-duplicate-urls" => (count("duplicateCount"), count("uniqueUrls")),
        "crawl-sitemap-cross-duplicates" => (count("duplicateCount"), count("trackedUrlCount")),
        "crawl-sitemap-orphan-urls" => (count("orphanCount"), count("eligibleCount")),
        "crawl-sitemap-domain" => (
            count("invalidCount")
                .filter(|_| d["uniqueUrls"] == d["totalUrls"] && count("totalUrls").is_some()),
            count("totalUrls"),
        ),
        "crawl-sitemap-url-limit"
        | "crawl-sitemap-size-limit"
        | "crawl-sitemap-in-robotstxt"
        | "crawl-sitemap-lastmod"
        | "crawl-crawl-delay"
        | "technical-robots-txt-exists"
        | "technical-robots-txt-valid"
        | "technical-sitemap-exists"
        | "technical-sitemap-valid"
        | "technical-404-page"
        | "security-security-txt" => (None, None),
        _ => return None,
    };
    Some(TargetScope { affected, checked })
}

#[derive(Default)]
struct AffectedPages {
    targets: Option<TargetScope>,
    counts: (u64, u64, u64),
    missing_page_url: bool,
    representative_row: bool,
}

impl AffectedPages {
    fn record(&mut self, row: &Value) {
        TargetScope::record(&mut self.targets, row);
        self.missing_page_url |= !row["details"]["pageUrl"].is_string();
        self.representative_row |= row["samplePages"].is_array() || row["affectedPages"].is_u64();
    }

    fn exact(&self, result: &Value) -> bool {
        !self.representative_row
            && result["coverage"]["detail"] != "aggregated"
            && (!self.missing_page_url
                || (result["crawledPages"] == 1
                    && result["url"].as_str().is_some_and(|url| !url.is_empty())))
    }

    fn add_severity(&self, action: &mut Value, result: &Value, failed: u64, warned: u64) {
        if let Some(scope) = self.targets {
            scope.apply(action);
        } else if self.exact(result) {
            action["failedPages"] = json!(failed);
            action["warningPages"] = json!(warned);
        }
    }
}

#[derive(Default)]
struct Repair {
    fix: Fix,
    direct_evidence: bool,
    priority_reason: Option<&'static str>,
    cause: Option<Cause>,
    broken_destinations: u64,
    sampled_destinations: bool,
    has_scored: bool,
    has_diagnostic: bool,
}

impl Repair {
    fn record(&mut self, row: &Value, rank: u8) {
        let details = &row["details"];
        self.has_scored |= row["scoringRole"] == "measured";
        self.has_diagnostic |= row["scoringRole"] == "diagnostic";
        let direct_evidence = details.as_object().is_some_and(|fields| {
            fields.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "pageUrl" | "impact" | "recommendation" | "suggestion"
                )
            })
        });
        let reason = priority_reason(row);
        let first = self.fix.example.is_none();
        if first
            || (
                reason.is_none(),
                rank,
                !direct_evidence,
                s(details, "pageUrl"),
            ) < (
                self.priority_reason.is_none(),
                self.fix.severity,
                !self.direct_evidence,
                self.fix
                    .example
                    .as_ref()
                    .map_or("", |example| s(&example["details"], "pageUrl")),
            )
        {
            self.fix.example = Some(json!({
                "status":row["status"],"message":row["message"],"scoringRole":row["scoringRole"],
                "classification":row["classification"],"overridden":{"priority":row["overridden"]["priority"],"classification":row["overridden"]["classification"]},
                "details":{"pageUrl":details["pageUrl"],"impact":details["impact"],
                    "recommendation":details["recommendation"],"suggestion":details["suggestion"]},
            }));
            self.fix.severity = rank;
            self.direct_evidence = direct_evidence;
            self.priority_reason = reason;
        }
        if first {
            self.cause = Cause::from_row(row);
        } else if self.cause.is_some() && self.cause != Cause::from_row(row) {
            // Do not collapse a rule whose other rows would lose their own repair.
            self.cause = None;
        }
        if matches!(
            s(row, "ruleId"),
            "links-broken-internal" | "links-external-valid"
        ) {
            let links = array(details, "brokenLinks");
            self.sampled_destinations |= details["brokenCount"].as_u64()
                != Some(links.len() as u64)
                || links.iter().any(|target| s(target, "href").is_empty());
        }
        self.fix.pages.record(row);
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    Broken(String, u16),
    Redirect(String, String),
    Title(String),
    SecurityHeaders {
        origin: String,
        priority: &'static str,
    },
}

impl Cause {
    fn from_row(row: &Value) -> Option<Self> {
        let d = &row["details"];
        let page = d["pageUrl"].as_str()?;
        if security_header(s(row, "ruleId")) {
            return Some(Self::SecurityHeaders {
                origin: crate::context::validate_url(page)
                    .ok()?
                    .origin()
                    .ascii_serialization(),
                priority: repair_preference(row).0,
            });
        }
        let one = |list: &str| {
            let entries = array(d, list);
            (entries.len() == 1).then(|| &entries[0])
        };
        let address = |value: &Value| {
            crate::context::validate_url(value.as_str()?)
                .ok()
                .map(String::from)
        };
        let (target, status) = match s(row, "ruleId") {
            "links-broken-internal" | "links-external-valid" if d["brokenCount"] == 1 => {
                let link = one("brokenLinks")?;
                (&link["href"], &link["statusCode"])
            }
            "images-broken" if d["brokenCount"] == 1 => {
                let image = one("brokenImages")?;
                (&image["src"], &image["status"])
            }
            "i18n-hreflang-to-broken" if d["brokenCount"] == 1 => {
                let link = one("errorUrls")?;
                (&link["href"], &link["statusCode"])
            }
            "redirect-resource-broken" if d["brokenCount"] == 1 => {
                let item = one("resources")?;
                (&item["url"], &item["finalStatusCode"])
            }
            "crawl-canonical-redirect" if d["redirects"] == false => {
                (&d["canonical"], &d["statusCode"])
            }
            "crawl-canonical-redirect"
                if d["redirects"] == true && d["finalStatusCode"].is_null() =>
            {
                return Some(Self::Redirect(
                    address(&d["canonical"])?,
                    address(&d["finalUrl"])?,
                ));
            }
            "redirect-navigation-chain" => {
                return Some(Self::Redirect(
                    address(&d["sourceUrl"])?,
                    address(&d["finalUrl"])?,
                ));
            }
            "links-redirect-chains" => {
                let link = if d["redirectingLinkCount"] == 1 {
                    one("redirectingLinks")?
                } else if d["longChainCount"] == 1 && d["shortChainCount"] == 0 {
                    one("longChains")?
                } else {
                    return None;
                };
                let last = array(link, "hops").last()?;
                if !matches!(last["statusCode"].as_u64(), Some(200..=299)) {
                    return None;
                }
                return Some(Self::Redirect(
                    address(&link["url"])?,
                    address(&link["finalUrl"])?,
                ));
            }
            "core-title-unique" if n(d, "duplicateCount") > 0 => {
                let title = d["title"].as_str()?.trim();
                return (!title.is_empty() && title.len() <= 512)
                    .then(|| Self::Title(title.to_owned()));
            }
            _ => return None,
        };
        let code = u16::try_from(status.as_u64()?).ok()?;
        if !matches!(code, 404 | 410) {
            return None;
        }
        Some(Self::Broken(address(target)?, code))
    }
}

fn security_header(rule: &str) -> bool {
    matches!(
        rule,
        "security-hsts"
            | "security-csp"
            | "security-x-frame-options"
            | "security-x-content-type-options"
            | "security-permissions-policy"
            | "security-referrer-policy"
            | "security-coop"
    )
}

fn repair_preference(row: &Value) -> (&'static str, u8) {
    match s(&row["overridden"], "priority") {
        "high" => ("high", 0),
        "low" => ("low", 2),
        _ => ("normal", 1),
    }
}

fn priority_reason(row: &Value) -> Option<&'static str> {
    let details = &row["details"];
    match s(row, "accessBlocker") {
        "noindex" => Some("A page intended for search tells crawlers not to index it."),
        "robots" => Some("Robots.txt blocks crawling of a page intended for search."),
        "emptyHtml" => Some("A public page returned an empty HTML response."),
        "httpStatus" => Some("An HTTP error prevented access to a public page."),
        _ => match s(row, "ruleId") {
            "technical-server-error"
                if matches!(details["statusCode"].as_u64(), Some(500..=599)) =>
            {
                Some("The server returned a 5xx error when this page was requested.")
            }
            "security-password-http"
                if details["isHttps"] == false
                    && details["passwordInputCount"]
                        .as_u64()
                        .is_some_and(|count| count > 0) =>
            {
                Some("A password field is exposed on an unsecured HTTP page.")
            }
            "security-mixed-content" if details["hasActiveMixed"] == true => {
                Some("An HTTPS page references active content over HTTP.")
            }
            _ => None,
        },
    }
}

fn verification_step(rule: &str) -> Option<&'static str> {
    match rule {
        "technical-soft-404" => Some(
            "Open the page and check whether the expected content is missing. Restore it if needed. If the page is gone, return HTTP 404 or 410.",
        ),
        "crawl-noindex-in-sitemap" => Some(
            "Should this URL appear in search? If yes, check the noindex directive before removing it. If no, remove the URL from the sitemap.",
        ),
        _ => None,
    }
}

// Use the same evidence rules for the summary and optional search exposure.
pub(crate) fn repair_roles(row: &Value) -> (bool, bool) {
    let status = s(row, "status");
    let rule = s(row, "ruleId");
    if row["advisory"] == true
        || !matches!(status, "fail" | "warn")
        || row["overridden"]["priority"] == "ignore"
    {
        return (false, false);
    }
    let scored_fix = row["weight"] != 0
        && row["scoringRole"]
            .as_str()
            .is_none_or(|role| role == "measured");
    let repair = match row["scoringRole"].as_str() {
        Some("measured") => true,
        Some("diagnostic") => actionable_diagnostic(row, rule),
        None => scored_fix,
        _ => false,
    };
    (scored_fix, repair)
}

fn actionable_diagnostic(row: &Value, rule: &str) -> bool {
    let details = &row["details"];
    if row["accessBlocker"].is_string() {
        return true;
    }
    // Length targets and optional absences are observations without a
    // verified repair. Keep them in Findings and the recorded evidence.
    match rule {
        "core-robots-meta" | "crawl-indexability-conflict" => return false,
        "technical-soft-404" => {
            return details["statusCode"] == 200 && !array(details, "indicators").is_empty();
        }
        "crawl-noindex-in-sitemap" => {
            return details["isNoindexed"] == true && details["isInSitemap"] == true;
        }
        "content-word-count"
        | "content-reading-level"
        | "content-keyword-stuffing"
        | "content-heading-length"
        | "content-text-html-ratio"
        | "content-title-pixel-width"
        | "content-description-pixel-width"
        | "core-title-length"
        | "core-description-length"
        | "core-canonical-present"
        | "schema-present"
        | "social-share-buttons"
        | "social-profiles" => return false,
        "social-twitter-card" if details["found"] == false => return false,
        "social-og-url-canonical"
            if details["hasOgUrl"] != true || details["hasCanonical"] != true =>
        {
            return false;
        }
        _ => {}
    }
    [
        s(details, "recommendation"),
        s(details, "suggestion"),
        super::fix(rule),
    ]
    .into_iter()
    .any(|instruction| !instruction.trim().is_empty())
}

fn repair_impact<'a>(row: &'a Value, rule: &str, category: &str) -> &'a str {
    match rule {
        "technical-soft-404" => {
            return "The page returns HTTP 200 but looks like an error page. The wording alone cannot confirm that the content is missing.";
        }
        "crawl-noindex-in-sitemap" => {
            return "The sitemap lists this URL, but noindex asks search engines to exclude it. The intended behavior is unknown.";
        }
        "core-title-present" | "js-rendered-title" => {
            return "A page title helps readers identify a page in search results, browser tabs and bookmarks.";
        }
        "links-broken-internal" => {
            return "Visitors and crawlers following these links encounter an error instead of reaching the destination.";
        }
        "core-title-unique" => {
            return "Distinct titles help readers and search engines tell these pages apart.";
        }
        _ => {}
    }
    let impact = s(&row["details"], "impact");
    if !impact.trim().is_empty() {
        return impact;
    }
    match category {
        "security" => {
            "The recorded security condition can affect the safety of visitors or site data."
        }
        "a11y" => {
            "The recorded accessibility condition can make the affected content harder to use."
        }
        "perf" => "The recorded performance condition can add work or waiting when the page loads.",
        "links" | "redirect" | "crawl" => {
            "This condition can affect how users or search engines reach the affected URLs."
        }
        "schema" => {
            "Invalid or missing information can affect how search engines interpret the relevant page content."
        }
        _ => {
            "This condition affects a technical check on the audited pages. Review the recorded evidence to see its scope."
        }
    }
}

#[derive(Default)]
struct CategorySummary {
    fixes: BTreeMap<String, Fix>,
    repairs: BTreeMap<String, Repair>,
    observations: BTreeMap<String, Observation>,
    inconsistent_headers: BTreeSet<String>,
}

#[derive(Default)]
struct Observation {
    observed: usize,
    unmeasured: usize,
    example: Option<Value>,
}

impl Observation {
    fn record(&mut self, row: &Value) {
        let status = s(row, "status");
        let measured = status != "not-measured";
        self.observed += usize::from(measured);
        self.unmeasured += usize::from(!measured);
        // Keep one representative observation per rule, preferring collected evidence.
        let priority = |status| (status == "not-measured", severity(status));
        if self
            .example
            .as_ref()
            .is_none_or(|example| priority(status) < priority(s(example, "status")))
        {
            self.example = Some(json!({
                "ruleId":row["ruleId"],"status":status,"message":row["message"],"pageUrl":row["details"]["pageUrl"],
                "details":evidence_lines(&row["details"]),
            }));
        }
    }
}

#[derive(Default)]
pub(crate) struct ReportSummary {
    categories: Vec<CategorySummary>,
    audience: Option<rusqlite::Connection>,
    groups: BTreeMap<String, Value>,
    last_url: Option<(String, i64)>,
    error: Option<anyhow::Error>,
}

impl ReportSummary {
    // Two bits each for fixes and repairs. Keep a separate identity for
    // missing page URLs until we see the report URL (possibly after the rows).
    fn mark(
        &mut self,
        category: usize,
        rule: &str,
        url: Option<&str>,
        mask: u8,
        broken: &[Value],
    ) -> anyhow::Result<()> {
        if self.audience.is_none() {
            let db = crate::resource::scratch()?;
            db.execute_batch(
                "CREATE TABLE urls(id INTEGER PRIMARY KEY,url TEXT UNIQUE);
                CREATE TABLE broken_targets(category INTEGER,rule TEXT,url TEXT,
                PRIMARY KEY(category,rule,url)) WITHOUT ROWID;
                CREATE TABLE audience(category INTEGER,rule TEXT,page INTEGER,mask INTEGER,
                PRIMARY KEY(category,rule,page)) WITHOUT ROWID",
            )?;
            self.audience = Some(db);
        }
        let db = self.audience.as_ref().unwrap();
        if !broken.is_empty() {
            let mut add =
                db.prepare_cached("INSERT OR IGNORE INTO broken_targets VALUES(?1,?2,?3)")?;
            for target in broken {
                if let Some(href) = target["href"].as_str().filter(|s| !s.is_empty()) {
                    add.execute(rusqlite::params![category, rule, href])?;
                }
            }
        }
        let page = if let Some(url) = url {
            if let Some((_, id)) = self.last_url.as_ref().filter(|(last, _)| last == url) {
                *id
            } else {
                db.prepare_cached("INSERT OR IGNORE INTO urls(url) VALUES(?1)")?
                    .execute([url])?;
                let id = db
                    .prepare_cached("SELECT id FROM urls WHERE url=?1")?
                    .query_row([url], |r| r.get(0))?;
                self.last_url = Some((url.to_owned(), id));
                id
            }
        } else {
            0
        };
        db.prepare_cached(
            "INSERT INTO audience VALUES(?1,?2,?3,?4)
            ON CONFLICT(category,rule,page) DO UPDATE SET mask=mask|excluded.mask",
        )?
        .execute(rusqlite::params![category, rule, page, mask])?;
        Ok(())
    }

    pub(crate) fn resolve(&mut self, result: &Value) -> anyhow::Result<()> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        let Some(db) = self.audience.take() else {
            return Ok(());
        };
        if let Some(url) = result["url"].as_str() {
            db.execute("INSERT OR IGNORE INTO urls(url) VALUES(?1)", [url])?;
            db.execute("INSERT INTO audience SELECT category,rule,(SELECT id FROM urls WHERE url=?1),mask
                FROM audience WHERE page=0 ON CONFLICT(category,rule,page) DO UPDATE SET mask=mask|excluded.mask",[url])?;
        }
        let mut stmt = db.prepare(
            "SELECT category,rule,sum((mask&3)!=0),sum(mask&1),sum((mask&2)!=0),
            sum((mask&12)!=0),sum((mask&4)!=0),sum((mask&8)!=0)
            FROM audience WHERE page!=0 GROUP BY category,rule",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let cat = &mut self.categories[row.get::<_, usize>(0)?];
            let rule = row.get_ref(1)?.as_str()?;
            if let Some(fix) = cat.fixes.get_mut(rule) {
                fix.pages.counts = (row.get(2)?, row.get(3)?, row.get(4)?);
            }
            if let Some(repair) = cat.repairs.get_mut(rule) {
                repair.fix.pages.counts = (row.get(5)?, row.get(6)?, row.get(7)?);
            }
        }
        let mut targets =
            db.prepare("SELECT category,rule,count(*) FROM broken_targets GROUP BY category,rule")?;
        let mut counts = targets.query([])?;
        while let Some(row) = counts.next()? {
            let cat = &mut self.categories[row.get::<_, usize>(0)?];
            if let Some(repair) = cat.repairs.get_mut(row.get_ref(1)?.as_str()?) {
                repair.broken_destinations = row.get(2)?;
            }
        }
        let mut related: BTreeMap<(&Cause, &str), Vec<&str>> = BTreeMap::new();
        for category in &self.categories {
            for (id, repair) in &category.repairs {
                if repair.fix.pages.exact(result)
                    && let Some(cause) = &repair.cause
                {
                    if category.inconsistent_headers.contains(id) {
                        continue;
                    }
                    let class = repair
                        .fix
                        .example
                        .as_ref()
                        .map_or("", |r| s(&r["overridden"], "classification"));
                    related.entry((cause, class)).or_default().push(id);
                }
            }
        }
        // Count each source once across rules. Page evidence stays on disk.
        for ((cause, _), mut ids) in related {
            if matches!(cause, Cause::SecurityHeaders { .. }) && ids.len() < 2 {
                continue;
            }
            ids.sort_unstable();
            let mut query = db.prepare_cached(
                "SELECT u.url,max(a.mask&4)>0,max(a.mask&8)>0
                FROM audience a JOIN urls u ON u.id=a.page
                WHERE a.rule IN (SELECT value FROM json_each(?1)) AND (a.mask&12)!=0
                GROUP BY a.page ORDER BY u.url",
            )?;
            let mut records = query.query([serde_json::to_string(&ids)?])?;
            let (mut count, mut failed, mut warned) = (0u64, 0u64, 0u64);
            let mut examples = Vec::new();
            while let Some(record) = records.next()? {
                count += 1;
                failed += record.get::<_, u64>(1)?;
                warned += record.get::<_, u64>(2)?;
                if examples.len() < 5 {
                    examples.push(record.get::<_, String>(0)?);
                }
            }
            if count < 2 && ids.len() < 2 {
                continue;
            }
            let mut group = json!({"affectedRuleIds":ids,"affectedUrlExamples":examples,
                "affectedUrls":count,"failedPages":failed,"warningPages":warned});
            match cause {
                Cause::SecurityHeaders { .. } => {
                    group["ruleName"] = json!("Review server security headers");
                    group["hypothesis"] = json!(
                        "These header issues appeared on the same origin. Check whether the pages share a server or CDN configuration."
                    );
                    group["recommendation"] = json!(
                        "Review each affected header in the server or CDN response policy. Test the changes on the affected pages and rerun the audit."
                    );
                }
                Cause::Title(_) => {
                    group["hypothesis"] = json!(
                        "The repeated title may come from a shared template. Check the title source on each page before changing it."
                    )
                }
                Cause::Broken(url, status) => {
                    let kind = if ids == ["links-broken-internal"] {
                        "broken-link-target"
                    } else {
                        "broken-resource"
                    };
                    group["sharedCause"] = json!({"kind":kind,"url":url,"statusCode":status});
                    group["recommendation"] = json!(
                        "Restore the missing destination or update each affected reference to a working URL. Verify the response and rerun all affected checks."
                    );
                }
                Cause::Redirect(url, destination) => {
                    group["sharedCause"] =
                        json!({"kind":"redirect-target","url":url,"finalUrl":destination});
                    group["recommendation"] = if ids.contains(&"redirect-navigation-chain") {
                        json!(format!(
                            "Redirect {url} directly to {destination} and update the affected links."
                        ))
                    } else {
                        json!(
                            "Confirm the final destination and point each affected reference directly to it."
                        )
                    };
                }
            }
            if ids.len() > 1 {
                group["estimatedPoints"] = Value::Null;
                group["status"] = json!(if failed > 0 { "fail" } else { "warn" });
                let roles: BTreeSet<_> = self
                    .categories
                    .iter()
                    .flat_map(|cat| &cat.repairs)
                    .filter(|(id, _)| ids.contains(&id.as_str()))
                    .map(|(_, r)| (r.has_scored, r.has_diagnostic))
                    .collect();
                if roles.len() > 1 {
                    group["scoringRole"] = json!("mixed");
                }
            }
            for rule in ids {
                self.groups.insert(rule.to_owned(), group.clone());
            }
        }
        Ok(())
    }

    pub(crate) fn check(&self) -> anyhow::Result<()> {
        if let Some(error) = &self.error {
            anyhow::bail!("Recording affected pages: {error:#}");
        }
        Ok(())
    }

    pub(crate) fn record(&mut self, category_index: usize, row: &Value, report_url: &str) {
        self.record_optional_url(category_index, row, Some(report_url));
    }

    pub(crate) fn record_optional_url(
        &mut self,
        category_index: usize,
        row: &Value,
        report_url: Option<&str>,
    ) {
        if category_index >= self.categories.len() {
            self.categories
                .resize_with(category_index + 1, Default::default);
        }
        let category = &mut self.categories[category_index];
        let advisory = row["advisory"] == true;
        let rule = s(row, "ruleId");
        if advisory
            && matches!(rule.split_once('-'), Some(("eeat" | "geo", _)))
            && row["score"].is_null()
        {
            if let Some(observation) = category.observations.get_mut(rule) {
                observation.record(row);
            } else {
                category
                    .observations
                    .entry(rule.to_owned())
                    .or_default()
                    .record(row);
            }
        }
        let status = s(row, "status");
        // A passing or inconclusive check can indicate a route-specific policy.
        // HTTP error pages where this check does not apply are outside that comparison.
        if !matches!(status, "fail" | "warn")
            && security_header(rule)
            && row["scoringRole"] != "not-applicable"
            && !category.inconsistent_headers.contains(rule)
        {
            category.inconsistent_headers.insert(rule.to_owned());
        }
        let (scored_fix, repair) = repair_roles(row);
        if !scored_fix && !repair {
            return;
        }
        let rank = severity(status);
        let mask = (u8::from(scored_fix) | (u8::from(repair) << 2)) << rank;
        let url = row["details"]["pageUrl"].as_str().or(report_url);
        if self.error.is_none() {
            let broken =
                if repair && matches!(rule, "links-broken-internal" | "links-external-valid") {
                    array(&row["details"], "brokenLinks")
                } else {
                    &[]
                };
            if target_scope(row).is_none() {
                self.error = self.mark(category_index, rule, url, mask, broken).err();
            }
        }
        let category = &mut self.categories[category_index];
        if scored_fix {
            let fix = match category.fixes.get_mut(rule) {
                Some(fix) => fix,
                None => category.fixes.entry(rule.to_owned()).or_default(),
            };
            if fix.example.is_none() || rank < fix.severity {
                fix.example = Some(
                    json!({"status":row["status"],"classification":row["classification"], "message":row["message"],
                    "details":{"recommendation":row["details"]["recommendation"],"suggestion":row["details"]["suggestion"]}}),
                );
                fix.severity = rank;
            }
            fix.pages.record(row);
        }
        if repair {
            let issue = match category.repairs.get_mut(rule) {
                Some(issue) => issue,
                None => category.repairs.entry(rule.to_owned()).or_default(),
            };
            issue.record(row, rank);
        }
    }

    pub(crate) fn try_finish(
        mut self,
        result: &Value,
        row_count: impl Fn(usize) -> usize,
    ) -> anyhow::Result<Value> {
        self.resolve(result)?;
        Ok(self.build(result, row_count))
    }

    fn build(self, result: &Value, row_count: impl Fn(usize) -> usize) -> Value {
        let categories = array(result, "categoryResults");
        let impacts = scoring_impacts(result);
        let mut queue = Vec::new();
        let mut repairs = Vec::new();
        let mut evidence = Vec::new();
        for (category, summary) in categories.iter().zip(self.categories) {
            let id = s(category, "categoryId");
            if crate::engine::is_evidence_category(id) {
                evidence.extend(summary.observations.into_iter().filter_map(
                    |(rule, observation)| {
                        let mut row = observation.example?;
                        row["categoryId"] = json!(id);
                        row["ruleName"] = json!(super::rule_name(&rule));
                        row["observedCount"] = json!(observation.observed);
                        row["notMeasuredCount"] = json!(observation.unmeasured);
                        Some(row)
                    },
                ));
            }
            for (rule, fix) in summary.fixes {
                let row = fix.example.as_ref().expect("fix retains an example");
                let rule_name = super::rule_name(&rule);
                let recommendation = super::suggested_fix(row, &rule, rule_name);
                let (affected, failed, warned) = fix.pages.counts;
                let points = impacts[&rule].as_f64();
                let mut action = json!({"ruleId":rule,"categoryId":id,"categoryName":category_name(id),
                    "ruleName":rule_name,"status":row["status"],"classification":row["classification"],
                    "affectedUrls":affected,"estimatedPoints":points.map(round),
                    "evidence":row["message"],"recommendation":recommendation});
                fix.pages.add_severity(&mut action, result, failed, warned);
                queue.push((
                    fix.severity,
                    n(&action, "affectedUrls"),
                    points.unwrap_or(0.),
                    action,
                ));
            }
            for (rule, repair) in summary.repairs {
                let row = repair
                    .fix
                    .example
                    .as_ref()
                    .expect("repair retains an example");
                let rule_name = super::rule_name(&rule);
                let (affected, failed, warned) = repair.fix.pages.counts;
                let (preference, preference_rank) = repair_preference(row);
                let role = if repair.has_scored && repair.has_diagnostic {
                    "mixed"
                } else {
                    row["scoringRole"].as_str().unwrap_or("measured")
                };
                let points = impacts[&rule].as_f64().filter(|_| role != "diagnostic");
                let mut action = json!({
                    "ruleId":rule,"categoryId":id,"categoryName":category_name(id),
                    "ruleName":rule_name,"status":row["status"],"classification":row["classification"],"scoringRole":role,
                    "priority":preference,"affectedUrls":affected,"estimatedPoints":points.map(round),
                    "evidence":row["message"],"evidencePageUrl":row["details"]["pageUrl"],
                    "whyItMatters":repair_impact(row, &rule, id),
                    "recommendation":super::suggested_fix(row,&rule,rule_name),
                });
                if let Some(reason) = repair.priority_reason {
                    action["priorityReason"] = json!(reason);
                }
                if let Some(step) = verification_step(&rule) {
                    action["reviewState"] = json!("needs-verification");
                    action["recommendation"] = json!(step);
                }
                repair
                    .fix
                    .pages
                    .add_severity(&mut action, result, failed, warned);
                if let Some(fields) = self.groups.get(&rule).and_then(Value::as_object) {
                    action.as_object_mut().unwrap().extend(fields.clone());
                }
                if repair.broken_destinations > 0 && action["sharedCause"].is_null() {
                    action["brokenDestinations"] = json!({
                        "observed":repair.broken_destinations,
                        "sampled":repair.sampled_destinations || !repair.fix.pages.exact(result)
                    });
                }
                let blocks_access = action["sharedCause"]["statusCode"].is_number()
                    || (matches!(rule.as_str(), "redirect-loop" | "links-broken-internal")
                        && repair.fix.severity == severity("fail"));
                repairs.push((
                    (
                        preference_rank,
                        repair.priority_reason.is_none(),
                        security_header(&rule),
                        repair.fix.severity,
                        !repair.direct_evidence,
                        action["reviewState"] == "needs-verification",
                        !blocks_access,
                        std::cmp::Reverse(n(&action, "affectedUrls")),
                    ),
                    action,
                ));
            }
        }
        queue.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| s(&a.3, "ruleId").cmp(s(&b.3, "ruleId")))
        });
        repairs.sort_by(|(rank_a, a), (rank_b, b)| {
            rank_a
                .cmp(rank_b)
                .then_with(|| s(a, "ruleId").cmp(s(b, "ruleId")))
        });
        let mut grouped = BTreeSet::new();
        repairs.retain(|(_, action)| {
            array(action, "affectedRuleIds")
                .first()
                .and_then(Value::as_str)
                .is_none_or(|key| grouped.insert(key.to_owned()))
        });
        let focus: Vec<_> = ["eeat", "geo"]
            .into_iter()
            .map(|id| {
                let selected = categories
                    .iter()
                    .enumerate()
                    .find(|(_, c)| s(c, "categoryId") == id);
                json!({"categoryId":id,"name":category_name(id),
                "score":selected.and_then(|(_, c)| scored_focus(c)),
                "state":match selected {
                    Some((_, c)) if is_evidence_only_category(result, c) => "evidence-only",
                    Some((_, c)) if super::provisional_category(result, c) => "incomplete",
                    Some((_, c)) if scored_focus(c).is_some() => "measured",
                    Some((_, c)) if c["scoreState"] == "not-applicable" => "not-applicable",
                    Some((index, _)) if row_count(index) > 0 => "not-measured",
                    _ => "not-selected",
                }})
            })
            .collect();
        let mut summary = json!({"focusAreas":focus,
            "fixQueue":queue.into_iter().map(|(_,_,_,row)|row).collect::<Vec<_>>(),
            "lostPointsByCategory":[],"scoreCapped":result["scoreCap"].is_object()});
        if super::scoring_version(result).is_some_and(|version| version >= 10)
            && (!repairs.is_empty()
                || super::scoring_version(result).is_some_and(|version| version >= 11))
        {
            let mut actions: Vec<_> = repairs.into_iter().map(|(_, row)| row).collect();
            // Excluded URLs have no page checks. Count distinct inventory rows, not link occurrences.
            let crawl = &result["extras"]["crawl"];
            let sample = &crawl["diagnostics"]["samples"]["robots"];
            let blocked =
                result["extras"]["crawlIndex"]["coverage"]["indexability"]["robots-blocked"]
                    .as_u64()
                    .unwrap_or_default();
            if blocked > 0
                && sample["observed"] == "disallowed"
                && crawl["robotsSimulation"].is_null()
            {
                actions.push(json!({
                    "ruleId":"crawl-robots-blocked","categoryId":"crawl","categoryName":category_name("crawl"),
                    "ruleName":"Blocked by robots.txt","status":"warn","classification":"warning",
                    "scoringRole":"diagnostic","reviewState":"needs-verification","targetScope":"inventory",
                    "affectedUrls":blocked,"estimatedPoints":null,"evidencePageUrl":sample["url"],
                    "evidence":"Blocking crawling does not guarantee that a URL stays out of search results.",
                    "recommendation":"Check whether these URLs should be crawled. If so, update robots.txt and run the crawl again."
                }));
            }
            summary["repairQueue"] = Value::Array(actions);
        }
        if !evidence.is_empty() {
            summary["focusEvidence"] = json!(evidence);
        }
        summary
    }
}

fn scored_focus(category: &Value) -> Option<u64> {
    (n(category, "passCount") + n(category, "warnCount") + n(category, "failCount") > 0)
        .then(|| category["score"].as_u64())
        .flatten()
}

fn round(points: f64) -> f64 {
    (points * 100.).round() / 100.
}

pub(crate) fn prepare(result: &mut Value) -> anyhow::Result<()> {
    if !result["categoryResults"].is_array() {
        return Ok(());
    }
    if !result["ruleCoverage"].is_object() {
        result["ruleCoverage"] = rule_coverage(result, crate::engine::rule_count(), None);
    }
    if result["reportSummary"].is_object() {
        return Ok(());
    }
    let categories = array(result, "categoryResults");
    let mut summary = ReportSummary::default();
    for (index, category) in categories.iter().enumerate() {
        for row in array(category, "results") {
            summary.record_optional_url(index, row, result["url"].as_str());
        }
    }
    result["reportSummary"] =
        summary.try_finish(result, |index| array(&categories[index], "results").len())?;
    Ok(())
}

fn severity_counts(row: &Value) -> Option<(u64, u64)> {
    row["failedPages"]
        .as_u64()
        .zip(row["warningPages"].as_u64())
}

pub(super) fn coverage_lines(result: &Value) -> Vec<String> {
    format_coverage_lines(result, false)
}

pub(super) fn recorded_coverage_lines(result: &Value) -> Vec<String> {
    format_coverage_lines(result, true)
}

fn format_coverage_lines(result: &Value, distinguish_missing: bool) -> Vec<String> {
    let coverage = &result["ruleCoverage"];
    let counts = [
        ("catalogSize", "catalog rules"),
        ("selectedRules", "selected"),
        ("measuredResults", "measured results"),
        ("advisoryResults", "advisory results"),
        ("notMeasuredResults", "not measured"),
    ]
    .map(|(key, label)| match coverage[key].as_u64() {
        Some(count) => format!("{count} {label}"),
        None if distinguish_missing => format!("{label}: Unavailable"),
        None => format!("0 {label}"),
    });
    let mut lines = vec![counts.join(" · ")];
    let audit = &result["extras"]["crawl"]["sitemapAudit"];
    if audit.is_object() {
        lines.push(format!("Sitemap membership · {} indexable · {} missing (404/410) · {} redirected · {} non-indexable · {} unknown. Link reachability and orphan status were not assessed.",
            audit["indexable"],audit["missing"],audit["redirected"],audit["nonIndexable"],audit["unknown"]));
    }
    for (field, label) in [
        ("diagnosticResults", "diagnostic results"),
        ("notApplicableResults", "not applicable"),
        ("unknownApplicabilityResults", "unknown applicability"),
    ] {
        if let Some(count) = coverage[field].as_u64() {
            lines.push(format!("{count} {label}"));
        }
    }
    if coverage["inferred"] == true {
        lines.push("Recorded results are used to infer rule selection for this report.".into());
    }
    if let Some(reasons) = coverage["unmeasuredReasons"].as_object() {
        lines.extend(reasons.iter().map(|(reason, count)| {
            if distinguish_missing && !count.is_u64() {
                format!("{reason}: Unavailable")
            } else {
                format!("{reason}: {count}")
            }
        }));
    }
    lines
}

pub(super) fn aeo_lines(result: &Value) -> Vec<String> {
    let aeo = &result["extras"]["aeo"];
    if !aeo.is_object() {
        return vec![];
    }
    let mut lines = vec![
        format!("Question: {}", s(aeo, "question")),
        format!("Page: {}", s(aeo, "pageUrl")),
    ];
    lines.push(format!(
        "Assessment: {}",
        match s(aeo, "state") {
            "answer-found" => "Answer passage found",
            "unavailable" => "Unavailable",
            _ => "Inconclusive",
        }
    ));
    for (label, field) in [
        ("Evidence URL", "evidenceUrl"),
        ("Passage", "passage"),
        ("Reason", "reason"),
        ("Method", "method"),
    ] {
        if let Some(text) = aeo[field].as_str() {
            lines.push(format!("{label}: {text}"));
        }
    }
    let missing: Vec<_> = array(aeo, "missing")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if !missing.is_empty() {
        lines.push(format!("Missing terms: {}", missing.join(", ")));
    }
    lines.extend(
        array(aeo, "sources")
            .iter()
            .map(|row| format!("Supporting link: {} — {}", s(row, "label"), s(row, "url"))),
    );
    lines
}

pub(super) fn sections(result: &Value, limit: usize) -> Vec<(&'static str, Vec<String>)> {
    sections_from(result, &result["reportSummary"], limit)
}

pub(super) fn repair_queue(summary: &Value) -> Option<&[Value]> {
    summary["repairQueue"]
        .as_array()
        .or_else(|| summary["fixQueue"].as_array())
        .map(Vec::as_slice)
}

pub(super) fn outcome_lines(result: &Value) -> Vec<String> {
    let mut lines = super::outcome_totals(result)
        .into_iter()
        .flat_map(|totals| super::OUTCOME_ROLES.iter().zip(totals))
        .filter_map(|((key, label), [pass, warn, fail, not_measured])| {
            let count = pass + warn + fail + not_measured;
            if count == 0 {
                None
            } else if matches!(
                *key,
                "advisory" | "unmeasured" | "unknownApplicability" | "notApplicable"
            ) {
                Some(format!("{label}: {count}"))
            } else {
                Some(format!(
                    "{label}: {pass} passed, {warn} warnings, {fail} failures"
                ))
            }
        })
        .collect::<Vec<_>>();
    if !lines.is_empty() && super::uses_model_11(result) {
        lines.push("Counts show recorded finding severity. Scoring uses the evidence verified for each criterion.".into());
    }
    lines
}

pub(super) fn sections_from(
    result: &Value,
    summary: &Value,
    limit: usize,
) -> Vec<(&'static str, Vec<String>)> {
    let focus = array(summary, "focusAreas")
        .iter()
        .map(|area| {
            let state = match s(area, "state") {
                "measured" => format!("{}/100", n(area, "score")),
                "incomplete" => format!("{}/100 (provisional)", n(area, "score")),
                "evidence-only" => "Evidence only".into(),
                "not-applicable" => "Not applicable".into(),
                "not-measured" => "Not measured".into(),
                _ => "Not selected".into(),
            };
            format!("{} · {state}", s(area, "name"))
        })
        .collect();
    let has_repairs = summary["repairQueue"].is_array();
    let mut queue = vec![if has_repairs {
        "Your preferences come first, then verified access, delivery and safety issues. Severity, evidence and affected URLs break ties. Estimated points refer to scored checks.".into()
    } else {
        "Ordered by severity, affected URLs, then estimated score impact.".into()
    }];
    if summary["scoreCapped"] == true {
        queue.push(format!(
            "{} · {}",
            super::score_limit_title(&result["scoreCap"]),
            s(&result["scoreCap"]["caps"][0], "reason")
        ));
    }
    let fixes = repair_queue(summary).unwrap_or_default();
    for (index, row) in fixes.iter().take(limit).enumerate() {
        let mut line = format!(
            "{}. {} · {}",
            index + 1,
            s(row, "ruleName"),
            finding_scope(row)
        );
        if row["estimatedPoints"].is_number() {
            line.push_str(&format!(" · {} estimated points", row["estimatedPoints"]));
        }
        if let Some(role) = super::role_label(row) {
            line.push_str(&format!(" · {role}"));
        }
        if let Some(related) = group_description(row) {
            line.push_str(" · ");
            line.push_str(&related);
        }
        if let Some(reason) = row["priorityReason"].as_str() {
            line.push_str(&format!(" · {reason}"));
        }
        if row["reviewState"] == "needs-verification" {
            if let Some(url) = row["evidencePageUrl"].as_str() {
                line.push_str(&format!(" · {url}"));
            }
            line.push_str(&format!(
                " · {}. {}",
                s(row, "evidence").trim_end_matches('.'),
                s(row, "recommendation")
            ));
        }
        queue.push(line);
    }
    if fixes.len() > limit {
        queue.push(format!(
            "{} more fixes in the full report.",
            fixes.len() - limit
        ));
    }
    let mut result_sections = vec![
        ("Rule coverage", coverage_lines(result)),
        ("Audit focus", focus),
    ];
    let discovery =
        super::discovery_coverage_lines(&result["coverage"]["discovery"]).collect::<Vec<_>>();
    if !discovery.is_empty() {
        result_sections.insert(0, ("URL discovery coverage", discovery));
    }
    let reliability = score_reliability_lines(result);
    if !reliability.is_empty() {
        result_sections.insert(0, ("Score reliability", reliability));
    }
    let category_coverage = category_coverage_lines(result);
    if !category_coverage.is_empty() {
        result_sections.insert(1, ("Score coverage by category", category_coverage));
    }
    let outcomes = outcome_lines(result);
    if !outcomes.is_empty() {
        result_sections.insert(0, ("Recorded outcomes", outcomes));
    }
    let aeo = aeo_lines(result);
    if !aeo.is_empty() {
        result_sections.push(("Local answer check (AEO)", aeo));
    }
    if !result["overallScore"].is_null() || super::score_label(result) != "Evidence only" {
        result_sections.extend([
            ("Fix queue", queue),
            (
                "Estimated points lost by category",
                array(summary, "lostPointsByCategory")
                    .iter()
                    .map(|row| {
                        format!(
                            "{} · {} points",
                            s(row, "categoryName"),
                            row["estimatedPoints"]
                        )
                    })
                    .collect(),
            ),
        ]);
    }
    result_sections
}

pub(super) fn category_coverage_lines(result: &Value) -> Vec<String> {
    array(result, "categoryResults")
        .iter()
        .filter_map(|category| {
            let coverage = &category["scoreCoverage"];
            let nominal = coverage["nominalWeight"].as_u64()?;
            let applicable = coverage["applicableWeight"].as_u64()?;
            let measured = coverage["measuredWeight"].as_u64()?;
            let category_weight = coverage["categoryWeight"].as_u64()?;
            let name = category["categoryName"]
                .as_str()
                .unwrap_or_else(|| category_name(s(category, "categoryId")));
            let mut line = format!(
                "{name} · category weight {category_weight} · measured {measured} of {applicable} applicable criterion weight ({nominal} nominal)"
            );
            if let Some((lower, upper)) = coverage["lowerBound"]
                .as_f64()
                .zip(coverage["upperBound"].as_f64())
                .filter(|(lower, upper)| lower < upper)
            {
                line.push_str(&format!(
                    " · bounds {}–{} / 100",
                    super::lower_bound_label(lower),
                    super::upper_bound_label(upper)
                ));
            }
            Some(line)
        })
        .collect()
}

pub(super) fn score_reliability_lines(result: &Value) -> Vec<String> {
    let reliability = &result["scoreReliability"];
    let mut lines = match reliability["state"].as_str() {
        Some("incomplete") => {
            vec!["Provisional. Unresolved measurements may change the final result.".into()]
        }
        Some("unavailable") => {
            vec!["A score could not be calculated from the available evidence.".into()]
        }
        Some("not-applicable") => vec!["No scoring criterion applies to this evidence.".into()],
        Some("measured") => Vec::new(),
        _ if super::provisional_score(result) => {
            vec!["This report completed with gaps. Any displayed score is provisional.".into()]
        }
        _ if super::score_is_withheld(result) => Vec::new(),
        _ => return Vec::new(),
    };
    if reliability["crawlScopeLimited"] == true {
        lines.push(super::LIMITED_CRAWL_SCOPE.into());
    }
    let bounds = super::conservative_bounds(result);
    if super::score_is_withheld(result) || bounds.is_some_and(|(lower, upper)| upper - lower >= 50.)
    {
        lines.push("Insufficient evidence. The available evidence cannot support an overall headline score.".into());
    }
    if super::minimum_score(result).is_some() {
        lines.push("The minimum is the lowest score consistent with the evidence.".into());
    }
    if let Some((lower, upper)) = bounds {
        lines.push(format!(
            "Possible range: {}–{} / 100.",
            super::lower_bound_label(lower),
            super::upper_bound_label(upper)
        ));
        if (lower, upper) == (0., 100.) {
            lines.push(
                "Available measurements cannot establish a useful positive lower bound.".into(),
            );
        }
    } else if super::provisional_score(result)
        || super::score_is_withheld(result)
        || reliability["state"] == "unavailable"
    {
        lines.push("No numerical lower bound is available.".into());
    }
    if super::provisional_score(result)
        && let Some(score) = result["overallScore"].as_u64()
    {
        lines.push(format!("Measured checks only: {score}/100 (provisional)."));
    }
    for (field, label) in [
        ("measuredPages", "Measured pages"),
        ("blockedPages", "Pages with verified eligibility blockers"),
        ("unmeasuredPages", "Pages missing required measurements"),
        (
            "unknownApplicabilityPages",
            "Pages with unknown applicability",
        ),
        ("notApplicablePages", "Pages outside scoring scope"),
        ("measuredCategoryWeight", "Measured category weight"),
        ("applicableCategoryWeight", "Applicable category weight"),
        ("nominalCategoryWeight", "Nominal category weight"),
    ] {
        if let Some(count) = reliability[field].as_u64().filter(|&count| count > 0) {
            lines.push(format!("{label}: {count}"));
        }
    }
    lines
}

pub(super) fn evidence_lines(details: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if details["pageType"].is_null() && details["access"].is_null() && details["direct"].is_null() {
        return lines;
    }
    if let Some(url) = details["pageUrl"].as_str() {
        lines.push(format!("Page URL: {url}"));
    }
    for (key, label) in [
        ("pageType", "Page type"),
        ("manualReview", "Manual review"),
        ("credentialEvidence", "Credentials"),
        ("googleSearchAiControl", "Google Search AI control"),
    ] {
        if let Some(value) = details[key].as_str() {
            lines.push(format!("{label}: {value}"));
        }
    }
    for signal in array(details, "signals") {
        if let Some(text) = signal.as_str() {
            lines.push(text.into());
        }
        if let (Some(kind), Some(value)) = (signal["type"].as_str(), signal["value"].as_str()) {
            lines.push(format!("{kind}: {value}"));
        }
    }
    for source in array(details, "sources") {
        lines.push(format!(
            "Source: {} — {}",
            s(source, "label"),
            s(source, "url")
        ));
    }
    for bot in array(details, "access") {
        lines.push(format!(
            "{} / {} ({}) · {} · {}",
            s(bot, "provider"),
            s(bot, "token"),
            s(bot, "purpose"),
            s(bot, "state"),
            bot["directive"].as_str().unwrap_or("No matching directive")
        ));
    }
    if let Some(state) = details["direct"]["state"].as_str() {
        let opening = details["direct"]["openingLine"]
            .as_u64()
            .map(|line| format!(" · line {line}"))
            .unwrap_or_default();
        lines.push(format!("Direct /llms.txt · {state}{opening}"));
        for reference in array(details, "references") {
            lines.push(format!(
                "{} · {}",
                s(reference, "reference"),
                s(reference, "state")
            ));
        }
        for link in array(details, "declaredLinks") {
            if link["state"] == "ok" {
                continue;
            }
            let observation = match link["response"]["status"].as_u64() {
                Some(status) if status > 0 => format!("HTTP {status} · {}", s(link, "state")),
                _ if link["state"] == "unmeasured" => "unchecked".into(),
                _ => s(link, "state").to_owned(),
            };
            lines.push(format!(
                "{} · line {} · {} · {observation}",
                s(link, "source"),
                link["position"],
                s(link, "declared")
            ));
        }
    }
    lines
}

pub(super) fn focus_evidence(summary: &Value, limit: usize) -> Vec<String> {
    let mut evidence = Vec::new();
    for row in array(summary, "focusEvidence").iter().take(limit) {
        let status = s(row, "status");
        let label = if status == "not-measured" {
            "Not measured".to_owned()
        } else {
            format!("{status} (advisory)")
        };
        evidence.push(format!(
            "{} · {} · {}",
            s(row, "ruleId"),
            label,
            s(row, "message"),
        ));
        evidence.extend(
            array(row, "details")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    evidence
}

fn group_description(row: &Value) -> Option<String> {
    if let Some(note) = row["hypothesis"].as_str() {
        return Some(format!("Hypothesis · {note}"));
    }
    let cause = &row["sharedCause"];
    let url = cause["url"].as_str()?;
    let ids = array(row, "affectedRuleIds")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    Some(if let Some(dest) = cause["finalUrl"].as_str() {
        format!("Shared redirect · {url} → {dest} · {ids}")
    } else {
        format!(
            "Shared destination · {url} · HTTP {} · {ids}",
            cause["statusCode"]
        )
    })
}

pub(super) fn brief_head(row: &Value) -> String {
    let mut finding = format!("Finding: {}", finding_scope(row));
    if let Some(group) = group_description(row) {
        finding.push('\n');
        finding.push_str(&group);
    }
    if row["estimatedPoints"].is_number() {
        finding.push_str(&format!(" · {} estimated points", row["estimatedPoints"]));
    }
    [
        format!("{} ({})", s(row, "ruleName"), s(row, "ruleId")),
        finding,
        format!("Evidence: {}", s(row, "evidence")),
        if row["reviewState"] == "needs-verification" {
            format!("Needs verification · {}", s(row, "recommendation"))
        } else {
            format!("Suggested fix: {}", s(row, "recommendation"))
        },
        if row["targetScope"] == "inventory" {
            format!(
                "Sample URL (may be shortened): {}",
                s(row, "evidencePageUrl")
            )
        } else {
            "Affected URLs and evidence".into()
        },
    ]
    .join("\n")
}

pub(super) fn finding_scope(row: &Value) -> String {
    let classification = match row["classification"].as_str() {
        Some("opportunity") => "Opportunity · ",
        Some("warning") if row["status"] != "warn" => "Warning · ",
        Some("issue") if row["status"] != "fail" => "Issue · ",
        _ => "",
    };
    let severity = match severity_counts(row) {
        Some((0, warnings)) => format!("{warnings} with warnings"),
        Some((failures, 0)) => format!("{failures} failed"),
        Some((failures, warnings)) => format!("{failures} failed, {warnings} with warnings"),
        None if row["status"] == "fail" => "Includes failures".into(),
        None => "Includes warnings".into(),
    };
    if row["targetScope"] == "site" {
        let count = row["affectedUrls"]
            .as_u64()
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string());
        return match row["checkedUrls"].as_u64() {
            Some(checked) => {
                format!("{classification}Affected targets: {count} · {checked} URLs checked")
            }
            None => format!("{classification}Site-wide · affected targets: {count}"),
        };
    }
    let count = n(row, "affectedUrls");
    let unit = if count == 1 { "URL" } else { "URLs" };
    format!("{classification}{severity} · {count} affected {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advisory_coverage_separates_scope_from_unavailable_evidence() {
        let mut coverage = RuleCoverage::new(4, Some(4));
        for reason in [
            "not-applicable",
            "needs-crawl",
            "unknown-applicability",
            "could-not-verify",
        ] {
            coverage.record(&json!({"scoringRole":"advisory","advisory":true,"status":"not-measured","reason":reason}));
        }
        let counts = coverage.finish();
        assert_eq!(counts["notApplicableResults"], 2);
        assert_eq!(counts["unknownApplicabilityResults"], 1);
        assert_eq!(counts["notMeasuredResults"], 1);
        assert_eq!(counts["unmeasuredReasons"], json!({"could-not-verify":1}));
    }

    #[test]
    fn optional_absences_and_length_heuristics_keep_their_evidence_outside_the_repair_queue() {
        let report = report(&["core", "schema", "content", "social", "security"]);
        let mut summary = ReportSummary::default();
        for (index, id, detail) in [
            (0, "core-canonical-present", json!({})),
            (1, "schema-present", json!({})),
            (2, "content-word-count", json!({"wordCount":30})),
            (3, "social-twitter-card", json!({"found":false})),
            (4, "security-mixed-content", json!({"hasActiveMixed":true})),
        ] {
            let mut row = json!({"ruleId":id,"status":"fail","scoringRole":"diagnostic","weight":0,
                "details":detail});
            row["details"]["recommendation"] = json!("Inspect this recorded condition");
            summary.record(index, &row, "https://example.test/");
        }
        let recorded = summary.try_finish(&report, |_| 1).unwrap();
        let repairs = array(&recorded, "repairQueue");
        assert_eq!(repairs.len(), 1);
        assert_eq!(repairs[0]["ruleId"], "security-mixed-content");
    }

    fn report(categories: &[&str]) -> Value {
        json!({
            "url":"https://example.test/",
            "run":{"scoringVersion":crate::engine::SCORING_VERSION},
            "categoryResults":categories.iter().map(|id| json!({"categoryId":id})).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn server_errors_and_broken_links_outrank_repeated_security_headers() {
        for (pages, sources) in [(1, 1), (3, 1), (3, 2), (15, 1)] {
            let mut result = report(&["security", "links", "technical"]);
            result["crawledPages"] = json!(pages);
            let mut summary = ReportSummary::default();
            for page in 0..pages {
                let url = format!("https://example.test/{page}");
                for id in [
                    "security-x-frame-options",
                    "security-x-content-type-options",
                ] {
                    summary.record(
                        0,
                        &json!({"ruleId":id,"status":"fail","scoringRole":"measured",
                        "details":{"pageUrl":url,"url":url}}),
                        &url,
                    );
                }
                if page < sources {
                    summary.record(1, &json!({"ruleId":"links-broken-internal","status":"fail","scoringRole":"measured",
                        "details":{"pageUrl":url,"brokenCount":1,"brokenLinks":[{"href":"https://example.test/gone","statusCode":404}]}}), &url);
                }
            }
            // A linked page can return 500 even without a sitemap or an accessBlocker flag.
            summary.record(
                2,
                &json!({"ruleId":"technical-server-error","status":"fail","scoringRole":"measured",
                "details":{"pageUrl":"https://example.test/0","statusCode":500}}),
                "https://example.test/",
            );
            let recorded = summary.try_finish(&result, |_| pages).unwrap();
            let queue = array(&recorded, "repairQueue");
            assert_eq!(queue[0]["ruleId"], "technical-server-error");
            assert_eq!(queue[1]["ruleId"], "links-broken-internal");
            assert_eq!(queue[1]["affectedUrls"], sources);
            assert_eq!(queue.len(), 3);
            let headers = &queue[2];
            assert_eq!(
                headers["affectedRuleIds"],
                json!([
                    "security-x-content-type-options",
                    "security-x-frame-options"
                ])
            );
            assert_eq!(headers["affectedUrls"], pages);
            assert_eq!(headers["failedPages"], pages);
            assert!(headers["estimatedPoints"].is_null());
            assert!(headers["hypothesis"].is_string());
            assert!(headers["sharedCause"].is_null());
            assert_eq!(array(&recorded, "fixQueue").len(), 4);
        }
    }

    #[test]
    fn header_groups_respect_origin_priority_and_route_specific_results() {
        for (page, priority, status, role, groups) in [
            (
                "https://example.test/other",
                "normal",
                "skip",
                "not-applicable",
                1,
            ),
            (
                "https://example.test/other",
                "high",
                "skip",
                "not-applicable",
                2,
            ),
            ("https://other.test/", "normal", "skip", "not-applicable", 2),
            (
                "https://example.test/other",
                "normal",
                "pass",
                "measured",
                2,
            ),
            (
                "https://example.test/other",
                "normal",
                "skip",
                "not-measured",
                2,
            ),
        ] {
            let mut summary = ReportSummary::default();
            let url = "https://example.test/";
            summary.record(
                0,
                &json!({"ruleId":"security-x-frame-options","status":"fail",
                "scoringRole":"measured","details":{"pageUrl":url}}),
                url,
            );
            summary.record(0, &json!({"ruleId":"security-x-content-type-options","status":"fail",
                "scoringRole":"measured","overridden":{"priority":priority},"details":{"pageUrl":page}}), page);
            summary.record(
                0,
                &json!({"ruleId":"security-x-frame-options","status":status,
                "scoringRole":role,"details":{"pageUrl":page}}),
                page,
            );
            let result = summary.try_finish(&report(&["security"]), |_| 2).unwrap();
            assert_eq!(
                array(&result, "repairQueue").len(),
                groups,
                "{page} {priority} {status} {role}"
            );
        }
    }

    #[test]
    fn broken_links_count_unique_targets_separately_from_source_pages() {
        for (total, sampled) in [(2, false), (12, true)] {
            let mut summary = ReportSummary::default();
            for source in ["a", "b", "b", "c"] {
                let row = json!({"ruleId":"links-broken-internal","weight":1,"scoringRole":"measured","status":"fail",
                    "details":{"brokenCount":total,"pageUrl":format!("https://example.test/{source}"),
                        "brokenLinks":[{"href":"https://example.test/one"},{"href":"https://example.test/two"}]}});
                summary.record(0, &row, "https://example.test/");
            }
            let recorded = summary.try_finish(&report(&["links"]), |_| 4).unwrap();
            let action = &recorded["repairQueue"][0];
            assert_eq!(action["affectedUrls"], 3);
            assert_eq!(
                action["brokenDestinations"],
                json!({"observed":2,"sampled":sampled})
            );
        }
    }

    #[test]
    fn grouped_repairs_count_distinct_sources_without_adding_overlapping_gains() {
        let report = report(&["links", "images"]);
        for status in [404, 410] {
            let mut summary = ReportSummary::default();
            let target = "https://example.test/missing";
            let link = json!({"ruleId":"links-broken-internal","weight":1,"scoringRole":"measured","status":"fail",
                "details":{"brokenCount":1,"pageUrl":"https://example.test/a","brokenLinks":[{"href":target,"statusCode":404}]}});
            summary.record(0, &link, "https://example.test/");
            for source in ["https://example.test/a", "https://example.test/b"] {
                let image = json!({"ruleId":"images-broken","weight":1,"scoringRole":"measured","status":"fail",
                    "details":{"brokenCount":1,"pageUrl":source,"brokenImages":[{"src":target,"status":status}]}});
                summary.record(1, &image, "https://example.test/");
            }
            let recorded = summary.try_finish(&report, |i| i + 1).unwrap();
            let actions = array(&recorded, "repairQueue");
            if status == 410 {
                assert_eq!(actions.len(), 2);
                continue;
            }
            assert_eq!(actions.len(), 1);
            let action = &actions[0];
            assert_eq!(
                action["affectedRuleIds"],
                json!(["images-broken", "links-broken-internal"])
            );
            assert_eq!(action["affectedUrls"], 2);
            assert_eq!(action["failedPages"], 2);
            assert_eq!(
                action["affectedUrlExamples"],
                json!(["https://example.test/a", "https://example.test/b"])
            );
            assert_eq!(action["sharedCause"]["url"], target);
            assert!(action["estimatedPoints"].is_null());
        }
    }

    #[test]
    fn verification_requires_evidence_and_counts_each_url_once() {
        let mut summary = ReportSummary::default();
        let mut row = json!({"ruleId":"technical-soft-404","status":"warn","weight":0,
            "scoringRole":"diagnostic","details":{"pageUrl":"https://example.test/a","statusCode":200}});
        summary.record_optional_url(0, &row, None);
        row["details"]["indicators"] = json!(["Page not found"]);
        row["details"]["pageUrl"] = json!("https://example.test/b");
        for _ in 0..2 {
            summary.record_optional_url(0, &row, None);
        }
        let view = summary.try_finish(&report(&["technical"]), |_| 3).unwrap();
        let items = array(&view, "repairQueue");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["affectedUrls"], 1);
        assert_eq!(items[0]["evidencePageUrl"], "https://example.test/b");
    }

    #[test]
    fn repair_priority_keeps_actionable_diagnostics_separate_from_scored_fixes() {
        let report = report(&["core", "security", "a11y"]);
        let mut summary = ReportSummary::default();
        let measure = |rule: &str, role: &str, status: &str, priority: &str, weight: u64| {
            json!({
                "ruleId":rule,"scoringRole":role,"status":status,"weight":weight,
                "message":"Observation from the audit",
                "details":{"pageUrl":"https://example.test/sign-in","recommendation":"Adjust the recorded condition"},
                "overridden":{"priority":priority}
            })
        };
        for (index, row) in [
            (
                0,
                measure("core-title-present", "measured", "fail", "normal", 1),
            ),
            (
                1,
                measure("security-password-http", "diagnostic", "fail", "high", 0),
            ),
            (
                1,
                json!({
                    "ruleId":"security-mixed-content","scoringRole":"diagnostic","status":"fail","weight":0,
                    "message":"Found 1 HTTP resource(s) on HTTPS page",
                    "details":{"pageUrl":"https://example.test/sign-in","totalMixed":1,"hasActiveMixed":true,
                        "mixedContent":[{"type":"script","url":"http://example.test/app.js"}],"byType":{"script":1}}
                }),
            ),
            (
                2,
                measure("a11y-button-name", "unmeasured", "fail", "high", 0),
            ),
            (
                2,
                measure("a11y-aria-hidden-body", "diagnostic", "fail", "ignore", 0),
            ),
            (
                2,
                measure("a11y-empty-heading", "advisory", "warn", "high", 0),
            ),
        ] {
            summary.record_optional_url(index, &row, report["url"].as_str());
        }
        let view = summary.try_finish(&report, |_| 1).unwrap();
        assert_eq!(array(&view, "fixQueue").len(), 1);
        assert_eq!(view["fixQueue"][0]["ruleId"], "core-title-present");
        let repairs = array(&view, "repairQueue");
        assert_eq!(repairs.len(), 3);
        assert_eq!(repairs[0]["ruleId"], "security-password-http");
        assert_eq!(repairs[0]["affectedUrls"], 1);
        assert_eq!(repairs[0]["estimatedPoints"], Value::Null);
        assert_eq!(repairs[0]["scoringRole"], "diagnostic");
        assert_eq!(repairs[1]["ruleId"], "security-mixed-content");
        assert!(s(&repairs[1], "recommendation").contains("HTTPS"));
        assert_eq!(repairs[2]["ruleId"], "core-title-present");
    }

    #[test]
    fn reported_severity_counts_mixed_unique_urls() {
        let report = report(&["core"]);
        let mut summary = ReportSummary::default();
        let mut row = json!({
            "ruleId":"core-title-length","scoringRole":"measured","status":"fail","weight":1,
            "details":{"pageUrl":"https://example.test/0"},"message":"Missing title"
        });
        summary.record_optional_url(0, &row, report["url"].as_str());
        row["status"] = json!("warn");
        for id in 1..1_000 {
            row["details"]["pageUrl"] = json!(format!("https://example.test/{id}"));
            summary.record_optional_url(0, &row, report["url"].as_str());
        }
        summary.record_optional_url(0, &row, report["url"].as_str());

        let fresh = summary.try_finish(&report, |_| 1_001).unwrap();
        for key in ["fixQueue", "repairQueue"] {
            assert_eq!(
                finding_scope(&fresh[key][0]),
                "1 failed, 999 with warnings · 1000 affected URLs"
            );
            assert_eq!(fresh[key][0]["affectedUrls"], 1_000);
            assert_eq!(fresh[key][0]["failedPages"], 1);
            assert_eq!(fresh[key][0]["warningPages"], 999);
        }
    }

    #[test]
    fn shared_broken_target_needs_exact_evidence_for_each_affected_page() {
        let report = report(&["links"]);
        let mut summary = ReportSummary::default();
        let mut row = json!({
            "ruleId":"links-broken-internal","scoringRole":"measured","status":"fail","weight":1,
            "details":{"pageUrl":"https://example.test/a","brokenCount":1,
                "brokenLinks":[{"href":"https://example.test/missing","statusCode":404}]}
        });
        summary.record_optional_url(0, &row, report["url"].as_str());
        row["details"]["pageUrl"] = json!("https://example.test/b");
        summary.record_optional_url(0, &row, report["url"].as_str());
        summary.record_optional_url(0, &row, report["url"].as_str());
        let mut incomplete = ReportSummary::default();
        incomplete.record_optional_url(0, &row, report["url"].as_str());
        row["details"]["pageUrl"] = json!("https://example.test/c");
        row["details"]["brokenCount"] = json!(2);
        incomplete.record_optional_url(0, &row, report["url"].as_str());

        let shared = summary.try_finish(&report, |_| 3).unwrap();
        assert_eq!(shared["repairQueue"][0]["affectedUrls"], 2);
        assert_eq!(
            shared["repairQueue"][0]["sharedCause"],
            json!({"kind":"broken-link-target","url":"https://example.test/missing","statusCode":404})
        );
        assert_eq!(
            incomplete.try_finish(&report, |_| 2).unwrap()["repairQueue"][0]["sharedCause"],
            Value::Null
        );
    }
}
