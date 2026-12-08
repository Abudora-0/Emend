//! Token-level JSON. Every scalar keeps the byte span it came from, and an edit
//! splices only that token, so the rest of the file keeps its exact formatting.

use crate::{corrupt, DocInfo, FormatError, ReadContext, Result, SaveDoc, SaveFormat};
use emend_tree::{join, Kind, Node, Origin, Tree, Value};
use std::path::Path;

const MAX_DEPTH: usize = 256;
const BOM: &str = "\u{feff}";

pub struct JsonDoc {
    text: String,
    file: String,
    tree: Tree,
}

impl JsonDoc {
    /// `file` names the payload in node origins, such as `file1.rpgsave`.
    pub fn parse(text: String, file: &str) -> Result<Self> {
        let root = Parser::new(&text, file).document()?;
        Ok(JsonDoc { tree: Tree::new(root), text, file: file.to_string() })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub fn tree_mut(&mut self) -> &mut Tree {
        &mut self.tree
    }

    pub fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        let node = self.tree.find(path).ok_or_else(|| FormatError::NoPath(path.into()))?;
        let (Some(old), Some(origin)) = (&node.value, &node.origin) else {
            return Err(FormatError::NoPath(path.into()));
        };
        if old.kind() != value.kind() {
            return Err(emend_tree::ValueError::NotEditable.into());
        }
        let ascii = node.meta.as_deref() == Some("json string, ascii escapes");
        let token = encode(value, ascii)?;
        let mut text = String::with_capacity(self.text.len() + token.len());
        text.push_str(&self.text[..origin.start]);
        text.push_str(&token);
        text.push_str(&self.text[origin.end..]);
        *self = JsonDoc::parse(text, &self.file)?;
        Ok(())
    }
}

fn encode(value: &Value, ascii: bool) -> Result<String> {
    Ok(match value {
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) if f.is_finite() => emend_tree::float_text(*f),
        Value::Float(_) => return Err(emend_tree::ValueError::NotFloat.into()),
        Value::Str(s) => quote(s, ascii),
    })
}

