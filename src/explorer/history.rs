//! Stream exact historical crawl differences using indexed, private scratch.

use super::{text, COMPARED_PAGE_FIELDS};
use crate::{
    crawl_store::DiscardJson,
    storage::{compare_run_profiles, Store},
};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Statement, MAIN_DB};
use serde::de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde::{Deserializer, Serialize};
use serde_json::{json, Value};
use std::fmt;
use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, Write};

const DISK_COMPARISON_BYTES: i64 = 8 * 1024 * 1024;
const STAGING_ERROR: &str = "Could not index archived crawl";

#[derive(Default)]
struct Metadata {
    inventory: bool,
    run: Value,
    scope: Value,
    coverage: Value,
}

struct Index {
    database: Connection,
}

impl Index {
    fn new() -> Result<Self> {
        // An empty SQLite filename creates a private, file-backed temporary
        // database. There is no durable state to preserve after an error.
        let database = Connection::open("")?;
        database.execute_batch(
            "PRAGMA cache_size=-8192;
             PRAGMA temp_store=FILE;
             PRAGMA journal_mode=OFF;
             CREATE TABLE pages (
                 side INTEGER, url TEXT, fields TEXT, PRIMARY KEY (side,url)
             ) WITHOUT ROWID;
             CREATE TABLE links (
                 side INTEGER, target TEXT, source TEXT, anchor TEXT, kind TEXT,
                 PRIMARY KEY (side,target,source,anchor,kind)
             ) WITHOUT ROWID;",
        )?;
        Ok(Self { database })
    }

    fn import(&mut self, input: impl std::io::Read, side: i64) -> Result<Metadata> {
        let transaction = self.database.transaction()?;
        let mut metadata = Metadata::default();
        {
            let mut reader = serde_json::Deserializer::from_reader(BufReader::new(input));
            let mut pages =
                transaction.prepare("INSERT OR REPLACE INTO pages VALUES (?1,?2,?3)")?;
            let mut links =
                transaction.prepare("INSERT OR IGNORE INTO links VALUES (?1,?2,?3,?4,?5)")?;
            Archive {
                level: Level::Root,
                side,
                connection: &transaction,
                pages: &mut pages,
                links: &mut links,
                metadata: &mut metadata,
            }
            .deserialize(&mut reader)?;
            reader.end()?;
        }
        transaction.commit()?;
        Ok(metadata)
    }

