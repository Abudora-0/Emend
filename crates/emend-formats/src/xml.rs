//! Plain XML saves, such as Unity's XmlSerializer output. Text that holds a
//! value keeps its byte span, and an edit splices only that span.

use crate::{corrupt, DocInfo, FormatError, ReadContext, Result, SaveDoc, SaveFormat};
use emend_tree::{join, Kind, Node, Origin, Tree, Value};
use std::collections::HashMap;
use std::path::Path;

const MAX_DEPTH: usize = 128;
const BOM: &[u8] = &[0xef, 0xbb, 0xbf];

pub struct XmlFormat;

pub struct XmlDoc {
    bytes: Vec<u8>,
    file: String,
    tree: Tree,
    info: DocInfo,
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    file: &'a str,
}

impl<'a> Parser<'a> {
    fn starts(&self, pat: &[u8]) -> bool {
        self.s[self.i..].starts_with(pat)
    }

    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }

    /// Moves past the next occurrence of `pat`.
    fn skip_to(&mut self, pat: &[u8]) -> Result<()> {
        let at = self.s[self.i..].windows(pat.len()).position(|w| w == pat).ok_or_else(|| corrupt("unterminated XML section"))?;
        self.i += at + pat.len();
        Ok(())
    }

    /// Declarations, comments and whitespace outside the root element.
    fn misc(&mut self) -> Result<()> {
        loop {
            self.ws();
            if self.starts(b"<?") {
                self.skip_to(b"?>")?;
            } else if self.starts(b"<!--") {
                self.skip_to(b"-->")?;
            } else if self.starts(b"<!DOCTYPE") {
                self.skip_to(b">")?;
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> Result<&'a [u8]> {
        let start = self.i;
        while self.s.get(self.i).is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'/' | b'>' | b'=' | b'<')) {
            self.i += 1;
        }
        if self.i == start {
            return Err(corrupt(format!("expected a name at byte {start}")));
        }
        Ok(&self.s[start..self.i])
    }

    fn element(&mut self, depth: usize) -> Result<(String, Node)> {
        if depth > MAX_DEPTH {
            return Err(corrupt("XML nests too deeply"));
        }
        if self.s.get(self.i) != Some(&b'<') {
            return Err(corrupt(format!("expected '<' at byte {}", self.i)));
        }
        self.i += 1;
        let name = String::from_utf8_lossy(self.name()?).into_owned();
        // Attributes are kept as they are and not shown.
        loop {
            self.ws();
            match self.s.get(self.i) {
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'>') => {
                    self.i += 2;
                    return Ok((name, Node::opaque(String::new(), "empty")));
                }
                Some(b'>') => {
                    self.i += 1;
                    break;
                }
                Some(_) => {
                    self.name()?;
                    self.ws();
                    if self.s.get(self.i) == Some(&b'=') {
                        self.i += 1;
                        self.ws();
                        let q = *self.s.get(self.i).filter(|q| matches!(q, b'"' | b'\'')).ok_or_else(|| corrupt("bad attribute"))?;
                        self.i += 1;
                        self.skip_to(&[q])?;
                    }
                }
                None => return Err(corrupt("the XML ends inside a tag")),
            }
        }
        let content = self.i;
        let mut kids: Vec<(String, Node)> = Vec::new();
        let mut text_end = None;
        let mut plain = true;
        loop {
            let lt = self.s[self.i..].iter().position(|&b| b == b'<').ok_or_else(|| corrupt("the XML ends inside an element"))?;
            self.i += lt;
            if self.starts(b"</") {
                text_end.get_or_insert(self.i);
                self.i += 2;
                let close = self.name()?;
                if close != name.as_bytes() {
                    return Err(corrupt(format!("</{}> does not match <{name}>", String::from_utf8_lossy(close))));
                }
                self.ws();
                if self.s.get(self.i) != Some(&b'>') {
                    return Err(corrupt("bad closing tag"));
                }
                self.i += 1;
                break;
            } else if self.starts(b"<!--") {
                plain = false;
                self.skip_to(b"-->")?;
            } else if self.starts(b"<![CDATA[") {
                plain = false;
                self.skip_to(b"]]>")?;
            } else if self.starts(b"<?") {
                self.skip_to(b"?>")?;
            } else {
                text_end.get_or_insert(self.i);
                kids.push(self.element(depth + 1)?);
            }
        }
        if kids.is_empty() {
            let end = text_end.unwrap_or(content);
            return Ok((name, self.leaf(content, end, plain)));
        }
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (n, _) in &kids {
            *counts.entry(n.clone()).or_insert(0) += 1;
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut node = Node::new(String::new(), Kind::Object);
        for (n, mut child) in kids {
            let seg = if counts[&n] > 1 {
                let k = seen.entry(n.clone()).or_insert(0);
                *k += 1;
                format!("{n}#{}", *k - 1)
            } else {
                n
            };
            reroot(&mut child, &join("", &seg));
            node.children.push(child);
        }
        Ok((name, node))
    }

    fn leaf(&self, start: usize, end: usize, plain: bool) -> Node {
        let raw = &self.s[start..end];
        let Ok(text) = std::str::from_utf8(raw) else { return Node::opaque(String::new(), "text") };
        if !plain {
            return Node::opaque(String::new(), "text with comments or CDATA");
        }
        let Some(decoded) = unescape(text) else { return Node::opaque(String::new(), "text") };
        let (value, meta) = typed(&decoded);
        let mut n = Node::leaf(String::new(), value);
        n.meta = Some(meta.into());
        n.origin = Some(Origin { file: self.file.to_string(), start, end });
        n
    }
}

