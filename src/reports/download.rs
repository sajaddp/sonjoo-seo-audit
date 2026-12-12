//! Stream large saved JSON reports without keeping their per-page results in memory.
use super::{registry, summary};
use anyhow::Result;
use serde::de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};
use serde::{Deserializer, Serialize};
use serde_json::ser::{Formatter, PrettyFormatter};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    fmt,
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
};

struct Scan {
    failure: Option<anyhow::Error>,
    header: Value,
    late_url: bool,
    counts: Vec<usize>,
    rules: HashSet<String>,
    summary: summary::ReportSummary,
    coverage: summary::RuleCoverage,
}

/// The stored format is raw audit JSON. Saved downloads also wrap it with history and rule metadata.
pub(crate) fn write(
    reader: impl Read,
    writer: impl Write,
    metadata: impl FnOnce(&Value, usize, &HashSet<String>) -> Map<String, Value>,
) -> Result<bool> {
    write_report(reader, writer, Some(metadata))
}

pub(crate) fn write_raw(reader: impl Read, writer: impl Write) -> Result<bool> {
    struct Sink<W> {
        writer: W,
        error: Option<std::io::Error>,
    }

    impl<W: Write> Write for Sink<W> {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.writer.write(data).inspect_err(|error| {
                self.error = Some(match error.raw_os_error() {
                    Some(code) => std::io::Error::from_raw_os_error(code),
                    None => std::io::Error::new(error.kind(), error.to_string()),
                });
            })
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.writer.flush()
        }
    }

    // The visitor converts output errors to serde errors. Keep the distinction so
    // an exhausted sink never triggers full-report materialization as a fallback.
    let mut sink = Sink {
        writer,
        error: None,
    };
    let streamed = write_report(
        reader,
        &mut sink,
        None::<fn(&Value, usize, &HashSet<String>) -> Map<String, Value>>,
    );
    if let Some(error) = sink.error {
        return Err(error.into());
    }
    match streamed {
        Err(error)
            if error
                .downcast_ref::<serde_json::Error>()
                .is_some_and(|err| err.is_data()) =>
        {
            Ok(false)
        }
        result => result,
    }
}

fn write_report(
    reader: impl Read,
    writer: impl Write,
    metadata: Option<impl FnOnce(&Value, usize, &HashSet<String>) -> Map<String, Value>>,
) -> Result<bool> {
    let mut output = Output {
        inventory: None,
        writer,
        formatter: PrettyFormatter::new(),
    };
    if metadata.is_some() {
        output.formatter.begin_object(&mut output.writer)?;
        output.field("result", true)?;
    }
    let mut scan = Scan {
        failure: None,
        header: json!({}),
        late_url: false,
        counts: Vec::new(),
        rules: HashSet::new(),
        summary: summary::ReportSummary::default(),
        coverage: summary::RuleCoverage::new(registry().len(), None),
    };
    let mut parser = serde_json::Deserializer::from_reader(reader);
    let parsed = Seed {
        scan: &mut scan,
        output: &mut output,
        part: Part::Report,
    }
    .deserialize(&mut parser);
    if let Some(error) = scan.failure {
        return Err(error);
    }
    scan.summary.check()?;
    if scan.late_url {
        return Ok(false);
    }
    parsed?;
    parser.end()?;
    if let Some(metadata) = metadata {
        output.formatter.end_object_value(&mut output.writer)?;
        for (key, value) in metadata(&scan.header, scan.counts.iter().sum(), &scan.rules) {
            output.member(&key, &value, false)?;
        }
        output.formatter.end_object(&mut output.writer)?;
    }
    Ok(true)
}

type InventoryRows = (BufWriter<File>, usize);
struct Output<W> {
    inventory: Option<InventoryRows>,
    writer: W,
    formatter: PrettyFormatter<'static>,
}

impl<W: Write> Output<W> {
    fn value(&mut self, value: &impl Serialize) -> Result<()> {
        value.serialize(&mut serde_json::Serializer::with_formatter(
            &mut self.writer,
            self.formatter.clone(),
        ))?;
        Ok(())
    }

