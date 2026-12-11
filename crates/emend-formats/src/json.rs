//! Token-level JSON. Every scalar keeps the byte span it came from, and an edit
//! splices only that token, so the rest of the file keeps its exact formatting.

use crate::{corrupt, DocInfo, FormatError, ReadContext, Result, SaveDoc, SaveFormat};
use emend_tree::{join, Kind, Node, Origin, Tree, Value};
use std::path::Path;

const MAX_DEPTH: usize = 256;
const BOM: &str = "\u{feff}";

/// How many layers of JSON inside strings are opened up.
const MAX_NESTING: usize = 3;
const MAX_NESTED_TEXT: usize = 16 * 1024 * 1024;

pub struct JsonDoc {
    text: String,
    file: String,
    tree: Tree,
    /// JSON kept inside string values, opened up so its variables can be edited.
    inner: Vec<Nested>,
    layer: usize,
}

/// A string value that holds a JSON document of its own.
struct Nested {
    /// Path of the string in this document, which the inner tree now sits at.
    path: String,
    doc: JsonDoc,
    /// Where the string token is, so an edit can write the inner text back.
    origin: Origin,
    ascii: bool,
}

impl JsonDoc {
    /// `file` names the payload in node origins, such as `file1.rpgsave`.
    pub fn parse(text: String, file: &str) -> Result<Self> {
        Self::parse_layer(text, file, 0)
    }

    fn parse_layer(text: String, file: &str, layer: usize) -> Result<Self> {
        let mut root = Parser::new(&text, file).document()?;
        let mut inner = Vec::new();
        if layer < MAX_NESTING {
            open_nested(&mut root, file, layer, &mut inner);
        }
        label_pairs(&mut root);
        Ok(JsonDoc { tree: Tree::new(root), text, file: file.to_string(), inner, layer })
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
        let nested = self.inner.iter().position(|n| path.strip_prefix(n.path.as_str()).is_some_and(|r| r.starts_with('/')));
        if let Some(i) = nested {
            let n = &mut self.inner[i];
            let rel = path[n.path.len() + 1..].to_string();
            n.doc.set_value(&rel, value)?;
            let token = quote(n.doc.text(), n.ascii);
            let (start, end) = (n.origin.start, n.origin.end);
            let mut text = String::with_capacity(self.text.len() + token.len());
            text.push_str(&self.text[..start]);
            text.push_str(&token);
            text.push_str(&self.text[end..]);
            *self = JsonDoc::parse_layer(text, &self.file, self.layer)?;
            return Ok(());
        }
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
        *self = JsonDoc::parse_layer(text, &self.file, self.layer)?;
        Ok(())
    }
}

impl JsonDoc {
    /// Gives element `index` of the array at `array` a value when it has none,
    /// filling any gap before it with nulls, as the game's own arrays do.
    pub(crate) fn set_slot(&mut self, array: &str, index: usize, value: &Value) -> Result<()> {
        let missing = || FormatError::NoPath(format!("{array}/{index}"));
        let node = self.tree.find(array).filter(|n| n.kind == Kind::List).ok_or_else(missing)?;
        let end = node.origin.as_ref().ok_or_else(missing)?.end;
        let token = encode(value, false)?;
        let mut text = self.text.clone();
        match node.children.get(index) {
            Some(child) => {
                let o = child.origin.as_ref().ok_or_else(missing)?;
                if text.get(o.start..o.end) != Some("null") {
                    return Err(missing());
                }
                text.replace_range(o.start..o.end, &token);
            }
            None => {
                let mut add: String = (node.children.len()..index).map(|i| if i > 0 { ",null" } else { "null" }).collect();
                if index > 0 {
                    add.push(',');
                }
                add.push_str(&token);
                text.insert_str(end - 1, &add);
            }
        }
        *self = JsonDoc::parse_layer(text, &self.file, self.layer)?;
        Ok(())
    }
}

