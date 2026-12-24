//! A bounded page of matched content comparisons. Keep samples on disk until
//! the matching, ordering and paging are complete.
use super::super::{choice, measurement, query_count};
use anyhow::Result;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::io::Write;

pub(in crate::explorer) struct ContentQuery<'a> {
    filter: Option<&'a str>,
    order: &'a str,
    offset: u64,
}

pub(super) fn sample(row: &Value) -> Value {
    let status = super::super::recorded_status(&row["finalStatus"])
        .or_else(|| super::super::recorded_status(&row["status"]));
    if measurement(row) != "measured" || !matches!(status, Some(200..=299)) || status == Some(206) {
        return Value::Null;
    }
    let capture = &row["analysisText"];
    let text = capture["body"].as_str().filter(|s| s.len() <= 16384);
    json!({"words":row["wordCount"], "source":row["wordCountSource"],
        "text":text, "method":capture["bodyMethod"].as_str(), "limited":capture["bodyLimited"],"entities":capture["jsonLd"]})
}

// Sørensen–Dice distance on adjacent Unicode tokens, including punctuation.
// Count repeated pairs individually. Avoid a quadratic edit-distance matrix.
pub(super) fn text_change(before: &Value, after: &Value) -> (&'static str, Option<f64>) {
    use std::collections::HashMap;
    use unicode_segmentation::UnicodeSegmentation;
    let (Some(a), Some(b)) = (before["text"].as_str(), after["text"].as_str()) else {
        return ("missing", None);
    };
    if before["limited"] != false || after["limited"] != false {
        return ("incomplete", None);
    }
    if before["method"] != after["method"] {
        return ("incompatible", None);
    }
    if a == b {
        return ("unchanged", Some(0.));
    }
    fn tokens(s: &str) -> Vec<&str> {
        s.split_word_bounds()
            .filter(|token| !token.trim().is_empty())
            .collect()
    }
    let left = tokens(a);
    let right = tokens(b);
    if left.len() < 2 || right.len() < 2 {
        return ("changed", Some(100.));
    }
    let mut remaining = HashMap::new();
    for pair in left.windows(2) {
        *remaining.entry(pair).or_insert(0usize) += 1;
    }
    let mut unmatched = left.len() + right.len() - 2;
    for pair in right.windows(2) {
        if let Some(count) = remaining.get_mut(pair).filter(|n| **n > 0) {
            *count -= 1;
            unmatched -= 2;
        }
    }
    (
        "changed",
        Some(100. * unmatched as f64 / (left.len() + right.len() - 2) as f64),
    )
}

// Keep only complete, small JSON-LD observations, under the same explicit
// retention option and private-response guard as saved text samples.
pub(in crate::explorer) fn schema_sample(page: &crate::context::Context) -> Value {
    fn collect(
        value: Value,
        entities: &mut serde_json::Map<String, Value>,
    ) -> Result<(), &'static str> {
        match value {
            Value::Array(nodes) => {
                for node in nodes {
                    collect(node, entities)?;
                }
            }
            Value::Object(mut node) => {
                if let Some(graph) = node.remove("@graph") {
                    collect(graph, entities)?;
                    if !node.contains_key("@type") {
                        return Ok(());
                    }
                }
                let key = if let Some(id) = node
                    .get("@id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    format!("@id {id}")
                } else {
                    let kind = node.get("@type").ok_or("ambiguous")?;
                    match kind {
                        Value::String(name) if !name.trim().is_empty() => format!("@type {name}"),
                        Value::Array(kinds)
                            if !kinds.is_empty() && kinds.iter().all(Value::is_string) =>
                        {
                            format!("@type {kind}")
                        }
                        _ => return Err("ambiguous"),
                    }
                };
                if entities.len() >= 32 {
                    return Err("limited");
                }
                if entities.insert(key, Value::Object(node)).is_some() {
                    return Err("ambiguous");
                }
            }
            _ => return Err("invalid"),
        }
        Ok(())
    }
    fn within_depth(value: &Value, depth: usize) -> bool {
        depth <= 24
            && match value {
                Value::Array(arr) => arr.iter().all(|v| within_depth(v, depth + 1)),
                Value::Object(obj) => obj.values().all(|v| within_depth(v, depth + 1)),
                _ => true,
            }
    }
    let mut entities = serde_json::Map::new();
    let mut remaining = 16384usize;
    for script in page.select("script[type]") {
        let mime = script
            .value()
            .attr("type")
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        if !mime.eq_ignore_ascii_case("application/ld+json") {
            continue;
        }
        for text in script.text() {
            let Some(bytes) = remaining.checked_sub(text.len()) else {
                return json!("limited");
            };
            remaining = bytes;
        }
        let Ok(mut value) = crate::rules::group2::jsonld::parse(&script.inner_html()) else {
            return json!("invalid");
        };
        if !within_depth(&value, 0) {
            return json!("limited");
        }
        value.sort_all_objects();
        if let Err(reason) = collect(value, &mut entities) {
            return json!(reason);
        }
    }
    Value::Object(entities)
}

