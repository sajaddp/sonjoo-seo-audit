//! Spreadsheet output for recorded SEO report evidence.

use super::{ExportIssue, ExportReport, inventory_columns};
use anyhow::{Context, Result, bail};
use rust_xlsxwriter::{Color, Format, FormatAlign, Worksheet};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::io::Write;

const FONT: &str = "Vazirmatn";
const NAVY: Color = Color::RGB(0x142E49);
const BLUE: Color = Color::RGB(0x185BA4);
const GOLD: Color = Color::RGB(0xF3C171);
const WHITE: Color = Color::RGB(0xFFFFFF);
const STRIPE: Color = Color::RGB(0xF3F6FA);
const EXCEL_TEXT_LIMIT: usize = 32_767;
const EXCEL_LAST_ROW: u32 = 1_048_575;
const WORKBOOK_TITLE: &str = "Sonjoo SEO audit";
const INVENTORY_SHEET: &str = "Page inventory";

#[derive(serde::Serialize)]
pub(crate) struct Tab {
    name: String,
    rows: u32,
    columns: u16,
}

#[derive(Default)]
pub(crate) struct Workbook {
    inner: rust_xlsxwriter::Workbook,
    tabs: Vec<Tab>,
}

impl Workbook {
    pub(crate) fn save(mut self, writer: impl Write + Send, sheets: bool) -> Result<Vec<Tab>> {
        if sheets {
            let cells: u64 = self
                .tabs
                .iter()
                .map(|tab| (u64::from(tab.rows) + 1) * u64::from(tab.columns))
                .sum();
            anyhow::ensure!(cells <= 10_000_000, crate::sheets::CellLimit);
        }
        self.inner
            .save_to_writer(writer)
            .context("Write Excel export")?;
        Ok(self.tabs)
    }
}

/// Each sheet spools its rows to a private temporary file, and the final ZIP
/// streams straight to the supplied writer. Strings are always literal cells.
pub(crate) fn write(report: &ExportReport, writer: impl Write + Send) -> Result<()> {
    build(report)?.save(writer, false)?;
    Ok(())
}

pub(crate) fn build(report: &ExportReport) -> Result<Workbook> {
    let mut workbook = Workbook::default();
    workbook.inner.set_zip_compression_level(3);
    workbook.inner.set_properties(
        &rust_xlsxwriter::DocProperties::new()
            .set_title(WORKBOOK_TITLE)
            .set_author("Sonjoo"),
    );
    summary(&mut workbook, report)?;
    if let Some(issue) = &report.issue {
        issue_rows(&mut workbook, issue)?;
    } else {
        if report.header["scope"]["kind"] != "inventory" {
            categories(&mut workbook, &report.header)?;
            issues(
                &mut workbook,
                super::super::summary::repair_queue(&report.header["reportSummary"])
                    .unwrap_or_default(),
            )?;
            if let Some(observations) = report.header["reportSummary"]["focusEvidence"].as_array() {
                evidence(&mut workbook, observations)?;
            }
        }
        if let Some(inventory) = &report.inventory {
            pages(&mut workbook, &inventory.rows)?;
            custom_extraction(&mut workbook, &inventory.rows)?;
        }
    }
    Ok(workbook)
}

