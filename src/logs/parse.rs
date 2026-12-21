use anyhow::{Result, ensure};
use jiff::Timestamp;
use std::net::IpAddr;

#[derive(Default, Debug)]
pub(super) struct Event<'a> {
    pub time: i64,
    pub zone: &'a str,
    pub host: Option<&'a str>,
    pub target: &'a str,
    pub status: Option<u16>,
    pub upstream: Option<u16>,
    pub location: Option<&'a str>,
    pub query: Option<&'a str>,
    pub ip: Option<IpAddr>,
    pub forwarded: Option<&'a str>,
    pub referer: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub bytes: Option<i64>,
    pub micros: Option<i64>,
    pub unit: Option<&'a str>,
}

pub(super) struct Format<'a> {
    pub(super) columns: Vec<&'a str>,
    pub(super) host: Option<&'a str>,
}

const COMBINED: &[&str] = &[
    "ip", "-", "-", "time", "request", "status", "bytes", "referer", "agent",
];

impl<'a> Format<'a> {
    pub fn new(fields: &'a str, host: Option<&'a str>) -> Result<Self> {
        let columns: Vec<_> = fields.split(',').map(str::trim).collect();
        if fields != "auto" {
            ensure!(
                columns.len() <= 64
                    && columns.contains(&"time")
                    && columns.contains(&"request") != columns.contains(&"target"),
                "Mapping needs time and exactly one of request or target (up to 64 fields)"
            );
            for (i, key) in columns.iter().enumerate() {
                ensure!(
                    matches!(
                        *key,
                        "ip" | "forwarded"
                            | "host"
                            | "time"
                            | "request"
                            | "target"
                            | "location"
                            | "status"
                            | "upstream"
                            | "millis"
                            | "bytes"
                            | "agent"
                            | "referer"
                            | "seconds"
                            | "micros"
                            | "-"
                    ) && (*key == "-" || !columns[..i].contains(key)),
                    "Unknown or duplicate log column"
                );
            }
            ensure!(
                columns
                    .iter()
                    .filter(|&&s| matches!(s, "seconds" | "millis" | "micros"))
                    .count()
                    <= 1,
                "Choose one duration unit"
            );
        }
        ensure!(host.is_none_or(valid_host), "Invalid fallback host");
        Ok(Self { columns, host })
    }

    pub fn parse<'b>(&'b self, mut line: &'b str) -> Option<Event<'b>> {
        let mut row = Event {
            host: self.host,
            ..Event::default()
        };
        let mut tokens = [""; 64];
        let mut n = 0;
        while !line.trim_start().is_empty() {
            let (field, rest) = token(line.trim_start())?;
            *tokens.get_mut(n)? = field;
            n += 1;
            line = rest;
        }
        let mut values = &tokens[..n];
        let columns = if self.columns == ["auto"] {
            if matches!(n, 8 | 10) && values[4].contains('/') {
                row.host = Some(values[0]).filter(|s| valid_host(s));
                values = &values[1..];
            }
            if !matches!(values.len(), 7 | 9) {
                return None;
            }
            &COMBINED[..values.len()]
        } else {
            if values.len() != self.columns.len() {
                return None;
            }
            &self.columns
        };
        Self::mapped(
            row.host,
            columns.iter().copied().zip(values.iter().copied()),
        )
    }

