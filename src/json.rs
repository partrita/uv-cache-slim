//! Minimal JSON value model, strict parser and Python-compatible serializer.
//!
//! Written in pure Rust with no external crates: the crate intentionally avoids
//! `serde`/`serde_json` so it builds with no C toolchain and links statically.
//!
//! Behaviour mirrors Python's `json.loads` / `json.dumps(..., ensure_ascii=False)`:
//! objects keep insertion order (duplicate keys: last value wins, first position
//! kept), integers and floats are distinguished, floats use Python `repr` style
//! (`5000.0`, `0.4`), and compact/pretty dumps use Python's default separators
//! (`", "` / `": "`, and a 2-space indent for the pretty form).

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    /// An integer that does not fit in `i64`, kept as canonical decimal digits (Python ints are unbounded).
    BigInt(String),
    Float(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }

    pub fn is_bool(&self) -> bool {
        matches!(self, JsonValue::Bool(_))
    }

    pub fn is_object(&self) -> bool {
        matches!(self, JsonValue::Object(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, JsonValue::Array(_))
    }

    pub fn as_array(&self) -> Option<&Vec<JsonValue>> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<JsonValue>> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Vec<(String, JsonValue)>> {
        match self {
            JsonValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Vec<(String, JsonValue)>> {
        match self {
            JsonValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut JsonValue> {
        match self {
            JsonValue::Object(entries) => {
                entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }
}

/// Python `dict[key] = value`: an existing key keeps its position, a new key is appended.
pub fn obj_set(obj: &mut Vec<(String, JsonValue)>, key: &str, value: JsonValue) {
    if let Some(slot) = obj.iter_mut().find(|(k, _)| k == key) {
        slot.1 = value;
    } else {
        obj.push((key.to_string(), value));
    }
}

/// Python `dict.pop(key, None)`: remove the key, keeping the order of the rest.
pub fn obj_remove(obj: &mut Vec<(String, JsonValue)>, key: &str) -> Option<JsonValue> {
    let pos = obj.iter().position(|(k, _)| k == key)?;
    Some(obj.remove(pos).1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub msg: String,
    pub pos: usize,
    pub line: usize,
    pub col: usize,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: line {} column {} (char {})",
            self.msg, self.line, self.col, self.pos
        )
    }
}

impl std::error::Error for JsonError {}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Parser {
            text,
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    /// Python `JSONDecodeError` position conventions: `pos` is a character offset,
    /// `line` is 1-based, `col` is the 1-based character column within that line.
    fn err_at(&self, msg: &str, byte_pos: usize) -> JsonError {
        let clamped = byte_pos.min(self.bytes.len());
        let mut boundary = clamped;
        while boundary > 0 && !self.text.is_char_boundary(boundary) {
            boundary -= 1;
        }
        let prefix = &self.text[..boundary];
        let pos = prefix.chars().count();
        let mut line = 1usize;
        let mut col = 1usize;
        for ch in prefix.chars() {
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        JsonError {
            msg: msg.to_string(),
            pos,
            line,
            col,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        if depth > 512 {
            return Err(self.err_at("Maximum recursion depth exceeded", self.pos));
        }
        self.skip_ws();
        let Some(&b) = self.bytes.get(self.pos) else {
            return Err(self.err_at("Expecting value", self.pos));
        };
        match b {
            b'{' => self.parse_object(depth),
            b'[' => self.parse_array(depth),
            b'"' => Ok(JsonValue::Str(self.parse_string()?)),
            b't' => self.parse_literal("true", JsonValue::Bool(true)),
            b'f' => self.parse_literal("false", JsonValue::Bool(false)),
            b'n' => self.parse_literal("null", JsonValue::Null),
            b'N' => self.parse_literal("NaN", JsonValue::Float(f64::NAN)),
            b'I' => self.parse_literal("Infinity", JsonValue::Float(f64::INFINITY)),
            b'-' => {
                if self.bytes[self.pos..].starts_with(b"-Infinity") {
                    self.pos += 9;
                    Ok(JsonValue::Float(f64::NEG_INFINITY))
                } else {
                    self.parse_number()
                }
            }
            b'0'..=b'9' => self.parse_number(),
            _ => Err(self.err_at("Expecting value", self.pos)),
        }
    }

    fn parse_literal(&mut self, word: &str, value: JsonValue) -> Result<JsonValue, JsonError> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.err_at("Expecting value", self.pos))
        }
    }

    fn parse_number(&mut self) -> Result<JsonValue, JsonError> {
        let start = self.pos;
        let neg = if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
            true
        } else {
            false
        };
        let mut int_val: i64 = 0;
        let mut overflow = false;
        match self.bytes.get(self.pos) {
            Some(&b'0') => {
                self.pos += 1;
            }
            Some(&b) if (b'1'..=b'9').contains(&b) => {
                while let Some(&d) = self.bytes.get(self.pos) {
                    if !d.is_ascii_digit() {
                        break;
                    }
                    let dv = (d - b'0') as i64;
                    match int_val.checked_mul(10).and_then(|v| v.checked_add(dv)) {
                        Some(v) => int_val = v,
                        None => overflow = true,
                    }
                    self.pos += 1;
                }
            }
            _ => return Err(self.err_at("Expecting value", self.pos)),
        }
        let mut is_float = false;
        if self.bytes.get(self.pos) == Some(&b'.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                return Err(self.err_at("Expecting value", self.pos));
            }
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e') | Some(b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            if !matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                return Err(self.err_at("Expecting value", self.pos));
            }
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if !is_float && !overflow {
            return Ok(JsonValue::Int(if neg { -int_val } else { int_val }));
        }
        if !is_float && overflow {
            let raw = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("0");
            let digits = raw.trim_start_matches('-').trim_start_matches('0');
            let digits = if digits.is_empty() { "0" } else { digits };
            let text = if neg && digits != "0" {
                format!("-{}", digits)
            } else {
                digits.to_string()
            };
            return Ok(JsonValue::BigInt(text));
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("0");
        match text.parse::<f64>() {
            Ok(v) => Ok(JsonValue::Float(v)),
            Err(_) => Err(self.err_at("Expecting value", start)),
        }
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        debug_assert_eq!(self.bytes.get(self.pos), Some(&b'"'));
        self.pos += 1;
        let mut out = String::new();
        let mut chunk_start = self.pos;
        loop {
            let Some(&b) = self.bytes.get(self.pos) else {
                return Err(self.err_at("Unterminated string starting at", start));
            };
            match b {
                b'"' => {
                    let chunk = &self.bytes[chunk_start..self.pos];
                    let text = std::str::from_utf8(chunk)
                        .map_err(|_| self.err_at("Invalid UTF-8", self.pos))?;
                    self.pos += 1;
                    if out.is_empty() {
                        return Ok(text.to_string());
                    }
                    out.push_str(text);
                    return Ok(out);
                }
                b'\\' => {
                    let chunk = &self.bytes[chunk_start..self.pos];
                    let text = std::str::from_utf8(chunk)
                        .map_err(|_| self.err_at("Invalid UTF-8", self.pos))?;
                    out.push_str(text);
                    self.pos += 1;
                    let Some(&esc) = self.bytes.get(self.pos) else {
                        return Err(self.err_at("Unterminated string starting at", start));
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cp = self.parse_hex4()?;
                            if (0xD800..0xDC00).contains(&cp) {
                                // High surrogate: must be followed by a low surrogate escape.
                                if self.bytes.get(self.pos) == Some(&b'\\')
                                    && self.bytes.get(self.pos + 1) == Some(&b'u')
                                {
                                    let save = self.pos;
                                    self.pos += 2;
                                    let low = self.parse_hex4()?;
                                    if (0xDC00..0xE000).contains(&low) {
                                        let combined =
                                            0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                                        out.push(char::from_u32(combined).unwrap_or('\u{FFFD}'));
                                    } else {
                                        self.pos = save;
                                        out.push('\u{FFFD}');
                                    }
                                } else {
                                    out.push('\u{FFFD}');
                                }
                            } else if (0xDC00..0xE000).contains(&cp) {
                                out.push('\u{FFFD}');
                            } else {
                                out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                            }
                        }
                        _ => return Err(self.err_at("Invalid \\escape", self.pos - 2)),
                    }
                    chunk_start = self.pos;
                }
                c if c < 0x20 => {
                    return Err(self.err_at("Invalid control character at", self.pos));
                }
                _ => {
                    self.pos += 1;
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u32, JsonError> {
        let start = self.pos;
        if self.pos + 4 > self.bytes.len() {
            return Err(self.err_at("Invalid \\uXXXX escape", start.saturating_sub(2)));
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| self.err_at("Invalid \\uXXXX escape", start))?;
        let value = u32::from_str_radix(hex, 16)
            .map_err(|_| self.err_at("Invalid \\uXXXX escape", start))?;
        self.pos += 4;
        Ok(value)
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let value = self.parse_value(depth + 1)?;
            items.push(value);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(self.err_at("Expecting ',' delimiter", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.pos += 1; // '{'
        let mut entries: Vec<(String, JsonValue)> = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.err_at(
                    "Expecting property name enclosed in double quotes",
                    self.pos,
                ));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(self.err_at("Expecting ':' delimiter", self.pos));
            }
            self.pos += 1;
            let value = self.parse_value(depth + 1)?;
            if let Some(slot) = entries.iter_mut().find(|(k, _)| *k == key) {
                slot.1 = value;
            } else {
                entries.push((key, value));
            }
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => return Err(self.err_at("Expecting ',' delimiter", self.pos)),
            }
        }
    }
}

/// Parse one JSON document (strict, like Python `json.loads`).
pub fn parse(text: &str) -> Result<JsonValue, JsonError> {
    let mut parser = Parser::new(text);
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(parser.err_at("Extra data", parser.pos));
    }
    Ok(value)
}

// --------------------------------------------------------------------------- output

/// Python `repr(float)` / `json.dumps` float formatting.
pub fn py_float_repr(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    let abs = value.abs();
    if abs != 0.0 && (abs < 1e-4 || abs >= 1e16) {
        // Python switches to scientific notation outside [1e-4, 1e16).
        let sci = format!("{:e}", value);
        if let Some((mant, exp)) = sci.split_once('e') {
            let exp_num: i32 = exp.parse().unwrap_or(0);
            let sign = if exp_num < 0 { '-' } else { '+' };
            return format!("{}e{}{:02}", mant, sign, exp_num.abs());
        }
        return sci;
    }
    let text = format!("{}", value);
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{}.0", text)
    }
}

/// Escape a string exactly like Python `json.dumps(..., ensure_ascii=False)`.
pub fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn write_scalar(value: &JsonValue, out: &mut String) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Int(v) => {
            use std::fmt::Write as _;
            let _ = write!(out, "{}", v);
        }
        JsonValue::BigInt(digits) => out.push_str(digits),
        JsonValue::Float(v) => out.push_str(&py_float_repr(*v)),
        JsonValue::Str(s) => {
            out.push('"');
            out.push_str(&json_escape(s));
            out.push('"');
        }
        JsonValue::Array(_) | JsonValue::Object(_) => {}
    }
}

