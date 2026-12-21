//! Structured inputs share one normalizer with Common and Combined records.
use super::{
    Options,
    parse::{Event, Format},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Copy, Clone, PartialEq, Eq, Deserialize, Serialize, Debug, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    #[default]
    Auto,
    Common,
    Csv,
    Tsv,
    Json,
    W3c,
    Elb,
    Haproxy,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Common => "common",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Json => "json",
            Self::W3c => "w3c",
            Self::Elb => "elb",
            Self::Haproxy => "haproxy",
        }
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "Each record is consumed immediately. Boxing allocates for every valid log line."
)]
pub(super) enum Record<'a> {
    Header,
    Invalid,
    Event(Event<'a>),
}

pub(super) struct Decoder<'a> {
    pub kind: Kind,
    opt: &'a Options,
    format: &'a Format<'a>,
    columns: Vec<String>,
    fields: BTreeMap<&'static str, String>,
    first: bool,
    mixed: bool,
}

fn alias(name: &str) -> Option<&'static str> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "time" | "timestamp" | "@timestamp" | "time_iso8601" | "time_local" => "time",
        "date" => "date",
        "time-taken" | "millis" | "duration_ms" | "request_time_ms" => "millis",
        "seconds" | "request_time" | "duration_s" => "seconds",
        "micros" | "duration_us" => "micros",
        "host" | "cs-host" | "http_host" => "host",
        "target" | "uri" | "path" | "url" | "request_uri" | "cs-uri-stem" => "target",
        "query" | "cs-uri-query" | "args" => "query",
        "request" | "request_line" => "request",
        "referer" | "referrer" | "http_referer" | "cs(referer)" => "referer",
        "agent" | "user_agent" | "user-agent" | "http_user_agent" | "cs(user-agent)" => "agent",
        "status" | "status_code" | "sc-status" | "elb_status_code" => "status",
        "upstream" | "upstream_status" | "target_status_code" => "upstream",
        "bytes" | "sc-bytes" | "bytes_sent" | "body_bytes_sent" | "sent_bytes" => "bytes",
        "ip" | "client_ip" | "remote_addr" | "c-ip" => "ip",
        "forwarded" | "x-forwarded-for" | "http_x_forwarded_for" | "cs(x-forwarded-for)" => {
            "forwarded"
        }
        "location" => "location",
        _ => return None,
    })
}

fn detect(s: &str) -> Kind {
    if s.starts_with('{') {
        return Kind::Json;
    }
    if s.starts_with('#') {
        return Kind::W3c;
    }
    if s.contains(" [")
        && s.contains("] ")
        && s.contains(" HTTP/")
        && s.split_once(" [").is_some_and(|(_, v)| {
            v.split(']')
                .next()
                .is_some_and(|v| v.contains('/') && !v.contains(' '))
        })
    {
        return Kind::Haproxy;
    }
    if (s.starts_with("http ")
        || s.starts_with("https ")
        || s.starts_with("h2 ")
        || s.starts_with("grpcs ")
        || s.split_whitespace()
            .next()
            .is_some_and(|v| v.ends_with('Z') && v.contains('T')))
        && s.contains(" HTTP/")
        && s.split_whitespace().count() >= 14
    {
        return Kind::Elb;
    }
    if s.contains('\t') {
        return Kind::Tsv;
    }
    if s.contains(',') && !s.contains('[') {
        return Kind::Csv;
    }
    Kind::Common
}