    fn field(&mut self, key: &str, first: bool) -> Result<()> {
        self.formatter.begin_object_key(&mut self.writer, first)?;
        self.value(&key)?;
        self.formatter.end_object_key(&mut self.writer)?;
        self.formatter.begin_object_value(&mut self.writer)?;
        Ok(())
    }

    fn member(&mut self, key: &str, value: &Value, first: bool) -> Result<()> {
        self.field(key, first)?;
        self.value(value)?;
        self.formatter.end_object_value(&mut self.writer)?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Part {
    Report,
    Categories,
    Category,
    Rows,
}

/// Forward a JSON subtree token by token. Keep only fields required by the
/// summary reducer. Never assemble a crawl inventory, URL list or score map.
#[derive(Clone, Copy, PartialEq)]
enum Keep {
    None,
    Coverage,
    Row,
    Details,
    Text,
    TextDetails,
    Preview,
    Extras,
    Inventory,
    InventoryRows,
}
struct Forward<'a, W> {
    output: &'a mut Output<W>,
    keep: Keep,
    first: Option<bool>,
}
impl<'de, W: Write> DeserializeSeed<'de> for Forward<'_, W> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(mut self, parser: D) -> Result<Value, D::Error> {
        let first = self.first.take();
        if let Some(first) = first {
            self.output
                .formatter
                .begin_array_value(&mut self.output.writer, first)
                .map_err(D::Error::custom)?;
        }
        let value = parser.deserialize_any(Forward {
            output: self.output,
            keep: self.keep,
            first: None,
        })?;
        if first.is_some() {
            self.output
                .formatter
                .end_array_value(&mut self.output.writer)
                .map_err(D::Error::custom)?;
        }
        Ok(value)
    }
}

impl<'de, W: Write> Visitor<'de> for Forward<'_, W> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let out = self.output;
        out.formatter
            .begin_object(&mut out.writer)
            .map_err(M::Error::custom)?;
        let mut fields = Map::new();
        let mut first = true;
        while let Some(key) = map.next_key::<String>()? {
            out.field(&key, first).map_err(M::Error::custom)?;
            let child = match (self.keep, key.as_str()) {
                (Keep::None, _)
                | (Keep::Coverage, "pages")
                | (
                    Keep::Details,
                    "sameTitleUrls" | "sameDescriptionUrls" | "duplicateUrls" | "inboundLinkers",
                ) => Some(Keep::None),
                (Keep::Row, "details") => Some(Keep::Details),
                (Keep::Extras, "crawlIndex") => Some(Keep::Inventory),
                (Keep::Inventory, "rows") => Some(Keep::InventoryRows),
                (Keep::Extras, "aeo") | (Keep::Inventory, "coverage") => None,
                (Keep::Extras | Keep::Inventory, _) => Some(Keep::None),
                (Keep::Text, "details") => Some(Keep::TextDetails),
                (
                    Keep::TextDetails,
                    "sameTitleUrls" | "sameDescriptionUrls" | "duplicateUrls" | "inboundLinkers",
                ) => Some(Keep::Preview),
                _ => None,
            };
            if let Some(keep) = child {
                let value = map.next_value_seed(Forward {
                    output: out,
                    keep,
                    first: None,
                })?;
                if keep != Keep::None || self.keep == Keep::Details {
                    fields.insert(key, value);
                }
            } else {
                let value: Value = map.next_value()?;
                out.value(&value).map_err(M::Error::custom)?;
                fields.insert(key, value);
            }
            out.formatter
                .end_object_value(&mut out.writer)
                .map_err(M::Error::custom)?;
            first = false;
        }
        out.formatter
            .end_object(&mut out.writer)
            .map_err(M::Error::custom)?;
        Ok(Value::Object(fields))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        if self.keep == Keep::Preview {
            // Only the text projection uses this seed. Preserve enough input
            // to render the exact existing 100 UTF-16 unit display prefix.
            let mut prefix = Vec::new();
            while prefix.len() < 101 {
                let Some(item) = seq.next_element::<Value>()? else {
                    return Ok(Value::Array(prefix));
                };
                prefix.push(item);
            }
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            return Ok(Value::Array(prefix));
        }
        let out = self.output;
        out.formatter
            .begin_array(&mut out.writer)
            .map_err(A::Error::custom)?;
        if self.keep == Keep::InventoryRows {
            let mut file = BufWriter::new(tempfile::tempfile().map_err(A::Error::custom)?);
            let mut count = 0;
            while let Some(row) = seq.next_element::<Value>()? {
                out.formatter
                    .begin_array_value(&mut out.writer, count == 0)
                    .map_err(A::Error::custom)?;
                out.value(&row).map_err(A::Error::custom)?;
                out.formatter
                    .end_array_value(&mut out.writer)
                    .map_err(A::Error::custom)?;
                serde_json::to_writer(&mut file, &row).map_err(A::Error::custom)?;
                file.write_all(b"\n").map_err(A::Error::custom)?;
                count += 1;
            }
            out.inventory = Some((file, count));
        }
        let mut first = true;
        while self.keep != Keep::InventoryRows
            && seq
                .next_element_seed(Forward {
                    output: out,
                    keep: Keep::None,
                    first: Some(first),
                })?
                .is_some()
        {
            first = false;
        }
        out.formatter
            .end_array(&mut out.writer)
            .map_err(A::Error::custom)?;
        Ok(Value::Null)
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        self.output.value(&()).map_err(E::custom)?;
        Ok(Value::Null)
    }
    fn visit_str<E: Error>(self, v: &str) -> Result<Value, E> {
        self.output.value(&v).map_err(E::custom)?;
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, v: bool) -> Result<Value, E> {
        self.output.value(&v).map_err(E::custom)?;
        Ok(Value::Null)
    }
    fn visit_i64<E: Error>(self, v: i64) -> Result<Value, E> {
        self.output.value(&v).map_err(E::custom)?;
        Ok(Value::Null)
    }
    fn visit_u64<E: Error>(self, v: u64) -> Result<Value, E> {
        self.output.value(&v).map_err(E::custom)?;
        Ok(Value::Null)
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        self.output.value(&v).map_err(E::custom)?;
        Ok(Value::Null)
    }
}