fn dump_compact_into(value: &JsonValue, out: &mut String) {
    match value {
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                dump_compact_into(item, out);
            }
            out.push(']');
        }
        JsonValue::Object(entries) => {
            out.push('{');
            for (i, (key, val)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push('"');
                out.push_str(&json_escape(key));
                out.push_str("\": ");
                dump_compact_into(val, out);
            }
            out.push('}');
        }
        scalar => write_scalar(scalar, out),
    }
}

/// `json.dumps(value, ensure_ascii=False)` — insertion order, default separators.
pub fn dump_compact(value: &JsonValue) -> String {
    let mut out = String::new();
    dump_compact_into(value, &mut out);
    out
}

fn push_spaces(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

fn dump_pretty_into(value: &JsonValue, indent: usize, out: &mut String) {
    match value {
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            let inner = indent + 2;
            for (i, item) in items.iter().enumerate() {
                push_spaces(out, inner);
                dump_pretty_into(item, inner, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_spaces(out, indent);
            out.push(']');
        }
        JsonValue::Object(entries) => {
            if entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let inner = indent + 2;
            for (i, (key, val)) in entries.iter().enumerate() {
                push_spaces(out, inner);
                out.push('"');
                out.push_str(&json_escape(key));
                out.push_str("\": ");
                dump_pretty_into(val, inner, out);
                if i + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_spaces(out, indent);
            out.push('}');
        }
        scalar => write_scalar(scalar, out),
    }
}

/// `json.dumps(value, ensure_ascii=False, indent=2)` (insertion order preserved).
pub fn dump_pretty(value: &JsonValue) -> String {
    let mut out = String::new();
    dump_pretty_into(value, 0, &mut out);
    out
}

fn dump_tight_into(value: &JsonValue, out: &mut String) {
    match value {
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                dump_tight_into(item, out);
            }
            out.push(']');
        }
        JsonValue::Object(entries) => {
            out.push('{');
            for (i, (key, val)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&json_escape(key));
                out.push_str("\":");
                dump_tight_into(val, out);
            }
            out.push('}');
        }
        scalar => write_scalar(scalar, out),
    }
}