fn summary(workbook: &mut Workbook, report: &ExportReport) -> Result<()> {
    let header = &report.header;
    let scope = &header["scope"];
    let title = match scope["kind"].as_str() {
        Some("inventory") => INVENTORY_SHEET,
        Some("issue") if report.issue.as_ref().is_some_and(ExportIssue::advisory) => {
            "SEO advisory evidence"
        }
        Some("issue") => "SEO issue report",
        _ => WORKBOOK_TITLE,
    };
    let mode = match scope["mode"].as_str() {
        Some("single") => "Single page",
        Some("linked") => "Website crawl",
        Some("list") => "URL list",
        _ => "Unavailable",
    };
    let mut table = Table::new(
        workbook,
        "Summary",
        [("Metric", 31), ("Recorded value", 48), ("Context", 66)],
        0,
    )?;
    table.sheet.set_tab_color(GOLD);
    table.wrap_columns(&[1, 2]);
    table.metric("Report", title.into(), "Recorded audit evidence")?;
    table.metric("Audit target", (&header["url"]).into(), "Entry URL")?;
    table.metric("Audited at (UTC)", (&header["timestamp"]).into(), "")?;
    table.metric("Audit scope", mode.into(), "")?;
    if scope["fixValidation"] == true {
        table.metric(
            "Audit type",
            "Fix validation".into(),
            "The score applies to the selected checks",
        )?;
    }
    if scope["mode"] == "linked" || scope["mode"] == "list" {
        table.metric(
            "Page limit",
            (&scope["pageLimit"]).into(),
            "Configured maximum",
        )?;
    }
    let bounded = super::super::conservative_bounds(header).is_some();
    table.metric(
        if bounded {
            "Conservative lower bound"
        } else {
            "Overall score"
        },
        if !super::super::score_is_withheld(header)
            && !super::super::provisional_score(header)
            && !bounded
            && header["overallScore"].is_number()
        {
            (&header["overallScore"]).into()
        } else {
            super::super::displayed_score(header).into()
        },
        if bounded {
            "Lower endpoint of the recorded score interval"
        } else {
            "Recorded audit score for scored checks"
        },
    )?;
    if header["scoringVersion"].is_number() {
        table.metric("Scoring model", (&header["scoringVersion"]).into(), "")?;
    }
    if let Some(notice) = super::super::browser_notice(header) {
        table.metric("Browser coverage", notice.into(), "")?;
    }
    for line in super::super::summary::score_reliability_lines(header) {
        table.metric("Score reliability", line.as_str().into(), "")?;
    }
    for line in super::super::summary::category_coverage_lines(header) {
        table.metric("Category score coverage", line.as_str().into(), "")?;
    }
    let completion = match header["completionState"].as_str() {
        Some("completed-with-gaps") => "Completed with gaps",
        Some("completed") => "Completed",
        _ => "Unavailable",
    };
    table.metric("Completion", completion.into(), "")?;
    if !header["scoreCap"].is_null() {
        let cap = &header["scoreCap"];
        table.metric(
            "Score cap",
            cap.get("reason").unwrap_or(cap).into(),
            "A recorded condition limited the overall score",
        )?;
    }

    let coverage = &header["coverage"];
    let rules = &header["ruleCoverage"];
    if scope["kind"] == "report" {
        match super::super::summary::repair_queue(&header["reportSummary"]) {
            Some(fixes) => table.metric(
                "Prioritized issues",
                fixes.len().into(),
                "See the Issues sheet",
            )?,
            None => table.metric(
                "Prioritized issues",
                "Unavailable".into(),
                "This audit has no recorded fix queue",
            )?,
        }
    }
    for line in super::super::summary::outcome_lines(header) {
        table.metric("Recorded outcomes", line.as_str().into(), "")?;
    }
    for (label, value, note) in [
        (
            "Pages in audit",
            &header["crawledPages"],
            "Reported audit page count",
        ),
        (
            "Pages measured",
            &coverage["measured"],
            "Coverage reported by the audit",
        ),
        (
            "Pages attempted",
            &coverage["attempted"],
            "Coverage reported by the audit",
        ),
        (
            "Pages failed",
            &coverage["failed"],
            "Coverage reported by the audit",
        ),
        (
            "Pages not fetched",
            &coverage["notFetched"],
            "Rule evidence may be unavailable",
        ),
        (
            "Pages rate-limited",
            &coverage["rateLimited"],
            "Rule evidence may be unavailable",
        ),
        (
            "Selected rules",
            &rules["selectedRules"],
            "Rules selected for the audit",
        ),
        (
            "Measured rule results",
            &rules["measuredResults"],
            "Individual recorded results",
        ),
        (
            "Advisory results",
            &rules["advisoryResults"],
            "Recorded advisory observations",
        ),
        (
            "Unmeasured rule results",
            &rules["notMeasuredResults"],
            "Coverage gap, not a pass",
        ),
    ] {
        table.metric(label, value.into(), note)?;
    }
    if let Some(reasons) = rules["unmeasuredReasons"].as_object() {
        for (reason, count) in reasons {
            table.metric("Unmeasured reason", count.into(), reason)?;
        }
    }
    let discovery = &coverage["discovery"];
    for (label, value) in [
        ("Eligible discovered URLs", &discovery["eligible"]),
        ("Measured discovered URLs", &discovery["measured"]),
        ("Unmeasured discovered URLs", &discovery["unmeasured"]),
        ("Sitemap evidence complete", &coverage["sitemapComplete"]),
        (
            "Sitemap discovery complete",
            &discovery["sitemap"]["complete"],
        ),
        (
            "Browser-rendered pages",
            &discovery["javascript"]["pagesRendered"],
        ),
        (
            "Unmeasured browser rendering",
            &discovery["javascript"]["pagesUnmeasured"],
        ),
    ] {
        if !value.is_null() {
            table.metric(label, value.into(), "Recorded discovery coverage")?;
        }
    }

    if header["redactedFields"]
        .as_u64()
        .is_some_and(|count| count > 0)
    {
        table.metric(
            "Sensitive values masked",
            (&header["redactedFields"]).into(),
            "Workbook contains sanitized audit evidence",
        )?;
    }

    if let Some(inventory) = &report.inventory {
        table.metric(
            "Inventory rows in export",
            (&inventory.meta["selected"]).into(),
            "Includes recorded rows without measurements",
        )?;
        table.metric(
            "Inventory rows in audit",
            (&inventory.meta["total"]).into(),
            "",
        )?;
        if let Some(filters) = scope["filters"].as_object() {
            for (name, value) in filters {
                table.metric("Inventory selection", value.into(), filter_name(name))?;
            }
        }
    } else if scope["kind"] != "issue" {
        table.metric(
            INVENTORY_SHEET,
            "Unavailable".into(),
            "No inventory was recorded",
        )?;
    }
    if let Some(issue) = &report.issue {
        let finding = &issue.summary;
        let advisory = issue.advisory();
        if let Some(class) = finding["classification"].as_str() {
            table.metric("Classification", class.into(), "")?;
        }
        if let Some(reason) = finding["priorityReason"].as_str() {
            table.metric("Priority", reason.into(), "")?;
        }
        for (label, key) in [
            (
                if advisory {
                    "Advisory finding"
                } else {
                    "Issue"
                },
                "ruleName",
            ),
            ("Rule ID", "ruleId"),
            ("Category", "categoryName"),
            (
                if advisory {
                    "Recorded status"
                } else {
                    "Outcome"
                },
                "status",
            ),
            ("Recorded observation", "evidence"),
            (
                if finding["reviewState"] == "needs-verification" {
                    "Needs verification"
                } else if advisory {
                    "Guidance"
                } else {
                    "Recommended fix"
                },
                "recommendation",
            ),
        ] {
            table.metric(label, (&finding[key]).into(), "")?;
        }
        if !advisory && finding["targetScope"] == "site" {
            table.metric(
                "Affected targets",
                (&finding["affectedUrls"]).into(),
                "Site-wide finding",
            )?;
            table.metric("Targets checked", (&finding["checkedUrls"]).into(), "")?;
        } else {
            table.metric(
                if advisory {
                    "Recorded URLs"
                } else {
                    "Recorded affected URLs"
                },
                issue.affected_urls.into(),
                "Distinct URLs in the recorded evidence",
            )?;
        }
        table.metric(
            "Evidence rows",
            issue.evidence_rows.into(),
            "Before splitting long records into parts",
        )?;
        let coverage = match issue.coverage {
            "per-page" => "Per-page evidence",
            "samples" => "Recorded samples only",
            _ => "Unavailable",
        };
        table.metric(
            if advisory {
                "Evidence coverage"
            } else {
                "Issue evidence coverage"
            },
            coverage.into(),
            "",
        )?;
        if issue.evidence_rows > 0 {
            table.metric(
                "Evidence parts",
                if advisory { "Recorded evidence sheet" } else { "Affected URLs sheet" }.into(),
                "For long records, join the JSON parts by record and part number. Blank URLs are unassigned evidence.",
            )?;
        }
    }
    Ok(())
}

