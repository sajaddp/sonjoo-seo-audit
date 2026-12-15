//! One private comparison database per validation. Duplicate observations
//! remain ambiguous even when the last one would otherwise look conclusive.
use anyhow::Result;
use rusqlite::{Connection, params};
use serde_json::Value;

pub(crate) struct Index(pub(super) Connection);

impl Index {
    pub(crate) fn new() -> Result<Self> {
        let db = crate::resource::scratch()?;
        db.execute_batch("CREATE TABLE targets(url TEXT PRIMARY KEY) WITHOUT ROWID;
            CREATE TABLE docs(side INTEGER,url TEXT,covered INTEGER DEFAULT 0,inventory INTEGER DEFAULT 0,
                final_url TEXT,status INTEGER, PRIMARY KEY(side,url)) WITHOUT ROWID;
            CREATE TABLE observations(side INTEGER, rule TEXT, url TEXT, data BLOB, required INTEGER,
                measured INTEGER, issue INTEGER, PRIMARY KEY(side,rule,url)) WITHOUT ROWID;
            CREATE INDEX observed_issues ON observations(rule,url) WHERE issue;")?;
        Ok(Self(db))
    }

    pub(crate) fn cover(&self, side: u8, url: &str) -> Result<()> {
        self.0
            .prepare_cached(
                "INSERT INTO docs(side,url,covered) VALUES(?,?,1)
            ON CONFLICT(side,url) DO UPDATE SET covered=1",
            )?
            .execute((side, url))?;
        Ok(())
    }
    pub(crate) fn document(&self, side: u8, row: &Value) -> Result<()> {
        if let Some(url) = row["url"].as_str() {
            let status = row["finalStatus"]
                .as_u64()
                .or_else(|| row["status"].as_u64());
            self.0.prepare_cached("INSERT INTO docs(side,url,inventory,final_url,status) VALUES(?,?,1,?,?)
              ON CONFLICT(side,url) DO UPDATE SET inventory=1,final_url=excluded.final_url,status=excluded.status")?
              .execute(params![side,url,row["finalUrl"].as_str(),status.map(|v|v.min(i64::MAX as u64))])?;
        }
        Ok(())
    }
    pub(super) fn inline(&self, side: u8, report: &Value) -> Result<()> {
        for page in report["coverage"]["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            self.cover(side, page)?;
        }
        for row in report["extras"]["crawlIndex"]["rows"]
            .as_array()
            .into_iter()
            .flatten()
        {
            self.document(side, row)?;
        }
        Ok(())
    }
    pub(super) fn observation(&self, side: u8, row: &Value) -> Result<()> {
        use super::compare::{Rating, has_required_row};
        let (Some(rule), Some(url)) = (row["ruleId"].as_str(), row["details"]["pageUrl"].as_str())
        else {
            return Ok(());
        };
        if row.get("samplePages").is_some() {
            return Ok(());
        }
        let rating = Rating::read(row);
        self.0
            .prepare_cached(
                "INSERT INTO observations VALUES(?,?,?,?,?,?,?)
            ON CONFLICT(side,rule,url) DO UPDATE SET data=NULL, required=0, measured=0, issue=0",
            )?
            .execute(params![
                side,
                rule,
                url,
                serde_json::to_vec(row)?,
                has_required_row(Some(row)),
                rating != Rating::Unmeasured,
                rating.issue()
            ])?;
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn covered(&self) -> Result<Vec<String>> {
        Ok(self
            .0
            .prepare("SELECT url FROM docs WHERE side=0 AND covered ORDER BY url")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
}

// Read historical inline inventories and coverage one entry at a time.
// The empty arrays left in the projection indicate that the section exists.
use crate::crawl_store::DiscardJson;
use serde::de::{DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
#[derive(Clone, Copy)]
enum Part {
    Root,
    Extras,
    Inventory,
    Pages,
    Rows,
    Coverage,
    // Stage fallback coverage separately until the root coverage is known.
    InventoryCoverage,
    InventoryPages,
    Crawl,
    Page,
}
struct Scan<'a>(&'a Index, Part);
impl<'de> DeserializeSeed<'de> for Scan<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Scan<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a validation report section")
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        use Part::*;
        let mut fields = serde_json::Map::new();
        let mut record = crate::resource::json::Record::default();
        while let Some(key) = map.next_key::<String>()? {
            let part = match (self.1, key.as_str()) {
                (Root, "coverage") => Coverage,
                (Inventory, "coverage") => InventoryCoverage,
                (Root, "extras") => Extras,
                (Root, "page") => Page,
                (Extras, "crawl") => Crawl,
                (Extras, "crawlIndex") => Inventory,
                (Inventory, "rows") => Rows,
                (Coverage, "pages") => Pages,
                (InventoryCoverage, "pages") => InventoryPages,
                (Root, "completionState" | "scoringCategoryWeights" | "scoringVersion")
                | (Inventory, "scope")
                | (
                    Page,
                    "responseStatus" | "documentUrl" | "url" | "status" | "finalStatus"
                    | "finalUrl",
                )
                | (Crawl, "stoppedByDeadline")
                | (Coverage | InventoryCoverage, _) => {
                    fields.insert(key, map.next_value_seed(&mut record)?);
                    continue;
                }
                _ => {
                    map.next_value::<DiscardJson>()?;
                    continue;
                }
            };
            if fields.contains_key(&key) {
                return Err(M::Error::custom("Duplicate validation section"));
            }
            fields.insert(key, map.next_value_seed(Scan(self.0, part))?);
        }
        Ok(Value::Object(fields))
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Value, S::Error> {
        match self.1 {
            Part::Pages | Part::InventoryPages => {
                let mut record = crate::resource::json::Record::default();
                while let Some(v) = record.next(&mut seq)? {
                    if let Some(url) = v.as_str() {
                        self.0
                            .cover(if matches!(self.1, Part::Pages) { 0 } else { 2 }, url)
                            .map_err(S::Error::custom)?
                    }
                }
            }
            Part::Rows => {
                while let Some(v) = seq.next_element_seed(Scan(self.0, Part::Page))? {
                    self.0.document(0, &v).map_err(S::Error::custom)?;
                }
            }
            _ => return Err(S::Error::custom("Unexpected validation array")),
        }
        Ok(Value::Array(Vec::new()))
    }
}
impl Index {
    pub(crate) fn read(&self, input: &mut dyn std::io::Read) -> Result<Value> {
        let mut d = serde_json::Deserializer::from_reader(crate::resource::json::input(input));
        let mut report = Scan(self, Part::Root).deserialize(&mut d)?;
        d.end()?;
        if report["coverage"].is_null() {
            anyhow::ensure!(report.is_object(), "Missing validation report");
            report["coverage"] = report
                .pointer_mut("/extras/crawlIndex/coverage")
                .map(Value::take)
                .unwrap_or_default();
            self.0.execute("INSERT INTO docs(side,url,covered) SELECT 0,url,1 FROM docs WHERE side=2 ON CONFLICT(side,url) DO UPDATE SET covered=1",[])?;
        }
        self.0.execute("DELETE FROM docs WHERE side=2", [])?;
        Ok(report)
    }
}