/// Replaces every string that holds a JSON object or array with that
/// document's own tree.
fn open_nested(node: &mut Node, file: &str, layer: usize, out: &mut Vec<Nested>) {
    if let (Some(Value::Str(s)), Some(origin)) = (&node.value, &node.origin) {
        let t = s.trim_start();
        if (t.starts_with('{') || t.starts_with('[')) && s.len() <= MAX_NESTED_TEXT {
            let ascii = node.meta.as_deref() == Some("json string, ascii escapes");
            if let Ok(doc) = JsonDoc::parse_layer(s.clone(), file, layer + 1) {
                let path = node.path.clone();
                let mut tree = doc.tree.root.clone();
                reprefix(&mut tree, &path);
                tree.meta = Some("JSON kept inside a string".into());
                tree.origin = None;
                out.push(Nested { path, doc, origin: origin.clone(), ascii });
                *node = tree;
            }
        }
        return;
    }
    for c in &mut node.children {
        open_nested(c, file, layer, out);
    }
}

/// Naninovel and similar frameworks store a map as two arrays, `keys` and
/// `values`. Each value is labelled with its key so it reads as a variable.
fn label_pairs(node: &mut Node) {
    if node.kind == Kind::Map {
        let keys: Option<Vec<String>> = node.children.iter().find(|c| c.name() == "keys").and_then(|k| {
            k.children.iter().map(|c| if let Some(Value::Str(s)) = &c.value { Some(s.clone()) } else { None }).collect()
        });
        if let Some(keys) = keys {
            if let Some(values) = node.children.iter_mut().find(|c| c.name() == "values" && c.kind == Kind::List) {
                if values.children.len() == keys.len() {
                    for (v, k) in values.children.iter_mut().zip(keys) {
                        v.label = Some(k);
                    }
                }
            }
        }
    }
    for c in &mut node.children {
        label_pairs(c);
    }
}

/// Moves a tree whose root path is empty to sit at `prefix`.
fn reprefix(node: &mut Node, prefix: &str) {
    node.path = if node.path.is_empty() { prefix.to_string() } else { format!("{prefix}/{}", node.path) };
    for c in &mut node.children {
        reprefix(c, prefix);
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

/// TyranoBuilder-style saves (`.sav`): JSON passed through JavaScript's
/// `escape()` or `encodeURIComponent()`, so braces and quotes are `%XX`.
pub struct UrlJsonFormat;

#[derive(Clone, Copy, PartialEq)]
enum Escape {
    /// `escape()`: Latin-1 as `%XX`, anything else as `%uXXXX`.
    Legacy,
    /// `encodeURIComponent()`: UTF-8 bytes as `%XX`.
    Uri,
}

fn hex(bytes: &[u8]) -> Option<u32> {
    u32::from_str_radix(std::str::from_utf8(bytes).ok()?, 16).ok()
}

fn url_decode(bytes: &[u8], mode: Escape) -> Option<String> {
    let mut raw: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b != b'%' {
            raw.push(b);
            i += 1;
        } else if mode == Escape::Legacy && bytes.get(i + 1) == Some(&b'u') {
            units.push(hex(bytes.get(i + 2..i + 6)?)? as u16);
            i += 6;
            flush(&mut raw, &mut units)?;
        } else {
            let v = hex(bytes.get(i + 1..i + 3)?)?;
            if mode == Escape::Legacy {
                units.push(v as u16);
                flush(&mut raw, &mut units)?;
            } else {
                raw.push(v as u8);
            }
            i += 3;
        }
    }
    let text = String::from_utf8(raw).ok()?;
    let t = text.trim_start();
    (t.starts_with('{') || t.starts_with('[')).then_some(text)
}

/// Legacy escapes are UTF-16 units; a surrogate pair is held until both halves
/// have arrived.
fn flush(raw: &mut Vec<u8>, units: &mut Vec<u16>) -> Option<()> {
    // A lone surrogate waits for its pair.
    if units.len() == 1 && (0xD800..0xDC00).contains(&units[0]) {
        return Some(());
    }
    let s = String::from_utf16(units).ok()?;
    raw.extend_from_slice(s.as_bytes());
    units.clear();
    Some(())
}

fn url_encode(text: &str, mode: Escape) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2);
    match mode {
        Escape::Uri => {
            for &b in text.as_bytes() {
                if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                    out.push(b);
                } else {
                    out.extend_from_slice(format!("%{b:02X}").as_bytes());
                }
            }
        }
        Escape::Legacy => {
            for u in text.encode_utf16() {
                if u < 0x80 && ((u as u8).is_ascii_alphanumeric() || b"@*_+-./".contains(&(u as u8))) {
                    out.push(u as u8);
                } else if u < 0x100 {
                    out.extend_from_slice(format!("%{u:02X}").as_bytes());
                } else {
                    out.extend_from_slice(format!("%u{u:04X}").as_bytes());
                }
            }
        }
    }
    out
}