fn filter_name(name: &str) -> &str {
    match name {
        "q" => "Search",
        "statusClass" => "HTTP status class",
        "canonicalState" => "Canonical state",
        "maxDepth" => "Maximum depth",
        "minInlinks" => "Minimum inlinks",
        "contentType" => "Content type",
        "sort" => "Sort by",
        "order" => "Sort order",
        _ => name,
    }
}

fn categories(workbook: &mut Workbook, header: &Value) -> Result<()> {
    let mut table = Table::new(
        workbook,
        "Categories",
        [
            ("Category", 29),
            ("Category ID", 17),
            ("Score", 12),
            ("Passed", 12),
            ("Warnings", 12),
            ("Failed", 12),
            ("Unmeasured", 15),
            ("Scoring", 16),
        ],
        1,
    )?;
    for category in header["categoryResults"].as_array().into_iter().flatten() {
        let id = category["categoryId"].as_str().unwrap_or_default();
        let name = category["categoryName"]
            .as_str()
            .unwrap_or_else(|| super::super::category_name(id));
        let scored = crate::engine::category_has_scored_results(category)
            || header["scoringVersion"]
                .as_u64()
                .is_some_and(|version| version >= 10);
        let [passed, warned, failed, unmeasured] = super::super::category_counts(category);
        let count = |field, derived: u64| {
            if category["outcomes"].is_object() {
                Cell::Number(derived as f64)
            } else {
                (&category[field]).into()
            }
        };
        table.write([
            name.into(),
            id.into(),
            if scored {
                (&category["score"]).into()
            } else {
                Cell::Blank
            },
            count("passCount", passed),
            count("warnCount", warned),
            count("failCount", failed),
            count("notMeasuredCount", unmeasured),
            if super::super::is_evidence_only_category(header, category) {
                "Evidence only".into()
            } else if super::super::provisional_category(header, category) {
                "Provisional".into()
            } else {
                Cell::Blank
            },
        ])?;
    }
    table.filter()
}

fn evidence(workbook: &mut Workbook, observations: &[Value]) -> Result<()> {
    let mut table = Table::new(
        workbook,
        "E-E-A-T and GEO evidence",
        [
            ("Rule ID", 36),
            ("Outcome", 16),
            ("Observations", 16),
            ("Not measured", 16),
            ("Example observation", 65),
            ("Example URL", 48),
        ],
        1,
    )?;
    table.wrap_columns(&[4, 5]);
    for row in observations {
        table.write([
            (&row["ruleId"]).into(),
            (&row["status"]).into(),
            (&row["observedCount"]).into(),
            (&row["notMeasuredCount"]).into(),
            (&row["message"]).into(),
            (&row["pageUrl"]).into(),
        ])?;
    }
    table.filter()
}

pub(crate) fn repairs(report: &ExportReport, writer: impl Write + Send) -> Result<()> {
    let source =
        super::super::summary::repair_queue(&report.header["reportSummary"]).unwrap_or_default();
    let mut book = Workbook::default();
    let mut actions = Table::new(
        &mut book,
        "Actions",
        [
            ("Rule ID", 35),
            ("Repair", 52),
            ("Priority", 12),
            ("Affected URLs", 18),
            ("Evidence", 55),
            ("Owner", 24),
            ("Due date", 16),
            ("Status", 18),
            ("Notes", 42),
        ],
        1,
    )?;
    actions.wrap_columns(&[1, 4, 8]);
    let statuses = ["Open", "Completed", "Excluded"];
    for (i, item) in source.iter().enumerate() {
        actions.write([
            (&item["ruleId"]).into(),
            (&item["recommendation"]).into(),
            (i + 1).into(),
            (&item["affectedUrls"]).into(),
            (&item["evidence"]).into(),
            Cell::Blank,
            Cell::Blank,
            "Open".into(),
            Cell::Blank,
        ])?;
    }
    if !source.is_empty() {
        let validation = rust_xlsxwriter::DataValidation::new()
            .allow_list_strings(&statuses)?
            .ignore_blank(false);
        actions
            .sheet
            .add_data_validation(1, 7, source.len().try_into()?, 7, &validation)?;
    }
    actions.filter()?;
    let sheet = book.inner.add_worksheet();
    sheet
        .set_name("Progress")?
        .set_column_range_format(0, 1, &Format::new().set_font_name(FONT))?
        .set_column_width(0, 58)?
        .set_column_width(1, 16)?;
    sheet.write_string(
        0,
        0,
        "One action per grouped rule in the audit repair queue",
    )?;
    for (i, status) in statuses.iter().enumerate() {
        let row = (i + 1) as u32;
        sheet.write_string(row, 0, *status)?;
        let formula = format!(
            "=COUNTIF(Actions!H2:H{},A{})",
            source.len().max(1) + 1,
            row + 1
        );
        sheet.write_formula(
            row,
            1,
            rust_xlsxwriter::Formula::new(formula.as_str())
                .set_result(if i == 0 { source.len() } else { 0 }.to_string()),
        )?;
    }
    sheet
        .write_string(4, 0, "Applicable actions (open + completed)")?
        .write_formula(
            4,
            1,
            rust_xlsxwriter::Formula::new("=B2+B3").set_result(source.len().to_string()),
        )?;
    sheet.write_string(5, 0, "Offline copy. Edits do not sync with Sonjoo.")?;
    book.save(writer, false)?;
    Ok(())
}