/// Gives a freshly parsed subtree its place in the tree. Paths inside it were
/// built relative to its own root.
fn reroot(node: &mut Node, prefix: &str) {
    node.path = if node.path.is_empty() { prefix.to_string() } else { format!("{prefix}/{}", node.path) };
    for c in &mut node.children {
        reroot(c, prefix);
    }
}

/// What a text value is. Only text that prints back exactly as it was is
/// treated as a number, so editing never reformats a value the user left alone.
fn typed(text: &str) -> (Value, &'static str) {
    match text {
        "true" => return (Value::Bool(true), "xml bool"),
        "false" => return (Value::Bool(false), "xml bool"),
        _ => {}
    }
    if let Ok(i) = text.parse::<i64>() {
        if i.to_string() == text {
            return (Value::Int(i), "xml int");
        }
    }
    if text.contains('.') && text.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'e' | b'E' | b'+')) {
        if let Ok(f) = text.parse::<f64>() {
            if f.is_finite() {
                return (Value::Float(f), "xml float");
            }
        }
    }
    (Value::Str(text.to_string()), "xml string")
}

fn unescape(text: &str) -> Option<String> {
    if !text.contains('&') {
        return Some(text.to_string());
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(';')? + at;
        let ent = &rest[at + 1..end];
        match ent {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = match ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => ent.strip_prefix('#')?.parse().ok()?,
                };
                out.push(char::from_u32(code)?);
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

impl XmlDoc {
    pub fn parse(bytes: Vec<u8>, file: &str) -> Result<Self> {
        let mut p = Parser { s: &bytes, i: if bytes.starts_with(BOM) { BOM.len() } else { 0 }, file };
        p.misc()?;
        let (name, mut root) = p.element(0)?;
        p.misc()?;
        if p.i != bytes.len() {
            return Err(corrupt("unexpected data after the XML"));
        }
        root.summary.get_or_insert(name);
        let info = DocInfo {
            format: "xml",
            engine: "XML".into(),
            container: "XML".into(),
            game_title: None,
            notes: Vec::new(),
            signature: crate::Signing::None,
        };
        Ok(XmlDoc { tree: Tree::new(root), bytes, file: file.to_string(), info })
    }
}

impl SaveFormat for XmlFormat {
    fn id(&self) -> &'static str {
        "xml"
    }

    fn detect(&self, _path: &Path, bytes: &[u8]) -> bool {
        let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
        let lead = body.iter().position(|b| !b.is_ascii_whitespace()).map_or(&body[..0], |p| &body[p..]);
        (lead.starts_with(b"<?xml") || lead.starts_with(b"<")) && XmlDoc::parse(bytes.to_vec(), "").is_ok()
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        Ok(Box::new(XmlDoc::parse(bytes.to_vec(), &crate::file_name(ctx.path))?))
    }
}

impl SaveDoc for XmlDoc {
    fn info(&self) -> &DocInfo {
        &self.info
    }

    fn tree(&self) -> &Tree {
        &self.tree
    }

    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        let node = self.tree.find(path).ok_or_else(|| FormatError::NoPath(path.into()))?;
        let (Some(old), Some(origin)) = (&node.value, &node.origin) else {
            return Err(FormatError::NoPath(path.into()));
        };
        if old.kind() != value.kind() {
            return Err(emend_tree::ValueError::NotEditable.into());
        }
        let text = match value {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) if f.is_finite() => emend_tree::float_text(*f),
            Value::Float(_) => return Err(emend_tree::ValueError::NotFloat.into()),
            Value::Str(s) => escape(s),
        };
        let mut bytes = Vec::with_capacity(self.bytes.len() + text.len());
        bytes.extend_from_slice(&self.bytes[..origin.start]);
        bytes.extend_from_slice(text.as_bytes());
        bytes.extend_from_slice(&self.bytes[origin.end..]);
        *self = XmlDoc::parse(bytes, &self.file)?;
        Ok(())
    }

    fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(self.bytes.clone())
    }

    fn payload(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<PlayerData xmlns:xsi=\"x\">\r\n  <Name>Mike &amp; Co</Name>\r\n  <Money>13404</Money>\r\n  <Alive>true</Alive>\r\n  <Luck>0.50</Luck>\r\n  <Items>\r\n    <Item><Id>1</Id></Item>\r\n    <Item><Id>2</Id></Item>\r\n  </Items>\r\n  <Note/>\r\n</PlayerData>";

    #[test]
    fn reads_values_and_repeated_elements() {
        let doc = XmlDoc::parse(SAMPLE.as_bytes().to_vec(), "t").unwrap();
        let t = doc.tree();
        assert_eq!(t.find("Name").unwrap().value, Some(Value::Str("Mike & Co".into())));
        assert_eq!(t.find("Money").unwrap().value, Some(Value::Int(13404)));
        assert_eq!(t.find("Alive").unwrap().value, Some(Value::Bool(true)));
        assert_eq!(t.find("Luck").unwrap().value, Some(Value::Float(0.5)));
        assert_eq!(t.find("Items/Item#1/Id").unwrap().value, Some(Value::Int(2)));
        assert_eq!(t.find("Note").unwrap().kind, Kind::Opaque);
    }

    #[test]
    fn edits_only_the_text() {
        let mut doc = XmlDoc::parse(SAMPLE.as_bytes().to_vec(), "t").unwrap();
        doc.set_value("Money", &Value::Int(1)).unwrap();
        doc.set_value("Name", &Value::Str("A<B".into())).unwrap();
        doc.set_value("Alive", &Value::Bool(false)).unwrap();
        let expected = SAMPLE.replace("13404", "1").replace("Mike &amp; Co", "A&lt;B").replace(">true<", ">false<");
        assert_eq!(String::from_utf8(doc.to_bytes().unwrap()).unwrap(), expected);
    }

    #[test]
    fn rejects_broken_xml() {
        for bad in ["<a><b></a>", "<a>", "<a></a>x", "plain text"] {
            assert!(XmlDoc::parse(bad.as_bytes().to_vec(), "t").is_err(), "{bad}");
        }
    }

    #[test]
    fn round_trips_unchanged() {
        let path = Path::new("x.sav");
        let doc = crate::open_with(path, SAMPLE.as_bytes(), None).unwrap();
        crate::verify_roundtrip(path, doc.as_ref()).unwrap();
    }
}
