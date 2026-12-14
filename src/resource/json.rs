//! Admission for the parts of an archived record which consumers must own.
//! The fixed allowance covers a small working buffer. Only larger records
//! grow a lease, reused across a sequential scan.
use super::{MemoryBudget, Reservation};
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::io::{self, BufReader, Read};

const BLOCK: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct Record {
    budget: Option<MemoryBudget>,
    used: usize,
    peak: usize,
    lease: Option<Reservation>,
}
impl Record {
    pub(crate) fn for_run(budget: &MemoryBudget) -> Self {
        Self {
            budget: Some(budget.clone()),
            ..Self::default()
        }
    }

    pub(crate) fn reset(&mut self) {
        self.used = 0;
    }
    pub(crate) fn charge(&mut self, bytes: usize) -> io::Result<()> {
        self.used = self.used.checked_add(bytes).ok_or_else(overflow)?;
        if self.used > self.peak.max(BLOCK) {
            let more = (self.used - self.peak).max(BLOCK);
            if let Some(lease) = &mut self.lease {
                lease
                    .grow("JSON evidence", more)
                    .map_err(io::Error::other)?;
            } else {
                self.lease = Some(
                    self.budget
                        .get_or_insert_with(MemoryBudget::reader)
                        .acquire("JSON evidence", more)
                        .map_err(io::Error::other)?,
                );
            }
            self.peak = self.peak.checked_add(more).ok_or_else(overflow)?;
        }
        Ok(())
    }
    pub(crate) fn next<'de, S: SeqAccess<'de>>(
        &mut self,
        input: &mut S,
    ) -> Result<Option<Value>, S::Error> {
        self.reset();
        input.next_element_seed(self)
    }
    pub(crate) fn key<E: Error>(&mut self, key: &str) -> Result<(), E> {
        self.text(key)?;
        self.charge(192).map_err(E::custom)
    }
    fn text<E: Error>(&mut self, text: &str) -> Result<(), E> {
        self.charge(
            text.len()
                .checked_mul(6)
                .ok_or_else(|| E::custom(overflow()))?,
        )
        .map_err(E::custom)
    }
}
fn overflow() -> io::Error {
    io::Error::other("resource-exhausted: evidence size overflow")
}

impl<'de> DeserializeSeed<'de> for &mut Record {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        self.charge(192).map_err(D::Error::custom)?;
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for &mut Record {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E: Error>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E: Error>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_str<E: Error>(self, v: &str) -> Result<Value, E> {
        self.text(v)?;
        Ok(v.into())
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Value, S::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(&mut *self)? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut values = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            self.key(&key)?;
            values.insert(key, map.next_value_seed(&mut *self)?);
        }
        Ok(Value::Object(values))
    }
}

// serde_json grows its string scratch space before calling visit_str. Check
// the longest encoded token before each buffer becomes visible to the parser.
// Serde itself still validates the grammar, escapes, numbers and nesting.
pub(crate) fn input(reader: impl Read) -> impl Read {
    checked_input(reader, Record::default())
}
pub(crate) fn checked_input(reader: impl Read, bytes: Record) -> impl Read {
    struct Tokens<R> {
        reader: R,
        bytes: Record,
        quoted: bool,
        escaped: bool,
    }
    impl<R: Read> Read for Tokens<R> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = self.reader.read(out)?;
            for &b in &out[..n] {
                if self.quoted {
                    self.bytes.charge(6)?;
                    if self.escaped {
                        self.escaped = false
                    } else if b == b'\\' {
                        self.escaped = true
                    } else if b == b'"' {
                        self.quoted = false;
                        self.bytes.reset();
                    }
                } else if b == b'"' {
                    self.quoted = true;
                    self.bytes.reset();
                } else if b.is_ascii_whitespace()
                    || matches!(b, b'[' | b']' | b':' | b',' | b'{' | b'}')
                {
                    self.bytes.reset();
                } else {
                    self.bytes.charge(6)?;
                }
            }
            Ok(n)
        }
    }
    BufReader::with_capacity(
        BLOCK,
        Tokens {
            reader,
            bytes,
            quoted: false,
            escaped: false,
        },
    )
}