fn issues(workbook: &mut Workbook, source: &[Value]) -> Result<()> {
    let mut table = Table::new(
        workbook,
        "Issues",
        [
            ("Priority order", 16),
            ("Issue", 39),
            ("Worst outcome", 16),
            ("Category", 27),
            ("Affected URLs", 17),
            ("Estimated lost points", 23),
            ("Recorded observation", 52),
            ("Recommended fix", 62),
            ("Rule ID", 36),
            ("Classification", 18),
            ("Targets checked", 18),
        ],
        1,
    )?;
    table.wrap_columns(&[2, 6, 7]);
    for (position, finding) in source.iter().enumerate() {
        let mut outcome = finding["status"].as_str().unwrap_or_default().to_owned();
        if let Some((failed, warnings)) = finding["failedPages"]
            .as_u64()
            .zip(finding["warningPages"].as_u64())
        {
            outcome.push_str(&format!(" · {failed} failed, {warnings} with warnings"));
        }
        if let Some(role) = super::super::role_label(finding) {
            outcome.push_str(&format!(" · {role}"));
        }
        if let Some(reason) = finding["priorityReason"].as_str() {
            outcome.push_str(&format!(" · {reason}"));
        }
        table.write([
            (position + 1).into(),
            (&finding["ruleName"]).into(),
            outcome.into(),
            (&finding["categoryName"]).into(),
            (&finding["affectedUrls"]).into(),
            (&finding["estimatedPoints"]).into(),
            (&finding["evidence"]).into(),
            (&finding["recommendation"]).into(),
            (&finding["ruleId"]).into(),
            (&finding["classification"]).into(),
            (&finding["checkedUrls"]).into(),
        ])?;
    }
    table.filter()
}

fn pages(workbook: &mut Workbook, source: &crate::explorer::Selected) -> Result<()> {
    let keys: Vec<_> = inventory_columns().collect();
    let mut has_long_values = false;
    {
        let mut table = Table::new(
            workbook,
            INVENTORY_SHEET,
            keys.iter().map(|key| page_column(key)),
            1,
        )?;
        source.visit(|_, row| {
            table.write(keys.iter().map(|key| {
                let cell = page_cell(row, key);
                if let Cell::Text(text) = &cell
                    && utf16_boundary(text, EXCEL_TEXT_LIMIT) < text.len()
                {
                    has_long_values = true;
                    return shortened(text, " … [See Long values]").into();
                }
                cell
            }))?;
            Ok(())
        })?;
        table.filter()?;
    }
    if has_long_values {
        let mut table = Table::new(
            workbook,
            "Long values",
            [
                ("Inventory row", 18),
                ("Column", 27),
                ("Part", 12),
                ("Full text", 72),
            ],
            0,
        )?;
        source.visit(|index, row| {
            for key in &keys {
                if let Cell::Text(text) = page_cell(row, key)
                    && utf16_boundary(&text, EXCEL_TEXT_LIMIT) < text.len()
                {
                    for (part, section) in utf16_chunks(&text).enumerate() {
                        table.write([
                            (index + 2).into(),
                            page_column(key).0.into(),
                            (part + 1).into(),
                            section.into(),
                        ])?;
                    }
                }
            }
            Ok(())
        })?;
        table.filter()?;
    }
    Ok(())
}

fn page_cell<'a>(row: &'a Value, key: &str) -> Cell<'a> {
    match (key, &row[key]) {
        ("sources" | "robotsDirectives", Value::Array(values)) => values
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
            .into(),
        (_, value) => value.into(),
    }
}

fn custom_extraction(workbook: &mut Workbook, source: &crate::explorer::Selected) -> Result<()> {
    use crate::explorer::{extraction_entries, extraction_text};
    if !source.extractions {
        return Ok(());
    }
    let mut table = Table::new(
        workbook,
        "Custom extraction",
        [
            ("URL", 52),
            ("Extraction", 27),
            ("Source", 16),
            ("Status", 16),
            ("Recorded matches", 18),
            ("Limited", 12),
            ("Value part", 13),
            ("Recorded values", 68),
            ("Note", 48),
        ],
        2,
    )?;
    table.wrap_columns(&[7, 8]);
    source.visit(|_, row| {
        for entry in extraction_entries(row) {
            let values = extraction_text(entry);
            let value_count = entry["values"].as_array().map_or(0, Vec::len);
            let parts = if values.is_empty() { Some("") } else { None };
            for (part, section) in parts.into_iter().chain(utf16_chunks(&values)).enumerate() {
                table.write([
                    (&row["url"]).into(),
                    (&entry["name"]).into(),
                    (&entry["source"]).into(),
                    (&entry["status"]).into(),
                    value_count.into(),
                    (&entry["truncated"]).into(),
                    (part + 1).into(),
                    section.into(),
                    (&entry["message"]).into(),
                ])?;
            }
        }
        Ok(())
    })?;
    table.filter()
}

pub(crate) fn inventory_schema() -> Value {
    let columns: Vec<_> = inventory_columns()
        .map(|key| json!({"key": key, "xlsxHeader": page_column(key).0}))
        .collect();
    json!({"sheet": INVENTORY_SHEET, "columns": columns})
}

fn page_column(key: &str) -> (&str, u16) {
    match key {
        "url" => ("URL", 52),
        "status" => ("HTTP status", 14),
        "finalUrl" => ("Final URL", 48),
        "finalStatus" => ("Final HTTP status", 18),
        "canonical" => ("Canonical URL", 48),
        "indexability" => ("Indexability", 23),
        "sources" => ("Discovery sources", 25),
        "depth" => ("Crawl depth", 15),
        "inlinkCount" => ("Inlinks", 14),
        "orphanCandidate" => ("Orphan candidate", 20),
        "linkCoverage" => ("Link coverage", 20),
        "measurement" => ("Measurement", 22),
        "title" => ("Title", 37),
        "metaDescription" => ("Meta description", 52),
        "h1" => ("First H1", 39),
        "h1Count" => ("H1 count", 14),
        "wordCount" => ("Word count", 15),
        "contentType" => ("Content type", 27),
        "responseTimeMs" => ("Response time (ms)", 22),
        "redirectCount" => ("Redirects", 15),
        "robotsDirectives" => ("Robots directives", 34),
        "canonicalState" => ("Canonical state", 19),
        "internalOutlinkCount" => ("Internal outlinks", 21),
        "externalOutlinkCount" => ("External outlinks", 21),
        "rendered" => ("Browser rendered", 20),
        "lcpMs" => ("LCP (ms)", 16),
        "cls" => ("CLS", 12),
        "inpMs" => ("Measured INP (ms)", 22),
        "error" => ("Fetch error", 53),
        _ => (key, 22),
    }
}

