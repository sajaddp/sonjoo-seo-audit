//! Stream exact historical crawl differences using indexed, private scratch.

mod content;
use super::{COMPARED_PAGE_FIELDS, text};
use crate::{
    crawl_store::DiscardJson,
    storage::{Store, compare_run_profiles},
};
use anyhow::Result;
pub(super) use content::{ContentQuery, schema_sample};
use rusqlite::{Connection, Statement, params};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::{Deserializer, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Seek, Write};

#[cfg(test)]
const DISK_COMPARISON_BYTES: i64 = 8 * 1024 * 1024;
const STAGING_ERROR: &str = "Could not index archived crawl";

#[derive(Default)]
struct Metadata {
    inventory: bool,
    header: Value,
    run: Value,
    scope: Value,
    coverage: Value,
}

#[derive(Default)]
pub(crate) struct Mapping(Vec<(String, String)>);

impl Mapping {
    pub(crate) fn parse(raw: Option<&str>) -> Result<Self> {
        let Some(raw) = raw else {
            return Ok(Self::default());
        };
        anyhow::ensure!(raw.len() <= 4096, "Mappings exceed 4096 bytes.");
        let pairs: Vec<[String; 2]> = serde_json::from_str(raw)?;
        anyhow::ensure!(
            (1..=16).contains(&pairs.len()),
            "Provide 1 to 16 URL pairs."
        );
        let mut rules = Vec::new();
        for [left, right] in pairs {
            let prefix = |s: &str| -> Result<String> {
                let u = crate::context::validate_url(s)?;
                anyhow::ensure!(
                    u.query().is_none() && u.fragment().is_none(),
                    "Map absolute URLs without queries or fragments."
                );
                Ok(u.into())
            };
            let (left, right) = (prefix(&left)?, prefix(&right)?);
            anyhow::ensure!(
                left.ends_with('/') == right.ends_with('/'),
                "Use two directories or two exact paths."
            );
            rules.push((left, right));
        }
        Ok(Self(rules))
    }
    // A directory rule includes its descendants. Preserve the encoded suffix.
    fn apply(&self, url: &str) -> Option<String> {
        let mut target = None;
        for (from, to) in &self.0 {
            if let Some(rest) = url.strip_prefix(from)
                && (from.ends_with('/') || rest.is_empty() || rest.starts_with('?'))
            {
                let candidate = format!("{to}{rest}");
                if target.as_ref().is_some_and(|v| *v != candidate) {
                    return None;
                }
                target = Some(candidate);
            }
        }
        Some(target.unwrap_or_else(|| url.into()))
    }

    fn rewrite(&self, v: &mut Value) {
        if let Some(url) = v.as_str() {
            *v = json!(self.apply(url));
        }
    }
}

struct Index {
    mapping: Mapping,
    database: Connection,
}

impl Index {
    fn new(mapping: Mapping) -> Result<Self> {
        // An empty SQLite filename creates a private, file-backed temporary
        // database. There is no durable state to preserve after an error.
        let database = crate::resource::temporary_database()?;
        database.execute_batch(
            "PRAGMA journal_mode=OFF;
             CREATE TABLE pages (
                 side INTEGER, original TEXT, url TEXT, fields TEXT, measured INTEGER, exposure TEXT, PRIMARY KEY (side,original)
             ) WITHOUT ROWID;
             CREATE INDEX page_match ON pages(side,url);
             CREATE TABLE links (
                 side INTEGER, target TEXT, source TEXT, anchor TEXT, kind TEXT,
                 PRIMARY KEY (side,target,source,anchor,kind)
             ) WITHOUT ROWID;",
        )?;
        Ok(Self { database, mapping })
    }

