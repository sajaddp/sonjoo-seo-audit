//! Standalone HTML renders the same ordered evidence for archive and in-memory sources.
use super::{
    array, category_name, category_score_label, coverage, display, displayed_score, fix,
    is_evidence_only_category, n, role_label, rule_name, s, score_heading, scoring_version,
    severity, summary, xml,
};
use anyhow::Result;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{self, Write},
};

pub(super) fn write(result: &Value, out: &mut impl Write) -> Result<()> {
    let mut overview = Overview::default();
    let mut briefs = HashMap::<&str, Vec<&Value>>::new();
    for (category, rows) in array(result, "categoryResults").iter().enumerate() {
        for row in array(rows, "results") {
            overview.record(category, row);
            if brief_candidate(row) {
                briefs.entry(s(row, "ruleId")).or_default().push(row);
            }
        }
    }
    write_document(result, overview, &mut Memory { result, briefs }, out, None)
}

pub(crate) mod archive;

struct Memory<'a> {
    result: &'a Value,
    briefs: HashMap<&'a str, Vec<&'a Value>>,
}

trait Source {
    fn archived_extras(&self) -> Option<&super::download::ArchivedExtras> {
        None
    }
    fn write_rows(&mut self, category: usize, focus: bool, out: &mut impl Write) -> Result<()>;
    fn write_brief(&mut self, rule: &str, url: &str, out: &mut impl Write) -> Result<()>;
}

impl Source for Memory<'_> {
    fn write_rows(&mut self, category: usize, focus: bool, out: &mut impl Write) -> Result<()> {
        let rows = array(&self.result["categoryResults"][category], "results");
        for rank in 0..4 {
            for row in rows.iter().filter(|row| row_rank(row) == rank) {
                write_row(row, focus, out, None, None)?;
            }
        }
        Ok(())
    }

    fn write_brief(&mut self, rule: &str, url: &str, out: &mut impl Write) -> Result<()> {
        for row in self.briefs.get(rule).into_iter().flatten() {
            write_brief_row(row, url, out)?;
        }
        Ok(())
    }
}

fn row_rank(row: &Value) -> u8 {
    // Standalone HTML orders by the recorded status, including zero-weight rows.
    severity(s(row, "status"))
}

fn brief_candidate(row: &Value) -> bool {
    matches!(s(row, "status"), "fail" | "warn") && row["advisory"] != true
}

#[derive(Default)]
struct Overview {
    best_category: Vec<Option<u8>>,
    best_rule: HashMap<String, u8>,
}

impl Overview {
    fn record(&mut self, category: usize, row: &Value) {
        let rank = row_rank(row);
        if self.best_category.len() <= category {
            self.best_category.resize(category + 1, None);
        }
        let best = &mut self.best_category[category];
        *best = Some(best.map_or(rank, |best| best.min(rank)));
        if row["advisory"] != true || row["status"] == "not-measured" {
            let id = s(row, "ruleId");
            if let Some(best) = self.best_rule.get_mut(id) {
                *best = (*best).min(rank);
            } else {
                self.best_rule.insert(id.to_owned(), rank);
            }
        }
    }

    fn sorted_categories(&self) -> Vec<usize> {
        let mut categories = self
            .best_category
            .iter()
            .enumerate()
            .filter_map(|(index, rank)| rank.map(|rank| (rank, index)))
            .collect::<Vec<_>>();
        categories.sort_unstable();
        categories.into_iter().map(|(_, index)| index).collect()
    }

    fn rule_totals(&self) -> [usize; 4] {
        let mut totals = [0; 4];
        for &rank in self.best_rule.values() {
            totals[usize::from(rank)] += 1;
        }
        totals
    }
}

fn write_brief_row(row: &Value, url: &str, out: &mut impl Write) -> Result<()> {
    use summary::evidence_lines;
    let url = row["details"]["pageUrl"].as_str().unwrap_or(url);
    write!(Escaped(out), "\n- {url} — {}", s(row, "message"))?;
    for line in evidence_lines(&row["details"]) {
        write!(Escaped(out), "\n  {line}")?;
    }
    Ok(())
}

