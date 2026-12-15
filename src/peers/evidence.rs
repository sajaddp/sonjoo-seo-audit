//! An ordered sequence of labels or hreflang conflicts. A label can itself
//! contain one fragment per page. Keep both dimensions out of cached findings.
use super::{Lists, Peers};
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use serde::{
    Serialize, Serializer,
    ser::{Error as _, SerializeSeq},
};
use serde_json::{Value, json};
use std::{cell::RefCell, fmt};

const INLINE: usize = 8192;

pub(crate) struct Evidence<'a> {
    peers: Option<&'a Peers>,
    parts: Vec<(usize, String)>,
    size: usize,
    group: Option<i64>,
    count: usize,
    stored: usize,
    objects: bool,
}

impl<'a> Evidence<'a> {
    pub(crate) fn new(ctx: &'a crate::context::Context) -> Self {
        Self {
            peers: ctx.peers.as_deref(),
            parts: Vec::new(),
            size: 0,
            group: None,
            count: 0,
            stored: 0,
            objects: false,
        }
    }
    pub(crate) fn push(&mut self, text: &str) -> Result<()> {
        self.count += 1;
        self.extend(text)
    }
    pub(crate) fn object(&mut self, value: &Value) -> Result<()> {
        self.objects = true;
        self.push(&serde_json::to_string(value)?)
    }
    pub(crate) fn extend(&mut self, text: &str) -> Result<()> {
        self.size = self.size.saturating_add(text.len()).saturating_add(32);
        if let Some(peers) = self.peers.filter(|_| self.size > INLINE) {
            let db = peers
                .db
                .lock()
                .map_err(|_| anyhow::anyhow!("Peer index lock failed"))?;
            let group = match self.group {
                Some(g) => g,
                None => {
                    let g: i64 =
                        db.query_row("SELECT COALESCE(max(g),0)+1 FROM global_parts", [], |row| {
                            row.get(0)
                        })?;
                    self.group = Some(g);
                    g
                }
            };
            let mut add = db.prepare_cached("INSERT INTO global_parts VALUES(?1,?2,?3,?4)")?;
            for (item, part) in self.parts.drain(..) {
                add.execute(params![group, self.stored, item, part])?;
                self.stored += 1;
            }
            add.execute(params![group, self.stored, self.count, text])?;
            self.stored += 1;
        } else {
            self.parts.push((self.count, text.to_owned()));
        }
        Ok(())
    }
    pub(crate) fn finish(self, rule: &'static str, prefix: &str, take: usize) -> Result<Labels> {
        let take = take.min(self.count);
        let mut message = prefix.to_string();
        let data = if let Some(group) = self.group {
            let reference = json!({"_sonjooList":"global","group":group,"count":self.count,"parts":self.stored,"objects":self.objects,"prefix":prefix,"take":take});
            // Compact consumers get a bounded preview. The full message is
            // reconstructed from the same ordered pieces as the evidence.
            if take > 0 {
                let peers = self.peers.context("Missing global evidence index")?;
                peers
                    .messages
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Message index lock failed"))?
                    .insert(rule, reference.clone());
                message.clear();
                visit(
                    &reference,
                    Lists::Live(peers),
                    take,
                    |_, s| {
                        if message.len() + s.len() <= INLINE {
                            message.push_str(s);
                            Ok(true)
                        } else {
                            message.push_str(
                                &s[..s.floor_char_boundary(INLINE.saturating_sub(message.len()))],
                            );
                            message.push('…');
                            Ok(false)
                        }
                    },
                    true,
                )?;
            }
            reference
        } else {
            let mut values = Vec::new();
            for (item, text) in self.parts {
                if item <= take {
                    if item > 1 && item > values.len() {
                        message.push_str("; ");
                    }
                    message.push_str(&text);
                }
                if self.objects {
                    values.push(serde_json::from_str(&text)?);
                } else if item > values.len() {
                    values.push(Value::String(text));
                } else if let Some(Value::String(s)) = values.last_mut() {
                    s.push_str(&text);
                }
            }
            Value::Array(values)
        };
        Ok(Labels {
            count: self.count,
            message,
            data,
        })
    }
}