fn schema_state(before: &Value, after: &Value) -> &'static str {
    match (&before["entities"], &after["entities"]) {
        (Value::Object(a), Value::Object(b)) if a == b => "unchanged",
        (Value::Object(_), Value::Object(_)) => "changed",
        _ => "unverified",
    }
}

impl<'a> ContentQuery<'a> {
    pub(in crate::explorer) fn parse(
        param: &mut impl FnMut(&str) -> Option<&'a str>,
    ) -> Result<Option<Self>> {
        if param("view") != Some("content") {
            return Ok(None);
        }
        let mut get = |key| param(key).filter(|value| !value.is_empty());
        Ok(Some(Self {
            filter: choice(
                "contentFilter",
                get("contentFilter"),
                &[
                    "gained",
                    "lost",
                    "unmeasured",
                    "text",
                    "incomplete",
                    "schema",
                    "unverified",
                ],
            )?,
            order: choice(
                "contentSort",
                get("contentSort"),
                &["gain", "loss", "url", "text"],
            )?
            .unwrap_or("url"),
            offset: query_count("offset", get("offset"))?.unwrap_or_default(),
        }))
    }

    pub(super) fn write(&self, db: &Connection, writer: &mut impl Write) -> Result<()> {
        let transaction = db.unchecked_transaction()?;
        transaction.execute_batch("CREATE TABLE changes(url TEXT PRIMARY KEY, delta INTEGER, text_state TEXT, changed REAL) WITHOUT ROWID")?;
        let mut total = 0usize;
        {
            let mut matching = transaction.prepare(
                "SELECT a.url,a.fields,b.fields FROM pages a
                JOIN pages b ON b.side=1 AND a.url=b.url WHERE a.side=0",
            )?;
            let mut add = transaction.prepare("INSERT INTO changes VALUES (?1,?2,?3,?4)")?;
            let mut rows = matching.query([])?;
            while let Some(row) = rows.next()? {
                let before: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
                let after: Value = serde_json::from_str(row.get_ref(2)?.as_str()?)?;
                let delta = after["words"]
                    .as_i64()
                    .zip(before["words"].as_i64())
                    .and_then(|(now, old)| now.checked_sub(old));
                let (state, percent) = text_change(&before, &after);
                let include = match self.filter {
                    Some("schema") => schema_state(&before, &after) == "changed",
                    Some("unverified") => schema_state(&before, &after) == "unverified",
                    Some("text") => state == "changed",
                    Some("incomplete") => percent.is_none(),
                    Some("gained") => delta.is_some_and(|n| n > 0),
                    Some("lost") => delta.is_some_and(|n| n < 0),
                    Some("unmeasured") => delta.is_none(),
                    _ => true,
                };
                if include {
                    add.execute(params![row.get_ref(0)?, delta, state, percent])?;
                    total += 1;
                }
            }
        }
        let order = match self.order {
            "text" => "changed DESC NULLS LAST,url",
            "gain" => "delta DESC NULLS LAST, url",
            "loss" => "delta ASC NULLS LAST, url",
            _ => "url",
        };
        let mut page=transaction.prepare(&format!(
            "WITH selected AS (SELECT * FROM changes ORDER BY {order} LIMIT 25 OFFSET ?1)
             SELECT c.url,a.original,a.fields,b.fields,c.delta,c.text_state,c.changed FROM selected c
             JOIN pages a USING(url) JOIN pages b USING(url) WHERE a.side=0 AND b.side=1 ORDER BY {order}"))?;
        let mut rows = page.query([self.offset])?;
        write!(writer, "{{\"total\":{total},\"rows\":[")?;
        let mut comma = super::Comma::default();
        while let Some(row) = rows.next()? {
            let before: Value = serde_json::from_str(row.get_ref(2)?.as_str()?)?;
            let after: Value = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
            let delta: Option<i64> = row.get(4)?;
            let percent = before["words"]
                .as_u64()
                .filter(|n| *n > 0)
                .zip(delta)
                .map(|(n, d)| 100. * d as f64 / n as f64);
            let scope = match (&before["source"], &after["source"]) {
                (Value::String(a), Value::String(b)) if a == b => "same",
                (Value::String(_), Value::String(_)) => "different",
                _ => "unknown",
            };
            comma.write(writer)?;
            serde_json::to_writer(
                &mut *writer,
                &json!({"url":row.get_ref(0)?.as_str()?,
                "baselineUrl":row.get_ref(1)?.as_str()?,"before":before,"after":after,
                "textState":row.get_ref(5)?.as_str()?,"textPercent":row.get::<_,Option<f64>>(6)?,
                "schemaState":schema_state(&before,&after),"wordDelta":delta,"wordPercent":percent,"wordScope":scope}),
            )?;
        }
        writer.write_all(b"]}")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::{
        InventoryQuery, Source,
        history::{Index, Mapping},
    };

    fn compare(before: Value, after: Value, filter: &str, sort: &str) -> Result<Value> {
        let query = InventoryQuery::parse(|key| match key {
            "view" => Some("content"),
            "contentFilter" => Some(filter),
            "contentSort" => Some(sort),
            _ => None,
        })?;
        let mut index = Index::new(Mapping::default())?;
        for (side, rows) in [before, after].into_iter().enumerate() {
            let fixture = json!({"rows":rows});
            index.import(&Source::borrowed(&fixture).unwrap(), side as i64, &query)?;
        }
        let mut bytes = Vec::new();
        query.content.unwrap().write(&index.database, &mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    #[test]
    fn schema_changes_distinguish_a_removed_entity_from_an_unreadable_capture() -> Result<()> {
        let make = |script: &str| {
            let ctx = crate::context::Context::from_html("https://example.test/", script);
            json!({"status":200,"url":"a","analysisText":{"jsonLd":schema_sample(&ctx)}})
        };
        let old = make(
            r#"<script type="application/ld+json">{"@graph":[{"@type":"Product","@id":"p","price":10,"color":"red"},{"@type":"Organization","name":"Acme"}]}</script>"#,
        );
        let new = make(
            r#"<script type="application/ld+json">{"@type":"Product","@id":"p","price":15,"size":"M"}</script>"#,
        );
        let changes = compare(json!([old]), json!([new]), "schema", "url")?;
        assert_eq!(changes["total"], 1);
        let pair = &changes["rows"][0];
        assert_eq!(pair["before"]["entities"]["@id p"]["price"], 10);
        assert_eq!(pair["after"]["entities"]["@id p"]["price"], 15);
        assert!(
            pair["after"]["entities"]
                .get("@type Organization")
                .is_none()
        );
        let empty = make("<main>No markup</main>");
        assert_eq!(
            compare(json!([old]), json!([empty]), "schema", "url")?["total"],
            1
        );
        let invalid = make(r#"<script type="application/ld+json">{</script>"#);
        let ambiguous = make(
            r#"<script type="application/ld+json">[{"@type":"Product"},{"@type":"Product"}]</script>"#,
        );
        for unknown in [
            invalid,
            ambiguous,
            json!({"status":200,"url":"a"}),
            json!({"status":404,"url":"a","analysisText":empty["analysisText"]}),
        ] {
            let report = compare(json!([old]), json!([unknown]), "unverified", "url")?;
            assert_eq!(report["total"], 1);
        }
        Ok(())
    }

    #[test]
    fn content_comparison_preserves_block_but_not_inline_word_breaks() -> Result<()> {
        let make = |html: &str| {
            let page = crate::context::Context::from_html("https://example.test/", html);
            json!({"status":200,"url":"a","analysisText":crate::explorer::analysis_text(&page)})
        };
        let blocks = make("<p>Now</p><p>here</p>");
        let inline = make("<p>Now<em>here</em></p>");
        let result = compare(json!([blocks]), json!([inline]), "", "url")?;
        let pair = &result["rows"][0];
        assert_eq!(pair["before"]["text"], "Now here");
        assert_eq!(pair["after"]["text"], "Nowhere");
        assert_eq!(pair["textState"], "changed");
        assert_eq!(pair["textPercent"], 100.);
        let previous =
            json!({"url":"a","status":200,"analysisText":{"body":"Nowhere","bodyLimited":false}});
        let mixed = compare(json!([previous]), json!([blocks]), "", "url")?;
        assert_eq!(mixed["rows"][0]["textState"], "incompatible");
        assert!(mixed["rows"][0]["textPercent"].is_null());
        Ok(())
    }

    #[test]
    fn text_changes_require_complete_samples_and_preserve_multilingual_evidence() -> Result<()> {
        let sample = |url: &str, body: &str, limited: bool| json!({"status":200,"url":url,"analysisText":{"body":body,"bodyLimited":limited}});
        let before = json!([sample("a","یک دو سه",false),sample("b","",false),sample("c","partial",true),{"url":"d","status":200}]);
        let after = json!([
            sample("a", "یک دو چهار", false),
            sample("b", "", false),
            sample("c", "partial", false),
            sample("d", "new", false)
        ]);
        let data = compare(before.clone(), after.clone(), "", "text")?;
        let rows = &data["rows"];
        assert_eq!(rows[0]["before"]["text"], "یک دو سه");
        assert_eq!(rows[0]["textPercent"], 50.);
        assert_eq!(rows[1]["textState"], "unchanged");
        assert_eq!(rows[1]["textPercent"], 0.);
        assert_eq!(rows[2]["textState"], "incomplete");
        assert_eq!(rows[3]["textState"], "missing");
        assert!(rows[2]["textPercent"].is_null());
        assert_eq!(compare(before, after, "text", "text")?["total"], 1);
        Ok(())
    }

    #[test]
    fn word_counts_distinguish_empty_missing_and_changed_extraction() -> Result<()> {
        let before = json!([{"url":"a","status":200,"wordCount":0},{"url":"b","status":200,"wordCount":10,"wordCountSource":"body"},
            {"url":"c","status":200},{"url":"d","status":200,"wordCount":3}]);
        let after = json!([{"url":"a","status":200,"wordCount":2},{"url":"b","status":200,"wordCount":4,"wordCountSource":"main"},{"url":"c","status":200,"wordCount":1}]);
        let data = compare(before.clone(), after.clone(), "", "loss")?;
        assert_eq!(data["total"], 3);
        let rows = &data["rows"];
        assert_eq!(rows[0]["wordDelta"], -6);
        assert_eq!(rows[0]["wordPercent"], -60.);
        assert_eq!(rows[0]["wordScope"], "different");
        assert_eq!(rows[1]["wordDelta"], 2);
        assert!(rows[1]["wordPercent"].is_null());
        assert!(rows[2]["wordDelta"].is_null());
        assert_eq!(compare(before, after, "gained", "gain")?["total"], 1);
        Ok(())
    }
}