/// `json.dumps(value, ensure_ascii=False, separators=(",", ":"))`.
pub fn dump_tight(value: &JsonValue) -> String {
    let mut out = String::new();
    dump_tight_into(value, &mut out);
    out
}

fn dump_tight_sorted_into(value: &JsonValue, out: &mut String) {
    match value {
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                dump_tight_sorted_into(item, out);
            }
            out.push(']');
        }
        JsonValue::Object(entries) => {
            let mut sorted: Vec<&(String, JsonValue)> = entries.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (i, (key, val)) in sorted.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&json_escape(key));
                out.push_str("\":");
                dump_tight_sorted_into(val, out);
            }
            out.push('}');
        }
        scalar => write_scalar(scalar, out),
    }
}

/// `json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"))`.
pub fn dump_tight_sorted(value: &JsonValue) -> String {
    let mut out = String::new();
    dump_tight_sorted_into(value, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_and_nested() {
        let v = parse(r#"{"a": [1, 2.5, "x", true, null], "b": {"c": -3}}"#).unwrap();
        assert_eq!(
            v.get("a").unwrap(),
            &JsonValue::Array(vec![
                JsonValue::Int(1),
                JsonValue::Float(2.5),
                JsonValue::Str("x".to_string()),
                JsonValue::Bool(true),
                JsonValue::Null,
            ])
        );
        assert_eq!(v.get("b").unwrap().get("c"), Some(&JsonValue::Int(-3)));
    }

    #[test]
    fn duplicate_keys_last_wins_first_position_kept() {
        let v = parse(r#"{"a": 1, "b": 2, "a": 3}"#).unwrap();
        assert_eq!(
            v,
            JsonValue::Object(vec![
                ("a".to_string(), JsonValue::Int(3)),
                ("b".to_string(), JsonValue::Int(2)),
            ])
        );
    }

    #[test]
    fn parses_unicode_escapes_and_surrogates() {
        let v = parse(r#""\u00e9\ud83e\uddea""#).unwrap();
        assert_eq!(v, JsonValue::Str("é🧪".to_string()));
    }

    #[test]
    fn rejects_trailing_data_and_bad_json() {
        assert_eq!(
            parse("{").unwrap_err().msg,
            "Expecting property name enclosed in double quotes"
        );
        assert_eq!(
            parse("[1, 2]").unwrap(),
            JsonValue::Array(vec![JsonValue::Int(1), JsonValue::Int(2)])
        );
        assert_eq!(parse("{} x").unwrap_err().msg, "Extra data");
        assert_eq!(parse("not json").unwrap_err().msg, "Expecting value");
        let err = parse("{\"a\": 1,}").unwrap_err();
        assert_eq!(err.msg, "Expecting property name enclosed in double quotes");
        assert_eq!((err.line, err.col), (1, 9));
    }

    #[test]
    fn error_positions_match_python() {
        let e = parse("{nope\n").unwrap_err();
        assert_eq!(
            (e.msg.as_str(), e.line, e.col),
            ("Expecting property name enclosed in double quotes", 1, 2)
        );
        let e = parse("{\"broken\": \n").unwrap_err();
        assert_eq!((e.msg.as_str(), e.line, e.col), ("Expecting value", 2, 1));
        let e = parse("{\"a\": 1} extra\n").unwrap_err();
        assert_eq!((e.msg.as_str(), e.line, e.col), ("Extra data", 1, 10));
        let e = parse("{\"a\" 1}\n").unwrap_err();
        assert_eq!(
            (e.msg.as_str(), e.line, e.col),
            ("Expecting ':' delimiter", 1, 6)
        );
        let e = parse("\"abc").unwrap_err();
        assert_eq!(
            (e.msg.as_str(), e.line, e.col),
            ("Unterminated string starting at", 1, 1)
        );
    }

    #[test]
    fn float_and_int_are_distinguished() {
        assert_eq!(parse("5").unwrap(), JsonValue::Int(5));
        assert_eq!(parse("5.0").unwrap(), JsonValue::Float(5.0));
        assert_eq!(parse("1e3").unwrap(), JsonValue::Float(1000.0));
    }

    #[test]
    fn huge_integers_keep_full_precision() {
        let v = parse("12345678901234567890").unwrap();
        assert_eq!(v, JsonValue::BigInt("12345678901234567890".to_string()));
        assert_eq!(dump_compact(&v), "12345678901234567890");
        assert_eq!(parse("-0").unwrap(), JsonValue::Int(0));
    }

    #[test]
    fn python_float_repr_cases() {
        assert_eq!(py_float_repr(48.0), "48.0");
        assert_eq!(py_float_repr(2.4), "2.4");
        assert_eq!(py_float_repr(0.0), "0.0");
        assert_eq!(py_float_repr(0.0574), "0.0574");
        assert_eq!(py_float_repr(1e-5), "1e-05");
        assert_eq!(py_float_repr(1e16), "1e+16");
        assert_eq!(py_float_repr(1234567.0), "1234567.0");
        assert_eq!(py_float_repr(-11.0), "-11.0");
    }

    #[test]
    fn compact_dump_matches_python_json_dumps() {
        let v = parse(r#"{"z": 1, "a": {"y": [3, 2], "x": null}}"#).unwrap();
        assert_eq!(
            dump_compact(&v),
            r#"{"z": 1, "a": {"y": [3, 2], "x": null}}"#
        );
    }

    #[test]
    fn pretty_keeps_insertion_order() {
        let v = parse(r#"{"b": 1, "a": [1, 2]}"#).unwrap();
        assert_eq!(
            dump_pretty(&v),
            "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2\n  ]\n}"
        );
    }

    #[test]
    fn escapes_like_python() {
        assert_eq!(
            json_escape("a\"b\\c\n\t\u{0001}é"),
            "a\\\"b\\\\c\\n\\t\\u0001é"
        );
    }

    #[test]
    fn tight_and_sorted_dumps_match_python_separators() {
        let v = parse(r#"{"b": 1, "a": {"y": [3, 2], "x": null}}"#).unwrap();
        assert_eq!(dump_tight(&v), r#"{"b":1,"a":{"y":[3,2],"x":null}}"#);
        assert_eq!(dump_tight_sorted(&v), r#"{"a":{"x":null,"y":[3,2]},"b":1}"#);
    }

    #[test]
    fn obj_set_keeps_position_and_remove_preserves_order() {
        let mut obj = vec![
            ("a".to_string(), JsonValue::Int(1)),
            ("b".to_string(), JsonValue::Int(2)),
            ("c".to_string(), JsonValue::Int(3)),
        ];
        obj_set(&mut obj, "b", JsonValue::Int(20));
        obj_set(&mut obj, "d", JsonValue::Int(4));
        assert_eq!(
            obj,
            vec![
                ("a".to_string(), JsonValue::Int(1)),
                ("b".to_string(), JsonValue::Int(20)),
                ("c".to_string(), JsonValue::Int(3)),
                ("d".to_string(), JsonValue::Int(4)),
            ]
        );
        assert_eq!(obj_remove(&mut obj, "b"), Some(JsonValue::Int(20)));
        assert_eq!(obj_remove(&mut obj, "zz"), None);
        assert_eq!(obj.len(), 3);
        assert_eq!(obj[1].0, "c");
    }

    #[test]
    fn parses_nan_and_infinity_like_python() {
        assert!(matches!(parse("NaN").unwrap(), JsonValue::Float(v) if v.is_nan()));
        assert_eq!(parse("Infinity").unwrap(), JsonValue::Float(f64::INFINITY));
        assert_eq!(
            parse("-Infinity").unwrap(),
            JsonValue::Float(f64::NEG_INFINITY)
        );
    }
}