pub(crate) fn quote(s: &str, ascii: bool) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if ascii && !c.is_ascii() => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04x}", unit));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    file: &'a str,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str, file: &'a str) -> Self {
        let i = if text.starts_with(BOM) { BOM.len() } else { 0 };
        Parser { s: text.as_bytes(), i, file }
    }

    fn document(&mut self) -> Result<Node> {
        let root = self.value(String::new(), 0)?;
        self.ws();
        if self.i != self.s.len() {
            return Err(corrupt(format!("unexpected data after JSON at byte {}", self.i)));
        }
        Ok(root)
    }

    fn ws(&mut self) {
        while let Some(b' ' | b'\n' | b'\r' | b'\t') = self.s.get(self.i) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn expect(&mut self, b: u8) -> Result<()> {
        if self.peek() == Some(b) {
            self.i += 1;
            Ok(())
        } else {
            Err(corrupt(format!("expected '{}' at byte {}", b as char, self.i)))
        }
    }

    fn origin(&self, start: usize) -> Option<Origin> {
        Some(Origin { file: self.file.to_string(), start, end: self.i })
    }

    fn value(&mut self, path: String, depth: usize) -> Result<Node> {
        if depth > MAX_DEPTH {
            return Err(corrupt("JSON nests too deeply"));
        }
        self.ws();
        let start = self.i;
        let mut node = match self.peek() {
            Some(b'{') => self.object(path, depth)?,
            Some(b'[') => self.array(path, depth)?,
            Some(b'"') => {
                let (s, escaped_non_ascii) = self.string()?;
                let mut n = Node::leaf(path, Value::Str(s));
                n.meta = Some(if escaped_non_ascii { "json string, ascii escapes" } else { "json string" }.into());
                n
            }
            Some(b't') => self.word("true", path, Some(Value::Bool(true)))?,
            Some(b'f') => self.word("false", path, Some(Value::Bool(false)))?,
            Some(b'n') => self.word("null", path, None)?,
            Some(b'-' | b'0'..=b'9') => self.number(path)?,
            _ => return Err(corrupt(format!("unexpected character at byte {}", self.i))),
        };
        node.origin = self.origin(start);
        Ok(node)
    }

    fn word(&mut self, w: &str, path: String, value: Option<Value>) -> Result<Node> {
        if !self.s[self.i..].starts_with(w.as_bytes()) {
            return Err(corrupt(format!("bad literal at byte {}", self.i)));
        }
        self.i += w.len();
        Ok(match value {
            Some(v) => {
                let mut n = Node::leaf(path, v);
                n.meta = Some("json literal".into());
                n
            }
            None => Node::opaque(path, "null"),
        })
    }

    fn number(&mut self, path: String) -> Result<Node> {
        let start = self.i;
        let mut float = false;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let digits = |p: &mut Self| {
            let s = p.i;
            while let Some(b'0'..=b'9') = p.peek() {
                p.i += 1;
            }
            p.i > s
        };
        if !digits(self) {
            return Err(corrupt(format!("bad number at byte {start}")));
        }
        if self.peek() == Some(b'.') {
            float = true;
            self.i += 1;
            if !digits(self) {
                return Err(corrupt(format!("bad number at byte {start}")));
            }
        }
        if let Some(b'e' | b'E') = self.peek() {
            float = true;
            self.i += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.i += 1;
            }
            if !digits(self) {
                return Err(corrupt(format!("bad number at byte {start}")));
            }
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).expect("ascii digits");
        let value = if float {
            text.parse::<f64>().ok().filter(|f| f.is_finite()).map(Value::Float)
        } else {
            text.parse::<i64>().ok().map(Value::Int)
        };
        Ok(match value {
            Some(v) => {
                let mut n = Node::leaf(path, v);
                n.meta = Some("json number".into());
                n
            }
            // Too large to edit without losing digits, so keep it as is.
            None => Node::opaque(path, text),
        })
    }

    /// Returns the decoded string and whether it used \u escapes for non-ASCII.
    fn string(&mut self) -> Result<(String, bool)> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        let mut escaped_non_ascii = false;
        loop {
            let Some(b) = self.peek() else {
                return Err(corrupt("unterminated string"));
            };
            self.i += 1;
            match b {
                b'"' => break,
                b'\\' => {
                    let Some(e) = self.peek() else {
                        return Err(corrupt("unterminated escape"));
                    };
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut unit = self.hex4()?;
                            let c = if (0xd800..0xdc00).contains(&unit) && self.s[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return Err(corrupt("bad surrogate pair"));
                                }
                                unit = 0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00);
                                char::from_u32(unit)
                            } else {
                                char::from_u32(unit)
                            };
                            let c = c.ok_or_else(|| corrupt("lone surrogate in string"))?;
                            if !c.is_ascii() {
                                escaped_non_ascii = true;
                            }
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return Err(corrupt(format!("bad escape at byte {}", self.i))),
                    }
                }
                b if b < 0x20 => return Err(corrupt("control character in string")),
                b => out.push(b),
            }
        }
        let s = String::from_utf8(out).map_err(|_| corrupt("invalid UTF-8 in string"))?;
        Ok((s, escaped_non_ascii))
    }

    fn hex4(&mut self) -> Result<u32> {
        let h = self.s.get(self.i..self.i + 4).ok_or_else(|| corrupt("short \\u escape"))?;
        let h = std::str::from_utf8(h).map_err(|_| corrupt("bad \\u escape"))?;
        let v = u32::from_str_radix(h, 16).map_err(|_| corrupt("bad \\u escape"))?;
        self.i += 4;
        Ok(v)
    }

    fn object(&mut self, path: String, depth: usize) -> Result<Node> {
        self.expect(b'{')?;
        let mut node = Node::new(path, Kind::Map);
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(node);
        }
        loop {
            self.ws();
            let (key, _) = self.string()?;
            self.ws();
            self.expect(b':')?;
            let child = self.value(join(&node.path, &key), depth + 1)?;
            node.children.push(child);
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(node);
                }
                _ => return Err(corrupt(format!("expected ',' or '}}' at byte {}", self.i))),
            }
        }
    }

    fn array(&mut self, path: String, depth: usize) -> Result<Node> {
        self.expect(b'[')?;
        let mut node = Node::new(path, Kind::List);
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(node);
        }
        loop {
            let child = self.value(join(&node.path, &node.children.len().to_string()), depth + 1)?;
            node.children.push(child);
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(node);
                }
                _ => return Err(corrupt(format!("expected ',' or ']' at byte {}", self.i))),
            }
        }
    }
}