impl<'a> Decoder<'a> {
    pub fn new(opt: &'a Options, format: &'a Format<'a>) -> Self {
        Self {
            kind: opt.format,
            opt,
            format,
            columns: Vec::new(),
            fields: BTreeMap::new(),
            first: true,
            mixed: false,
        }
    }
    pub fn mapping(&self) -> String {
        if self.opt.fields != "auto" {
            return self.opt.fields.clone();
        }
        if self.kind == Kind::Common {
            return "auto".into();
        }
        if self.mixed {
            return "mixed".into();
        }
        self.columns.join(",")
    }
    pub fn zone(&self) -> &str {
        match self.kind {
            Kind::Haproxy => &self.opt.timezone,
            Kind::W3c | Kind::Elb => "UTC",
            _ => "record offset",
        }
    }
    pub fn record<'b>(&'b mut self, text: Option<&'b str>) -> Record<'b> {
        if let Some(s) = text {
            return self.decode(s);
        }
        // An unreadable W3C directive may have replaced the active field order.
        if self.kind == Kind::W3c {
            self.columns.clear();
            self.mixed = true;
        }
        Record::Invalid
    }
    fn decode<'b>(&'b mut self, text: &'b str) -> Record<'b> {
        let text = text.trim_start_matches('\u{feff}');
        if text.is_empty() {
            return Record::Invalid;
        }
        if self.kind == Kind::Auto {
            self.kind = if self.opt.fields == "auto" {
                detect(text.trim_start())
            } else {
                Kind::Common
            };
        }
        let first = std::mem::take(&mut self.first);
        if self.kind == Kind::Common {
            if let Some(row) = self.format.parse(text) {
                return Record::Event(row);
            }
            if self.opt.format == Kind::Auto && self.opt.fields == "auto" && first {
                self.kind = Kind::Auto;
                self.first = true;
            }
            return Record::Invalid;
        }
        if self.kind == Kind::W3c && text.starts_with('#') {
            if let Some(keys) = text.strip_prefix("#Fields:") {
                self.mixed |= !self.columns.is_empty();
                self.columns = keys
                    .split_whitespace()
                    .map(|k| alias(k).unwrap_or("-").to_owned())
                    .collect();
            }
            return Record::Header;
        }
        self.fields.clear();
        let data = match self.kind {
            Kind::Csv | Kind::Tsv => {
                if !text.matches('"').count().is_multiple_of(2) {
                    return Record::Invalid;
                }
                let mut reader = csv::ReaderBuilder::new()
                    .delimiter(if self.kind == Kind::Csv { b',' } else { b'\t' })
                    .has_headers(false)
                    .from_reader(text.as_bytes());
                let Some(Ok(row)) = reader.records().next() else {
                    return Record::Invalid;
                };
                if row.len() > 64 || reader.records().next().is_some() {
                    return Record::Invalid;
                }
                if first {
                    self.columns = if self.opt.fields == "auto" {
                        row.iter()
                            .map(|k| alias(k).unwrap_or("-").to_owned())
                            .collect()
                    } else {
                        self.format.columns.iter().map(|k| k.to_string()).collect()
                    };
                    if self.opt.header || self.opt.fields == "auto" {
                        return Record::Header;
                    }
                }
                self.fill(row.iter())
            }
            Kind::W3c => self.fill(text.split_ascii_whitespace()),
            Kind::Json => self.json(text),
            Kind::Elb => self.elb(text),
            Kind::Haproxy => self.haproxy(text),
            _ => None,
        };
        if data.is_none() || self.normalize().is_none() {
            return Record::Invalid;
        }
        if self.columns.is_empty() {
            self.columns = self.fields.keys().map(|k| k.to_string()).collect();
        } else if self.kind == Kind::Json
            && !self
                .fields
                .keys()
                .copied()
                .eq(self.columns.iter().map(String::as_str))
        {
            self.mixed = true;
        }
        Format::mapped(
            self.format.host,
            self.fields.iter().map(|(k, v)| (*k, v.as_str())),
        )
        .map_or(Record::Invalid, Record::Event)
    }
    fn fill<'s>(&mut self, values: impl Iterator<Item = &'s str>) -> Option<()> {
        if self.columns.is_empty() || self.columns.len() > 64 {
            return None;
        }
        let mut count = 0;
        for v in values {
            let k = self.columns.get(count)?;
            count += 1;
            if k != "-" && self.fields.insert(alias(k)?, v.to_owned()).is_some() {
                return None;
            }
        }
        (count == self.columns.len()).then_some(())
    }
    fn json(&mut self, s: &str) -> Option<()> {
        let obj = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(s).ok()?;
        for (k, v) in obj {
            let Some(name) = alias(&k) else { continue };
            let value = match v {
                serde_json::Value::String(s) => s,
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Null if name == "referer" => String::new(),
                serde_json::Value::Null => continue,
                _ => return None,
            };
            if self.fields.insert(name, value).is_some() {
                return None;
            }
        }
        Some(())
    }
    fn normalize(&mut self) -> Option<()> {
        let f = &mut self.fields;
        if !f.contains_key("time")
            || f.contains_key("request") == f.contains_key("target")
            || ["seconds", "millis", "micros"]
                .iter()
                .filter(|k| f.contains_key(**k))
                .count()
                > 1
        {
            return None;
        }
        if let Some(date) = f.remove("date") {
            let t = f.get_mut("time")?;
            *t = format!("{date}T{t}Z");
        }
        if let Some(query) = f.remove("query").filter(|s| s != "-" && !s.is_empty()) {
            let target = f.get_mut("target")?;
            if !target.contains('?') {
                target.push('?');
                target.push_str(&query);
            }
        }
        if self.kind == Kind::W3c
            && let Some(agent) = f.get_mut("agent")
        {
            *agent = agent.replace('+', " ");
        }
        Some(())
    }
    fn endpoint(&mut self, s: &str) -> Option<()> {
        if s == "-" {
            return Some(());
        }
        let (ip, port) = s.rsplit_once(':')?;
        port.parse::<u16>().ok()?;
        self.fields.insert("ip", ip.trim_matches(['[', ']']).into());
        Some(())
    }
    fn elb(&mut self, s: &str) -> Option<()> {
        let mut quoted = s.split('"');
        let mut cols = quoted.next()?.split_ascii_whitespace();
        let first = cols.next()?;
        let time = if matches!(first, "http" | "https" | "h2" | "grpcs") {
            cols.next()?
        } else {
            first
        };
        self.fields.insert("time", time.into());
        self.endpoint(cols.nth(1)?)?;
        let duration = cols.nth(2)?;
        if duration != "-1" {
            self.fields.insert("seconds", duration.into());
        }
        self.fields.insert("status", cols.nth(1)?.into());
        self.fields.insert("upstream", cols.next()?.into());
        self.fields.insert("bytes", cols.nth(1)?.into());
        self.fields.insert("request", quoted.next()?.into());
        quoted.next()?;
        self.fields.insert("agent", quoted.next()?.into());
        Some(())
    }
    fn haproxy(&mut self, s: &str) -> Option<()> {
        let (before, tail) = s.split_once(" [")?;
        self.endpoint(before.split_ascii_whitespace().last()?)?;
        let (time, rest) = tail.split_once("] ")?;
        let stamp = jiff::civil::DateTime::strptime(
            if time.contains('.') {
                "%d/%b/%Y:%T%.f"
            } else {
                "%d/%b/%Y:%T"
            },
            time,
        )
        .ok()?;
        self.fields
            .insert("time", format!("{stamp}{}", self.opt.timezone));
        let mut tokens = rest.split_ascii_whitespace();
        let millis = tokens.nth(2)?.rsplit('/').next()?;
        if millis != "-1" {
            self.fields
                .insert("millis", millis.trim_start_matches('+').into());
        }
        self.fields.insert("status", tokens.next()?.into());
        self.fields
            .insert("bytes", tokens.next()?.trim_start_matches('+').into());
        self.fields
            .insert("request", rest.rsplit('"').nth(1)?.into());
        Some(())
    }
}
