//! Normalize historical wrappers and repeated result keys without decoding
//! the population. As in serde_json::Value, the final occurrence wins.
use super::{download::defer_field, Deferred};
use anyhow::Result;
use serde::de::{DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};

pub(crate) fn archive(reader: impl Read) -> Result<BufReader<File>> {
    let mut parser = serde_json::Deserializer::from_reader(crate::resource::json::input(reader));
    let mut out = BufWriter::new(tempfile::tempfile()?);
    Object(&mut out, true).deserialize(&mut parser)?;
    parser.end()?;
    out.rewind()?;
    Ok(BufReader::new(out.into_inner()?))
}

struct Object<'a>(&'a mut dyn Write, bool);
struct Categories<'a>(&'a mut dyn Write);
impl<'de> DeserializeSeed<'de> for Object<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for Object<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an audit or category")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        let mut file = Deferred::new().map_err(M::Error::custom)?;
        let mut fields = serde_json::Map::new();
        let mut record = crate::resource::json::Record::default();
        while let Some(key) = map.next_key::<String>()? {
            record.key(&key)?;
            let range = if self.1 && key == "categoryResults" {
                file.capture(|out| {
                    map.next_value_seed(Categories(out))
                        .map_err(|e| anyhow::anyhow!(e.to_string()))
                })
                .map_err(M::Error::custom)?
            } else if self.1 && key == "result" {
                file.capture(|out| {
                    map.next_value_seed(Object(out, true))
                        .map_err(|e| anyhow::anyhow!(e.to_string()))
                })
                .map_err(M::Error::custom)?
            } else {
                defer_field(&mut file, &mut map)?
            };
            fields.insert(key, range);
        }
        let out = self.0;
        if self.1 {
            if let Some(result) = fields.get("result") {
                if fields.contains_key("categoryResults") {
                    return Err(M::Error::custom("Ambiguous report envelope"));
                }
                return file.copy(result, out).map_err(M::Error::custom);
            }
        }
        out.write_all(b"{").map_err(M::Error::custom)?;
        for (i, (key, value)) in fields.iter().enumerate() {
            if i > 0 {
                out.write_all(b",").map_err(M::Error::custom)?;
            }
            serde_json::to_writer(&mut *out, key).map_err(M::Error::custom)?;
            out.write_all(b":").map_err(M::Error::custom)?;
            file.copy(value, out).map_err(M::Error::custom)?;
        }
        out.write_all(b"}").map_err(M::Error::custom)
    }
}
impl<'de> DeserializeSeed<'de> for Categories<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for Categories<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("audit categories")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<(), S::Error> {
        let out = self.0;
        out.write_all(b"[").map_err(S::Error::custom)?;
        let mut first = true;
        loop {
            let mut category = BufWriter::new(tempfile::tempfile().map_err(S::Error::custom)?);
            if seq
                .next_element_seed(Object(&mut category, false))?
                .is_none()
            {
                break;
            }
            if !first {
                out.write_all(b",").map_err(S::Error::custom)?;
            }
            category.rewind().map_err(S::Error::custom)?;
            std::io::copy(category.get_mut(), out).map_err(S::Error::custom)?;
            first = false;
        }
        out.write_all(b"]").map_err(S::Error::custom)
    }
}
