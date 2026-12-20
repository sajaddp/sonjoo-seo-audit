//! Local inventories never resolve links, fetch index members or evaluate workbook formulas.
use super::*;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::collections::{BTreeMap, BTreeSet};

type Save<'a> = dyn FnMut(usize, &str, Value) -> Result<()> + 'a;

pub(super) fn sitemap(
    file: &Path,
    members: &[PathBuf],
    mut remaining: u64,
    check: &impl Fn() -> Result<()>,
    save: &mut Save<'_>,
) -> Result<()> {
    ensure!(members.len() <= MAX_FILES, "Too many sitemap members");
    let mut supplied = BTreeMap::new();
    for path in members {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("Missing sitemap name")?;
        ensure!(
            supplied.insert(name, path).is_none(),
            "Duplicate sitemap filename"
        );
    }
    let mut children = Vec::new();
    let mut line = 0;
    for i in 0..=members.len() {
        check()?;
        let path = if i == 0 { file } else { children[i - 1] };
        let mut xml = String::new();
        let limit = remaining.min(crate::sitemap::MAX_SITEMAP_BYTES as u64);
        regular_file(path)?
            .take(limit + 1)
            .read_to_string(&mut xml)?;
        ensure!(xml.len() as u64 <= limit, "Sitemap exceeds input limit");
        remaining -= xml.len() as u64;
        crate::sitemap::visit_local(&xml, |index, raw, data| {
            check()?;
            if index {
                ensure!(i == 0, "Nested sitemap indexes are unsupported");
                let url =
                    crate::sitemap::sitemap_location(raw).context("Invalid sitemap member URL")?;
                let name = url
                    .path_segments()
                    .and_then(|mut s| s.next_back())
                    .context("Missing sitemap filename")?;
                children.push(
                    supplied
                        .remove(name)
                        .context("Supply a local file matching each index member exactly once")?
                        .as_path(),
                );
            } else {
                line += 1;
                save(
                    line,
                    if crate::sitemap::sitemap_location(raw).is_some() {
                        raw
                    } else {
                        ""
                    },
                    data,
                )?;
            }
            Ok(())
        })?;
        ensure!(supplied.is_empty(), "Unused sitemap members");
    }
    Ok(())
}

fn attr(tag: &BytesStart<'_>, name: &str) -> Result<Option<String>> {
    tag.try_get_attribute(name)?
        .map(|a| {
            Ok(a.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                .into_owned())
        })
        .transpose()
}

fn walk(
    xml: &str,
    check: &impl Fn() -> Result<()>,
    mut visit: impl FnMut(Event<'_>) -> Result<()>,
) -> Result<()> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0usize;
    let mut root = false;
    loop {
        check()?;
        let event = reader.read_event()?;
        match &event {
            Event::DocType(_) => bail!("Workbook DTDs are forbidden"),
            Event::Start(_) => {
                ensure!(
                    depth < 64 && (depth != 0 || !root),
                    "Invalid worksheet structure"
                );
                root = true;
                depth += 1;
            }
            Event::End(_) => depth = depth.checked_sub(1).context("Unexpected close")?,
            Event::Eof => {
                ensure!(root && depth == 0, "Truncated workbook XML");
                break;
            }
            _ => {}
        }
        visit(event)?;
    }
    Ok(())
}

fn append(text: &mut String, event: Event<'_>) -> Result<()> {
    match event {
        Event::Text(s) => text.push_str(&s.xml10_content()),
        Event::CData(s) => text.push_str(&s.xml10_content()),
        Event::GeneralRef(r) => {
            if let Some(c) = r.resolve_char_ref()? {
                text.push(c)
            } else {
                text.push_str(
                    quick_xml::escape::resolve_xml_entity(r.as_ref())
                        .context("Invalid XML reference")?,
                );
            }
        }
        _ => {}
    }
    ensure!(text.len() <= 8192, "Oversized workbook cell");
    Ok(())
}

