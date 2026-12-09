//! The typed save tree shared by every parser, the classifier and the UI.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Bool,
    Int,
    Float,
    Str,
    List,
    Map,
    Object,
    Opaque,
}

impl Kind {
    pub fn is_leaf(self) -> bool {
        matches!(self, Kind::Bool | Kind::Int | Kind::Float | Kind::Str | Kind::Opaque)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "v")]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ValueError {
    #[error("expected true or false")]
    NotBool,
    #[error("expected a whole number")]
    NotInt,
    #[error("expected a number")]
    NotFloat,
    #[error("this value cannot be edited")]
    NotEditable,
}

impl Value {
    pub fn kind(&self) -> Kind {
        match self {
            Value::Bool(_) => Kind::Bool,
            Value::Int(_) => Kind::Int,
            Value::Float(_) => Kind::Float,
            Value::Str(_) => Kind::Str,
        }
    }

    /// Display text. Floats always carry a decimal point so they never read as ints.
    pub fn text(&self) -> String {
        match self {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => float_text(*f),
            Value::Str(s) => s.clone(),
        }
    }

    /// Parses user input as a value of `kind`. The kind never changes: that is the
    /// type preservation rule.
    pub fn parse_as(kind: Kind, text: &str) -> Result<Value, ValueError> {
        let t = text.trim();
        match kind {
            Kind::Bool => match t.to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "yes" => Ok(Value::Bool(true)),
                "false" | "0" | "off" | "no" => Ok(Value::Bool(false)),
                _ => Err(ValueError::NotBool),
            },
            Kind::Int => t
                .replace(['_', ','], "")
                .parse::<i64>()
                .map(Value::Int)
                .map_err(|_| ValueError::NotInt),
            Kind::Float => match t.replace(['_', ','], "").parse::<f64>() {
                Ok(f) if f.is_finite() => Ok(Value::Float(f)),
                _ => Err(ValueError::NotFloat),
            },
            Kind::Str => Ok(Value::Str(text.to_string())),
            _ => Err(ValueError::NotEditable),
        }
    }
}