    fn import(
        &mut self,
        source: &super::Source<'_>,
        side: i64,
        selection: &super::InventoryQuery<'_>,
    ) -> Result<Metadata> {
        let mut coverage = source.header["coverage"].clone();
        let map = if side == 0 && !self.mapping.0.is_empty() {
            Some(&self.mapping)
        } else {
            None
        };
        let key = |url: &str| match map {
            Some(m) => m.apply(url),
            None => Some(url.into()),
        };
        let transaction = self.database.transaction()?;
        {
            let mut pages =
                transaction.prepare("INSERT OR REPLACE INTO pages VALUES (?1,?2,?3,?4,?5,?6)")?;
            source.visit("rows", |row| {
                // Last observation wins, including a URL leaving the selection.
                let original = text(row, "url");
                let target = key(original);
                let exposure=(!self.mapping.0.is_empty() && selection.content.is_none()).then(||json!({
                    "sample":content::sample(row),"status":row["status"],"indexability":row["indexability"],"canonical":row["canonical"],"directives":row["robotsDirectives"],"finalUrl":row["finalUrl"]
                }).to_string());
                let mut mapped;
                let row = if let Some(map) = map {
                    mapped = row.clone();
                    mapped["url"] = json!(target.as_deref().unwrap_or(original));
                    for field in ["canonical", "finalUrl"] {
                        if let Some(value) = mapped.get_mut(field) {
                            map.rewrite(value);
                        }
                    }
                    &mapped
                } else {
                    row
                };
                let fields = if !selection.matches(row) {
                    None
                } else if selection.content.is_some() {
                    Some(serde_json::to_string(&content::sample(row))?)
                } else {
                    Some(serde_json::to_string(
                        &COMPARED_PAGE_FIELDS.map(|field| &row[field]),
                    )?)
                };
                pages.execute(params![
                    side,
                    original,
                    target,
                    fields,
                    super::measurement(row) == "measured",exposure
                ])?;
                Ok(())
            })?;
            if selection.has_filters() {
                let population: usize = transaction.query_row(
                    "SELECT count(*) FROM pages WHERE side=?1",
                    [side],
                    |r| r.get(0),
                )?;
                let excluded = transaction
                    .execute("DELETE FROM pages WHERE side=?1 AND fields IS NULL", [side])?;
                if !coverage.is_object() {
                    coverage = json!({});
                }
                coverage["segment"] =
                    json!({"members":population-excluded,"population":population});
            }
            if map.is_some() {
                // Keep all colliding sources for review. Never select one by insertion order.
                transaction.execute_batch("CREATE TEMP TABLE collisions AS SELECT url FROM pages WHERE side=0 AND url IS NOT NULL GROUP BY url HAVING count(*)>1;
                    UPDATE pages SET url=NULL WHERE side=0 AND url IN (SELECT url FROM collisions);")?;
            }
        }
        if selection.content.is_none() {
            let mut links = transaction.prepare(
                "INSERT OR IGNORE INTO links SELECT ?1,?2,?3,?4,?5
                 WHERE EXISTS (SELECT 1 FROM pages WHERE side=?1 AND url=?2)",
            )?;
            source.visit("links", |row| {
                if row["external"] == true {
                    return Ok(());
                }
                links.execute(params![
                    side,
                    key(text(row, "targetUrl")),
                    key(text(row, "sourceUrl")),
                    text(row, "anchor"),
                    text(row, "linkType")
                ])?;
                Ok(())
            })?;
        }
        transaction.commit()?;
        let mut scope = source.header["scope"].clone();
        let mut run = source.run.clone();
        if let Some(map) = map {
            if let Some(entry) = scope.get_mut("entry") {
                map.rewrite(entry);
            }
            // The profile comparison also checks the list recorded in the run.
            for seeds in [
                scope.get_mut("seeds"),
                run.pointer_mut("/effectiveOptions/seedUrls"),
            ] {
                if let Some(urls) = seeds.and_then(Value::as_array_mut) {
                    for seed in urls {
                        map.rewrite(seed);
                    }
                }
            }
        }
        Ok(Metadata {
            run,
            scope,
            coverage,
            ..Default::default()
        })
    }

    fn write(&self, before: &Metadata, after: &Metadata, writer: &mut impl Write) -> Result<()> {
        writer.write_all(br#"{"added":["#)?;
        self.write_unpaired(1, writer)?;
        writer.write_all(br#"],"removed":["#)?;
        self.write_unpaired(0, writer)?;
        writer.write_all(br#"],"changed":["#)?;
        self.write_changed(writer)?;
        if !self.mapping.0.is_empty() {
            writer.write_all(br#"],"ambiguous":["#)?;
            let mut stmt = self.database.prepare(
                "SELECT original FROM pages WHERE side=0 AND url IS NULL ORDER BY original",
            )?;
            let mut cursor = stmt.query([])?;
            let mut comma = Comma::default();
            while let Some(row) = cursor.next()? {
                comma.write(writer)?;
                serde_json::to_writer(&mut *writer, row.get_ref(0)?.as_str()?)?;
            }
            let comparable = !comma.0
                && before.scope == after.scope
                && before.scope["entry"].is_string()
                && before.scope["mode"].is_string()
                && before.run["scoringVersion"].is_u64()
                && before.run["scoringVersion"] == after.run["scoringVersion"]
                && compare_run_profiles(&before.run, &after.run).is_empty();
            write!(writer, "],\"comparable\":{comparable},\"mapping\":")?;
            serde_json::to_writer(&mut *writer, &self.mapping.0)?;
            writer.write_all(br#","stagingExposure":["#)?;
            let mut query=self.database.prepare("SELECT a.original,b.original,a.exposure,b.exposure FROM pages a JOIN pages b ON a.url=b.url WHERE a.side=0 AND b.side=1 AND a.original<>a.url AND a.exposure IS NOT NULL ORDER BY a.original")?;
            let mut pairs = query.query([])?;
            let mut comma = Comma::default();
            while let Some(row) = pairs.next()? {
                let mut left: Value = serde_json::from_str(row.get_ref(2)?.as_str()?)?;
                let right: Value = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
                let sample = left["sample"].take();
                left.as_object_mut().unwrap().remove("sample");
                let similarity = content::text_change(&sample, &right["sample"])
                    .1
                    .filter(|_| {
                        sample["text"]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty())
                    })
                    .map(|n| 100. - n);
                let state = match (left["status"].as_u64(), left["indexability"].as_str()) {
                    (Some(401 | 403), _) => "Access restricted",
                    (Some(300..=399), _) => "Redirect",
                    (_, Some("robots-blocked")) => "Crawl blocked · indexing unknown",
                    (Some(200), Some("noindex")) => "Noindex recorded",
                    (Some(200), Some("indexable" | "canonical-elsewhere")) => match similarity {
                        Some(v) if v >= 85. => "Potential exposure",
                        Some(_) => "Below similarity threshold",
                        None => "Insufficient comparable text",
                    },
                    _ => "Unknown",
                };
                comma.write(writer)?;
                serde_json::to_writer(
                    &mut *writer,
                    &json!({"baseline":row.get_ref(0)?.as_str()?,"current":row.get_ref(1)?.as_str()?,"similarity":similarity,"evidence":left,"state":state}),
                )?;
            }
            writer.write_all(b"]")?;
        } else {
            writer.write_all(b"]")?;
        }

        write!(
            writer,
            ",\"scopeChanged\":{},\"settings\":",
            before.scope != after.scope
        )?;
        serde_json::to_writer(&mut *writer, &compare_run_profiles(&before.run, &after.run))?;
        writer.write_all(br#","coverage":{"before":"#)?;
        serde_json::to_writer(&mut *writer, &before.coverage)?;
        writer.write_all(br#","after":"#)?;
        serde_json::to_writer(&mut *writer, &after.coverage)?;
        writer.write_all(b"}}")?;
        Ok(())
    }

    fn write_unpaired(&self, side: i64, writer: &mut impl Write) -> Result<()> {
        let mut statement = self.database.prepare(
            "SELECT page.original FROM pages page WHERE page.side=?1 AND page.url IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM pages other WHERE other.side=1-?1 AND other.url=page.url)
             ORDER BY page.original",
        )?;
        let mut rows = statement.query([side])?;
        let mut comma = Comma::default();
        while let Some(row) = rows.next()? {
            comma.write(writer)?;
            serde_json::to_writer(&mut *writer, row.get_ref(0)?.as_str()?)?;
        }
        Ok(())
    }

    fn write_changed(&self, writer: &mut impl Write) -> Result<()> {
        let mut statement = self.database.prepare(
            "SELECT a.url, a.fields, b.fields,
             EXISTS (SELECT 1 FROM links l WHERE l.side=0 AND l.target=a.url
                     AND NOT EXISTS (SELECT 1 FROM links r WHERE r.side=1 AND r.target=l.target
                                     AND r.source=l.source AND r.anchor=l.anchor AND r.kind=l.kind))
             OR EXISTS (SELECT 1 FROM links r WHERE r.side=1 AND r.target=a.url
                        AND NOT EXISTS (SELECT 1 FROM links l WHERE l.side=0 AND l.target=r.target
                                        AND l.source=r.source AND l.anchor=r.anchor AND l.kind=r.kind))
             ,a.original,a.measured AND b.measured FROM pages a JOIN pages b ON b.side=1 AND a.url=b.url
             WHERE a.side=0 ORDER BY a.url",
        )?;
        let mut links = self.database.prepare(
            "SELECT source,anchor,kind FROM links WHERE side=?1 AND target=?2
             ORDER BY source,anchor,kind",
        )?;
        let mut rows = statement.query([])?;
        let mut comma = Comma::default();
        while let Some(row) = rows.next()? {
            let url = row.get_ref(0)?.as_str()?;
            let before = row.get_ref(1)?.as_str()?;
            let after = row.get_ref(2)?.as_str()?;
            let links_changed = row.get::<_, bool>(3)?;
            let mut changes = serde_json::Map::new();
            if before != after {
                let before: [Value; COMPARED_PAGE_FIELDS.len()] = staged_fields(before)?;
                let after: [Value; COMPARED_PAGE_FIELDS.len()] = staged_fields(after)?;
                for ((name, before), after) in
                    COMPARED_PAGE_FIELDS.into_iter().zip(before).zip(after)
                {
                    if before != after {
                        changes.insert(name.into(), json!({"before":before,"after":after}));
                    }
                }
            }
            if changes.is_empty() && !links_changed {
                continue;
            }
            comma.write(writer)?;
            writer.write_all(br#"{"url":"#)?;
            serde_json::to_writer(&mut *writer, url)?;
            if !self.mapping.0.is_empty() {
                writer.write_all(br#","baselineUrl":"#)?;
                serde_json::to_writer(&mut *writer, row.get_ref(4)?.as_str()?)?;
            }
            if !row.get::<_, bool>(5)? {
                writer.write_all(br#","incomplete":true"#)?;
            }
            writer.write_all(br#","fields":"#)?;
            if links_changed {
                // Add inbound evidence at the end of the field object, as in the
                // existing response, while serializing one edge at a time.
                writer.write_all(b"{")?;
                let mut comma = Comma::default();
                for (name, value) in changes {
                    comma.write(writer)?;
                    serde_json::to_writer(&mut *writer, &name)?;
                    writer.write_all(b":")?;
                    serde_json::to_writer(&mut *writer, &value)?;
                }
                comma.write(writer)?;
                writer.write_all(br#""inlinks":{"before":["#)?;
                write_links(&mut links, writer, 0, url)?;
                writer.write_all(br#"],"after":["#)?;
                write_links(&mut links, writer, 1, url)?;
                writer.write_all(b"]}}")?;
            } else {
                serde_json::to_writer(&mut *writer, &changes)?;
            }
            writer.write_all(b"}")?;
        }
        Ok(())
    }
}

fn staged_fields(raw: &str) -> Result<[Value; COMPARED_PAGE_FIELDS.len()]> {
    crate::engine::parse_preserved_row(raw.as_bytes())
}

fn write_links(
    statement: &mut Statement<'_>,
    writer: &mut impl Write,
    side: i64,
    url: &str,
) -> Result<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Link<'a> {
        source_url: &'a str,
        anchor: &'a str,
        link_type: &'a str,
    }

    let mut rows = statement.query(params![side, url])?;
    let mut comma = Comma::default();
    while let Some(row) = rows.next()? {
        comma.write(writer)?;
        serde_json::to_writer(
            &mut *writer,
            &Link {
                source_url: row.get_ref(0)?.as_str()?,
                anchor: row.get_ref(1)?.as_str()?,
                link_type: row.get_ref(2)?.as_str()?,
            },
        )?;
    }
    Ok(())
}

#[derive(Default)]
struct Comma(bool);

impl Comma {
    fn write(&mut self, writer: &mut impl Write) -> std::io::Result<()> {
        if std::mem::replace(&mut self.0, true) {
            writer.write_all(b",")?;
        }
        Ok(())
    }
}

enum Level {
    Root,
    Extras,
    Inventory,
}

// Old snapshots can have null or scalar data in optional graph fields. Those
// values contribute no rows, just as an in-memory projection of the archive.
macro_rules! ignore_scalars {
    () => {
        fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
            Ok(())
        }
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
            Ok(())
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
            Ok(())
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
            Ok(())
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
            Ok(())
        }
        fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<(), E> {
            Ok(())
        }
    };
}

/// Stage old or temporary archives one admitted item at a time. Keep duplicate
/// occurrences and original order, even for a link preceding its target.
pub(super) fn archived(
    input: impl std::io::Read,
    with_links: bool,
) -> Result<Option<super::Source<'static>>> {
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE pages(data TEXT); CREATE TABLE links(data TEXT)")?;
    let mut metadata = Metadata::default();
    let mut parser = serde_json::Deserializer::from_reader(crate::resource::json::input(input));
    Archive {
        level: Level::Root,
        with_links,
        connection: &db,
        pages: &mut db.prepare("INSERT INTO pages VALUES(?1)")?,
        links: &mut db.prepare("INSERT INTO links VALUES(?1)")?,
        metadata: &mut metadata,
    }
    .deserialize(&mut parser)?;
    parser.end()?;
    Ok(metadata.inventory.then(|| super::Source {
        header: metadata.header,
        run: metadata.run,
        rows: super::SourceRows::Archived(db),
    }))
}

struct Archive<'a, 'db> {
    level: Level,
    with_links: bool,
    connection: &'db Connection,
    pages: &'a mut Statement<'db>,
    links: &'a mut Statement<'db>,
    metadata: &'a mut Metadata,
}

impl<'de> DeserializeSeed<'de> for Archive<'_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Archive<'_, '_> {
    type Value = ();

    ignore_scalars!();

    fn visit_seq<S: SeqAccess<'de>>(self, mut values: S) -> Result<(), S::Error> {
        while values.next_element::<DiscardJson>()?.is_some() {}
        Ok(())
    }

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a stored crawl object")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut fields: A) -> Result<(), A::Error> {
        let mut child_seen = false;
        let mut run_seen = false;
        while let Some(name) = fields.next_key::<String>()? {
            match (&self.level, name.as_str()) {
                (Level::Root, "extras") | (Level::Extras, "crawlIndex") if !child_seen => {
                    let level = match self.level {
                        Level::Root => Level::Extras,
                        _ => Level::Inventory,
                    };
                    fields.next_value_seed(Archive {
                        level,
                        ..self.reborrow()
                    })?;
                    child_seen = true;
                }
                (Level::Root, "run") if !run_seen => {
                    self.metadata.run = fields.next_value()?;
                    run_seen = true;
                }
                (Level::Inventory, "links") if !self.with_links => {
                    fields.next_value::<DiscardJson>()?;
                }
                (Level::Inventory, "scope" | "coverage" | "invalidRows" | "available") => {
                    self.metadata.header[&name] = fields.next_value()?;
                }
                (Level::Inventory, "rows" | "links") => {
                    let pages = name == "rows";
                    if pages {
                        self.metadata.inventory = false;
                    }
                    // A legacy object can repeat a key. Preserve the last array,
                    // while the first extras/crawlIndex lookup matches SQLite.
                    self.connection
                        .execute(
                            if pages {
                                "DELETE FROM pages"
                            } else {
                                "DELETE FROM links"
                            },
                            [],
                        )
                        .map_err(stage_error)?;
                    fields.next_value_seed(Entries {
                        rows: pages.then_some(&mut self.metadata.inventory),
                        insert: if pages { self.pages } else { self.links },
                    })?;
                }
                _ => {
                    fields.next_value::<DiscardJson>()?;
                }
            }
        }
        Ok(())
    }
}

impl<'db> Archive<'_, 'db> {
    fn reborrow(&mut self) -> Archive<'_, 'db> {
        Archive {
            level: Level::Root,
            with_links: self.with_links,
            connection: self.connection,
            pages: self.pages,
            links: self.links,
            metadata: self.metadata,
        }
    }
}

struct Entries<'a, 'db> {
    rows: Option<&'a mut bool>,
    insert: &'a mut Statement<'db>,
}

impl<'de> DeserializeSeed<'de> for Entries<'_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Entries<'_, '_> {
    type Value = ();

    ignore_scalars!();

    fn visit_map<A: MapAccess<'de>>(self, mut values: A) -> Result<(), A::Error> {
        while values.next_entry::<String, DiscardJson>()?.is_some() {}
        Ok(())
    }

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("stored crawl rows")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut entries: S) -> Result<(), S::Error> {
        if let Some(rows) = self.rows {
            *rows = true;
        }
        let mut record = crate::resource::json::Record::default();
        while let Some(row) = record.next(&mut entries)? {
            let data = serde_json::to_string(&row).map_err(serde::de::Error::custom)?;
            self.insert.execute([data]).map_err(stage_error)?;
        }
        Ok(())
    }
}

fn stage_error<E: serde::de::Error>(error: rusqlite::Error) -> E {
    E::custom(format_args!("{STAGING_ERROR}: {error}"))
}

/// Use the same ordered disk reduction for all saved crawl comparisons.
pub(crate) fn spool(
    store: &Store,
    current: &str,
    prior: &str,
    mapping: Mapping,
    selection: &super::InventoryQuery<'_>,
) -> Result<Option<(File, u64)>> {
    let budget = crate::resource::MemoryBudget::new(false, crate::resource::AUTOMATIC)?;
    let _lease = budget.acquire("crawl comparison", 12 * 1024 * 1024)?;
    let mut index = Index::new(mapping)?;
    let read = |index: &mut Index, id, side| {
        store
            .inventory_source(id, selection.content.is_none())?
            .map(|source| index.import(&source, side, selection))
            .transpose()
    };
    let Some(before) = read(&mut index, prior, 0)? else {
        return Ok(None);
    };
    let Some(after) = read(&mut index, current, 1)? else {
        return Ok(None);
    };
    let mut file = tempfile::tempfile()?;
    {
        let mut writer = BufWriter::with_capacity(64 * 1024, &mut file);
        if let Some(query) = &selection.content {
            query.write(&index.database, &mut writer)?;
        } else {
            index.write(&before, &after, &mut writer)?;
        }
        writer.flush()?;
    }
    let length = file.stream_position()?;
    file.rewind()?;
    Ok(Some((file, length)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn mapped_lists_compare_the_effective_seeds_and_scoring_version() -> Result<()> {
        let map = Mapping::parse(Some(r#"[["https://stage.test/x/","https://prod.test/"]]"#))?;
        let mut index = Index::new(map)?;
        let selection = super::super::InventoryQuery::parse(|_| None)?;
        let mut import = |side, url: &str| {
            let data = json!({"rows":[{"url":url,"status":200}],
                "scope":{"entry":url,"mode":"list","seeds":[url]}});
            let mut source = super::super::Source::borrowed(&data).unwrap();
            source.run = json!({"scoringVersion":11,"effectiveOptions":{"seedUrls":[url]}});
            index.import(&source, side, &selection)
        };
        let before = import(0, "https://stage.test/x/a")?;
        let mut after = import(1, "https://prod.test/a")?;
        let compare = |after: &Metadata| -> Result<Value> {
            let mut bytes = Vec::new();
            index.write(&before, after, &mut bytes)?;
            Ok(serde_json::from_slice(&bytes)?)
        };
        let equal = compare(&after)?;
        assert_eq!(equal["settings"], json!([]));
        assert_eq!(equal["comparable"], true);
        after.run["scoringVersion"] = json!(10);
        assert_eq!(compare(&after)?["comparable"], false);
        after.run["scoringVersion"] = json!(11);
        after.run["effectiveOptions"]["seedUrls"] = json!(["https://prod.test/b"]);
        assert_eq!(compare(&after)?["comparable"], false);
        after.run = Value::Null;
        assert_eq!(compare(&after)?["comparable"], false);
        Ok(())
    }

    #[test]
    fn mapping_aligns_paths_canonicals_and_edges_without_guessing_collisions() -> Result<()> {
        let map = Mapping::parse(Some(
            r#"[["https://stage.test/x/","https://prod.test/"],["https://stage.test/y/","https://prod.test/"]]"#,
        ))?;
        assert!(
            Mapping::parse(Some(
                r#"[["https://user:pass@stage.test/","https://prod.test/"]]"#
            ))
            .is_err()
        );
        let left = json!({"rows":[{"url":"https://stage.test/x/a","status":200,"title":"before","canonical":"https://stage.test/x/a","linkDistance":1},
          {"url":"https://stage.test/x/b"},{"url":"https://stage.test/y/b"},{"url":"https://stage.test/x/c","status":200}],
          "links":[{"targetUrl":"https://stage.test/x/a","sourceUrl":"https://stage.test/x/","anchor":"go"}]});
        let right = json!({"rows":[{"url":"https://prod.test/a","status":200,"title":"after","canonical":"https://prod.test/a","linkDistance":2},
            {"url":"https://prod.test/c"}],"links":[{"targetUrl":"https://prod.test/a","sourceUrl":"https://prod.test/","anchor":"go"}]});
        let selection = super::super::InventoryQuery::parse(|_| None)?;
        let mut index = Index::new(map)?;
        let before = index.import(
            &super::super::Source::borrowed(&left).unwrap(),
            0,
            &selection,
        )?;
        let after = index.import(
            &super::super::Source::borrowed(&right).unwrap(),
            1,
            &selection,
        )?;
        let mut bytes = Vec::new();
        index.write(&before, &after, &mut bytes)?;
        let diff: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(diff["ambiguous"].as_array().unwrap().len(), 2);
        assert_eq!(
            diff["changed"][0]["fields"],
            json!({"title":{"before":"before","after":"after"},"linkDistance":{"before":1,"after":2}})
        );
        assert_eq!(diff["changed"][1]["incomplete"], true);
        assert_eq!(diff["comparable"], false);
        Ok(())
    }
    #[test]
    fn mapped_exposure_excludes_protected_and_unmeasured_copies() -> Result<()> {
        let cases = [
            (200, "indexable", "same text", "Potential exposure"),
            (403, "unknown", "same text", "Access restricted"),
            (301, "redirect", "same text", "Redirect"),
            (200, "noindex", "same text", "Noindex recorded"),
            (
                0,
                "robots-blocked",
                "same text",
                "Crawl blocked · indexing unknown",
            ),
            (
                200,
                "indexable",
                "completely different",
                "Below similarity threshold",
            ),
        ];
        let inventory = |production: bool| {
            json!({"rows":cases.iter().enumerate().map(|(i,(status,state,body,_))|json!({
            "url":format!("https://{}.test/{i}",if production{"prod"}else{"stage"}),
            "status":if production{200}else{*status},"indexability":if production{"indexable"}else{*state},
            "analysisText":{"body":if production{"same text"}else{*body},"bodyLimited":false,"bodyMethod":"blocks"}
        })).collect::<Vec<_>>(),"links":[]})
        };
        let selection = super::super::InventoryQuery::parse(|_| None)?;
        let mut index = Index::new(Mapping::parse(Some(
            r#"[["https://stage.test/","https://prod.test/"]]"#,
        ))?)?;
        let left = index.import(
            &super::super::Source::borrowed(&inventory(false)).unwrap(),
            0,
            &selection,
        )?;
        let right = index.import(
            &super::super::Source::borrowed(&inventory(true)).unwrap(),
            1,
            &selection,
        )?;
        let mut bytes = Vec::new();
        index.write(&left, &right, &mut bytes)?;
        let diff: Value = serde_json::from_slice(&bytes)?;
        for (i, (_, _, _, expected)) in cases.iter().enumerate() {
            let pair = &diff["stagingExposure"][i];
            assert_eq!(pair["state"], *expected);
            assert!(!pair.to_string().contains("same text"));
        }
        Ok(())
    }

    #[test]
    fn ordered_sqlite_differences_match_the_existing_crawl_comparison() -> Result<()> {
        let before = json!({
            "rows":[
                {"url": "https://example.test/a#old"}, {"url":"https://example.test/b","canonical":"discarded"},
                {"url":"https://example.test/b","status":200,"canonical":"https://example.test/b"},
                {"url":"https://example.test/é","status":-0.0}
            ],
            "links":[
                {"targetUrl":"https://example.test/b","sourceUrl":"https://example.test/a","anchor":"Z","linkType":"nofollow"},
                {"targetUrl":"https://example.test/b","sourceUrl":"https://example.test/a","anchor":"Z","linkType":"nofollow"},
                {"targetUrl":"https://example.test/b","sourceUrl":"https://example.test/a","anchor":"a","linkType":"follow"},
                {"targetUrl":"outside","sourceUrl":"unchanged"}
            ],
            "scope":{"mode":"linked"},"coverage":{"attempted":3}
        });
        let after = json!({
            "rows":[
                {"url":"https://example.test/b","status":200.0,"canonical":"https://example.test/c"},
                {"url":"https://example.test/é","status":0.0},
                {"url":"https://example.test/z"}
            ],
            "links":[
                {"targetUrl":"https://example.test/b","sourceUrl":"https://example.test/a","anchor":"Z","linkType":"nofollow"},
                {"targetUrl":"https://example.test/b","sourceUrl":"https://example.test/a","anchor":"é","linkType":"follow"}
            ],
            "scope":{"mode":"list"},"coverage":{"attempted":2}
        });
        let before_run = json!({"maxPages":3});
        let after_run = json!({"maxPages":4});
        let want = super::super::comparison(&before, &after, &before_run, &after_run);
        let mut staging = Index::new(Mapping::default())?;
        let left = serde_json::to_vec(&json!({"extras":{"crawlIndex":before},"run":before_run}))?;
        let right = serde_json::to_vec(&json!({"run":after_run,"extras":{"crawlIndex":after}}))?;
        let selection = super::super::InventoryQuery::parse(|_| None)?;
        let before = staging.import(&archived(left.as_slice(), true)?.unwrap(), 0, &selection)?;
        let after = staging.import(&archived(right.as_slice(), true)?.unwrap(), 1, &selection)?;
        let mut bytes = vec![];
        staging.write(&before, &after, &mut bytes)?;
        assert_eq!(String::from_utf8(bytes)?, serde_json::to_string(&want)?);
        let matches = super::super::InventoryQuery::parse(|key| (key == "path").then_some("/b"))?;
        let mut filtered = Index::new(Mapping::default())?;
        let before = filtered.import(&archived(left.as_slice(), true)?.unwrap(), 0, &matches)?;
        let after = filtered.import(&archived(right.as_slice(), true)?.unwrap(), 1, &matches)?;
        let mut bytes = Vec::new();
        filtered.write(&before, &after, &mut bytes)?;
        let diff: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(diff["added"], json!([]));
        assert_eq!(diff["removed"], json!([]));
        assert_eq!(diff["changed"][0]["url"], "https://example.test/b");
        assert_eq!(
            diff["coverage"]["before"]["segment"],
            json!({"members":1,"population":3})
        );
        assert_eq!(
            diff["coverage"]["after"]["segment"],
            json!({"members":1,"population":3})
        );
        Ok(())
    }

    #[test]
    fn large_native_text_is_read_incrementally_from_sqlite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::at(dir.path().join("audits.db"))?;
        let connection = store.connection()?;
        let pa = json!({"rows":[{"url":"a","status":200},{"url":"b"}],"links":null});
        let pb = json!({"rows":[{"url":"a","status":410},{"url":"c"}]});
        for (id, inventory) in [("prior", &pa), ("current", &pb)] {
            let raw = serde_json::to_string(&json!({
                "categoryResults":[{"padding":"x".repeat(DISK_COMPARISON_BYTES as usize / 2)}],
                "extras":{"crawlIndex":inventory},
            }))?;
            connection.execute(
                "INSERT INTO native_audits(audit_id,domain,source,result) VALUES (?1,'fixture.test','cli',?2)",
                params![id, raw],
            )?;
        }
        let (mut output, length) = spool(
            &store,
            "current",
            "prior",
            Mapping::default(),
            &super::super::InventoryQuery::parse(|_| None)?,
        )?
        .unwrap();
        let mut bytes = vec![];
        output.read_to_end(&mut bytes)?;
        assert_eq!(length, bytes.len() as u64);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes)?,
            super::super::comparison(&pa, &pb, &Value::Null, &Value::Null),
        );
        Ok(())
    }
}