/// Reuse the download field selection for stored summaries and text views.
/// The discarded part of a URL sequence is never assembled into a Value.
pub(super) fn projected_row<'de, S: SeqAccess<'de>>(
    seq: &mut S,
    text: bool,
) -> Result<Option<Value>, S::Error> {
    let mut output = Output {
        inventory: None,
        writer: std::io::sink(),
        formatter: PrettyFormatter::new(),
    };
    seq.next_element_seed(Forward {
        output: &mut output,
        keep: if text { Keep::Text } else { Keep::Row },
        first: None,
    })
}

/// Standalone HTML includes the full extras JSON and a separate URL table.
/// Keep both streams off heap and preserve their independent ordering.
pub(super) struct ArchivedExtras {
    body: File,
    rows: Option<InventoryRows>,
}
impl ArchivedExtras {
    pub(super) fn read<'de, M: MapAccess<'de>>(map: &mut M) -> Result<(Value, Self), M::Error> {
        let mut out = Output {
            writer: BufWriter::new(tempfile::tempfile().map_err(M::Error::custom)?),
            formatter: PrettyFormatter::new(),
            inventory: None,
        };
        let value = map.next_value_seed(Forward {
            output: &mut out,
            keep: Keep::Extras,
            first: None,
        })?;
        out.writer.rewind().map_err(M::Error::custom)?;
        if let Some((file, _)) = &mut out.inventory {
            file.rewind().map_err(M::Error::custom)?;
        }
        Ok((
            value,
            Self {
                body: out.writer.into_inner().map_err(M::Error::custom)?,
                rows: out.inventory,
            },
        ))
    }
    pub(super) fn count(&self) -> Option<usize> {
        self.rows.as_ref().map(|(_, n)| *n)
    }
    pub(super) fn visit(&self, mut f: impl FnMut(&Value) -> Result<()>) -> Result<()> {
        if let Some((file, count)) = &self.rows {
            let mut n = 0;
            for row in serde_json::Deserializer::from_reader(BufReader::new(file.get_ref()))
                .into_iter::<Value>()
            {
                f(&row?)?;
                n += 1;
            }
            anyhow::ensure!(n == *count, "Incomplete HTML inventory");
        }
        Ok(())
    }
    pub(super) fn write(&self, mut out: impl Write) -> Result<()> {
        std::io::copy(&mut &self.body, &mut out)?;
        Ok(())
    }
}

