//! Bounded native JSON-LD parsing with the pinned JSON.parse grammar diagnostics.
use serde::Deserialize;
use serde_json::Value;
pub const SAFETY_PREFIX: &str = "JSON-LD could not be verified: ";
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{b}' | '\u{c}' | ' ' | '\u{a0}' | '\u{feff}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\n'
                | '\r'
                | '\u{2028}'
                | '\u{2029}'
    )
}
pub fn parse(raw: &str) -> Result<Value, String> {
    let text = raw.trim_matches(is_js_whitespace);
    if text.is_empty() {
        return Err("Empty JSON-LD script".into());
    }
    let mut grammar = Grammar {
        units: text.encode_utf16().collect(),
        position: 0,
    };
    grammar.document()?;
    let mut decoder = serde_json::Deserializer::from_str(text);
    decoder.disable_recursion_limit();
    Value::deserialize(&mut decoder)
        .map(normalize_numbers)
        .map_err(|e| format!("{SAFETY_PREFIX}the value cannot be represented as native JSON ({e})"))
}
struct Grammar {
    units: Vec<u16>,
    position: usize,
}
impl Grammar {
    fn current(&self) -> Option<u16> {
        self.units.get(self.position).copied()
    }
    fn ws(&mut self) {
        while self
            .current()
            .is_some_and(|u| matches!(u, 9 | 10 | 13 | 32))
        {
            self.position += 1;
        }
    }
    fn document(&mut self) -> Result<(), String> {
        self.ws();
        self.value(0)?;
        self.ws();
        if self.position < self.units.len() {
            Err(self.at("Unexpected non-whitespace character after JSON"))
        } else {
            Ok(())
        }
    }
    fn at(&self, message: &str) -> String {
        let (mut line, mut column, mut i) = (1, 1, 0);
        while i < self.position.min(self.units.len()) {
            match self.units[i] {
                13 => {
                    line += 1;
                    column = 1;
                    if i + 1 < self.position && self.units[i + 1] == 10 {
                        i += 1;
                    }
                }
                10 => {
                    line += 1;
                    column = 1;
                }
                _ => column += 1,
            }
            i += 1;
        }
        format!(
            "{message}{} at position {} (line {line} column {column})",
            if message.ends_with("JSON") {
                ""
            } else {
                " in JSON"
            },
            self.position
        )
    }
    fn unexpected(&self) -> String {
        if self.position >= self.units.len() {
            return "Unexpected end of JSON input".into();
        }
        let text = String::from_utf16_lossy(&self.units);
        if ["undefined", "NaN", "Infinity", "[object Object]"].contains(&text.as_str()) {
            return format!("\"{text}\" is not valid JSON");
        }
        let character = String::from_utf16_lossy(&self.units[self.position..self.position + 1]);
        let excerpt = if self.units.len() <= 20 {
            format!("\"{text}\"")
        } else {
            let start = self.position.saturating_sub(10);
            let end = (self.position + 10).min(self.units.len());
            format!(
                "{}\"{}\"{}",
                if start > 0 { "..." } else { "" },
                String::from_utf16_lossy(&self.units[start..end]),
                if end < self.units.len() { "..." } else { "" }
            )
        };
        format!("Unexpected token '{character}', {excerpt} is not valid JSON")
    }
    fn value(&mut self, depth: usize) -> Result<(), String> {
        if depth > 256 {
            return Err(format!(
                "{SAFETY_PREFIX}nesting exceeds the 256-level safety limit"
            ));
        }
        match self.current() {
            Some(123) => self.object(depth + 1),
            Some(91) => self.array(depth + 1),
            Some(34) => self.string(),
            Some(45 | 48..=57) => self.number(),
            Some(116) => self.literal("true"),
            Some(102) => self.literal("false"),
            Some(110) => self.literal("null"),
            _ => Err(self.unexpected()),
        }
    }
    fn object(&mut self, depth: usize) -> Result<(), String> {
        self.position += 1;
        self.ws();
        if self.current() == Some(125) {
            self.position += 1;
            return Ok(());
        }
        if self.current() != Some(34) {
            return Err(self.at("Expected property name or '}'"));
        }
        loop {
            self.string()?;
            self.ws();
            if self.current() != Some(58) {
                return Err(self.at("Expected ':' after property name"));
            }
            self.position += 1;
            self.ws();
            self.value(depth)?;
            self.ws();
            match self.current() {
                Some(125) => {
                    self.position += 1;
                    return Ok(());
                }
                Some(44) => {
                    self.position += 1;
                    self.ws();
                    if self.current() != Some(34) {
                        return Err(self.at("Expected double-quoted property name"));
                    }
                }
                _ => return Err(self.at("Expected ',' or '}' after property value")),
            }
        }
    }
    fn array(&mut self, depth: usize) -> Result<(), String> {
        self.position += 1;
        self.ws();
        if self.current() == Some(93) {
            self.position += 1;
            return Ok(());
        }
        loop {
            self.value(depth)?;
            self.ws();
            match self.current() {
                Some(93) => {
                    self.position += 1;
                    return Ok(());
                }
                Some(44) => {
                    self.position += 1;
                    self.ws();
                }
                _ => return Err(self.at("Expected ',' or ']' after array element")),
            }
        }
    }
    fn literal(&mut self, literal: &str) -> Result<(), String> {
        for u in literal.encode_utf16() {
            if self.current() != Some(u) {
                return Err(self.unexpected());
            }
            self.position += 1;
        }
        Ok(())
    }
    fn string(&mut self) -> Result<(), String> {
        self.position += 1;
        while let Some(u) = self.current() {
            match u {
                34 => {
                    self.position += 1;
                    return Ok(());
                }
                0..=31 => return Err(self.at("Bad control character in string literal")),
                92 => {
                    self.position += 1;
                    match self.current() {
                        Some(34 | 92 | 47 | 98 | 102 | 110 | 114 | 116) => self.position += 1,
                        Some(117) => {
                            self.position += 1;
                            for _ in 0..4 {
                                if !self
                                    .current()
                                    .is_some_and(|u| matches!(u,48..=57|65..=70|97..=102))
                                {
                                    return Err(self.at("Bad Unicode escape"));
                                }
                                self.position += 1;
                            }
                        }
                        None => break,
                        _ => return Err(self.at("Bad escaped character")),
                    }
                }
                _ => self.position += 1,
            }
        }
        Err(self.at("Unterminated string"))
    }
    fn number(&mut self) -> Result<(), String> {
        if self.current() == Some(45) {
            self.position += 1;
            if !self.current().is_some_and(|u| matches!(u, 48..=57)) {
                return Err(self.at("No number after minus sign"));
            }
        }
        if self.current() == Some(48) {
            self.position += 1;
            if self.current().is_some_and(|u| matches!(u, 48..=57)) {
                return Err(self.at("Unexpected number"));
            }
        } else {
            while self.current().is_some_and(|u| matches!(u, 48..=57)) {
                self.position += 1;
            }
        }
        if self.current() == Some(46) {
            self.position += 1;
            if !self.current().is_some_and(|u| matches!(u, 48..=57)) {
                return Err(self.at("Unterminated fractional number"));
            }
            while self.current().is_some_and(|u| matches!(u, 48..=57)) {
                self.position += 1;
            }
        }
        if self.current().is_some_and(|u| matches!(u, 69 | 101)) {
            self.position += 1;
            if self.current().is_some_and(|u| matches!(u, 43 | 45)) {
                self.position += 1;
            }
            if !self.current().is_some_and(|u| matches!(u, 48..=57)) {
                return Err(self.at("Exponent part is missing a number"));
            }
            while self.current().is_some_and(|u| matches!(u, 48..=57)) {
                self.position += 1;
            }
        }
        Ok(())
    }
}
pub fn javascript_number(number: f64) -> String {
    if number == 0. {
        return "0".into();
    }
    if number.abs() >= 1e21 || number.abs() < 1e-6 {
        let text = format!("{number:e}");
        if let Some((mantissa, exponent)) = text.split_once('e') {
            return format!(
                "{mantissa}e{}{exponent}",
                if exponent.starts_with('-') { "" } else { "+" }
            );
        }
        text
    } else {
        number.to_string()
    }
}
fn normalize_numbers(value: Value) -> Value {
    match value {
        Value::Number(number) => serde_json::from_str(&javascript_number(
            number.as_f64().expect("finite JSON number"),
        ))
        .expect("finite rounded JSON number"),
        Value::Array(values) => Value::Array(values.into_iter().map(normalize_numbers).collect()),
        Value::Object(values) => Value::Object(
            values
                .into_iter()
                .map(|(k, v)| (k, normalize_numbers(v)))
                .collect(),
        ),
        _ => value,
    }
}
