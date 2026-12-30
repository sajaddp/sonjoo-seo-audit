//! Printable views of the recorded audit. Chromium only receives Sonjoo-authored HTML.
use super::{ExportIssue, ExportReport};
use crate::reports::{array, category_name, coverage, discovery_coverage_lines, s, summary, xml};
use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    io::{BufWriter, Seek, Write},
    sync::{Arc, atomic::AtomicBool},
};

const MAX_LOGO_BYTES: usize = 256 * 1024;
const MAX_LOGO_DIMENSION: u32 = 2048;
// Chromium repeats table fragmentation work across pages. Bound each printed table.
const INVENTORY_ROWS_PER_TABLE: usize = 100;

#[derive(Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Section {
    Findings,
    Categories,
    Advisory,
    CoverageChart,
    CoverageTable,
    OutcomesChart,
    OutcomesTable,
    HttpChart,
    HttpTable,
    IndexabilityChart,
    IndexabilityTable,
    IncomingChart,
    IncomingTable,
    ReferrersChart,
    ReferrersTable,
}

const PAGE_SECTIONS: [(Section, Section, &str); 4] = [
    (Section::HttpChart, Section::HttpTable, "HTTP status class"),
    (
        Section::IndexabilityChart,
        Section::IndexabilityTable,
        "Indexability",
    ),
    (
        Section::IncomingChart,
        Section::IncomingTable,
        "Followed incoming occurrences",
    ),
    (
        Section::ReferrersChart,
        Section::ReferrersTable,
        "Distinct referring pages · all link types",
    ),
];

#[derive(Default)]
struct PageCounts {
    population: u64,
    selected: u64,
    filtered: bool,
    http: [u64; 6],
    index: [u64; 10],
    incoming: [u64; 7],
    referrers: [u64; 7],
}

impl PageCounts {
    fn record(&mut self, row: &Value) {
        use crate::explorer::{recorded_status, status_class};
        self.selected += 1;
        let class = status_class(recorded_status(&row["status"]));
        self.http[HTTP.iter().position(|&name| name == class).unwrap_or(5)] += 1;
        self.index[INDEX
            .iter()
            .position(|&(key, _)| row["indexability"] == key)
            .unwrap_or(9)] += 1;
        let band = |count: Option<u64>| -> usize {
            match count {
                Some(0) => 0,
                Some(1..=4) => 1,
                Some(5..=9) => 2,
                Some(10..=24) => 3,
                Some(25..=99) => 4,
                Some(_) => 5,
                None => 6,
            }
        };
        let count = |key: &str| {
            row[key]
                .as_f64()
                .filter(|n| n.fract() == 0. && *n >= 0.)
                .map(|n| n as u64)
        };
        let followed = count("followedOccurrences");
        self.incoming[band(followed)] += 1;
        let referring = count("inlinkCount").filter(|n| *n > 0 || followed.is_some());
        self.referrers[band(referring)] += 1;
    }
}

const HTTP: [&str; 6] = ["1xx", "2xx", "3xx", "4xx", "5xx", "No page crawl status"];
const INDEX: [(&str, &str); 10] = [
    ("indexable", "Indexable"),
    ("noindex", "Noindex"),
    ("robots-blocked", "Blocked by robots.txt"),
    ("canonical-elsewhere", "Canonical elsewhere"),
    ("redirect", "Redirect"),
    ("redirect-loop", "Redirect loop"),
    ("http-status", "HTTP status"),
    ("non-html", "Non-HTML or empty"),
    ("not-fetched", "Not fetched"),
    ("unknown", "Unmeasured"),
];
const INCOMING: [&str; 7] = ["0", "1–4", "5–9", "10–24", "25–99", "100+", "Unmeasured"];

#[derive(Default)]
pub(crate) struct Branding {
    narrative: Option<String>,
    agency: Option<String>,
    client: Option<String>,
    logo: Option<String>,
    white_label: bool,
    sections: Option<Vec<Section>>,
    pages: Option<PageCounts>,
}

impl Branding {
    pub(crate) fn new(
        agency: Option<String>,
        client: Option<String>,
        logo_png_base64: Option<String>,
    ) -> Result<Self> {
        fn name(value: Option<String>) -> Result<Option<String>> {
            let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
                return Ok(None);
            };
            if value.chars().count() > 100 || value.chars().any(char::is_control) {
                bail!("Branding names must be at most 100 characters and on one line");
            }
            Ok(Some(value.to_owned()))
        }
        let logo = logo_png_base64.as_deref().map(validate_logo).transpose()?;
        Ok(Self {
            agency: name(agency)?,
            client: name(client)?,
            logo,
            ..Self::default()
        })
    }

    pub(crate) fn customize(
        mut self,
        white_label: bool,
        sections: Option<Vec<Section>>,
    ) -> Result<Self> {
        if sections.as_ref().is_some_and(Vec::is_empty) {
            bail!("Choose at least one report section.");
        }
        self.white_label = white_label;
        self.sections = sections;
        Ok(self)
    }

    pub(crate) fn with_narrative(mut self, text: Option<String>) -> Result<Self> {
        if let Some(text) = text.filter(|s| !s.trim().is_empty()) {
            if text.chars().count() > 3000
                || text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                bail!("Use up to 3,000 characters of plain report text.");
            }
            self.narrative = Some(super::Redactions::default().text(&text));
        }
        Ok(self)
    }

    pub(crate) fn needs_pages(&self) -> bool {
        self.sections.as_ref().is_some_and(|sections| {
            PAGE_SECTIONS
                .iter()
                .any(|(chart, table, _)| sections.contains(chart) || sections.contains(table))
        })
    }

    pub(crate) fn collect_pages(
        &mut self,
        source: &crate::explorer::Source<'_>,
        selection: &crate::explorer::InventoryQuery<'_>,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let mut pages = PageCounts {
            filtered: selection.has_filters(),
            ..Default::default()
        };
        source.visit("rows", |row| {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                bail!("Export cancelled");
            }
            pages.population += 1;
            if selection.matches(row) {
                pages.record(row);
            }
            Ok(())
        })?;
        self.pages = Some(pages);
        Ok(())
    }

    fn includes(&self, section: Section) -> bool {
        self.sections
            .as_ref()
            .is_none_or(|items| items.contains(&section))
    }
}

fn validate_logo(value: &str) -> Result<String> {
    if value.len() > MAX_LOGO_BYTES.div_ceil(3) * 4 {
        bail!("The PNG logo must be at most 256 KiB");
    }
    let decoded = STANDARD
        .decode(value)
        .context("The logo must be a base64-encoded PNG")?;
    if decoded.len() > MAX_LOGO_BYTES {
        bail!("The PNG logo must be at most 256 KiB");
    }
    if decoded.len() < 33 || !decoded.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR") {
        bail!("The logo must be a PNG image");
    }
    let width = u32::from_be_bytes(decoded[16..20].try_into()?);
    let height = u32::from_be_bytes(decoded[20..24].try_into()?);
    if !(1..=MAX_LOGO_DIMENSION).contains(&width) || !(1..=MAX_LOGO_DIMENSION).contains(&height) {
        bail!("The PNG logo can be at most 2048 × 2048 pixels");
    }
    let mut remaining = &decoded[8..];
    let mut image_data = false;
    while let Some(header) = remaining.get(..8) {
        let length = usize::try_from(u32::from_be_bytes(header[..4].try_into()?))?;
        let chunk = remaining
            .get(..length.saturating_add(12))
            .context("The PNG logo is incomplete")?;
        let end = chunk.len() - 4;
        let mut crc = flate2::Crc::new();
        crc.update(&chunk[4..end]);
        if crc.sum() != u32::from_be_bytes(chunk[end..].try_into()?) {
            bail!("The PNG logo is damaged");
        }
        remaining = &remaining[chunk.len()..];
        match &header[4..] {
            b"acTL" => bail!("The PNG logo must be a static image"),
            b"IDAT" => image_data |= length > 0,
            b"IEND" if image_data && length == 0 && remaining.is_empty() => {
                return Ok(STANDARD.encode(decoded));
            }
            _ => {}
        }
    }
    bail!("The PNG logo is incomplete")
}