/// The escaping style that reproduces `bytes` exactly, with the text it holds.
fn url_json(bytes: &[u8]) -> Option<(String, Escape)> {
    if !(bytes.starts_with(b"%7B") || bytes.starts_with(b"%5B")) {
        return None;
    }
    [Escape::Legacy, Escape::Uri].into_iter().find_map(|mode| {
        let text = url_decode(bytes, mode)?;
        (url_encode(&text, mode) == bytes && JsonDoc::parse(text.clone(), "").is_ok()).then_some((text, mode))
    })
}

impl SaveFormat for UrlJsonFormat {
    fn id(&self) -> &'static str {
        "url-json"
    }

    fn detect(&self, _path: &Path, bytes: &[u8]) -> bool {
        url_json(bytes).is_some()
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let (text, mode) = url_json(bytes).ok_or_else(|| corrupt("could not read the URL-encoded save"))?;
        let doc = JsonDoc::parse(text, &crate::file_name(ctx.path))?;
        let info = DocInfo {
            format: "url-json",
            engine: "JSON".into(),
            container: "URL-encoded JSON".into(),
            game_title: None,
            notes: Vec::new(),
            signature: crate::Signing::None,
        };
        Ok(Box::new(UrlJson { doc, info, mode }))
    }
}

pub struct UrlJson {
    doc: JsonDoc,
    info: DocInfo,
    mode: Escape,
}

impl SaveDoc for UrlJson {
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
        Ok(url_encode(self.doc.text(), self.mode))
    }
    fn payload(&self) -> Vec<u8> {
        self.doc.text().as_bytes().to_vec()
    }
}

/// Naninovel (`.nson`, a Unity visual novel framework): JSON compressed as a
/// raw deflate stream.
pub struct NaninovelFormat;

pub struct PackedJson {
    doc: JsonDoc,
    info: DocInfo,
}

const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

fn inflate_json(bytes: &[u8]) -> Option<String> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(bytes).take(MAX_UNPACKED).read_to_end(&mut out).ok()?;
    let text = String::from_utf8(out).ok()?;
    let t = text.trim_start_matches(BOM).trim_start();
    (t.starts_with('{') || t.starts_with('[')).then_some(text)
}

impl SaveFormat for NaninovelFormat {
    fn id(&self) -> &'static str {
        "naninovel"
    }

    fn detect(&self, path: &Path, bytes: &[u8]) -> bool {
        crate::extension(path) == "nson" && inflate_json(bytes).is_some()
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let text = inflate_json(bytes).ok_or_else(|| corrupt("could not unpack the Naninovel save"))?;
        let doc = JsonDoc::parse(text, &crate::file_name(ctx.path))?;
        let info = DocInfo {
            format: "naninovel",
            engine: "Naninovel (Unity)".into(),
            container: "deflate / JSON".into(),
            game_title: None,
            notes: Vec::new(),
            signature: crate::Signing::None,
        };
        Ok(Box::new(PackedJson { doc, info }))
    }
}