    fn write(&self, before: &Metadata, after: &Metadata, writer: &mut impl Write) -> Result<()> {
        writer.write_all(br#"{"added":["#)?;
        self.write_unpaired(1, writer)?;
        writer.write_all(br#"],"removed":["#)?;
        self.write_unpaired(0, writer)?;
        writer.write_all(br#"],"changed":["#)?;
        self.write_changed(writer)?;
        write!(
            writer,
            "],\"scopeChanged\":{},\"settings\":",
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
            "SELECT page.url FROM pages page WHERE page.side=?1
             AND NOT EXISTS (SELECT 1 FROM pages other WHERE other.side=1-?1 AND other.url=page.url)
             ORDER BY page.url",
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
             FROM pages a JOIN pages b ON b.side=1 AND a.url=b.url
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
                let before: [Value; 5] = staged_fields(before)?;
                let after: [Value; 5] = staged_fields(after)?;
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

fn staged_fields(raw: &str) -> Result<[Value; 5]> {
    let value = crate::engine::parse_preserved_row(&mut raw.as_bytes().to_vec())?;
    Ok(serde_json::from_value(value)?)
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

struct Archive<'a, 'db> {
    level: Level,
    side: i64,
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
                (Level::Inventory, "scope") => self.metadata.scope = fields.next_value()?,
                (Level::Inventory, "coverage") => self.metadata.coverage = fields.next_value()?,
                (Level::Inventory, "rows" | "links") => {
                    let pages = name == "rows";
                    // A legacy object can repeat a key. Preserve the last array,
                    // while the first extras/crawlIndex lookup matches SQLite.
                    self.connection
                        .execute(
                            if pages {
                                "DELETE FROM pages WHERE side=?1"
                            } else {
                                "DELETE FROM links WHERE side=?1"
                            },
                            [self.side],
                        )
                        .map_err(stage_error)?;
                    fields.next_value_seed(Entries {
                        side: self.side,
                        pages,
                        insert: if pages { self.pages } else { self.links },
                    })?;
                }
                _ => {
                    fields.next_value::<DiscardJson>()?;
                }
            }
        }
        if matches!(self.level, Level::Inventory) {
            self.metadata.inventory = true;
        }
        Ok(())
    }
}

impl<'db> Archive<'_, 'db> {
    fn reborrow(&mut self) -> Archive<'_, 'db> {
        Archive {
            level: Level::Root,
            side: self.side,
            connection: self.connection,
            pages: self.pages,
            links: self.links,
            metadata: self.metadata,
        }
    }
}

struct Entries<'a, 'db> {
    side: i64,
    pages: bool,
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
        while let Some(row) = entries.next_element::<Value>()? {
            if self.pages {
                let fields = COMPARED_PAGE_FIELDS.map(|field| &row[field]);
                let fields = serde_json::to_string(&fields).map_err(S::Error::custom)?;
                self.insert
                    .execute(params![self.side, text(&row, "url"), fields])
                    .map_err(stage_error)?;
            } else {
                self.insert
                    .execute(params![
                        self.side,
                        text(&row, "targetUrl"),
                        text(&row, "sourceUrl"),
                        text(&row, "anchor"),
                        text(&row, "linkType"),
                    ])
                    .map_err(stage_error)?;
            }
        }
        Ok(())
    }
}

fn stage_error<E: serde::de::Error>(error: rusqlite::Error) -> E {
    E::custom(format_args!("{STAGING_ERROR}: {error}"))
}

/// Small and legacy reports keep the established comparison path.
pub(crate) fn spool(store: &Store, current: &str, prior: &str) -> Result<Option<(File, u64)>> {
    let mut connection = store.connection()?;
    let transaction = connection.transaction()?;
    let identify = |id| {
        transaction
            .query_row(
                "SELECT rowid, octet_length(result) FROM native_audits WHERE audit_id=?1",
                [id],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
    };
    let (Some((before, left_bytes)), Some((after, right_bytes))) =
        (identify(prior)?, identify(current)?)
    else {
        return Ok(None);
    };
    if left_bytes.saturating_add(right_bytes) < DISK_COMPARISON_BYTES {
        return Ok(None);
    }
    let encoding: String = transaction.pragma_query_value(None, "encoding", |row| row.get(0))?;
    if encoding != "UTF-8" {
        return Ok(None);
    }
    let mut index = Index::new()?;
    let read = |index: &mut Index, row, side| -> Result<Option<Metadata>> {
        let mut input = transaction.blob_open(MAIN_DB, "native_audits", "result", row, true)?;
        if !crate::storage::validate_legacy_text_and_rewind(&mut input)? {
            return Ok(None);
        }
        match index.import(input, side) {
            Ok(metadata)
                if metadata.inventory && (metadata.run.is_object() || metadata.run.is_null()) =>
            {
                Ok(Some(metadata))
            }
            Ok(_) => Ok(None),
            Err(error)
                if error
                    .downcast_ref::<serde_json::Error>()
                    .is_some_and(|error| {
                        !error.is_io() && !error.to_string().starts_with(STAGING_ERROR)
                    }) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    };
    // Preserve the established SQLite projection and error format for legacy
    // scalar fields and invalid payloads. Storage failures still propagate.
    let Some(before) = read(&mut index, before, 0)? else {
        return Ok(None);
    };
    let Some(after) = read(&mut index, after, 1)? else {
        return Ok(None);
    };
    transaction.commit()?;
    let mut file = tempfile::tempfile()?;
    {
        let mut writer = BufWriter::with_capacity(64 * 1024, &mut file);
        index.write(&before, &after, &mut writer)?;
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
        let mut staging = Index::new()?;
        let left = serde_json::to_vec(&json!({"extras":{"crawlIndex":before},"run":before_run}))?;
        let right = serde_json::to_vec(&json!({"run":after_run,"extras":{"crawlIndex":after}}))?;
        let before = staging.import(left.as_slice(), 0)?;
        let after = staging.import(right.as_slice(), 1)?;
        let mut bytes = vec![];
        staging.write(&before, &after, &mut bytes)?;
        assert_eq!(String::from_utf8(bytes)?, serde_json::to_string(&want)?);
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
        let (mut output, length) = spool(&store, "current", "prior")?.unwrap();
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