pub fn float_text(f: f64) -> String {
    let s = f.to_string();
    if f.is_finite() && !s.contains(['.', 'e', 'E']) {
        format!("{s}.0")
    } else {
        s
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

/// Where a node came from: a file (or zip entry) and a byte span inside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub file: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub path: String,
    pub kind: Kind,
    /// Present on editable leaves only.
    pub value: Option<Value>,
    /// Short description for objects and opaque nodes, such as a class name.
    pub summary: Option<String>,
    /// A name the game itself gives this node, such as an RPG Maker variable name.
    pub label: Option<String>,
    /// Encoding detail the writer relies on, such as a pickle opcode.
    pub meta: Option<String>,
    pub origin: Option<Origin>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(path: String, kind: Kind) -> Self {
        Node {
            path,
            kind,
            value: None,
            summary: None,
            label: None,
            meta: None,
            origin: None,
            children: Vec::new(),
        }
    }

    pub fn leaf(path: String, value: Value) -> Self {
        let mut n = Node::new(path, value.kind());
        n.value = Some(value);
        n
    }

    pub fn opaque(path: String, summary: impl Into<String>) -> Self {
        let mut n = Node::new(path, Kind::Opaque);
        n.summary = Some(summary.into());
        n
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn is_editable(&self) -> bool {
        self.value.is_some()
    }

    /// Text shown in a value cell.
    pub fn text(&self) -> String {
        if let Some(v) = &self.value {
            return v.text();
        }
        if let Some(s) = &self.summary {
            return s.clone();
        }
        match self.kind {
            Kind::List => format!("[{} items]", self.children.len()),
            Kind::Map => format!("{{{} keys}}", self.children.len()),
            _ => String::new(),
        }
    }

    /// Depth-first walk over every node.
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Node)) {
        f(self);
        for c in &self.children {
            c.walk(f);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    pub root: Node,
}

impl Tree {
    pub fn new(root: Node) -> Self {
        Tree { root }
    }

    /// Variables as the editor lists them: scalar leaves, plus objects, opaque
    /// nodes and empty containers so that nothing in the save is hidden.
    pub fn variables(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        for c in &self.root.children {
            c.walk(&mut |n| {
                if n.kind.is_leaf() || n.children.is_empty() {
                    out.push(n);
                }
            });
        }
        out
    }

    pub fn find(&self, path: &str) -> Option<&Node> {
        let mut found = None;
        self.root.walk(&mut |n| {
            if found.is_none() && n.path == path {
                found = Some(n);
            }
        });
        found
    }
}

/// One variable that differs between two trees. A missing side means the
/// variable was added or removed.
#[derive(Debug)]
pub struct Diff<'a> {
    pub path: &'a str,
    pub before: Option<&'a Node>,
    pub after: Option<&'a Node>,
}

/// Variables whose kind or shown value differs, in the order of `after`,
/// followed by the ones only `before` has. Paths are matched against every
/// node, so a list that filled up is not reported as gone.
pub fn diff<'a>(before: &'a Tree, after: &'a Tree) -> Vec<Diff<'a>> {
    fn index(t: &Tree) -> std::collections::HashMap<&str, &Node> {
        let mut m = std::collections::HashMap::new();
        t.root.walk(&mut |n| {
            m.insert(n.path.as_str(), n);
        });
        m
    }
    let (old, new) = (index(before), index(after));
    let moved = |a: &Node, b: &Node| a.kind != b.kind || a.text() != b.text();
    let mut out = Vec::new();
    for n in after.variables() {
        match old.get(n.path.as_str()) {
            Some(o) if !moved(o, n) => {}
            o => out.push(Diff { path: &n.path, before: o.copied(), after: Some(n) }),
        }
    }
    for o in before.variables() {
        match new.get(o.path.as_str()) {
            None => out.push(Diff { path: &o.path, before: Some(o), after: None }),
            // Still a variable in `after`: already handled above.
            Some(n) if n.kind.is_leaf() || n.children.is_empty() => {}
            Some(n) if moved(o, n) => out.push(Diff { path: &o.path, before: Some(o), after: Some(n) }),
            Some(_) => {}
        }
    }
    out
}

/// Appends one path segment, escaping `~` and `/` the way JSON Pointer does.
pub fn join(parent: &str, segment: &str) -> String {
    let seg = segment.replace('~', "~0").replace('/', "~1");
    if parent.is_empty() {
        seg
    } else {
        format!("{parent}/{seg}")
    }
}

/// The last segment of a path, unescaped.
pub fn last_segment(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .replace("~1", "/")
        .replace("~0", "~")
}

/// The single edit v1 supports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetValue {
    pub path: String,
    pub value: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_keeps_kind() {
        assert_eq!(Value::parse_as(Kind::Int, "50,000"), Ok(Value::Int(50000)));
        assert_eq!(Value::parse_as(Kind::Int, "1.5"), Err(ValueError::NotInt));
        assert_eq!(Value::parse_as(Kind::Bool, "On"), Ok(Value::Bool(true)));
        assert_eq!(Value::parse_as(Kind::Float, "2"), Ok(Value::Float(2.0)));
        assert_eq!(Value::parse_as(Kind::Opaque, "x"), Err(ValueError::NotEditable));
    }

    #[test]
    fn float_text_has_point() {
        assert_eq!(float_text(1.0), "1.0");
        assert_eq!(float_text(0.25), "0.25");
    }

    fn tree(vars: &[(&str, Value)]) -> Tree {
        let mut root = Node::new(String::new(), Kind::Map);
        root.children = vars.iter().map(|(p, v)| Node::leaf(p.to_string(), v.clone())).collect();
        Tree::new(root)
    }

    #[test]
    fn diff_lists_what_moved() {
        let before = tree(&[("gold", Value::Int(100)), ("day", Value::Int(3)), ("old", Value::Bool(true))]);
        let after = tree(&[("gold", Value::Int(150)), ("day", Value::Int(3)), ("met", Value::Bool(true))]);
        let d = diff(&before, &after);
        let summary: Vec<_> = d
            .iter()
            .map(|c| (c.path, c.before.map(Node::text), c.after.map(Node::text)))
            .collect();
        assert_eq!(
            summary,
            [
                ("gold", Some("100".into()), Some("150".into())),
                ("met", None, Some("true".into())),
                ("old", Some("true".into()), None),
            ]
        );
    }

    #[test]
    fn diff_ignores_a_list_that_filled_up() {
        let mut empty = Node::new("seen".into(), Kind::List);
        empty.summary = Some("RevertableList".into());
        let mut full = empty.clone();
        full.children.push(Node::leaf("seen/0".into(), Value::Str("cafe".into())));
        let before = Tree::new(Node { children: vec![empty], ..Node::new(String::new(), Kind::Map) });
        let after = Tree::new(Node { children: vec![full], ..Node::new(String::new(), Kind::Map) });
        let d = diff(&before, &after);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].path, d[0].before.is_none()), ("seen/0", true));
    }

    #[test]
    fn diff_sees_kind_changes() {
        let before = tree(&[("x", Value::Int(1))]);
        let after = tree(&[("x", Value::Float(1.0))]);
        assert_eq!(diff(&before, &after).len(), 1);
        assert!(diff(&after, &after).is_empty());
    }

    #[test]
    fn join_escapes() {
        assert_eq!(join("store", "a/b~c"), "store/a~1b~0c");
        assert_eq!(last_segment("store/a~1b~0c"), "a/b~c");
    }
}