impl SaveDoc for PackedJson {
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
        use std::io::Write;
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(self.doc.text().as_bytes()).map_err(|e| corrupt(format!("could not pack the save: {e}")))?;
        enc.finish().map_err(|e| corrupt(format!("could not pack the save: {e}")))
    }
    fn payload(&self) -> Vec<u8> {
        self.doc.text().as_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A Naninovel-style save: the state is JSON inside a string inside JSON.
    const NESTED: &str = "\u{feff}{\"values\":[\"{\\\"variables\\\":{\\\"gold\\\":120,\\\"met\\\":true},\\\"name\\\":\\\"Noa\\\"}\"]}";

    #[test]
    fn json_in_a_string_is_opened_and_written_back() {
        let mut doc = JsonDoc::parse(NESTED.into(), "t").unwrap();
        assert_eq!(doc.tree().find("values/0/variables/gold").unwrap().value, Some(Value::Int(120)));
        doc.set_value("values/0/variables/gold", &Value::Int(9000)).unwrap();
        doc.set_value("values/0/variables/met", &Value::Bool(false)).unwrap();
        assert_eq!(doc.text(), NESTED.replace("120", "9000").replace("true", "false"));
        let again = JsonDoc::parse(doc.text().to_string(), "t").unwrap();
        assert_eq!(again.tree().find("values/0/variables/gold").unwrap().value, Some(Value::Int(9000)));
    }

    #[test]
    fn url_encoded_json_round_trips_in_both_styles() {
        let json = "{\"gold\":120,\"name\":\"Noa & co's+\",\"jp\":\"\u{3042}\u{e9}\"}";
        let uri = "%7B%22gold%22%3A120%2C%22name%22%3A%22Noa%20%26%20co's%2B%22%2C%22jp%22%3A%22%E3%81%82%C3%A9%22%7D";
        let legacy = "%7B%22gold%22%3A120%2C%22name%22%3A%22Noa%20%26%20co%27s+%22%2C%22jp%22%3A%22%u3042%E9%22%7D";
        assert_eq!(url_encode(json, Escape::Uri), uri.as_bytes());
        assert_eq!(url_encode(json, Escape::Legacy), legacy.as_bytes());
        let path = Path::new("save.sav");
        for enc in [uri, legacy] {
            let mut doc = crate::open_with(path, enc.as_bytes(), None).unwrap();
            assert_eq!(doc.tree().find("jp").unwrap().value, Some(Value::Str("\u{3042}\u{e9}".into())));
            crate::verify_roundtrip(path, doc.as_ref()).unwrap();
            assert_eq!(doc.to_bytes().unwrap(), enc.as_bytes());
            doc.set_value("gold", &Value::Int(5)).unwrap();
            assert!(String::from_utf8(doc.to_bytes().unwrap()).unwrap().contains("%22gold%22%3A5%2C"));
        }
    }

    #[test]
    fn parallel_keys_and_values_are_labelled() {
        let doc = JsonDoc::parse("{\"map\":{\"keys\":[\"gold\",\"met\"],\"values\":[\"13\",\"False\"]}}".into(), "t").unwrap();
        let t = doc.tree();
        assert_eq!(t.find("map/values/0").unwrap().label.as_deref(), Some("gold"));
        assert_eq!(t.find("map/values/1").unwrap().label.as_deref(), Some("met"));
    }

    #[test]
    fn nson_round_trips_through_deflate() {
        use std::io::Write;
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(NESTED.as_bytes()).unwrap();
        let packed = enc.finish().unwrap();
        let path = Path::new("GameSave001.nson");
        let mut doc = crate::open_with(path, &packed, None).unwrap();
        assert_eq!(doc.info().engine, "Naninovel (Unity)");
        crate::verify_roundtrip(path, doc.as_ref()).unwrap();
        doc.set_value("values/0/variables/gold", &Value::Int(7)).unwrap();
        let out = doc.to_bytes().unwrap();
        let again = crate::open_with(path, &out, None).unwrap();
        assert_eq!(again.tree().find("values/0/variables/gold").unwrap().value, Some(Value::Int(7)));
    }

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