pub(super) fn excel(
    path: &Path,
    sheets: &[String],
    column: &str,
    limit: u64,
    check: &impl Fn() -> Result<()>,
    save: &mut Save<'_>,
) -> Result<()> {
    let mut file = regular_file(path)?;
    ensure!(
        file.metadata()?.len() <= limit,
        "Workbook exceeds input budget"
    );
    let mut parts = BTreeMap::new();
    let mut remaining = limit.min(64 * MIB);
    let mut zip = zip::unstable::read::ZipIterable::try_new(&mut file, Default::default())?
        .enforce_header_consistency(true);
    for (i, entry) in zip.files()?.enumerate() {
        check()?;
        let entry = entry?;
        let name = entry.name()?.into_owned();
        ensure!(
            i < 512
                && !name.contains(['\\', ':'])
                && !name.split('/').any(|p| p == "..")
                && !name.starts_with('/')
                && !entry.is_symlink()
                && !entry.encrypted()
                && !name.starts_with("xl/externalLinks/")
                && !name.to_ascii_lowercase().ends_with(".bin"),
            "Unsafe or unsupported workbook part"
        );
        if !entry.is_dir() {
            remaining = remaining
                .checked_sub(entry.size())
                .context("Workbook expansion exceeds limit")?;
            ensure!(
                parts.insert(name, entry).is_none(),
                "Duplicate workbook part"
            );
        }
    }
    let has_shared = parts.contains_key("xl/sharedStrings.xml");
    let mut read = |name: &str| -> Result<String> {
        let entry = parts.remove(name).context("Missing workbook part")?;
        let size = entry.size();
        let mut xml = String::new();
        entry
            .with_reader(&mut file, Default::default())?
            .take(size + 1)
            .read_to_string(&mut xml)?;
        ensure!(xml.len() as u64 == size, "Invalid workbook size");
        Ok(xml)
    };
    let mut paths = BTreeMap::new();
    walk(&read("xl/_rels/workbook.xml.rels")?, check, |e| {
        if let Event::Start(tag) = e
            && tag.local_name().as_ref() == "Relationship"
        {
            let target = attr(&tag, "Target")?.context("Missing workbook target")?;
            ensure!(
                attr(&tag, "TargetMode")?
                    .as_deref()
                    .is_none_or(|m| m == "Internal")
                    && !target.contains([':', '\\'])
                    && !target.contains(".."),
                "External workbook references are disabled"
            );
            let part = if let Some(part) = target.strip_prefix('/') {
                part.to_string()
            } else {
                format!("xl/{target}")
            };
            ensure!(
                paths.len() < 512
                    && paths
                        .insert(attr(&tag, "Id")?.context("Missing worksheet ID")?, part)
                        .is_none(),
                "Invalid workbook relationships"
            );
        }
        Ok(())
    })?;
    let mut chosen = Vec::new();
    walk(&read("xl/workbook.xml")?, check, |e| {
        if let Event::Start(tag) = e
            && tag.local_name().as_ref() == "sheet"
        {
            let name = attr(&tag, "name")?.context("Missing sheet name")?;
            if (sheets.is_empty() && chosen.is_empty()) || sheets.contains(&name) {
                chosen.push(
                    paths
                        .remove(&attr(&tag, "r:id")?.context("Missing sheet link")?)
                        .context("Unknown worksheet link")?,
                );
            }
        }
        Ok(())
    })?;
    ensure!(
        chosen.len() == sheets.len().max(1),
        "Select existing worksheet names once each"
    );
    let mut shared = Vec::new();
    if has_shared {
        let xml = read("xl/sharedStrings.xml")?;
        let mut text = String::new();
        let mut active = false;
        walk(&xml, check, |e| {
            match e {
                Event::Start(t) if t.local_name().as_ref() == "t" => active = true,
                Event::End(t) if t.local_name().as_ref() == "t" => active = false,
                Event::End(t) if t.local_name().as_ref() == "si" => {
                    ensure!(shared.len() < 1_000_000, "Too many shared strings");
                    shared.push(std::mem::take(&mut text));
                }
                e if active => append(&mut text, e)?,
                _ => {}
            }
            Ok(())
        })?;
    }
    let mut line = 0;
    for part in chosen {
        let mut headers = Vec::<String>::new();
        let mut index = 0;
        let mut row = Vec::new();
        let mut text = String::new();
        let (mut active, mut reference) = (false, false);
        walk(&read(&part)?, check, |e| {
            match e {
                Event::Start(t) => match t.local_name().as_ref() {
                    "f" => bail!("Use values only, without Excel formulas"),
                    "row" => row.clear(),
                    "c" => {
                        text.clear();
                        reference = attr(&t, "t")?.as_deref() == Some("s");
                        if let Some(address) = attr(&t, "r")? {
                            let col = address
                                .bytes()
                                .take_while(u8::is_ascii_uppercase)
                                .try_fold(0usize, |v, b| {
                                    (v < 33).then(|| v * 26 + usize::from(b - b'A' + 1))
                                })
                                .context("Invalid Excel column")?;
                            ensure!(
                                col > row.len() && col <= 33,
                                "Expected at most 33 ordered columns"
                            );
                            row.resize(col - 1, String::new());
                        }
                    }
                    "t" | "v" => active = true,
                    _ => {}
                },
                Event::End(t) => match t.local_name().as_ref() {
                    "t" | "v" => active = false,
                    "c" => {
                        ensure!(row.len() < 33, "Too many columns");
                        row.push(if reference {
                            shared
                                .get(text.parse::<usize>()?)
                                .context("Invalid shared string")?
                                .clone()
                        } else {
                            std::mem::take(&mut text)
                        });
                    }
                    "row" if !row.is_empty() => {
                        if headers.is_empty() {
                            let mut seen = BTreeSet::new();
                            headers = std::mem::take(&mut row);
                            ensure!(
                                headers.iter().all(|s| !s.trim().is_empty()
                                    && s.len() <= 120
                                    && seen.insert(s.trim().to_lowercase())),
                                "Invalid or duplicate worksheet headers"
                            );
                            index = headers
                                .iter()
                                .position(|k| k.trim().eq_ignore_ascii_case(column))
                                .context("URL column missing")?;
                        } else {
                            line += 1;
                            ensure!(row.len() <= headers.len(), "Unexpected worksheet column");
                            let data = headers
                                .iter()
                                .zip(&row)
                                .enumerate()
                                .filter(|(i, _)| *i != index)
                                .map(|(_, (k, v))| (k.clone(), json!(v)))
                                .collect();
                            save(
                                line,
                                row.get(index).map_or("", String::as_str),
                                Value::Object(data),
                            )?;
                        }
                    }
                    _ => {}
                },
                e if active => append(&mut text, e)?,
                _ => {}
            }
            Ok(())
        })?;
        ensure!(!headers.is_empty(), "Missing worksheet header");
    }
    Ok(())
}