/// Plain JSON save files.
pub struct JsonFormat;

pub struct GenericJson {
    doc: JsonDoc,
    info: DocInfo,
}

impl SaveFormat for JsonFormat {
    fn id(&self) -> &'static str {
        "json"
    }

    fn detect(&self, _path: &Path, bytes: &[u8]) -> bool {
        let Ok(text) = std::str::from_utf8(bytes) else { return false };
        let t = text.trim_start_matches(BOM).trim_start();
        (t.starts_with('{') || t.starts_with('[')) && JsonDoc::parse(text.to_string(), "").is_ok()
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let text = String::from_utf8(bytes.to_vec()).map_err(|_| corrupt("not UTF-8 text"))?;
        let doc = JsonDoc::parse(text, &crate::file_name(ctx.path))?;
        let info = DocInfo {
            format: "json",
            engine: "JSON".into(),
            container: "plain JSON".into(),
            game_title: None,
            notes: Vec::new(),
            signature: crate::Signing::None,
        };
        Ok(Box::new(GenericJson { doc, info }))
    }
}

impl SaveDoc for GenericJson {
    fn info(&self) -> &DocInfo {
        &self.info
    }
    fn tree(&self) -> &Tree {
        self.doc.tree()
    }
    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        self.doc.set_value(path, value)
    }
    fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(self.doc.text().as_bytes().to_vec())
    }
    fn payload(&self) -> Vec<u8> {
        self.doc.text().as_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "{\n  \"gold\": 120,\n  \"name\" : \"Noa\",\"flags\":[true, false],\n  \"rate\": 0.5, \"big\": 123456789012345678901234, \"n\": null, \"jp\": \"\\u3042\"\n}\n";

    #[test]
    fn parses_paths_and_kinds() {
        let doc = JsonDoc::parse(SAMPLE.into(), "t").unwrap();
        let t = doc.tree();
        assert_eq!(t.find("gold").unwrap().value, Some(Value::Int(120)));
        assert_eq!(t.find("flags/1").unwrap().value, Some(Value::Bool(false)));
        assert_eq!(t.find("rate").unwrap().kind, Kind::Float);
        assert_eq!(t.find("big").unwrap().kind, Kind::Opaque);
        assert_eq!(t.find("jp").unwrap().value, Some(Value::Str("\u{3042}".into())));
    }

    #[test]
    fn edit_touches_only_the_token() {
        let mut doc = JsonDoc::parse(SAMPLE.into(), "t").unwrap();
        doc.set_value("gold", &Value::Int(50000)).unwrap();
        doc.set_value("flags/1", &Value::Bool(true)).unwrap();
        doc.set_value("jp", &Value::Str("\u{3044}\"".into())).unwrap();
        let expected = SAMPLE
            .replace("120", "50000")
            .replace("true, false", "true, true")
            .replace("\\u3042", "\\u3044\\\"");
        assert_eq!(doc.text(), expected);
    }

    #[test]
    fn rejects_kind_change() {
        let mut doc = JsonDoc::parse(SAMPLE.into(), "t").unwrap();
        assert!(doc.set_value("gold", &Value::Float(1.5)).is_err());
    }

    #[test]
    fn rejects_garbage() {
        for bad in ["{", "{\"a\":}", "[1,]", "\"\\x\"", "{\"a\":1} x"] {
            assert!(JsonDoc::parse(bad.into(), "t").is_err(), "{bad}");
        }
    }
}
