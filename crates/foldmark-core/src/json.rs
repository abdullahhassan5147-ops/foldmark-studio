//! Minimal JSON value, parser and serializer. Enough for Foldmark's own
//! API, MCP and session storage; no external crates.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
    Obj(BTreeMap<String, Value>),
}

impl Value {
    pub fn s(v: impl Into<String>) -> Value { Value::Str(v.into()) }
    pub fn n(v: f64) -> Value { Value::Num(v) }
    pub fn obj(pairs: Vec<(&str, Value)>) -> Value {
        Value::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self { Value::Obj(m) => m.get(key), _ => None }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self { Value::Str(s) => Some(s), _ => None }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self { Value::Num(n) => Some(*n), _ => None }
    }
    pub fn as_arr(&self) -> Option<&Vec<Value>> {
        match self { Value::Arr(a) => Some(a), _ => None }
    }
    pub fn str_list(&self, key: &str) -> Vec<String> {
        self.get(key).and_then(|v| v.as_arr())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default()
    }
    pub fn to_string_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
    fn write(&self, out: &mut String) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Num(n) => {
                if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.0e15 {
                    out.push_str(&format!("{}", *n as i64));
                } else if n.is_finite() {
                    out.push_str(&format!("{n:.6}").trim_end_matches('0').trim_end_matches('.'));
                } else { out.push_str("0"); }
            }
            Value::Str(s) => write_escaped(s, out),
            Value::Arr(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    v.write(out);
                }
                out.push(']');
            }
            Value::Obj(m) => {
                out.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    write_escaped(k, out);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_escaped(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Maximum nesting depth. Untrusted JSON (vault bundles, session
/// files, API bodies) with 100k nested arrays previously recursed
/// until stack overflow — a crash, not an error.
pub const MAX_JSON_DEPTH: usize = 128;

pub fn parse(text: &str) -> Result<Value, String> {
    let bytes = text.as_bytes();
    let mut p = Parser { b: bytes, i: 0, depth: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != bytes.len() { return Err(format!("trailing data at {}", p.i)); }
    Ok(v)
}

struct Parser<'a> { b: &'a [u8], i: usize, depth: usize }

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn peek(&self) -> Result<u8, String> {
        self.b.get(self.i).copied().ok_or_else(|| "unexpected end".to_string())
    }
    fn value(&mut self) -> Result<Value, String> {
        if self.depth > MAX_JSON_DEPTH {
            return Err("json nested too deeply".into());
        }
        match self.peek()? {
            b'{' => {
                self.depth += 1;
                let r = self.object();
                self.depth -= 1;
                r
            }
            b'[' => {
                self.depth += 1;
                let r = self.array();
                self.depth -= 1;
                r
            }
            b'"' => Ok(Value::Str(self.string()?)),
            b't' => self.lit("true", Value::Bool(true)),
            b'f' => self.lit("false", Value::Bool(false)),
            b'n' => self.lit("null", Value::Null),
            _ => self.number(),
        }
    }
    fn object(&mut self) -> Result<Value, String> {
        {
                self.i += 1;
                let mut map = BTreeMap::new();
                self.ws();
                if self.peek()? == b'}' { self.i += 1; return Ok(Value::Obj(map)); }
                loop {
                    self.ws();
                    let key = match self.value()? {
                        Value::Str(s) => s,
                        _ => return Err("object key must be string".into()),
                    };
                    self.ws();
                    if self.peek()? != b':' { return Err("expected :".into()); }
                    self.i += 1;
                    self.ws();
                    let val = self.value()?;
                    map.insert(key, val);
                    self.ws();
                    match self.peek()? {
                        b',' => { self.i += 1; }
                        b'}' => { self.i += 1; break; }
                        c => return Err(format!("expected , or }} got {}", c as char)),
                    }
                }
                Ok(Value::Obj(map))
        }
    }
    fn array(&mut self) -> Result<Value, String> {
        {
                self.i += 1;
                let mut arr = Vec::new();
                self.ws();
                if self.peek()? == b']' { self.i += 1; return Ok(Value::Arr(arr)); }
                loop {
                    self.ws();
                    arr.push(self.value()?);
                    self.ws();
                    match self.peek()? {
                        b',' => { self.i += 1; }
                        b']' => { self.i += 1; break; }
                        c => return Err(format!("expected , or ] got {}", c as char)),
                    }
                }
                Ok(Value::Arr(arr))
        }
    }
    fn lit(&mut self, word: &str, v: Value) -> Result<Value, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else { Err(format!("bad literal, expected {word}")) }
    }
    fn number(&mut self) -> Result<Value, String> {
        let start = self.i;
        while self.i < self.b.len()
            && matches!(self.b[self.i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
            self.i += 1;
        }
        if start == self.i { return Err(format!("unexpected byte at {}", self.i)); }
        let n: f64 = std::str::from_utf8(&self.b[start..self.i]).unwrap_or("")
            .parse().map_err(|e: std::num::ParseFloatError| e.to_string())?;
        if !n.is_finite() {
            return Err("json number out of range".into());
        }
        Ok(Value::Num(n))
    }
    fn string(&mut self) -> Result<String, String> {
        // assumes current byte is opening quote
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            match c {
                b'"' => break,
                0x00..=0x1f => return Err("control character in json string".into()),
                b'\\' => {
                    let e = self.peek()?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp) {
                                // surrogate pair
                                if self.b[self.i..].starts_with(b"\\u") {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    let c = 0x10000 + ((cp - 0xD800) << 10) + (lo.wrapping_sub(0xDC00));
                                    out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                                } else { out.push('\u{FFFD}'); }
                            } else {
                                out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                            }
                        }
                        _ => return Err("bad escape".into()),
                    }
                }
                _ => {
                    // copy full UTF-8 sequence
                    let start = self.i - 1;
                    let mut end = self.i;
                    while end < self.b.len() && (self.b[end] & 0xC0) == 0x80 { end += 1; }
                    out.push_str(std::str::from_utf8(&self.b[start..end]).unwrap_or("\u{FFFD}"));
                    self.i = end;
                }
            }
        }
        Ok(out)
    }
    fn hex4(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.b.len() { return Err("bad \\u escape".into()); }
        let s = std::str::from_utf8(&self.b[self.i..self.i + 4]).map_err(|e| e.to_string())?;
        self.i += 4;
        u32::from_str_radix(s, 16).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let v = parse(r#"{"a":[1,2.5,"x\né","😀"],"b":{"c":true,"d":null}}"#).unwrap();
        let s = v.to_string_compact();
        assert_eq!(parse(&s).unwrap(), v);
        assert_eq!(v.get("a").unwrap().as_arr().unwrap().len(), 4);
    }
    #[test]
    fn deep_nesting_rejected_not_crash() {
        let deep = "[".repeat(100_000);
        assert!(parse(&deep).is_err());
        let ok = format!("{}1{}", "[".repeat(50), "]".repeat(50));
        assert!(parse(&ok).is_ok());
        assert!(parse("1e999").is_err());
        assert!(parse("\"a\u{0001}b\"").is_err());
    }
    #[test]
    fn rejects_garbage() {
        assert!(parse("{nope}").is_err());
        assert!(parse("[1,").is_err());
    }
}