fn issue_rows(workbook: &mut Workbook, issue: &ExportIssue) -> Result<()> {
    let advisory = issue.advisory();
    let mut table = Table::new(
        workbook,
        if advisory {
            "Recorded evidence"
        } else {
            "Affected URLs"
        },
        [
            (
                if advisory {
                    "Recorded URL"
                } else {
                    "Affected URL"
                },
                55,
            ),
            ("Outcome", 15),
            if advisory {
                ("Recorded status", 17)
            } else {
                ("Score", 11)
            },
            ("Recorded observation", 51),
            (
                if advisory {
                    "Guidance"
                } else {
                    "Recommended fix"
                },
                58,
            ),
            ("Record", 13),
            ("Part", 12),
            ("Recorded evidence (JSON)", 74),
        ],
        1,
    )?;
    table.wrap_columns(&[3, 4]);
    let mut record = 0;
    issue.for_each_row(|row| {
        record += 1;
        // Include the complete projected row so even unusually large observations,
        // recommendations, and URLs can be reconstructed from the parts.
        let evidence = serde_json::to_string(row)?;
        for (part, section) in utf16_chunks(&evidence).enumerate() {
            table.write([
                (&row["pageUrl"]).into(),
                if advisory {
                    "Advisory".into()
                } else {
                    (&row["status"]).into()
                },
                (&row[if advisory { "status" } else { "score" }]).into(),
                (&row["message"]).into(),
                (&row["recommendation"]).into(),
                record.into(),
                (part + 1).into(),
                section.into(),
            ])?;
        }
        Ok(())
    })?;
    table.filter()
}

fn utf16_chunks(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let (part, remaining) = text.split_at(utf16_boundary(text, EXCEL_TEXT_LIMIT));
        text = remaining;
        Some(part)
    })
}

fn utf16_boundary(text: &str, max: usize) -> usize {
    if text.len() <= max {
        return text.len();
    }
    let mut units = 0;
    text.char_indices()
        .find_map(|(index, ch)| {
            units += ch.len_utf16();
            (units > max).then_some(index)
        })
        .unwrap_or(text.len())
}

fn display_text(original: &str) -> Cow<'_, str> {
    let limit = utf16_boundary(original, EXCEL_TEXT_LIMIT);
    if limit == original.len() {
        return original.into();
    }
    shortened(original, " … [Excel cell limit]").into()
}

fn shortened(original: &str, marker: &str) -> String {
    let preview = utf16_boundary(original, EXCEL_TEXT_LIMIT - marker.encode_utf16().count());
    format!("{}{marker}", &original[..preview])
}

pub(crate) enum Cell<'a> {
    Blank,
    Text(Cow<'a, str>),
    Number(f64),
    Boolean(bool),
}

impl<'a> From<&'a str> for Cell<'a> {
    fn from(value: &'a str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for Cell<'_> {
    fn from(value: String) -> Self {
        Self::Text(value.into())
    }
}

impl From<usize> for Cell<'_> {
    fn from(value: usize) -> Self {
        Self::Number(value as f64)
    }
}

impl<'a> From<&'a Value> for Cell<'a> {
    fn from(value: &'a Value) -> Self {
        match value {
            Value::Null => Self::Blank,
            Value::Bool(value) => Self::Boolean(*value),
            Value::String(value) => value.as_str().into(),
            Value::Number(number) => match number.as_f64() {
                // Excel keeps only 15 significant decimal digits. An oversized
                // exact integer must remain a literal string to preserve it.
                Some(n) if number.is_f64() || n.abs() < 1_000_000_000_000_000.0 => Self::Number(n),
                _ => number.to_string().into(),
            },
            _ => value.to_string().into(),
        }
    }
}

pub(crate) struct Table<'a> {
    sheet: &'a mut Worksheet,
    tab: &'a mut Tab,
    last_column: u16,
    plain: Format,
    striped: Format,
    wrapped: Format,
    wrapped_striped: Format,
    wraps: &'static [u16],
}

impl<'a> Table<'a> {
    pub(crate) fn new<'head>(
        workbook: &'a mut Workbook,
        name: &str,
        headers: impl IntoIterator<Item = (&'head str, u16)>,
        frozen_columns: u16,
    ) -> Result<Self> {
        let sheet = workbook.inner.add_worksheet_with_constant_memory()?;
        sheet.set_name(name)?;
        sheet.set_freeze_panes(1, frozen_columns)?;
        sheet.set_tab_color(BLUE).set_screen_gridlines(false);
        sheet.set_row_height(0, 27)?;
        let header = Format::new()
            .set_font_name(FONT)
            .set_background_color(NAVY)
            .set_font_color(WHITE)
            .set_align(FormatAlign::VerticalCenter)
            .set_bold();
        let mut last_column = 0;
        for (column, (title, width)) in headers.into_iter().enumerate() {
            last_column = column.try_into()?;
            sheet.set_column_width(last_column, width)?;
            sheet.write_string_with_format(0, last_column, title, &header)?;
        }
        let plain = Format::new()
            .set_font_name(FONT)
            .set_font_color(NAVY)
            .set_align(FormatAlign::Top);
        let striped = plain.clone().set_background_color(STRIPE);
        let tab = workbook.tabs.push_mut(Tab {
            name: name.into(),
            columns: last_column + 1,
            rows: 0,
        });
        Ok(Self {
            sheet,
            tab,
            last_column,
            wrapped: plain.clone().set_text_wrap(),
            wrapped_striped: striped.clone().set_text_wrap(),
            plain,
            striped,
            wraps: &[],
        })
    }