    pub(super) fn mapped<'b>(
        host: Option<&'b str>,
        fields: impl Iterator<Item = (&'b str, &'b str)>,
    ) -> Option<Event<'b>> {
        let mut row = Event {
            host,
            ..Default::default()
        };
        for (key, value) in fields {
            if key == "referer" {
                row.referer = Some(value);
                continue;
            }
            if value.contains(char::is_control) {
                return None;
            }
            if matches!(key, "seconds" | "millis" | "micros") {
                row.unit = Some(key);
            }
            if key == "-" {
                continue;
            }
            if value == "-" || value.is_empty() {
                if matches!(key, "time" | "request" | "target") {
                    return None;
                }
                continue;
            }
            match key {
                "time" => {
                    let (stamp, zone) = if value.contains('/') {
                        (
                            Timestamp::strptime("%d/%b/%Y:%T %z", value).ok()?,
                            value.rsplit_once(' ')?.1,
                        )
                    } else {
                        // Only an offset may cross the redaction boundary.
                        if value.contains('[') {
                            return None;
                        }
                        let i = value.rfind(['+', '-', 'Z', 'z'])?;
                        if i < 10 {
                            return None;
                        }
                        (value.parse::<Timestamp>().ok()?, &value[i..])
                    };
                    row.time = stamp.as_microsecond();
                    row.zone = zone;
                }
                "forwarded" => row.forwarded = Some(value),
                "ip" => row.ip = Some(value.parse().ok()?),
                "host" => row.host = Some(value).filter(|v| valid_host(v)),
                "request" | "target" => {
                    let target = if key == "request" {
                        value.split_ascii_whitespace().nth(1)?
                    } else {
                        value
                    };
                    let target = target.split('#').next()?;
                    row.query = target.split_once('?').map(|(_, q)| q);
                    let mut path = target.split('?').next()?;
                    if let Some((scheme, authority)) = path.split_once("://")
                        && matches!(scheme, "http" | "https")
                    {
                        let at = authority.find('/').unwrap_or(authority.len());
                        row.host = Some(&authority[..at]).filter(|v| valid_host(v));
                        path = authority.get(at..).filter(|s| !s.is_empty()).unwrap_or("/");
                    }
                    if !(path.starts_with('/') || path == "*") || path.len() > 8192 {
                        return None;
                    }
                    row.target = path;
                }
                "location" => {
                    let path = value.split(['?', '#']).next()?;
                    if !path.is_empty()
                        && path.len() <= 8192
                        && !path.contains(['@', '\\'])
                        && !path.contains(char::is_control)
                        && url::Url::parse("https://example.invalid/")
                            .ok()?
                            .join(path)
                            .is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
                    {
                        row.location = Some(path);
                    }
                }
                "status" | "upstream" if value == "000" => {}
                "status" | "upstream" => {
                    let code = value.parse().ok()?;
                    if value.len() != 3 || !(100..=599).contains(&code) {
                        return None;
                    }
                    if key == "upstream" {
                        row.upstream = Some(code);
                    } else {
                        row.status = Some(code);
                    }
                }
                "agent" => row.agent = Some(value),
                "bytes" | "micros" => {
                    let v = value.parse::<i64>().ok()?;
                    if v < 0 {
                        return None;
                    }
                    if key == "bytes" {
                        row.bytes = Some(v)
                    } else {
                        row.micros = Some(v)
                    }
                }
                "seconds" | "millis" => {
                    let v = value.parse::<f64>().ok()?
                        * if key == "seconds" { 1_000_000. } else { 1_000. };
                    if !(0.0..i64::MAX as f64).contains(&v) {
                        return None;
                    }
                    row.micros = Some(v.round() as i64);
                }
                _ => return None,
            }
        }
        Some(row)
    }
}

fn valid_host(host: &str) -> bool {
    (1..=255).contains(&host.len())
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_:[]".contains(&c))
}

// Retain escaped bytes literally. Quotes and brackets each group a single field.
fn token(s: &str) -> Option<(&str, &str)> {
    let end = match s.as_bytes()[0] {
        b'"' => b'"',
        b'[' => b']',
        _ => return Some(s.split_at(s.find(char::is_whitespace).unwrap_or(s.len()))),
    };
    let mut escaped = false;
    for (i, b) in s.bytes().enumerate().skip(1) {
        if !escaped && b == end {
            let rest = &s[i + 1..];
            return (rest.is_empty() || rest.starts_with(char::is_whitespace))
                .then_some((&s[1..i], rest));
        }
        escaped = !escaped && b == b'\\';
    }
    None
}

// Called only for a trusted socket peer. Walk the proxy chain from the right
// and stop at the first untrusted hop, ignoring any client-supplied prefix.
pub(super) fn forwarded_client(value: Option<&str>, trusted: &[ipnet::IpNet]) -> Option<IpAddr> {
    for hop in value?.rsplit(',').take(32) {
        let ip = hop.trim().parse::<IpAddr>().ok()?.to_canonical();
        if !trusted.iter().any(|net| net.contains(&ip)) {
            return Some(ip);
        }
    }
    None
}