#[derive(Default)]
pub(crate) struct Labels {
    pub(crate) count: usize,
    pub(crate) message: String,
    pub(crate) data: Value,
}

pub(crate) fn message(details: &Value) -> Option<&Value> {
    ["conflicts", "drifts", "splits", "issues"]
        .iter()
        .map(|field| &details[*field])
        .find(|list| {
            list.get("_sonjooList").is_some_and(|v| v == "global")
                && list["take"].as_u64().unwrap_or(0) > 0
        })
}

/// Validate both the list indexes and the fragment indexes as consumers
/// advance. Each call holds only the current fragment and one lookahead.
type Parts<'a> = std::iter::Peekable<&'a mut dyn Iterator<Item = Result<(usize, String)>>>;
fn scan<T>(
    list: &Value,
    source: Lists<'_>,
    read: impl FnOnce(&mut Parts<'_>) -> Result<T>,
) -> Result<T> {
    let count = number(list, "count")?;
    let parts = number(list, "parts")?;
    let key = super::cohort(list)?;
    let guard;
    let mut stmt;
    let mut rows = match source {
        Lists::Inline => anyhow::bail!("Missing global evidence"),
        Lists::Live(peers) => {
            guard = peers
                .db
                .lock()
                .map_err(|_| anyhow::anyhow!("Peer index lock failed"))?;
            stmt = guard.prepare_cached(
                "SELECT ordinal,item,data FROM global_parts WHERE g=?1 ORDER BY ordinal",
            )?;
            stmt.query([list["group"].as_i64()])?
        }
        Lists::Saved(db, id) => {
            stmt=db.prepare_cached("SELECT ordinal,CAST(identity AS INTEGER),url FROM audit_url_evidence WHERE audit_id=?1 AND cohort=?2 ORDER BY ordinal")?;
            stmt.query(params![id, key])?
        }
    };
    let mut item = 0;
    let mut ord = 0;
    let mut iter = std::iter::from_fn(|| {
        let row = match rows.next() {
            Ok(Some(row)) => row,
            Ok(None) if item == count && ord == parts => return None,
            Ok(None) => return Some(Err(anyhow::anyhow!("Incomplete global evidence"))),
            Err(err) => return Some(Err(err.into())),
        };
        Some((|| {
            let next: usize = row.get(1)?;
            ensure!(
                row.get::<_, usize>(0)? == ord
                    && next > 0
                    && next <= count
                    && (next == item || next == item + 1),
                "Invalid global evidence order"
            );
            ord += 1;
            item = next;
            Ok((next, row.get::<_, String>(2)?))
        })())
    });
    read(&mut (&mut iter as &mut dyn Iterator<Item = _>).peekable())
}

fn visit(
    list: &Value,
    source: Lists<'_>,
    limit: usize,
    mut emit: impl FnMut(usize, &str) -> Result<bool>,
    joined: bool,
) -> Result<()> {
    scan(list, source, |parts| {
        if joined
            && !emit(
                1,
                list["prefix"].as_str().context("Missing message prefix")?,
            )?
        {
            return Ok(());
        }
        let mut item = 0;
        for pair in parts {
            let (next, text) = pair?;
            if next > limit {
                break;
            }
            if joined && item != 0 && item != next && !emit(next, "; ")? {
                break;
            }
            if !emit(next, &text)? {
                break;
            }
            item = next;
        }
        Ok(())
    })
}
fn number(list: &Value, field: &str) -> Result<usize> {
    Ok(usize::try_from(
        list[field]
            .as_u64()
            .context("Missing global evidence size")?,
    )?)
}

pub(super) fn preview(list: &Value, source: Lists<'_>, limit: u64) -> Result<Value> {
    let mut result = Vec::new();
    let mut remaining = 65536usize;
    visit(
        list,
        source,
        limit as usize,
        |index, text| {
            if text.len() > remaining {
                if list["objects"] == false {
                    let piece = &text[..text.floor_char_boundary(remaining)];
                    if index > result.len() {
                        result.push(Value::String(piece.into()));
                    } else if let Some(Value::String(label)) = result.last_mut() {
                        label.push_str(piece);
                    }
                }
                return Ok(false);
            }
            remaining -= text.len();
            if list["objects"] == true {
                result.push(serde_json::from_str(text)?);
            } else if index > result.len() {
                result.push(Value::String(text.into()));
            } else if let Some(Value::String(label)) = result.last_mut() {
                label.push_str(text);
            }
            Ok(true)
        },
        false,
    )?;
    Ok(Value::Array(result))
}

// serde_json streams Display fragments through its string escaper. A
// database error must be returned through Serialize, never as fmt::Error
// (which serde_json reserves for failures of its own output writer).
struct Stream<F>(RefCell<F>, RefCell<Option<anyhow::Error>>);
impl<F: FnMut(&mut fmt::Formatter<'_>) -> Result<()>> fmt::Display for Stream<F> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Err(error) = (self.0.borrow_mut())(out) {
            if error.is::<fmt::Error>() {
                return Err(fmt::Error);
            }
            *self.1.borrow_mut() = Some(error);
        }
        Ok(())
    }
}
impl<F: FnMut(&mut fmt::Formatter<'_>) -> Result<()>> Serialize for Stream<F> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let v = s.collect_str(self)?;
        if let Some(error) = self.1.take() {
            return Err(S::Error::custom(error));
        }
        Ok(v)
    }
}
fn stream(f: impl FnMut(&mut fmt::Formatter<'_>) -> Result<()>) -> impl Serialize {
    Stream(RefCell::new(f), RefCell::new(None))
}
pub(crate) struct Message<'a>(pub(crate) &'a Value, pub(crate) Lists<'a>);
impl Message<'_> {
    pub(crate) fn write(&self, mut emit: impl FnMut(&str) -> Result<()>) -> Result<()> {
        visit(
            self.0,
            self.1,
            number(self.0, "take")?,
            |_, chunk| {
                emit(chunk)?;
                Ok(true)
            },
            true,
        )
    }
}
impl Serialize for Message<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        stream(|f| self.write(|text| Ok(f.write_str(text)?))).serialize(s)
    }
}