    fn wrap_columns(&mut self, columns: &'static [u16]) {
        self.wraps = columns;
    }

    pub(crate) fn write<'value>(
        &mut self,
        values: impl IntoIterator<Item = Cell<'value>>,
    ) -> Result<()> {
        let row = self.tab.rows + 1;
        if row > EXCEL_LAST_ROW {
            bail!("The export exceeds the Excel worksheet row limit.");
        }
        let is_striped = row.is_multiple_of(2);
        for (column, value) in values.into_iter().enumerate() {
            let column = column.try_into()?;
            let format = match (is_striped, self.wraps.contains(&column)) {
                (true, true) => &self.wrapped_striped,
                (true, false) => &self.striped,
                (false, true) => &self.wrapped,
                (false, false) => &self.plain,
            };
            match value {
                Cell::Blank => self.sheet.write_blank(row, column, format)?,
                Cell::Text(text) => self.sheet.write_string_with_format(
                    row,
                    column,
                    display_text(&text).as_ref(),
                    format,
                )?,
                Cell::Number(n) => self
                    .sheet
                    .write_number_with_format(row, column, n, format)?,
                Cell::Boolean(value) => self
                    .sheet
                    .write_boolean_with_format(row, column, value, format)?,
            };
        }
        self.tab.rows = row;
        Ok(())
    }

    fn metric<'value>(
        &mut self,
        label: &'value str,
        value: Cell<'value>,
        note: &'value str,
    ) -> Result<()> {
        let value = match value {
            Cell::Blank => "Unavailable".into(),
            other => other,
        };
        self.write([label.into(), value, note.into()])
    }

    pub(crate) fn collapse_details(&mut self, first: u16) -> Result<()> {
        self.sheet
            .group_columns_collapsed(first, self.last_column)?;
        Ok(())
    }

    pub(crate) fn filter(&mut self) -> Result<()> {
        self.sheet
            .autofilter(0, 0, self.tab.rows, self.last_column)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Cursor, Read};

    type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

    #[test]
    fn sheets_limit_counts_every_tab_and_header() {
        let workbook = Workbook {
            tabs: vec![
                Tab {
                    name: "Pages".into(),
                    rows: 999_999,
                    columns: 10,
                },
                Tab {
                    name: "Summary".into(),
                    rows: 0,
                    columns: 1,
                },
            ],
            ..Default::default()
        };
        assert!(
            matches!(workbook.save(Vec::new(), true), Err(error) if error.is::<crate::sheets::CellLimit>())
        );
    }

    fn entry(archive: &mut Zip<'_>, name: &str) -> String {
        let mut xml = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml
    }

    fn cell(worksheet: &str, address: &str) -> Option<String> {
        let (_, cell) = worksheet.split_once(&format!(r#"<c r="{address}""#))?;
        let (cell, _) = cell.split_once("</c>")?;
        let (_, text) = cell.split_once("<t")?;
        let (_, text) = text.split_once('>')?;
        let (text, _) = text.split_once("</t>")?;
        Some(quick_xml::escape::unescape(text).unwrap().into_owned())
    }

    fn fixture(kind: &str, inventory: Option<Value>) -> ExportReport {
        ExportReport {
            header: json!({
                "scope":{"kind":kind,"mode":"linked","filters":{"q":"filtered"}},
                "url":"https://example.test/",
                "timestamp":"2026-12-01T10:00:00Z",
                "overallScore":87,
                "crawledPages":10_000,
                "completionState":"completed-with-gaps",
                "coverage":{"measured":9999,"attempted":10000,"failed":1},
                "ruleCoverage":{"selectedRules":4,"measuredResults":39996,"notMeasuredResults":4},
                "categoryResults":[{"categoryName":"Core","categoryId":"core","passCount":2,"failCount":1,"score":90}],
                "reportSummary":{"fixQueue":[{"ruleId":"core-title-present","ruleName":"Title present","status":"fail","recommendation":"Provide a page-specific title."}]}
            }),
            inventory: inventory.map(super::super::Inventory::fixture),
            issue: None,
        }
    }

    #[test]
    fn remediation_tracks_one_group_and_keeps_input_literal() {
        let mut report = fixture("report", None);
        for entries in [
            json!([]),
            json!([{"ruleId":"core-title-present","recommendation":"=SUM(1,2) فارسی","affectedUrls":42,"evidence":"Missing title"}]),
        ] {
            let empty = entries.as_array().unwrap().is_empty();
            report.header["reportSummary"]["repairQueue"] = entries;
            let mut output = Vec::new();
            repairs(&report, &mut output).unwrap();
            let mut archive = Zip::new(Cursor::new(&output)).unwrap();
            let actions = entry(&mut archive, "xl/worksheets/sheet1.xml");
            let progress = entry(&mut archive, "xl/worksheets/sheet2.xml");
            assert!(!actions.contains("<f>"));
            assert!(progress.contains("COUNTIF(Actions!H2:H2,A2)"));
            assert!(progress.contains("B2+B3"));
            assert_eq!(actions.contains("Open,Completed,Excluded"), !empty);
            if !empty {
                assert_eq!(cell(&actions, "B2").as_deref(), Some("=SUM(1,2) فارسی"));
                assert_eq!(cell(&actions, "H2").as_deref(), Some("Open"));
                assert!(!actions.contains("H3"));
            }
        }
    }

    #[test]
    fn large_inventory_keeps_every_row_typed_and_filterable_without_formulas() {
        let rows: Vec<_> = (1..=10_000)
            .map(|i| {
                json!({
                    "url":format!("https://example.test/filtered-{i}"),
                    "status":200,
                    "rendered":false,
                    "measurement":"measured",
                    "title":"=HYPERLINK(\"https://example.invalid\") & آزمون",
                    "customExtraction":[{"name":"Item label","source":"original","status":"matched",
                        "values":[format!("item-{i}")]}],
                })
            })
            .collect();
        let report = fixture(
            "inventory",
            Some(json!({"rows":rows,"total":10001,"selected":10000})),
        );
        let mut output = Vec::new();
        write(&report, &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let workbook = entry(&mut archive, "xl/workbook.xml");
        assert!(workbook.contains(r#"name="Summary""#));
        assert!(workbook.contains(r#"name="Page inventory""#));
        assert!(workbook.contains(r#"name="Custom extraction""#));
        assert!(!workbook.contains(r#"name="Issues""#));
        assert!(!workbook.contains(r#"name="Categories""#));
        let summary = entry(&mut archive, "xl/worksheets/sheet1.xml");
        assert!(summary.contains("Completed with gaps"));
        assert!(summary.contains("Unmeasured rule results"));
        assert!(summary.contains("filtered"));
        let pages = entry(&mut archive, "xl/worksheets/sheet2.xml");
        assert_eq!(pages.matches("<row r=").count(), 10_001);
        assert!(pages.contains("https://example.test/filtered-10000"));
        assert_eq!(cell(&pages, "AC1").as_deref(), Some("Link coverage"));
        assert!(pages.contains(r#"<autoFilter ref="A1:AC10001""#));
        assert!(pages.contains(r#"topLeftCell="B2""#));
        let last_status = pages
            .split(r#"r="B10001""#)
            .nth(1)
            .unwrap()
            .split("</c>")
            .next()
            .unwrap();
        assert!(last_status.ends_with("><v>200</v>"));
        assert!(pages.contains(r#"t="b"><v>0</v>"#));
        assert!(pages.contains("=HYPERLINK(\"https://example.invalid\") &amp; آزمون"));
        assert!(pages.contains(r#"t="inlineStr""#));
        assert!(!pages.contains("<f>"));
        assert!(!pages.contains("<hyperlinks"));
        let extraction = entry(&mut archive, "xl/worksheets/sheet3.xml");
        assert_eq!(extraction.matches("<row r=").count(), 10_001);
        assert_eq!(cell(&extraction, "H10001").as_deref(), Some("item-10000"));
        assert!(extraction.contains(r#"<autoFilter ref="A1:I10001""#));
        assert!(
            archive
                .file_names()
                .all(|name| !name.unwrap().starts_with("xl/externalLinks/"))
        );
    }

    #[test]
    fn full_audit_has_prioritized_issues_and_categories() {
        let mut output = Vec::new();
        write(&fixture("report", None), &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let styles = entry(&mut archive, "xl/styles.xml");
        assert!(styles.contains(r#"<name val="Vazirmatn""#));
        let workbook = entry(&mut archive, "xl/workbook.xml");
        assert!(workbook.contains(r#"name="Categories""#));
        assert!(workbook.contains(r#"name="Issues""#));
        let issues = entry(&mut archive, "xl/worksheets/sheet3.xml");
        assert!(issues.contains("core-title-present"));
        assert!(issues.contains("Provide a page-specific title."));
        assert!(issues.contains(r#"<autoFilter ref="A1:K2""#));
    }

    #[test]
    fn workbook_keeps_the_issue_columns_and_the_exact_mixed_severity_distribution() {
        let mut report = fixture("report", None);
        report.header["reportSummary"]["repairQueue"] = serde_json::json!([{
            "ruleId":"core-title-present","ruleName":"Title present","status":"fail",
            "classification":"opportunity","checkedUrls":1200,"scoringRole":"mixed","affectedUrls":1000,"failedPages":1,"warningPages":999
        }]);
        let mut output = Vec::new();
        write(&report, &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let sheet = entry(&mut archive, "xl/worksheets/sheet3.xml");
        assert!(sheet.contains(r#"<autoFilter ref="A1:K2""#));
        assert_eq!(cell(&sheet, "J2").as_deref(), Some("opportunity"));
        assert!(sheet.contains(r#"r="K2""#));
        assert_eq!(
            cell(&sheet, "C2").as_deref(),
            Some("fail · 1 failed, 999 with warnings · Scored and diagnostic evidence")
        );
    }

    #[test]
    fn custom_extraction_sheet_uses_filtered_evidence_and_literal_text() {
        use super::super::ExportInventory;
        let origin = "https://example.test";
        let result = json!({"url":origin, "categoryResults":[], "extras":{"crawlIndex":{
        "scope":{"mode":"linked"},"rows":[
            {"url": format!("{origin}/in"), "customExtraction":[
                {"name":"Price","source":"original","status":"matched","values":["=SUM(1,2)"]},
                {"name":"API key","source":"rendered","status":"matched","values":["sensitive-record"]},
                {"name":"Unavailable","source":"rendered","status":"unavailable","values":[]}
            ]},
            {"url": format!("{origin}/out"), "customExtraction":[
                {"name":"Price","source":"original","status":"matched","values":["out-of-scope-value"]}
            ]}
        ]}}});
        let filters = [("path".to_owned(), "/in".to_owned())];
        let selection =
            crate::explorer::InventoryQuery::parse(|name| (name == "path").then_some("/in"))
                .unwrap();
        let report = ExportReport::from_value(
            &result,
            None,
            ExportInventory::Filtered {
                filters: &filters,
                selection: &selection,
            },
        )
        .unwrap();
        let mut output = Vec::new();
        write(&report, &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let workbook = entry(&mut archive, "xl/workbook.xml");
        assert!(workbook.contains(r#"name="Custom extraction""#));
        let extraction = entry(&mut archive, "xl/worksheets/sheet3.xml");
        assert!(extraction.contains(r#"<autoFilter ref="A1:I4""#));
        assert_eq!(cell(&extraction, "H2").as_deref(), Some("=SUM(1,2)"));
        assert_eq!(cell(&extraction, "H3").as_deref(), Some("[redacted]"));
        assert_eq!(cell(&extraction, "D4").as_deref(), Some("unavailable"));
        assert!(!extraction.contains("<f>"));
        assert!(!extraction.contains("sensitive-record"));
        assert!(!extraction.contains("out-of-scope-value"));
    }

    #[test]
    fn long_inventory_cell_continues_in_order_without_data_loss() {
        let url = format!("https://example.test/{}", "x".repeat(EXCEL_TEXT_LIMIT + 10));
        let projected = json!({"rows":[{"url":url}],"total":1,"selected":1});
        let mut output = Vec::new();
        write(&fixture("inventory", Some(projected)), &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let workbook = entry(&mut archive, "xl/workbook.xml");
        assert!(workbook.contains(r#"name="Long values""#));
        let inventory = entry(&mut archive, "xl/worksheets/sheet2.xml");
        assert!(
            cell(&inventory, "A2")
                .unwrap()
                .ends_with("[See Long values]")
        );
        let continuation = entry(&mut archive, "xl/worksheets/sheet3.xml");
        assert_eq!(cell(&continuation, "B2").as_deref(), Some("URL"));
        assert_eq!(
            format!(
                "{}{}",
                cell(&continuation, "D2").unwrap(),
                cell(&continuation, "D3").unwrap()
            ),
            url
        );
    }

    #[test]
    fn issue_workbook_retains_every_record_and_long_details() {
        let evidence = "check & compare < 😀".repeat(5400);
        let rows = [
            json!({"ruleId":"core-title-present","status":"fail","score":0,"weight":25,
                "message":"=A1+A2","details":{"pageUrl":"https://example.test/a","observation":evidence,
                "recommendation":"Provide a page-specific title."}}),
            json!({"ruleId":"core-title-present","status":"warn","score":50,"weight":25,
                "message":"Check title","details":{"pageUrl":"https://example.test/b"}}),
            json!({"ruleId":"core-title-present","status":"pass","score":100,"weight":25,
                "message":"Has a title","details":{"pageUrl":"https://example.test/c"}}),
        ];
        let result = json!({"url":"https://example.test/","run":{"crawl":true},
            "coverage":{"detail":"per-page"},"overallScore":50,"crawledPages":3,
            "categoryResults":[{"categoryId":"core","score":50,"results":rows}]});
        let report = ExportReport::from_value(
            &result,
            Some("core-title-present"),
            super::super::ExportInventory::Omit,
        )
        .unwrap();
        let mut output = Vec::new();
        write(&report, &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let workbook = entry(&mut archive, "xl/workbook.xml");
        assert!(workbook.contains(r#"name="Affected URLs""#));
        let rows = entry(&mut archive, "xl/worksheets/sheet2.xml");
        assert!(!rows.contains("https://example.test/c"));
        assert!(!rows.contains("<f>"));
        assert_eq!(cell(&rows, "D2").as_deref(), Some("=A1+A2"));
        assert_eq!(
            cell(&rows, "E2").as_deref(),
            Some("Provide a page-specific title.")
        );

        let expected = cell(&rows, "A2");
        let parts = (2..)
            .map_while(|row| {
                (cell(&rows, &format!("A{row}")) == expected)
                    .then(|| cell(&rows, &format!("H{row}")))
                    .flatten()
            })
            .collect::<Vec<_>>();
        assert!(parts.len() > 1);
        let reconstructed: Value = serde_json::from_str(&parts.concat()).unwrap();
        assert_eq!(reconstructed["details"]["observation"], evidence);
        let second_issue: Value =
            serde_json::from_str(&cell(&rows, &format!("H{}", parts.len() + 2)).unwrap()).unwrap();
        assert_eq!(second_issue["pageUrl"], "https://example.test/b");
    }

    #[test]
    fn advisory_workbook_has_all_recorded_rows_and_no_issue_score() {
        use super::super::tests::{ADVISORY_RULE, advisory_fixture};
        let report = ExportReport::from_value(
            &advisory_fixture(),
            Some(ADVISORY_RULE),
            super::super::ExportInventory::Omit,
        )
        .unwrap();
        let mut output = Vec::new();
        write(&report, &mut output).unwrap();
        let mut archive = Zip::new(Cursor::new(&output)).unwrap();
        let workbook = entry(&mut archive, "xl/workbook.xml");
        assert!(workbook.contains(r#"name="Recorded evidence""#));
        assert!(!workbook.contains(r#"name="Affected URLs""#));
        let summary = entry(&mut archive, "xl/worksheets/sheet1.xml");
        assert!(summary.contains("SEO advisory evidence"));
        assert!(!summary.contains("Recommended fix"));
        let rows = entry(&mut archive, "xl/worksheets/sheet2.xml");
        assert_eq!(cell(&rows, "C1").as_deref(), Some("Recorded status"));
        assert_eq!(cell(&rows, "E1").as_deref(), Some("Guidance"));
        for (index, status) in ["pass", "warn", "not-measured", "fail"]
            .into_iter()
            .enumerate()
        {
            let row = index + 2;
            assert_eq!(cell(&rows, &format!("B{row}")).as_deref(), Some("Advisory"));
            assert_eq!(cell(&rows, &format!("C{row}")).as_deref(), Some(status));
            let raw: Value =
                serde_json::from_str(&cell(&rows, &format!("H{row}")).unwrap()).unwrap();
            assert_eq!(raw["advisory"], true);
            assert!(raw["score"].is_null());
        }
        assert!(rows.contains("not-applicable"));
        assert!(rows.contains("[redacted]"));
        assert!(!rows.contains("private-fixture-value"));
    }

    #[test]
    fn long_evidence_round_trips_without_splitting_unicode_characters() {
        let text = format!(
            "{}😀{} & value",
            "a".repeat(EXCEL_TEXT_LIMIT - 1),
            "🚀".repeat(19_000)
        );
        let chunks: Vec<_> = utf16_chunks(&text).collect();
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].len(), EXCEL_TEXT_LIMIT - 1);
        assert!(chunks[1].starts_with('😀'));
        assert!(
            chunks
                .iter()
                .all(|part| part.encode_utf16().count() <= EXCEL_TEXT_LIMIT)
        );
        assert_eq!(chunks.concat(), text);
        let shortened = display_text(&text);
        assert!(shortened.ends_with("[Excel cell limit]"));
        assert!(shortened.encode_utf16().count() <= EXCEL_TEXT_LIMIT);
    }
}