struct Seed<'a, W> {
    scan: &'a mut Scan,
    output: &'a mut Output<W>,
    part: Part,
}

impl<'de, W: Write> DeserializeSeed<'de> for Seed<'_, W> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, parser: D) -> Result<(), D::Error> {
        match self.part {
            Part::Report | Part::Category => parser.deserialize_map(self),
            Part::Categories | Part::Rows => parser.deserialize_seq(self),
        }
    }
}

impl<'de, W: Write> Visitor<'de> for Seed<'_, W> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a stored audit report")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        let Self { scan, output, part } = self;
        let object = match part {
            Part::Report => Part::Categories,
            Part::Category => Part::Rows,
            _ => unreachable!("only reports and categories are objects"),
        };
        let mut keys = HashSet::new();
        let mut category = Map::new();
        let mut first = true;
        output
            .formatter
            .begin_object(&mut output.writer)
            .map_err(M::Error::custom)?;
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key.clone()) {
                return Err(M::Error::custom("Duplicate key in stored audit report"));
            }
            match (part, key.as_str()) {
                (Part::Report, "categoryResults") | (Part::Category, "results") => {
                    // A legacy archive can put its URL after the findings. In that case
                    // the caller uses the materialized renderer for URL attribution.
                    if matches!(part, Part::Report) && !scan.header["url"].is_string() {
                        scan.late_url = true;
                        return Err(M::Error::custom("Stored audit URL follows its categories"));
                    }
                    output.field(&key, first).map_err(M::Error::custom)?;
                    map.next_value_seed(Seed {
                        scan,
                        output,
                        part: object,
                    })?;
                    output
                        .formatter
                        .end_object_value(&mut output.writer)
                        .map_err(M::Error::custom)?;
                }
                (Part::Report, "extras" | "gate" | "coverage") => {
                    output.field(&key, first).map_err(M::Error::custom)?;
                    let keep = if key == "coverage" {
                        Keep::Coverage
                    } else {
                        Keep::None
                    };
                    let value = map.next_value_seed(Forward {
                        output,
                        keep,
                        first: None,
                    })?;
                    if keep == Keep::Coverage {
                        scan.header[&key] = value;
                    }
                    output
                        .formatter
                        .end_object_value(&mut output.writer)
                        .map_err(M::Error::custom)?;
                }
                (Part::Report, "reportSummary") => {
                    scan.header[&key] = map.next_value()?;
                    continue;
                }
                (Part::Report, "ruleCoverage") => {
                    let value = map.next_value::<Value>()?;
                    if !value.is_object() {
                        continue;
                    }
                    output
                        .member(&key, &value, first)
                        .map_err(M::Error::custom)?;
                    scan.header[&key] = value;
                }
                _ => {
                    let value = map.next_value::<Value>()?;
                    output
                        .member(&key, &value, first)
                        .map_err(M::Error::custom)?;
                    match part {
                        Part::Report
                            if matches!(
                                key.as_str(),
                                "url"
                                    | "run"
                                    | "scoringVersion"
                                    | "coverage"
                                    | "scoreCap"
                                    | "overallScore"
                                    | "scoringImpact"
                                    | "scoringCategoryWeights"
                            ) =>
                        {
                            scan.header[&key] = value;
                        }
                        Part::Category => {
                            category.insert(key, value);
                        }
                        _ => {}
                    }
                }
            }
            first = false;
        }
        if matches!(part, Part::Report) {
            if !keys.contains("categoryResults") {
                return Err(M::Error::custom("Audit categories are missing"));
            }
            if !scan.header["ruleCoverage"].is_object() {
                output
                    .member("ruleCoverage", &scan.coverage.finish(), false)
                    .map_err(M::Error::custom)?;
            }
            if !summary::refresh_legacy(&mut scan.header) {
                scan.header["reportSummary"] = std::mem::take(&mut scan.summary)
                    .try_finish(&scan.header, |index| scan.counts[index])
                    .map_err(|err| {
                        scan.failure = Some(err);
                        M::Error::custom("Could not summarize report")
                    })?;
            }
            output
                .member("reportSummary", &scan.header["reportSummary"], false)
                .map_err(M::Error::custom)?;
        } else {
            if !keys.contains("results") {
                return Err(M::Error::custom("Audit category results are missing"));
            }
            scan.header["categoryResults"]
                .as_array_mut()
                .expect("categories initialized")
                .push(Value::Object(category));
        }
        output
            .formatter
            .end_object(&mut output.writer)
            .map_err(M::Error::custom)
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut input: S) -> Result<(), S::Error> {
        let Self { scan, output, part } = self;
        if matches!(part, Part::Categories) {
            scan.header["categoryResults"] = json!([]);
            let mut first = true;
            // Decode a category only after emitting its array separator. An empty sequence has none.
            output
                .formatter
                .begin_array(&mut output.writer)
                .map_err(S::Error::custom)?;
            while let Some(()) = input.next_element_seed(CategoryElement {
                scan,
                output,
                first,
            })? {
                first = false;
            }
        } else {
            let mut count = 0;
            let index = scan.counts.len();
            output
                .formatter
                .begin_array(&mut output.writer)
                .map_err(S::Error::custom)?;
            while let Some(row) = input.next_element_seed(Forward {
                output,
                keep: Keep::Row,
                first: Some(count == 0),
            })? {
                scan.summary
                    .record_optional_url(index, &row, scan.header["url"].as_str());
                scan.coverage.record(&row);
                if let Some(id) = row["ruleId"]
                    .as_str()
                    .filter(|id| !scan.rules.contains(*id))
                {
                    scan.rules.insert(id.to_owned());
                }
                count += 1;
            }
            scan.counts.push(count);
        }
        output
            .formatter
            .end_array(&mut output.writer)
            .map_err(S::Error::custom)
    }
}

