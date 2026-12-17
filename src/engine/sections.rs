//! Ordered page lists for CI gates and custom extraction fields.
use anyhow::{Result, anyhow};
use rusqlite::{Connection, params};
use serde::{
    Serialize, Serializer,
    ser::{Error as _, SerializeMap, SerializeSeq},
};
use serde_json::Value;
use std::{collections::HashMap, sync::Mutex};

#[derive(Default)]
pub(crate) struct Lists {
    db: Option<Mutex<Connection>>,
    counts: HashMap<String, usize>,
}
impl Lists {
    pub(crate) fn append(&mut self, key: &str, value: &Value, unique: bool) -> Result<()> {
        self.append_encoded(key, &serde_json::to_string(value)?, unique)
    }

    pub(crate) fn append_encoded(&mut self, key: &str, data: &str, unique: bool) -> Result<()> {
        if self.db.is_none() {
            let db = crate::resource::scratch()?;
            db.execute_batch("CREATE TABLE entries(name TEXT,data TEXT);
                CREATE INDEX sequence ON entries(name);
                CREATE UNIQUE INDEX distinct_pages ON entries(name,data) WHERE substr(name,1,5)='gate:';")?;
            self.db = Some(Mutex::new(db));
        }
        let db = self
            .db
            .as_mut()
            .unwrap()
            .get_mut()
            .map_err(|_| anyhow!("Report list lock failed"))?;
        let sql = if unique {
            "INSERT OR IGNORE INTO entries VALUES(?1,?2)"
        } else {
            "INSERT INTO entries VALUES(?1,?2)"
        };
        let added = db.prepare_cached(sql)?.execute(params![key, data])?;
        *self.counts.entry(key.to_owned()).or_default() += added;
        Ok(())
    }
    pub(crate) fn count(&self, key: &str) -> usize {
        self.counts.get(key).copied().unwrap_or_default()
    }
    pub(crate) fn section<'a>(&'a self, value: &'a Value, field: &'static str) -> Section<'a> {
        Section(self, value, field)
    }
}

pub(crate) struct Section<'a>(&'a Lists, &'a Value, &'static str);
struct Items<'a>(&'a Lists, &'a Value, bool);
struct Item<'a>(&'a Lists, &'a Value, String);
struct Pages<'a>(&'a Lists, &'a str);
impl Serialize for Section<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let fields = self
            .1
            .as_object()
            .ok_or_else(|| S::Error::custom("Invalid report section"))?;
        let mut map = s.serialize_map(Some(fields.len()))?;
        for (key, v) in fields {
            if key == self.2 {
                map.serialize_entry(key, &Items(self.0, v, key == "failedCiRules"))?;
            } else {
                map.serialize_entry(key, v)?;
            }
        }
        map.end()
    }
}
impl Serialize for Items<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let items = self
            .1
            .as_array()
            .ok_or_else(|| S::Error::custom("Invalid report list"))?;
        let mut seq = s.serialize_seq(Some(items.len()))?;
        for (i, item) in items.iter().enumerate() {
            let key = if self.2 {
                format!(
                    "gate:{}",
                    item["ruleId"]
                        .as_str()
                        .ok_or_else(|| S::Error::custom("Missing gated rule"))?
                )
            } else {
                format!("extract:{i}")
            };
            seq.serialize_element(&Item(self.0, item, key))?;
        }
        seq.end()
    }
}
impl Serialize for Item<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let fields = self
            .1
            .as_object()
            .ok_or_else(|| S::Error::custom("Invalid list item"))?;
        let mut map = s.serialize_map(Some(fields.len()))?;
        for (key, v) in fields {
            if key == "pages" {
                map.serialize_entry(key, &Pages(self.0, &self.2))?;
            } else {
                map.serialize_entry(key, v)?;
            }
        }
        map.end()
    }
}
impl Lists {
    pub(crate) fn visit(
        &self,
        key: &str,
        limit: usize,
        mut visit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        let expected = self.count(key).min(limit);
        let Some(db) = &self.db else {
            anyhow::ensure!(expected == 0, "Missing report list");
            return Ok(());
        };
        let mut ordinal = 0i64;
        for _ in 0..expected {
            let (id, data) = {
                let guard = db.lock().map_err(|_| anyhow!("Report list lock failed"))?;
                let mut select=guard.prepare_cached("SELECT rowid,data FROM entries WHERE name=?1 AND rowid>?2 ORDER BY rowid LIMIT 1")?;
                select.query_row(params![key, ordinal], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
            };
            // The output writer can call back into the report.
            visit(serde_json::from_str(&data)?)?;
            ordinal = id;
        }
        Ok(())
    }
}
impl Serialize for Pages<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.0.count(self.1)))?;
        self.0
            .visit(self.1, usize::MAX, |item| {
                seq.serialize_element(&item)
                    .map_err(|e| anyhow!(e.to_string()))
            })
            .map_err(S::Error::custom)?;
        seq.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_extraction_write_does_not_advance_the_page_count() -> Result<()> {
        let mut lists = Lists::default();
        let key = "extract:99";
        lists.append_encoded(key, r#"{"values":["saved"]}"#, false)?;
        lists
            .db
            .as_mut()
            .unwrap()
            .get_mut()
            .unwrap()
            .execute_batch("PRAGMA query_only=ON")?;
        assert!(
            lists
                .append_encoded(key, r#"{"values":["lost"]}"#, false)
                .is_err()
        );
        assert_eq!(lists.count(key), 1);
        Ok(())
    }
}
