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
    io::{Read, Write},
};

struct Scan {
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
        writer,
        formatter: PrettyFormatter::new(),
    };
    if metadata.is_some() {
        output.formatter.begin_object(&mut output.writer)?;
        output.field("result", true)?;
    }
    let mut scan = Scan {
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

struct Output<W> {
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
                                    | "scoringPolicyRevision"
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
                    .finish(&scan.header, |index| scan.counts[index]);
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
            while let Some(row) = input.next_element::<Value>()? {
                output
                    .formatter
                    .begin_array_value(&mut output.writer, count == 0)
                    .map_err(S::Error::custom)?;
                output.value(&row).map_err(S::Error::custom)?;
                output
                    .formatter
                    .end_array_value(&mut output.writer)
                    .map_err(S::Error::custom)?;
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