const BRAND_FOOTER: &str = "@page { @bottom-left { content: 'Sonjoo'; color: #495e73; font: 8pt Vazirmatn, sans-serif; } }";
const DOCUMENT_STYLE: &str = r#"
@page {
  size: A4;
  margin: 15mm 15mm 19mm;
  @bottom-right { content: counter(page) ' / ' counter(pages); color: #495e73; font: 8pt Vazirmatn, sans-serif; }
}
@page inventory {
  size: A4 landscape;
  margin: 14mm 15mm 17mm;
  @bottom-right { content: counter(page) ' / ' counter(pages); color: #495e73; font: 8pt Vazirmatn, sans-serif; }
}
*, *::before, *::after { box-sizing: border-box; }
body { margin: 0; color: var(--color-ink); background: white; font: 10pt/1.48 'Vazirmatn', system-ui, sans-serif; print-color-adjust: exact; overflow-wrap: anywhere; }
body.inventory { page: inventory; }
header { break-inside: avoid; padding: 5mm 6mm 6mm; margin-bottom: 6mm; border-top: 1.1mm solid var(--color-gold); background: var(--color-night); color: white; }
.header-brand { display: flex; align-items: center; gap: 3mm; min-height: 7mm; font-size: 11pt; font-weight: 700; }
.header-brand:empty { display: none; }
.header-brand img.product-mark { width: 7mm; height: 7mm; border-radius: 1.4mm; padding: .8mm; background: white; }
.agency-logo { margin-inline-start: auto; max-width: 40mm; max-height: 12mm; object-fit: contain; background: white; padding: 1.1mm; }
.prepared { margin: 1.5mm 0 0; color: var(--color-night-muted); }
header p { margin: 2mm 0 0; }
.target { color: white; font-size: 11pt; }
.recorded { color: var(--color-night-muted); font-size: 9pt; }
h1, h2, h3 { margin: 0; line-height: 1.22; break-after: avoid; }
h1 { margin-top: 5mm; font-size: 29pt; letter-spacing: -.024em; }
h2 { margin: 6mm 0 2.5mm; padding-bottom: 1.5mm; border-bottom: .4mm solid var(--color-line); font-size: 17pt; letter-spacing: -.015em; }
h3 { margin: 0 0 1mm; font-size: 12pt; }
p { margin: 0 0 2mm; orphans: 2; widows: 2; }
ul { margin: 1mm 0 2mm; padding-inline-start: 5mm; }
li { margin-bottom: .8mm; }
.metrics { margin: 3mm 0; display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; background: var(--color-soft); break-inside: avoid; }
.metrics div { padding: 3mm; }
.metrics div:first-child { background: var(--color-accent-soft); color: var(--color-accent); }
.metrics dt { color: var(--color-muted); font-size: 8.5pt; }
.metrics dd { margin: .6mm 0 0; font-size: 17pt; font-weight: 700; line-height: 1.2; }
.note { border-inline-start: 1mm solid var(--color-gold); background: var(--color-soft); padding: 2.5mm 3mm; break-inside: avoid; }
ul.note { list-style: none; }
.note li { display: inline; }
.note li + li::before { content: "  •  "; color: var(--color-muted); white-space: pre; }
.section-note, .muted, .finding-meta { color: var(--color-muted); }
section { counter-reset: priority; }
h2 + p:has(+ .finding) { break-after: avoid; }
.finding { counter-increment: priority; border-top: .25mm solid var(--color-line); margin-top: 2mm; padding: 3mm 0 1mm 9mm; break-inside: avoid; }
.finding h3::before { content: counter(priority, decimal-leading-zero); display: inline-block; margin-inline-start: -9mm; width: 9mm; color: var(--color-accent); }
.finding-meta { font-size: 8.5pt; margin-bottom: 1.4mm; break-after: avoid; }
.badge { display: inline-block; font-weight: 700; margin-inline-end: 2mm; padding: .3mm 1.3mm; color: var(--color-ink); background: var(--color-soft); }
.badge.fail { background: var(--color-fail-bg); color: var(--color-fail); }
.badge.warn { background: var(--color-warn-bg); color: var(--color-warn); }
.issue-evidence { border-top: .25mm solid var(--color-line); padding: 1.45mm 0 1.2mm; font-size: 9pt; line-height: 1.32; }
.issue-evidence p { margin: 0 0 .65mm; }
.issue-url { break-after: avoid; }
.recommendation { white-space: pre-wrap; }
.recommendation strong { margin-inline-end: 1mm; }
pre { margin: 0; color: var(--color-muted); font: 8pt/1.24 'Vazirmatn', system-ui, sans-serif; white-space: pre-wrap; overflow-wrap: anywhere; unicode-bidi: isolate; }
table { border-collapse: collapse; table-layout: fixed; width: 100%; }
thead { display: table-header-group; }
th { text-align: start; }
thead th { background: var(--color-night); color: white; }
th, td { padding: 1.4mm 1.8mm; vertical-align: top; border-bottom: .25mm solid var(--color-line); }
tr { break-inside: avoid; }
tbody tr:nth-child(even) { background: var(--color-soft); }
.inventory table + table { break-before: page; }
.inventory th, .inventory td { font-size: 8.5pt; line-height: 1.28; padding: 1mm 1.5mm; }
.inventory th:nth-child(1) { width: 28%; }
.inventory th:nth-child(2) { width: 8%; }
.inventory th:nth-child(3), .inventory th:nth-child(4), .inventory th:nth-child(5) { width: 12%; }
.inventory th:nth-child(6) { width: 28%; }
bdi { unicode-bidi: isolate; }
.metrics, table { font-variant-numeric: tabular-nums; }
.report table th:first-child { width: 30%; }
.report table :is(td, th):not(:first-child) { text-align: end; }
.print-hint { display: none; }
@media screen {
  html { background: var(--color-soft); }
  body { max-width: 960px; margin: 0 auto 3rem; font-size: 1rem; line-height: 1.6; }
  header, main { padding: clamp(1rem, 5vw, 3.25rem); }
  header { margin: 0; }
  main { padding-top: 0; display: flow-root; }
  h1 { font-size: clamp(2rem, 5vw, 3rem); }
  h2 { margin-top: 2rem; }
  .metrics div, th, td { padding: .85rem; }
  .metrics dt, .finding-meta, .recorded { font-size: .9rem; }
  .metrics dd { font-size: 1.6rem; }
  .finding { padding-block: 1.1rem .5rem; }
  .print-hint { display: block; margin: 0; padding: .6rem 1rem; color: var(--color-muted); background: var(--color-soft); text-align: end; font-size: .875rem; }
}
@media screen and (max-width: 660px) {
  .metrics { grid-auto-flow: row; grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .metrics dd { font-size: 1.25rem; }
  .report table { table-layout: auto; font-size: .8125rem; }
  .report table th:first-child { width: auto; }
  .report thead th { overflow-wrap: normal; }
  th, td { padding: .5rem .2rem; }
}
"#;

pub(crate) fn write(
    report: ExportReport,
    branding: Branding,
    writer: impl Write,
    cancel: Arc<AtomicBool>,
) -> Result<()> {
    let mut document = tempfile::tempfile()?;
    {
        let mut html = BufWriter::new(&mut document);
        write_document(&report, &branding, &mut html)?;
        html.flush()?;
    }
    // Rendering only needs the private document. Release the projection and any row files.
    drop((report, branding));
    document.rewind()?;
    crate::browser::print_local_html(document, writer, cancel)
}

pub(crate) fn write_document(
    report: &ExportReport,
    branding: &Branding,
    out: &mut impl Write,
) -> Result<()> {
    let metadata = &report.header;
    let kind = s(&metadata["scope"], "kind");
    let (title, body_class) = match kind {
        "inventory" => ("Page inventory", "inventory"),
        "issue" if report.issue.as_ref().is_some_and(ExportIssue::advisory) => {
            ("SEO advisory evidence", "issue")
        }
        "issue" => ("SEO issue report", "issue"),
        _ => ("SEO audit report", "report"),
    };
    let theme = include_str!("../../../assets/report/theme.css");
    let font = crate::reports::EXPORT_FONT_CSS.as_str();
    let (suffix, footer) = if branding.white_label {
        ("", "")
    } else {
        (" | Sonjoo", BRAND_FOOTER)
    };
    write!(
        out,
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data:; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer"><title>{title}{suffix}</title><style>
{font}
{theme}{DOCUMENT_STYLE}{footer}</style></head><body class="{body_class}">
<p class="print-hint">Print or save as PDF · Ctrl+P / ⌘P</p><header>
<div class="header-brand">"#
    )?;
    if !branding.white_label {
        let mark = STANDARD.encode(include_bytes!("../../../ui/images/sonjoo-mark.png"));
        write!(
            out,
            r#"<img class="product-mark" src="data:image/png;base64,{mark}" alt="">Sonjoo"#
        )?;
    }
    if let Some(logo) = &branding.logo {
        write!(
            out,
            r#"<img class="agency-logo" src="data:image/png;base64,{logo}" alt="Agency logo">"#
        )?;
    }
    write!(out, "</div><h1>{title}</h1>")?;
    for (label, value) in [
        ("Prepared by", &branding.agency),
        ("Prepared for", &branding.client),
    ] {
        if let Some(value) = value {
            write!(
                out,
                "<p class=\"prepared\">{label} <bdi>{}</bdi></p>",
                xml(value)
            )?;
        }
    }
    write!(
        out,
        "<p class=\"target\"><bdi dir=\"ltr\">{}</bdi></p>",
        xml(s(metadata, "url"))
    )?;
    let recorded = report_timestamp(s(metadata, "timestamp"));
    let mode = match s(&metadata["scope"], "mode") {
        "single" => "Single page audit",
        "linked" => "Website crawl",
        "list" => "URL list audit",
        _ => "Audit scope unavailable",
    };
    write!(
        out,
        "<p class=\"recorded\">{mode} · {}</p></header><main>",
        xml(&recorded)
    )?;
    match kind {
        "inventory" => write_inventory(
            out,
            metadata,
            report.inventory.as_ref().context("No recorded inventory")?,
        )?,
        "issue" => write_issue(
            out,
            metadata,
            report.issue.as_ref().context("No recorded issue")?,
        )?,
        _ => write_report(out, metadata, branding)?,
    }
    write!(out, "</main></body></html>")?;
    Ok(())
}

fn report_timestamp(stamp: &str) -> String {
    if let Some(value) = crate::engine::parse_timestamp(stamp) {
        return value.strftime("Recorded %e %b %Y, %H:%M UTC").to_string();
    }
    if stamp.is_empty() {
        "Recording date unavailable".to_owned()
    } else {
        format!("Recorded {stamp}")
    }
}

fn displayed(value: &Value) -> String {
    match value {
        Value::Null => "Unavailable".to_owned(),
        Value::String(value) if value.is_empty() => "Unavailable".to_owned(),
        Value::String(value) => value.clone(),
        Value::Array(values) if values.is_empty() => "Unavailable".to_owned(),
        Value::Array(values) => values.iter().map(displayed).collect::<Vec<_>>().join(", "),
        _ => value.to_string(),
    }
}

fn metric(out: &mut impl Write, name: &str, value: &str) -> Result<()> {
    write!(out, "<div><dt>{name}</dt><dd>{}</dd></div>", xml(value))?;
    Ok(())
}

fn write_coverage(out: &mut impl Write, metadata: &Value) -> Result<()> {
    write!(out, "<section><h2>Scope and measurement coverage</h2><ul>")?;
    let scope = &metadata["scope"];
    if let Some(limit) = scope["pageLimit"]
        .as_u64()
        .filter(|_| scope["mode"] == "linked")
    {
        write!(
            out,
            "<li>Configured crawl limit of up to {limit} pages.</li>"
        )?;
    }
    if scope["rendered"] == true {
        write!(
            out,
            "<li>Browser rendering was requested. Recorded measurement coverage determines which checks could run.</li>"
        )?;
    }
    if scope["fixValidation"] == true {
        write!(
            out,
            "<li>Fix validation: the score applies to the selected checks.</li>"
        )?;
    }
    if let Some(line) = coverage(metadata) {
        write!(out, "<li>{}</li>", xml(&line))?;
    }
    let discovery = &metadata["coverage"]["discovery"];
    let discovery_counts = [
        ("eligible", "eligible URLs"),
        ("measured", "measured"),
        ("unmeasured", "unmeasured"),
    ]
    .into_iter()
    .filter_map(|(key, label)| {
        discovery[key]
            .as_u64()
            .map(|count| format!("{count} {label}"))
    })
    .collect::<Vec<_>>();
    if !discovery_counts.is_empty() {
        write!(
            out,
            "<li>URL discovery · {}</li>",
            discovery_counts.join(" · ")
        )?;
    }
    for line in discovery_coverage_lines(discovery) {
        write!(out, "<li>{}</li>", xml(&line))?;
    }
    if metadata["ruleCoverage"].is_object() {
        for line in summary::recorded_coverage_lines(metadata) {
            write!(out, "<li>{}</li>", xml(&line))?;
        }
    } else {
        write!(
            out,
            "<li>Rule coverage was unavailable in the recorded audit.</li>"
        )?;
    }
    if metadata["completionState"] == "completed-with-gaps" {
        write!(
            out,
            "<li>The run completed with coverage gaps. Findings cover only the pages measured.</li>"
        )?;
    }
    if metadata["coverage"]["detail"] == "aggregated" {
        write!(
            out,
            "<li>This audit retained aggregate totals and sampled observations.</li>"
        )?;
    }
    if metadata["redactedFields"]
        .as_u64()
        .is_some_and(|count| count > 0)
    {
        write!(
            out,
            "<li>Recognized credentials and sensitive fields are redacted in this export.</li>"
        )?;
    }
    write!(
        out,
        "<li>Findings describe the audited scope at the recorded time.</li></ul></section>"
    )?;
    Ok(())
}

fn badge(out: &mut impl Write, status: &str) -> Result<()> {
    let (class, label) = match status {
        "fail" => ("fail", "Failed"),
        "warn" => ("warn", "Warning"),
        "pass" => ("", "Passed"),
        "advisory" => ("", "Advisory"),
        "not-measured" => ("", "Not measured"),
        _ => ("", "Unavailable"),
    };
    write!(out, "<span class=\"badge {class}\">{label}</span>")?;
    Ok(())
}

fn text_paragraph(out: &mut impl Write, label: &str, text: &str) -> Result<()> {
    if !text.is_empty() {
        write!(
            out,
            "<p class=\"recommendation\"><strong>{label}</strong> <bdi>{}</bdi></p>",
            xml(text)
        )?;
    }
    Ok(())
}

fn distribution(
    out: &mut impl Write,
    title: &str,
    values: &[(&str, Option<u64>)],
    chart: bool,
    table: bool,
    pages: Option<&PageCounts>,
) -> Result<()> {
    if !chart && !table {
        return Ok(());
    }
    write!(out, "<section style='break-inside:avoid'><h2>{title}</h2>")?;
    let total = values.iter().filter_map(|(_, n)| *n).sum::<u64>();
    if total == 0 {
        return Ok(write!(
            out,
            "<p>No recorded counts for this distribution.</p></section>"
        )?);
    }
    if let Some(pages) = pages {
        let scope = if pages.filtered {
            "Filtered Pages"
        } else {
            "Full inventory"
        };
        if matches!(values, [("Unmeasured" | "No page crawl status", _)]) {
            return Ok(write!(
                out,
                "<p>{scope} · {total} of {} URLs. No measurements were recorded for this metric in the selection.</p></section>",
                pages.population
            )?);
        }
        write!(
            out,
            "<p>{scope} · {total} of {} URLs. Shares include URLs with missing evidence.</p>",
            pages.population
        )?;
    } else {
        write!(
            out,
            "<p>Full audit · {total} recorded results. Missing counts are excluded.</p>"
        )?;
    }
    if chart {
        for (label, value) in values {
            let width = 100.0 * value.unwrap_or_default() as f64 / total as f64;
            let number = value.map_or_else(|| "Unavailable".into(), |n| n.to_string());
            write!(
                out,
                "<div>{label} · {number}<div style='border-top:5pt solid var(--color-accent);width:{width:.2}%;margin:2pt 0 6pt'></div></div>"
            )?;
        }
    }
    if table {
        write!(
            out,
            "<table><thead><tr><th>Result</th><th>Count</th><th>Share</th></tr></thead><tbody>"
        )?;
        for (label, value) in values {
            write!(out, "<tr><td>{label}</td>")?;
            if let Some(n) = value {
                write!(
                    out,
                    "<td>{n}</td><td>{:.1}%</td>",
                    100.0 * *n as f64 / total as f64
                )?;
            } else {
                write!(out, "<td>Unavailable</td><td>—</td>")?;
            }
            write!(out, "</tr>")?;
        }
        write!(out, "</tbody></table>")?;
    }
    write!(out, "</section>")?;
    Ok(())
}

fn write_report(out: &mut impl Write, metadata: &Value, branding: &Branding) -> Result<()> {
    if let Some(text) = &branding.narrative {
        write!(
            out,
            r#"<h2>Author notes</h2><p dir="auto" style="white-space:pre-wrap;overflow-wrap:anywhere">{}</p>"#,
            xml(text)
        )?;
    }
    let findings = summary::repair_queue(&metadata["reportSummary"]);
    let queue = findings.unwrap_or_default();
    write!(
        out,
        "<section><h2>Executive summary</h2><dl class=\"metrics\">"
    )?;
    metric(
        out,
        super::super::score_heading(metadata),
        &super::super::displayed_score(metadata),
    )?;
    if let Some(version) = metadata["scoringVersion"].as_u64() {
        metric(out, "Scoring model", &version.to_string())?;
    }
    if let Some(measured) = metadata["coverage"]["measured"].as_u64() {
        metric(out, "Pages measured", &measured.to_string())?;
    } else {
        metric(out, "Pages reported", &displayed(&metadata["crawledPages"]))?;
    }
    let issue_count = findings.map(|items| items.len().to_string());
    metric(
        out,
        "Prioritized issues",
        issue_count.as_deref().unwrap_or("Unavailable"),
    )?;
    write!(out, "</dl>")?;
    if branding.includes(Section::Findings)
        && let Some(first) = queue
            .first()
            .filter(|first| !s(first, "ruleName").is_empty())
    {
        let failed = queue.iter().filter(|item| item["status"] == "fail").count();
        let warnings = queue.iter().filter(|item| item["status"] == "warn").count();
        write!(
            out,
            "<p>Fix queue · Failed: {failed} · Warnings: {warnings}. Start with <strong><bdi>{}</bdi></strong>.</p>",
            xml(s(first, "ruleName"))
        )?;
    }
    if metadata["reportSummary"]["scoreCapped"] == true {
        write!(
            out,
            "<p class=\"note\">A score limit applies to this audit. {}</p>",
            xml(s(&metadata["scoreCap"]["caps"][0], "reason"))
        )?;
    }
    if let Some(notice) = super::super::browser_notice(metadata) {
        write!(out, "<p class=\"note\">{}</p>", xml(&notice))?;
    }
    let reliability = summary::score_reliability_lines(metadata);
    if !reliability.is_empty() {
        write!(out, "<ul class=\"note\">")?;
        for line in reliability {
            write!(out, "<li>{}</li>", xml(&line))?;
        }
        write!(out, "</ul>")?;
    }
    for line in summary::outcome_lines(metadata) {
        write!(out, "<p>{}</p>", xml(&line))?;
    }
    write!(out, "</section>")?;
    write_coverage(out, metadata)?;
    if let Some(sections) = &branding.sections {
        let coverage = &metadata["ruleCoverage"];
        let counts = [
            ("Scored", "measuredResults"),
            ("Advisory", "advisoryResults"),
            ("Diagnostic", "diagnosticResults"),
            ("Not measured", "notMeasuredResults"),
            ("Not applicable", "notApplicableResults"),
            ("Unknown applicability", "unknownApplicabilityResults"),
        ]
        .map(|(name, key)| (name, coverage[key].as_u64()));
        distribution(
            out,
            "Rule coverage",
            &counts,
            sections.contains(&Section::CoverageChart),
            sections.contains(&Section::CoverageTable),
            None,
        )?;
        let categories = array(metadata, "categoryResults");
        let outcomes = [
            ("Passed", "passCount", 0),
            ("Warnings", "warnCount", 1),
            ("Failed", "failCount", 2),
            ("Not measured", "notMeasuredCount", 3),
        ]
        .map(|(label, key, index)| {
            (
                label,
                (!categories.is_empty()
                    && categories
                        .iter()
                        .all(|c| c["outcomes"].is_object() || c[key].is_u64()))
                .then(|| {
                    categories
                        .iter()
                        .map(|cat| super::super::category_counts(cat)[index])
                        .sum()
                }),
            )
        });
        distribution(
            out,
            "Scored, diagnostic and unmeasured outcomes",
            &outcomes,
            sections.contains(&Section::OutcomesChart),
            sections.contains(&Section::OutcomesTable),
            None,
        )?;
        for (i, (chart, table, title)) in PAGE_SECTIONS.into_iter().enumerate() {
            let (chart, table) = (sections.contains(&chart), sections.contains(&table));
            if !chart && !table {
                continue;
            }
            let Some(pages) = &branding.pages else {
                write!(
                    out,
                    "<h2>{title}</h2><p>No page inventory was recorded for this audit.</p>"
                )?;
                continue;
            };
            if pages.selected == 0 {
                write!(
                    out,
                    "<h2>{title}</h2><p>No inventory URLs match this selection.</p>"
                )?;
                continue;
            }
            let (labels, counts): (&[&str], &[u64]) = match i {
                0 => (&HTTP, &pages.http),
                1 => (&INDEX.map(|(_, label)| label), &pages.index),
                2 => (&INCOMING, &pages.incoming),
                _ => (&INCOMING, &pages.referrers),
            };
            let rows: Vec<_> = labels
                .iter()
                .zip(counts)
                .filter(|(_, count)| **count != 0)
                .map(|(&label, &count)| (label, Some(count)))
                .collect();
            distribution(out, title, &rows, chart, table, Some(pages))?;
        }
    }
    if branding.includes(Section::Findings) {
        write!(out, "<section><h2>Prioritized findings</h2>")?;
        if findings.is_none() {
            write!(
                out,
                "<p>Prioritized findings are unavailable for this recorded audit.</p>"
            )?;
        } else if queue.is_empty() {
            write!(
                out,
                "<p>The recorded fix queue contains no prioritized findings for this scope.</p>"
            )?;
        } else {
            write!(
                out,
                "<p class=\"section-note\">Review the highest-priority repairs first. Estimated points refer to scored checks.</p>"
            )?;
        }
        for finding in queue {
            let name = finding["ruleName"]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| s(finding, "ruleId"));
            write!(
                out,
                "<article class=\"finding\"><h3><bdi>{}</bdi></h3><p class=\"finding-meta\">",
                xml(name)
            )?;
            if finding["affectedUrls"].is_u64() || finding["targetScope"] == "site" {
                write!(out, "{}", xml(&summary::finding_scope(finding)))?;
            } else {
                badge(out, s(finding, "status"))?;
                write!(out, "Affected URL count unavailable")?;
            }
            if finding["estimatedPoints"].is_number() {
                write!(out, " · {} estimated points", finding["estimatedPoints"])?;
            }
            if let Some(role) = super::super::role_label(finding) {
                write!(out, " · {role}")?;
            }
            write!(out, "</p>")?;
            text_paragraph(out, "Recorded observation", s(finding, "evidence"))?;
            if let Some(reason) = finding["priorityReason"].as_str() {
                text_paragraph(out, "Priority", reason)?;
            }
            let label = if finding["reviewState"] == "needs-verification" {
                "What to check"
            } else {
                "Recommended fix"
            };
            text_paragraph(out, label, s(finding, "recommendation"))?;
            write!(out, "</article>")?;
        }
        write!(out, "</section>")?;
    }
    let categories = array(metadata, "categoryResults");
    if branding.includes(Section::Categories) && !categories.is_empty() {
        write!(
            out,
            "<section><h2>Scores by category</h2><table><thead><tr><th>Category</th><th>Score</th><th>Failed</th><th>Warnings</th><th>Not measured</th></tr></thead><tbody>"
        )?;
        for category in categories {
            let id = s(category, "categoryId");
            let name = category["categoryName"]
                .as_str()
                .unwrap_or_else(|| category_name(id));
            let [_, warn, fail, unmeasured] = super::super::category_counts(category);
            let count = |field, derived: u64| {
                if category["outcomes"].is_object() {
                    derived.to_string()
                } else {
                    displayed(&category[field])
                }
            };
            let scored = ["passCount", "failCount", "warnCount"].map(|key| category[key].as_u64());
            let assessed = scored.iter().flatten().any(|&count| count > 0)
                || metadata["scoringVersion"]
                    .as_u64()
                    .is_some_and(|version| version >= 10);
            let score = if crate::engine::is_evidence_category(id)
                || super::super::provisional_category(metadata, category)
            {
                super::super::category_score_label(metadata, category)
            } else {
                match (category["score"].as_u64(), assessed) {
                    (Some(value), true) => format!("{value}/100"),
                    (_, false) if scored == [Some(0); 3] => "Not measured".to_owned(),
                    _ => "Unavailable".to_owned(),
                }
            };
            write!(
                out,
                "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                xml(name),
                xml(&score),
                xml(&count("failCount", fail)),
                xml(&count("warnCount", warn)),
                xml(&count("notMeasuredCount", unmeasured))
            )?;
        }
        write!(out, "</tbody></table></section>")?;
    }
    let category_coverage = summary::category_coverage_lines(metadata);
    if branding.includes(Section::Categories) && !category_coverage.is_empty() {
        write!(out, "<section><h2>Score coverage by category</h2><ul>")?;
        for line in category_coverage {
            write!(out, "<li>{}</li>", xml(&line))?;
        }
        write!(out, "</ul></section>")?;
    }
    let evidence = array(&metadata["reportSummary"], "focusEvidence");
    if branding.includes(Section::Advisory) && !evidence.is_empty() {
        write!(
            out,
            "<section><h2>E-E-A-T and GEO evidence</h2><p>Advisory checks with one example per rule.</p>"
        )?;
        for row in evidence {
            write!(
                out,
                "<article class=\"finding\"><h3><bdi>{}</bdi></h3><p class=\"finding-meta\">{} · {} observations · {} not measured</p>",
                xml(s(row, "ruleName")),
                xml(s(row, "status")),
                row["observedCount"],
                row["notMeasuredCount"]
            )?;
            text_paragraph(out, "Example observation", s(row, "message"))?;
            text_paragraph(out, "Example URL", s(row, "pageUrl"))?;
            write!(out, "</article>")?;
        }
        write!(out, "</section>")?;
    }
    Ok(())
}

fn write_inventory(
    out: &mut impl Write,
    metadata: &Value,
    inventory: &super::Inventory,
) -> Result<()> {
    let selected = inventory.rows.count;
    let total = inventory.meta["total"].as_u64().unwrap_or(selected as u64);
    write!(
        out,
        "<section><h2>Export selection</h2><p>{selected} of {total} recorded URLs are included.</p>"
    )?;
    if let Some(filters) = metadata["scope"]["filters"]
        .as_object()
        .filter(|filters| !filters.is_empty())
    {
        write!(out, "<ul class=\"section-note\">")?;
        for (key, value) in filters {
            let name = match key.as_str() {
                "q" => "Search",
                "status" => "HTTP status",
                "statusClass" => "HTTP response class",
                "indexability" => "Indexability",
                "source" => "Discovery source",
                "path" => "URL path",
                "canonical" => "Canonical URL",
                "canonicalState" => "Canonical state",
                "contentType" => "Content type",
                "titleState" => "Title",
                "descriptionState" => "Meta description",
                "h1State" => "Primary heading",
                "measurement" => "Measurement coverage",
                "maxDepth" => "Maximum depth",
                "minInlinks" => "Minimum inlinks",
                "orphans" => "Orphan candidates",
                "sort" => "Sort by",
                "order" | "direction" => "Sort direction",
                _ => key,
            };
            write!(
                out,
                "<li>{} <bdi>{}</bdi></li>",
                xml(name),
                xml(&displayed(value))
            )?;
        }
        write!(out, "</ul>")?;
    }
    write!(out, "</section>")?;
    write_coverage(out, metadata)?;
    if selected == 0 {
        write!(
            out,
            "<p class=\"note\">No recorded URLs match this selection.</p>"
        )?;
        return Ok(());
    }
    write!(out, "<section><h2>Recorded pages</h2>")?;
    inventory.rows.visit(|index,row|{
        if index.is_multiple_of(INVENTORY_ROWS_PER_TABLE){
        write!(out, "<table><thead><tr><th>Page URL</th><th>HTTP</th><th>Measurement</th><th>Indexability</th><th>Discovered via</th><th>Title</th></tr></thead><tbody>")?;
        }
            write!(out, "<tr>")?;
            for key in [
                "url",
                "status",
                "measurement",
                "indexability",
                "sources",
                "title",
            ] {
                let value = match (key, &row[key]) {
                    ("title", Value::String(title)) if title.is_empty() => "Missing".to_owned(),
                    ("measurement" | "indexability", Value::String(status)) => {
                        status.replace('-', " ")
                    }
                    _ => displayed(&row[key]),
                };
                write!(out, "<td><bdi>{}</bdi></td>", xml(&value))?;
            }
            write!(out, "</tr>")?;
        if (index+1).is_multiple_of(INVENTORY_ROWS_PER_TABLE) || index+1==selected {
            write!(out, "</tbody></table>")?;
        }
        Ok(())
    })?;
    write!(out, "</section>")?;
    Ok(())
}

fn write_issue(out: &mut impl Write, metadata: &Value, issue: &ExportIssue) -> Result<()> {
    let finding = &issue.summary;
    let advisory = issue.advisory();
    let instruction = if finding["reviewState"] == "needs-verification" {
        "What to check"
    } else if advisory {
        "Guidance"
    } else {
        "Recommended fix"
    };
    let id = s(finding, "ruleId");
    let name = finding["ruleName"]
        .as_str()
        .filter(|name| !name.is_empty())
        .unwrap_or(id);
    write!(
        out,
        "<section><h2><bdi>{}</bdi></h2><p class=\"finding-meta\">",
        xml(name)
    )?;
    badge(
        out,
        if advisory {
            "advisory"
        } else {
            s(finding, "status")
        },
    )?;
    write!(out, "<bdi>{}</bdi></p><dl class=\"metrics\">", xml(id))?;
    if let Some(class) = finding["classification"].as_str() {
        metric(out, "Classification", class)?;
    }
    if !advisory && finding["targetScope"] == "site" {
        metric(
            out,
            "Affected targets",
            &displayed(&finding["affectedUrls"]),
        )?;
        metric(out, "Targets checked", &displayed(&finding["checkedUrls"]))?;
    } else {
        metric(
            out,
            if advisory {
                "Recorded URLs"
            } else {
                "Recorded affected URLs"
            },
            &issue.affected_urls.to_string(),
        )?;
    }
    metric(
        out,
        "Recorded evidence rows",
        &issue.evidence_rows.to_string(),
    )?;
    if let Some(role) = super::super::role_label(finding) {
        metric(out, "Scoring role", role)?;
    }
    for (field, label) in [
        ("failedPages", "Failed URLs"),
        ("warningPages", "URLs with warnings"),
    ] {
        if let Some(count) = finding[field].as_u64() {
            metric(out, label, &count.to_string())?;
        }
    }
    write!(out, "</dl>")?;
    text_paragraph(out, "Recorded observation", s(finding, "evidence"))?;
    if let Some(reason) = finding["priorityReason"].as_str() {
        text_paragraph(out, "Priority", reason)?;
    }
    text_paragraph(out, instruction, s(finding, "recommendation"))?;
    match issue.coverage {
        "samples" if advisory => write!(
            out,
            "<p class=\"note\">The export includes every recorded evidence row. Older aggregate reports may retain only examples.</p>"
        )?,
        "samples" => write!(
            out,
            "<p class=\"note\">The issue summary reports {} affected URLs. The export contains every evidence row still recorded for this issue. Older aggregate records may retain only examples.</p>",
            xml(&displayed(&finding["affectedUrls"]))
        )?,
        "unavailable" => write!(
            out,
            "<p class=\"note\">Detailed evidence was unavailable in this recorded audit.</p>"
        )?,
        _ => {}
    }
    write!(out, "</section>")?;
    write_coverage(out, metadata)?;
    if issue.evidence_rows > 0 {
        let heading = if advisory {
            "Recorded evidence"
        } else {
            "Affected URLs and evidence"
        };
        write!(out, "<section><h2>{heading}</h2>")?;
        issue.for_each_row(|row| {
            let url = row["pageUrl"]
                .as_str()
                .filter(|url| !url.is_empty())
                .unwrap_or("Audit-level observation");
            write!(
                out,
                "<article class=\"issue-evidence\"><p class=\"issue-url\">"
            )?;
            let status = s(row, "status");
            badge(
                out,
                if advisory && status != "not-measured" {
                    "advisory"
                } else {
                    status
                },
            )?;
            write!(
                out,
                "<strong><bdi dir=\"ltr\">{}</bdi></strong></p>",
                xml(url)
            )?;
            if advisory {
                text_paragraph(out, "Recorded status", status)?;
                text_paragraph(out, "Measurement reason", s(row, "reason"))?;
            }
            if let Some(role) = super::super::role_label(row) {
                text_paragraph(out, "Scoring role", role)?;
            }
            text_paragraph(out, "Observation", s(row, "message"))?;
            let recommendation = s(row, "recommendation");
            if recommendation != s(finding, "recommendation") {
                text_paragraph(out, instruction, recommendation)?;
            }
            if !row["details"].is_null() {
                let details = serde_json::to_string(&row["details"])?;
                write!(
                    out,
                    "<pre dir=\"ltr\" aria-label=\"Recorded technical evidence\">{}</pre>",
                    xml(&details)
                )?;
            }
            write!(out, "</article>")?;
            Ok(())
        })?;
        write!(out, "</section>")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reports::professional::ExportInventory;
    use serde_json::json;

    const HOST: &str = "https://example.test/";

    fn write_html(report: &ExportReport, branding: &Branding) -> String {
        let mut html = Vec::new();
        write_document(report, branding, &mut html).unwrap();
        String::from_utf8(html).unwrap()
    }

    #[test]
    fn page_distributions_keep_missing_evidence_in_the_filtered_denominator() -> Result<()> {
        let inventory = serde_json::json!({"rows":[
            {"url":"https://example.test/selected/a","status":200,"indexability":"indexable","followedOccurrences":5.0,"inlinkCount":1.0},
            {"url":"https://example.test/selected/b","status":0,"inlinkCount":0},
            {"url":"https://example.test/private","status":404,"indexability":"http-status","followedOccurrences":0}
        ]});
        let mut branding = Branding::default().customize(
            true,
            Some(vec![
                Section::HttpChart,
                Section::IndexabilityTable,
                Section::IncomingTable,
                Section::IncomingChart,
                Section::ReferrersTable,
            ]),
        )?;
        let mut out = Vec::new();
        write_report(&mut out, &serde_json::json!({}), &branding)?;
        assert!(String::from_utf8(out)?.contains("No page inventory was recorded"));
        let query =
            crate::explorer::InventoryQuery::parse(|key| (key == "path").then_some("/selected/"))?;
        branding.collect_pages(
            &crate::explorer::Source::borrowed(&inventory).unwrap(),
            &query,
            &AtomicBool::new(false),
        )?;
        let mut out = Vec::new();
        write_report(&mut out, &serde_json::json!({}), &branding)?;
        let report = String::from_utf8(out)?;
        assert_eq!(report.matches("Filtered Pages · 2 of 3 URLs").count(), 4);
        for expected in [
            "2xx · 1",
            "No page crawl status · 1",
            "<td>Indexable</td><td>1</td><td>50.0%",
            "5–9 · 1",
            "<td>5–9</td><td>1",
            "<td>1–4</td><td>1",
            "<td>Unmeasured</td><td>1",
        ] {
            assert!(report.contains(expected), "{expected}");
        }
        for hidden in [
            "4xx",
            "<td>2xx</td>",
            "Indexable · 1",
            "/selected/",
            "Prioritized findings",
        ] {
            assert!(!report.contains(hidden), "{hidden}");
        }
        let missing =
            crate::explorer::InventoryQuery::parse(|key| (key == "path").then_some("/selected/b"))?;
        branding.collect_pages(
            &crate::explorer::Source::borrowed(&inventory).unwrap(),
            &missing,
            &AtomicBool::new(false),
        )?;
        let mut out = Vec::new();
        write_report(&mut out, &serde_json::json!({}), &branding)?;
        let report = String::from_utf8(out)?;
        assert_eq!(report.matches("No measurements were recorded").count(), 4);
        assert!(!report.contains("width:100.00%"));
        Ok(())
    }

    #[test]
    fn validates_static_png_branding_and_rejects_non_raster_input() {
        let png = include_bytes!("../../../ui/images/sonjoo-mark.png");
        let logo = STANDARD.encode(png);
        let branded =
            Branding::new(Some("  Agency  ".to_owned()), None, Some(logo.clone())).unwrap();
        assert_eq!(branded.agency.as_deref(), Some("Agency"));
        assert_eq!(branded.logo.as_deref(), Some(logo.as_str()));
        for invalid in [
            STANDARD.encode("<svg onload='alert(1)'/>"),
            STANDARD.encode(&png[..33]),
            STANDARD.encode(vec![0; MAX_LOGO_BYTES + 2]),
            format!("data:image/png;base64,{logo}"),
        ] {
            assert!(validate_logo(&invalid).is_err());
        }
        let mut oversized = png.to_vec();
        oversized[16..20].copy_from_slice(&2049u32.to_be_bytes());
        assert!(validate_logo(&STANDARD.encode(oversized)).is_err());
        assert!(Branding::new(None, Some("two\nlines".to_owned()), None).is_err());
    }

    #[test]
    fn report_escapes_branding_and_includes_ranked_fixes_and_coverage() {
        let report = ExportReport {
            header: json!({
                "url": HOST,
                "timestamp": "2026-12-01T10:12:34Z",
                "overallScore": 52,
                "crawledPages": 2,
                "scope": {"kind": "report", "mode": "linked", "pageLimit": 10},
                "coverage": {"attempted": 3, "measured": 2, "notFetched": 1, "discovery":{"eligible":4,"measured":2,"unmeasured":2}},
                "ruleCoverage": {"catalogSize": 398, "selectedRules": 40, "measuredResults": 36, "notMeasuredResults": 4},
                "reportSummary": {"fixQueue": [
                    {"ruleName": "Title Tag Present", "status": "fail", "affectedUrls": 2, "evidence": "Contains <script>example()</script>", "recommendation": "Write a concise title"},
                    {"ruleName": "Title Tag Length", "status": "warn", "affectedUrls": 1, "recommendation": "Shorten the title"}
                ]},
                "categoryResults": [{"categoryId": "core", "warnCount": 1, "failCount": 2, "passCount": 4, "score": 52}]
            }),
            inventory: None,
            issue: None,
        };
        let branding =
            Branding::new(Some("Bright <Studio>".into()), Some("مشتری".into()), None).unwrap();
        let notes = Branding::default()
            .with_narrative(Some(
                "سلام <script>\nAuthorization: Bearer private-token".into(),
            ))
            .unwrap();
        let custom = write_html(&report, &notes);
        assert!(custom.contains("سلام &lt;script&gt;"));
        assert!(!custom.contains("private-token"));
        assert!(
            Branding::default()
                .with_narrative(Some("a".repeat(3001)))
                .is_err()
        );
        let html = write_html(&report, &branding);
        for expected in [
            r#"font-family:"Vazirmatn""#,
            "Executive summary",
            "52/100",
            "Measured 2 of 3 pages",
            "URL discovery · 4 eligible URLs · 2 measured · 2 unmeasured",
            "Bright &lt;Studio&gt;",
            "مشتری",
            "Write a concise title",
            "&lt;script&gt;",
            "script-src 'none'",
        ] {
            assert!(html.contains(expected), "missing {expected}");
        }
        assert!(!html.contains("<script>"));
        assert!(html.find("Title Tag Present").unwrap() < html.find("Title Tag Length").unwrap());
        assert!(!html.contains("estimated points"));
        assert!(html.contains("SEO audit report | Sonjoo"));
        assert!(Branding::default().customize(true, Some(vec![])).is_err());
        let analytics = Branding::default()
            .customize(
                false,
                Some(vec![Section::CoverageChart, Section::OutcomesTable]),
            )
            .unwrap();
        let html = write_html(&report, &analytics);
        assert!(html.contains("Measured 2 of 3 pages"));
        assert!(html.contains("Scored · 36"));
        assert!(html.contains("width:90.00%"));
        assert!(html.contains("<td>Passed</td><td>4</td><td>57.1%"));
        assert!(html.contains("<td>Not measured</td><td>Unavailable</td>"));
        assert!(!html.contains("<td>Scored</td>"));
        assert!(!html.contains("Prioritized findings"));
        let custom = branding
            .customize(true, Some(vec![Section::Categories]))
            .unwrap();
        let html = write_html(&report, &custom);
        for expected in [
            "<title>SEO audit report</title>",
            "Scores by category",
            "Measured 2 of 3 pages",
            "مشتری",
            "52/100",
        ] {
            assert!(html.contains(expected));
        }
        for omitted in ["Sonjoo", "Prioritized findings", "Title Tag Present"] {
            assert!(!html.contains(omitted));
        }
    }

    #[test]
    fn pdf_score_range_rounds_outward_like_the_dashboard() {
        let mut report = ExportReport {
            header: json!({"overallScore":70,"scoreReliability":{
                "state":"incomplete","lowerBound":60.219,"upperBound":82.1025641025641
            }}),
            inventory: None,
            issue: None,
        };
        for (upper, expected) in [
            (82.1025641025641, "82.11"),
            (82.10, "82.10"),
            (100., "100.00"),
        ] {
            report.header["scoreReliability"]["upperBound"] = json!(upper);
            let html = write_html(&report, &Branding::default());
            assert!(html.contains(&format!("Possible range: 60.21–{expected} / 100.")));
        }
        report.header["scoreReliability"]["lowerBound"] = json!(0);
        let html = write_html(&report, &Branding::default());
        assert!(html.contains("Insufficient evidence"));
        assert!(!html.contains(">0.00 / 100<"));
        assert!(html.contains("Measured checks only: 70/100"));
    }

    #[test]
    fn historical_report_with_unavailable_issues_does_not_claim_zero() {
        let mut report = ExportReport {
            header: json!({"url":HOST,"scope":{"kind":"report"},"ruleCoverage":{"selectedRules":0,"measuredResults":11},"categoryResults":[{"categoryName":"Core checks","score":0}]}),
            inventory: None,
            issue: None,
        };
        let html = write_html(&report, &Branding::default());
        assert!(html.contains("<dt>Prioritized issues</dt><dd>Unavailable</dd>"));
        assert!(html.contains("Prioritized findings are unavailable for this recorded audit"));
        assert!(html.contains("<th scope=\"row\">Core checks</th><td>Unavailable</td>"));
        assert!(html.contains("catalog rules: Unavailable · 0 selected · 11 measured results · advisory results: Unavailable · not measured: Unavailable"));
        report.header["reportSummary"] = json!({"fixQueue":[]});
        let html = write_html(&report, &Branding::default());
        assert!(html.contains("<dt>Prioritized issues</dt><dd>0</dd>"));
        assert!(html.contains("The recorded fix queue contains no prioritized findings"));
    }

    #[test]
    fn filtered_inventory_pdf_uses_export_order_and_matching_counts() {
        let report = ExportReport {
            header: json!({"url": HOST, "scope": {"kind":"inventory", "mode":"linked","filters":{"q":"safe","measurement":"measured"}}}),
            inventory: Some(super::super::Inventory::fixture(json!({
                "total": 8, "selected": 2,
                "rows": [
                    {"url":"https://example.test/safe-z", "status":200, "title":"& Unicode گروه"},
                    {"url":"https://example.test/safe-a", "status":200, "title":"Another page"}
                ]
            }))),
            issue: None,
        };
        let html = write_html(&report, &Branding::default());
        assert!(html.contains("2 of 8 recorded URLs"));
        assert!(html.contains("Search <bdi>safe"));
        assert!(html.contains("&amp; Unicode گروه"));
        assert!(html.find("safe-z").unwrap() < html.find("safe-a").unwrap());
    }

    #[test]
    fn inventory_print_tables_keep_every_row_in_order_across_page_batches() {
        let total = INVENTORY_ROWS_PER_TABLE * 2 + 1;
        let rows = (0..total)
            .map(|index| json!({"url":format!("{HOST}page-{index:04}"),"status":200}))
            .collect::<Vec<_>>();
        let report = ExportReport {
            header: json!({"url":HOST,"scope":{"kind":"inventory","mode":"linked"}}),
            inventory: Some(super::super::Inventory::fixture(
                json!({"total":total,"selected":total,"rows":rows}),
            )),
            issue: None,
        };
        let html = write_html(&report, &Branding::default());
        assert_eq!(html.matches("<table>").count(), 3);
        let mut last_position = 0;
        for index in 0..total {
            let url = format!("{HOST}page-{index:04}");
            assert_eq!(html.matches(&url).count(), 1);
            let position = html.find(&url).unwrap();
            assert!(position > last_position);
            last_position = position;
        }
    }

    #[test]
    fn issue_pdf_prints_every_recorded_row_without_turning_evidence_into_html() {
        let report = ExportReport::from_value(
            &json!({"url":HOST,"timestamp":"\"><script>timestamp()</script>","run":{"crawl":true},"coverage":{"detail":"per-page"},"categoryResults":[{
                "categoryId":"core","results":[
                    {"ruleId":"core-title-present","status":"fail","score":0,"weight":25,"message":"One","details":{"pageUrl":"https://example.test/first","snippet":"<img src=x onerror=probe()>","authorization":"secret"}},
                    {"ruleId":"core-title-present","status":"warn","score":50,"weight":25,"message":"Additional observation <svg/onload=probe()>","details":{"pageUrl":"https://example.test/first"}},
                    {"ruleId":"core-title-present","status":"fail","score":0,"weight":25,"message":"Two","details":{"pageUrl":"https://example.test/second"}},
                    {"ruleId":"core-title-present","status":"pass","score":100,"weight":25,"message":"Exclude me","details":{"pageUrl":"https://example.test/healthy"}}
                ]
            }]}),
            Some("core-title-present"),
            ExportInventory::Omit,
        ).unwrap();
        let html = write_html(&report, &Branding::default());
        assert_eq!(html.matches("class=\"issue-evidence\"").count(), 3);
        assert!(html.contains("<dt>Recorded affected URLs</dt><dd>2</dd>"));
        assert!(html.contains("https://example.test/first"));
        assert!(html.contains("https://example.test/second"));
        assert!(html.contains("&lt;img src=x onerror=probe()&gt;"));
        assert!(html.contains("&lt;svg/onload=probe()&gt;"));
        assert!(html.contains("&lt;script&gt;timestamp()&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("[redacted]"));
        assert!(!html.contains("secret"));
        assert!(!html.contains("Exclude me"));
    }

    #[test]
    fn advisory_pdf_preserves_evidence_without_scored_issue_labels() {
        use super::super::tests::{ADVISORY_RULE, advisory_fixture};
        let report = ExportReport::from_value(
            &advisory_fixture(),
            Some(ADVISORY_RULE),
            ExportInventory::Omit,
        )
        .unwrap();
        let html = write_html(&report, &Branding::default());
        assert!(html.contains("<h1>SEO advisory evidence</h1>"));
        assert!(html.contains("<dt>Recorded URLs</dt><dd>3</dd>"));
        assert_eq!(html.matches("class=\"issue-evidence\"").count(), 4);
        for value in [
            "Markdown H1 detected",
            "Reference returned an HTML fallback",
            "Review the referenced URL.",
            "No file observed",
            "not-applicable",
            "Another observation for the same URL",
            "&lt;details&gt;",
            "[redacted]",
        ] {
            assert!(html.contains(value), "{value}");
        }
        assert!(!html.contains("Recorded affected URLs"));
        assert!(!html.contains("Recommended fix"));
        assert!(!html.contains("badge fail"));
        assert!(!html.contains("badge warn"));
        assert!(!html.contains("private-fixture-value"));
    }
}