struct Escaped<'a, W>(&'a mut W);

impl<W: Write> Write for Escaped<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut start = 0;
        for (index, byte) in bytes.iter().enumerate() {
            let entity: &[u8] = match byte {
                b'&' => b"&amp;",
                b'<' => b"&lt;",
                b'>' => b"&gt;",
                b'"' => b"&quot;",
                b'\'' => b"&apos;",
                _ => continue,
            };
            self.0.write_all(&bytes[start..index])?;
            self.0.write_all(entity)?;
            start = index + 1;
        }
        self.0.write_all(&bytes[start..])?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

fn write_document(
    result: &Value,
    overview: Overview,
    source: &mut impl Source,
    out: &mut impl Write,
    staged: Option<&crate::engine::SpooledAudit>,
) -> Result<()> {
    use base64::Engine as _;
    let url = s(result, "url");
    let groups = overview.sorted_categories();
    let [failed, warned, unmeasured, passed] = overview.rule_totals();
    let pages = result["coverage"]["measured"]
        .as_u64()
        .unwrap_or_else(|| n(result, "crawledPages"));
    let font = base64::engine::general_purpose::STANDARD
        .encode(include_bytes!("../../ui/fonts/dm-sans.woff2"));
    let mark = base64::engine::general_purpose::STANDARD
        .encode(include_bytes!("../../ui/images/sonjoo-mark.png"));
    let theme = include_str!("../../assets/report/theme.css");
    let name = crate::PRODUCT_NAME;
    write!(
        out,
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data:; base-uri 'none'; form-action 'none'">
<title>{name} — SEO Audit Report</title>
<style>
{theme}
@font-face{{font-family:"DM Sans";src:url("data:font/woff2;base64,{font}") format("woff2");font-weight:400 700;font-display:swap}}
:root{{color-scheme:light;font:16px/1.55 "DM Sans",system-ui,sans-serif;background:var(--color-surface);color:var(--color-ink)}}
*{{box-sizing:border-box}}
body{{width:min(100% - 2rem,68rem);margin:auto;padding-block:2rem}}
a{{color:var(--color-accent);text-underline-offset:3px}}
:focus-visible{{outline:2px solid var(--color-accent);outline-offset:3px}}
h1{{color:var(--color-accent);font-size:clamp(2.5rem,6vw,4.5rem);font-weight:650;line-height:1.15;letter-spacing:-.025em}}
h1,h2,p{{margin:.35rem 0}}
.report-brand{{display:flex;align-items:center;gap:.35rem;font-weight:700}}
.address,li,pre{{overflow-wrap:anywhere}}
.address{{color:var(--color-muted);font: .875rem/1.55 ui-monospace,monospace}}
.metrics{{display:grid;grid-template-columns:repeat(auto-fit,minmax(8rem,1fr));gap:2px;margin:1.5rem 0 .5rem;background:var(--color-surface)}}
.metrics div{{background:var(--color-accent-soft);padding:1rem}}
.metrics dt{{font-size:.875rem;color:var(--color-muted)}}
.metrics dd{{font-size:1.6rem;font-weight:650;margin:0;font-variant-numeric:tabular-nums}}
.metrics .score{{border-radius:10px 0 0 10px;background:var(--color-night);color:var(--color-gold)}}
.metrics .score dt{{color:var(--color-night-muted)}}
.coverage{{color:var(--color-muted);font-size:.875rem}}
section{{margin-block:1.5rem}}
.group{{border:1px solid var(--color-line);border-radius:9px;background:#fff;padding:0 .75rem;margin:.6rem 0}}
summary{{cursor:pointer;min-height:44px;padding-block:.6rem;font-weight:650}}
.jump ul{{display:flex;flex-wrap:wrap;gap:.45rem 1.125rem;padding-inline-start:1.1rem}}
ul.rows{{padding:0;list-style:none;margin:0}}
.crawl-table{{overflow:auto}}
.crawl-table table{{width:100%;border-collapse:collapse}}
.crawl-table th,.crawl-table td{{padding:.4em .6em;text-align:start;vertical-align:top;border-bottom:1px solid var(--color-line);overflow-wrap:anywhere}}
.rows li{{border-block-start:1px solid var(--color-line);padding-inline:.2rem}}
.rows li p{{max-width:70ch}}
.rows li details[open]{{padding-block-end:.5rem}}
.tag{{margin-inline:.2em .4em;padding:.15em .35em;border-radius:4px;background:var(--color-soft);color:var(--color-muted);font-size:.8125rem}}
.tag.fail{{background:var(--color-fail-bg);color:var(--color-fail)}}
.tag.warn{{background:var(--color-warn-bg);color:var(--color-warn)}}
.tag.pass{{background:var(--color-pass-bg);color:var(--color-pass)}}
pre{{max-height:24rem;overflow:auto;white-space:pre-wrap;padding:.6rem;background:var(--color-soft);border:1px solid var(--color-line);border-radius:5px}}
footer{{border-block-start:1px solid var(--color-line);padding-block:1rem;color:var(--color-muted)}}
</style></head><body><header>
<div class="report-brand"><img src="data:image/png;base64,{mark}" width="32" height="32" alt=""><p>{name}</p></div>
<h1>SEO Audit Report</h1><p class="address">{}</p>
<dl class="metrics"><div class="score"><dt>{}</dt><dd>{}</dd></div>
<div><dt>Pages checked</dt><dd>{pages}</dd></div>
<div><dt>Failed rules</dt><dd>{failed}</dd></div><div><dt>Rules with warnings</dt><dd>{warned}</dd></div>
<div><dt>Passed rules</dt><dd>{passed}</dd></div><div><dt>Rules not measured</dt><dd>{unmeasured}</dd></div></dl>
"#,
        xml(url),
        score_heading(result),
        xml(&displayed_score(result)),
    )?;
    if let Some(notice) = super::browser_notice(result) {
        write!(
            out,
            "<p><strong>Browser coverage</strong> — {}</p>",
            xml(notice)
        )?;
    }
    if let Some(version) = scoring_version(result) {
        write!(out, "<p>Scoring model {version}</p>")?;
    }
    if let Some(text) = coverage(result) {
        write!(out, "<p class=\"coverage\">{}</p>", xml(&text))?;
    }
    if let Some(cap) = result.get("scoreCap").filter(|cap| !cap.is_null()) {
        write!(out, "<p>Score limit: {}</p>", xml(&display(cap)))?;
    }
    let catalog = crate::engine::categories();
    let names = groups
        .iter()
        .map(|&index| {
            let category = &array(result, "categoryResults")[index];
            let id = s(category, "categoryId");
            catalog
                .iter()
                .find(|item| item["id"] == id)
                .map_or_else(|| category_name(id), |item| s(item, "name"))
        })
        .collect::<Vec<_>>();
    if let Some(scope) = result["run"]["evidenceScope"].as_str() {
        write!(out, "<p>{}</p>", xml(scope))?;
    }
    out.write_all(b"</header><main>")?;
    let crawl = &result["extras"]["crawlIndex"];
    let index = staged.and_then(|report| report.inventory.as_ref());
    let archived = source.archived_extras();
    let count = if let Some(index) = index {
        Some(index.page_count()?)
    } else {
        archived
            .and_then(|input| input.count())
            .or_else(|| crawl["rows"].as_array().map(Vec::len))
    };
    if let Some(count) = count {
        write!(
            out,
            "<section><details><summary>Crawl Explorer · {} URLs</summary><p>{} pages checked</p><div class=\"crawl-table\" tabindex=\"0\" role=\"region\" aria-label=\"Crawl URLs\"><table><thead><tr><th>URL</th><th>HTTP</th><th>Final URL</th><th>Final HTTP</th><th>Canonical</th><th>Indexability</th><th>Discovery</th><th>Depth</th><th>Inlinks</th><th>Orphan candidate</th></tr></thead><tbody>",
            count,
            n(&crawl["coverage"], "measured")
        )?;
        let mut write_page = |page: &Value| -> Result<()> {
            out.write_all(b"<tr>")?;
            for key in [
                "url",
                "status",
                "finalUrl",
                "finalStatus",
                "canonical",
                "indexability",
                "sources",
                "depth",
                "inlinkCount",
                "orphanCandidate",
            ] {
                let value = &page[key];
                let cell = match value {
                    Value::Null => "—".to_owned(),
                    Value::Array(values) => values
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                    value => display(value),
                };
                write!(out, "<td>{}</td>", xml(&cell))?;
            }
            out.write_all(b"</tr>")?;
            Ok(())
        };
        if let Some(index) = index {
            index.visit("rows", |_, data| write_page(&serde_json::from_str(data)?))?;
        } else if let Some(input) = archived {
            input.visit(write_page)?;
        } else {
            for page in array(crawl, "rows") {
                write_page(page)?;
            }
        }
        out.write_all(b"</tbody></table></div></details></section>")?;
    }
    for (title, lines) in summary::sections(result, usize::MAX) {
        write!(out, "<section><h2>{}</h2><ul>", xml(title))?;
        for line in lines {
            write!(out, "<li>{}</li>", xml(&line))?;
        }
        out.write_all(b"</ul></section>")?;
    }
    let queue = summary::repair_queue(&result["reportSummary"]).unwrap_or_default();
    if !queue.is_empty() {
        out.write_all(b"<section><details><summary>Developer briefs</summary>")?;
        for row in queue {
            write!(
                out,
                "<details><summary>{}</summary><pre tabindex=\"0\">{}",
                xml(s(row, "ruleName")),
                xml(&summary::brief_head(row))
            )?;
            let related = array(row, "affectedRuleIds");
            if related.len() > 1 {
                for id in related.iter().filter_map(Value::as_str) {
                    write!(out, "\n{}", xml(id))?;
                    source.write_brief(id, url, out)?;
                }
            } else {
                source.write_brief(s(row, "ruleId"), url, out)?;
            }
            out.write_all(b"</pre></details>")?;
        }
        out.write_all(b"</details></section>")?;
    }
    out.write_all(b"<section><h2>Findings</h2>")?;
    if names.is_empty() {
        out.write_all(b"<p>There are no findings in this report.</p>")?;
    } else {
        out.write_all(b"<details class=\"jump\"><summary>Jump to a category</summary><nav aria-label=\"Report categories\"><ul>")?;
        for (index, title) in names.iter().enumerate() {
            write!(
                out,
                "<li><a href=\"#category-{index}\">{}</a></li>",
                xml(title)
            )?;
        }
        out.write_all(b"</ul></nav></details>")?;
    }
    for (index, (&category_index, title)) in groups.iter().zip(names).enumerate() {
        let category = &array(result, "categoryResults")[category_index];
        let open = if index == 0 { " open" } else { "" };
        write!(
            out,
            "<details class=\"group\" id=\"category-{index}\"{open}><summary>{} · {}</summary><ul class=\"rows\" role=\"list\">",
            xml(title),
            xml(&category_score_label(result, category))
        )?;
        source.write_rows(
            category_index,
            is_evidence_only_category(result, category),
            out,
        )?;
        out.write_all(b"</ul></details>")?;
    }
    out.write_all(b"</section>")?;
    for (title, field) in [("Page snapshot", "page"), ("Additional evidence", "extras")] {
        if let Some(value) = result.get(field).filter(|value| !value.is_null()) {
            write!(
                out,
                "<section><details><summary>{title}</summary><pre tabindex=\"0\" aria-label=\"{title}\">",
            )?;
            if let Some(report) = staged.filter(|_| field == "extras") {
                serde_json::to_writer_pretty(Escaped(out), &super::spooled::Extras(report, value))?;
            } else if let Some(input) = source.archived_extras().filter(|_| field == "extras") {
                input.write(Escaped(out))?;
            } else {
                serde_json::to_writer_pretty(Escaped(out), value)?;
            }
            out.write_all(b"</pre></details></section>")?;
        }
    }
    write!(
        out,
        r#"</main><footer><a href="https://sajaddehshiri.ir/">Created by Sajad Dehshiri</a><details><summary>DM Sans font license</summary><pre tabindex="0">{}</pre></details><details><summary>Tailwind CSS license</summary><pre tabindex="0">{}</pre></details></footer></body></html>"#,
        xml(include_str!("../../ui/fonts/OFL-DM-Sans.txt")),
        xml(include_str!("../../LICENSES/tailwindcss.txt")),
    )?;
    Ok(())
}

fn write_row(
    row: &Value,
    focus: bool,
    out: &mut impl Write,
    peers: Option<&crate::peers::Peers>,
    technical: Option<&mut super::Deferred>,
) -> Result<()> {
    let id = s(row, "ruleId");
    let name = row["ruleName"].as_str().unwrap_or_else(|| rule_name(id));
    let name = if name.is_empty() { id } else { name };
    let (class, label) = match s(row, "status") {
        _ if row["scoringRole"] == "not-applicable" => ("unmeasured", "Outside scoring scope"),
        _ if row["scoringRole"] == "unknown-applicability" => {
            ("unmeasured", "Unknown applicability")
        }
        _ if row["scoringRole"] == "unmeasured" => ("unmeasured", "Not measured"),
        _ if row["advisory"] == true && row["status"] != "not-measured" => {
            ("unmeasured", "Advisory")
        }
        "fail" => ("fail", "Failed"),
        "warn" => ("warn", "Warning"),
        "pass" => ("pass", "Passed"),
        _ => ("unmeasured", "Not measured"),
    };
    write!(
        out,
        "<li data-rule-id=\"{}\" data-page-url=\"{}\"><details><summary><strong class=\"tag {class}\">{label}</strong> {}</summary><p>",
        xml(id),
        xml(s(&row["details"], "pageUrl")),
        xml(name),
    )?;
    if let Some((peers, list)) = peers.zip(crate::peers::evidence::message(&row["details"])) {
        crate::peers::evidence::Message(list, crate::peers::Lists::Live(peers))
            .write(|piece| Ok(out.write_all(xml(piece).as_bytes())?))?;
    } else {
        out.write_all(xml(s(row, "message")).as_bytes())?;
    }
    out.write_all(b"</p>")?;
    if matches!(s(row, "scoringRole"), "measured" | "diagnostic")
        && let Some(role) = role_label(row)
    {
        write!(out, "<p>{role}</p>")?;
    }
    if let Some(class) = row["classification"].as_str() {
        write!(out, "<p>Classification: {}</p>", xml(class))?;
    }
    if let Some(reason) = row["reason"].as_str() {
        write!(out, "<p>{}</p>", xml(reason))?;
    }
    let recommendation = row["details"]["recommendation"]
        .as_str()
        .or_else(|| row["details"]["suggestion"].as_str())
        .unwrap_or_else(|| fix(id));
    if !recommendation.is_empty() && row["status"] != "pass" {
        let heading = if focus || row["advisory"] == true {
            "Guidance"
        } else {
            "How to fix it"
        };
        write!(
            out,
            "<p><strong>{heading}</strong></p><p>{}</p>",
            xml(recommendation)
        )?;
    }
    if let Some(details) = row.get("details").filter(|details| !details.is_null()) {
        let lines = summary::evidence_lines(details);
        if !lines.is_empty() {
            out.write_all(b"<details><summary>Page evidence</summary><ul>")?;
            for line in lines {
                write!(out, "<li>{}</li>", xml(&line))?;
            }
            out.write_all(b"</ul></details>")?;
        }
        out.write_all(b"<details><summary>Technical evidence</summary><pre tabindex=\"0\" aria-label=\"Technical evidence\">")?;
        if let Some(file) = technical {
            file.copy(&row["_htmlRange"], &mut Escaped(out))?;
        } else if let Some(index) = peers.filter(|_| details.is_object()) {
            serde_json::to_writer_pretty(
                Escaped(out),
                &crate::peers::Details(details, crate::peers::Lists::Live(index)),
            )?;
        } else {
            serde_json::to_writer_pretty(Escaped(out), details)?;
        }
        out.write_all(b"</pre></details>")?;
    }
    out.write_all(b"</details></li>")?;
    Ok(())
}