pub(super) fn serialize<S: Serializer>(
    list: &Value,
    source: Lists<'_>,
    s: S,
) -> Result<S::Ok, S::Error> {
    let mut seq = s.serialize_seq(None)?;
    scan(list, source, |parts| {
        let mut index = 0;
        while let Some(piece) = parts.next() {
            let (item, text) = piece?;
            index += 1;
            ensure!(item == index, "Invalid evidence item index");
            if list["objects"] == true {
                let value: Value = serde_json::from_str(&text)?;
                seq.serialize_element(&value)
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            } else {
                let label = stream(|f| {
                    f.write_str(&text)?;
                    while matches!(parts.peek(),Some(Ok((n,_))) if *n==item) {
                        f.write_str(&parts.next().unwrap()?.1)?;
                    }
                    Ok(())
                });
                seq.serialize_element(&label)
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            }
        }
        Ok(())
    })
    .map_err(S::Error::custom)?;
    seq.end()
}

/// Live JSON includes the same full message in the summary as an export
/// rebuilt from saved findings. Compact readers keep the bounded preview.
pub(crate) struct Summary<'a>(pub(crate) &'a Value, pub(crate) Option<&'a Peers>);
impl Serialize for Summary<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let Some(peers) = self.1 else {
            return self.0.serialize(s);
        };
        match self.0 {
            Value::Object(fields) => {
                let message = if let Some(rule) = self.0["ruleId"].as_str() {
                    peers
                        .messages
                        .lock()
                        .map_err(|_| S::Error::custom("Message index lock failed"))?
                        .get(rule)
                        .cloned()
                } else {
                    None
                };
                let mut map = s.serialize_map(Some(fields.len()))?;
                for (key, value) in fields {
                    if let Some(list) = message
                        .as_ref()
                        .filter(|_| matches!(key.as_str(), "message" | "evidence"))
                    {
                        map.serialize_entry(key, &Message(list, Lists::Live(peers)))?;
                    } else {
                        map.serialize_entry(key, &Summary(value, self.1))?;
                    }
                }
                map.end()
            }
            Value::Array(values) => {
                let mut seq = s.serialize_seq(Some(values.len()))?;
                for value in values {
                    seq.serialize_element(&Summary(value, self.1))?;
                }
                seq.end()
            }
            value => value.serialize(s),
        }
    }
}