struct CategoryElement<'a, W> {
    scan: &'a mut Scan,
    output: &'a mut Output<W>,
    first: bool,
}

impl<'de, W: Write> DeserializeSeed<'de> for CategoryElement<'_, W> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, parser: D) -> Result<(), D::Error> {
        self.output
            .formatter
            .begin_array_value(&mut self.output.writer, self.first)
            .map_err(D::Error::custom)?;
        Seed {
            scan: self.scan,
            output: self.output,
            part: Part::Category,
        }
        .deserialize(parser)?;
        self.output
            .formatter
            .end_array_value(&mut self.output.writer)
            .map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_download_preserves_the_report_and_propagates_sink_failures() {
        let report = json!({
            "url":"https://example.test/",
            "categoryResults":[{"categoryId":"core","results":[{
                "ruleId":"core-title-present","status":"fail","weight":25,
                "details":{"pageUrl":"https://example.test/"}
            }]}]
        });
        let raw = serde_json::to_vec(&report).unwrap();
        let mut expected = Vec::new();
        super::super::write_audit_json(&mut report.clone(), &mut expected).unwrap();
        let mut output = Vec::new();
        assert!(write_raw(&raw[..], &mut output).unwrap());
        assert_eq!(
            serde_json::from_slice::<Value>(&output).unwrap(),
            serde_json::from_slice::<Value>(&expected).unwrap()
        );

        struct FullDisk;
        impl Write for FullDisk {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::StorageFull.into())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert_eq!(
            write_raw(&raw[..], FullDisk)
                .unwrap_err()
                .downcast::<std::io::Error>()
                .unwrap()
                .kind(),
            std::io::ErrorKind::StorageFull
        );
    }
}
