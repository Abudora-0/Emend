//! .NET BinaryFormatter streams (MS-NRBF), which Unity games use for saves.
//! Nothing is deserialized or run. Every primitive and string keeps the byte
//! span it came from, and an edit splices only that span.

use crate::{corrupt, DocInfo, FormatError, ReadContext, Result, SaveDoc, SaveFormat};
use emend_tree::{join, Kind, Node, Origin, Tree, Value};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

const MAX_DEPTH: usize = 128;
/// Runs of nulls longer than this are skipped instead of listed.
const MAX_NULL_NODES: usize = 64;
/// Magic for the stream header record: type 0, root id 1, header id -1,
/// version 1.0.
const HEADER: [u8; 17] = [0, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 1, 0, 0, 0, 0, 0, 0, 0];

pub struct NrbfFormat;

pub struct NrbfDoc {
    bytes: Vec<u8>,
    file: String,
    tree: Tree,
    info: DocInfo,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Prim {
    Bool,
    Byte,
    Char,
    Decimal,
    Double,
    I16,
    I32,
    I64,
    SByte,
    Single,
    TimeSpan,
    DateTime,
    U16,
    U32,
    U64,
    Null,
    Str,
}

impl Prim {
    fn from_code(c: u8) -> Result<Prim> {
        Ok(match c {
            1 => Prim::Bool,
            2 => Prim::Byte,
            3 => Prim::Char,
            5 => Prim::Decimal,
            6 => Prim::Double,
            7 => Prim::I16,
            8 => Prim::I32,
            9 => Prim::I64,
            10 => Prim::SByte,
            11 => Prim::Single,
            12 => Prim::TimeSpan,
            13 => Prim::DateTime,
            14 => Prim::U16,
            15 => Prim::U32,
            16 => Prim::U64,
            17 => Prim::Null,
            18 => Prim::Str,
            _ => return Err(corrupt(format!("unknown primitive type {c}"))),
        })
    }

    fn name(self) -> &'static str {
        match self {
            Prim::Bool => "bool",
            Prim::Byte => "byte",
            Prim::Char => "char",
            Prim::Decimal => "decimal",
            Prim::Double => "double",
            Prim::I16 => "short",
            Prim::I32 => "int",
            Prim::I64 => "long",
            Prim::SByte => "sbyte",
            Prim::Single => "float",
            Prim::TimeSpan => "timespan",
            Prim::DateTime => "datetime",
            Prim::U16 => "ushort",
            Prim::U32 => "uint",
            Prim::U64 => "ulong",
            Prim::Null => "null",
            Prim::Str => "string",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum BType {
    Prim(Prim),
    Str,
    Obj,
    SysClass,
    Class,
    ObjArray,
    StrArray,
    PrimArray,
}

struct ClassMeta {
    name: String,
    members: Vec<String>,
    types: Vec<BType>,
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    file: &'a str,
    classes: HashMap<i32, Rc<ClassMeta>>,
    defined: HashMap<i32, String>,
    libraries: Vec<String>,
}

enum Item {
    Node(Node),
    Nulls(usize),
    End,
}

impl<'a> Parser<'a> {
    fn new(s: &'a [u8], file: &'a str) -> Self {
        Parser { s, i: 0, file, classes: HashMap::new(), defined: HashMap::new(), libraries: Vec::new() }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.i.checked_add(n).filter(|&e| e <= self.s.len()).ok_or_else(|| corrupt("the stream ends early"))?;
        let out = &self.s[self.i..end];
        self.i = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn count(&mut self) -> Result<usize> {
        usize::try_from(self.i32()?).map_err(|_| corrupt("negative length"))
    }

    /// A length-prefixed string. The prefix is a 7-bit varint.
    fn string(&mut self) -> Result<String> {
        let mut len = 0usize;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            len |= ((b & 0x7f) as usize) << shift;
            if b & 0x80 == 0 {
                let bytes = self.take(len)?;
                return String::from_utf8(bytes.to_vec()).map_err(|_| corrupt("a string is not UTF-8"));
            }
        }
        Err(corrupt("string length is too long"))
    }

    fn origin(&self, start: usize) -> Option<Origin> {
        Some(Origin { file: self.file.to_string(), start, end: self.i })
    }

    fn primitive(&mut self, kind: Prim, path: String) -> Result<Node> {
        let start = self.i;
        let (value, meta) = match kind {
            Prim::Bool => (Some(Value::Bool(self.u8()? != 0)), kind),
            Prim::Byte => (Some(Value::Int(self.u8()? as i64)), kind),
            Prim::SByte => (Some(Value::Int(self.u8()? as i8 as i64)), kind),
            Prim::I16 => (Some(Value::Int(i16::from_le_bytes(self.take(2)?.try_into().unwrap()) as i64)), kind),
            Prim::U16 => (Some(Value::Int(u16::from_le_bytes(self.take(2)?.try_into().unwrap()) as i64)), kind),
            Prim::I32 => (Some(Value::Int(self.i32()? as i64)), kind),
            Prim::U32 => (Some(Value::Int(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as i64)), kind),
            Prim::I64 => (Some(Value::Int(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))), kind),
            Prim::U64 => {
                let v = u64::from_le_bytes(self.take(8)?.try_into().unwrap());
                (i64::try_from(v).ok().map(Value::Int), kind)
            }
            Prim::Single => {
                let f = f32::from_le_bytes(self.take(4)?.try_into().unwrap());
                // Shortest text that reads back as the same f32, so 0.1 stays 0.1.
                let shown = f.to_string().parse::<f64>().unwrap_or(f as f64);
                (f.is_finite().then_some(Value::Float(shown)), kind)
            }
            Prim::Double => {
                let f = f64::from_le_bytes(self.take(8)?.try_into().unwrap());
                (f.is_finite().then_some(Value::Float(f)), kind)
            }
            Prim::Char => {
                let first = self.u8()?;
                let extra = match first {
                    0x00..=0x7f => 0,
                    0xc0..=0xdf => 1,
                    0xe0..=0xef => 2,
                    0xf0..=0xf7 => 3,
                    _ => return Err(corrupt("bad character")),
                };
                self.take(extra)?;
                (None, kind)
            }
            Prim::Decimal => {
                self.string()?;
                (None, kind)
            }
            Prim::TimeSpan | Prim::DateTime => {
                self.take(8)?;
                (None, kind)
            }
            Prim::Str => {
                let s = self.string()?;
                let mut n = Node::leaf(path, Value::Str(s));
                n.meta = Some("nrbf string".into());
                n.origin = self.origin(start);
                return Ok(n);
            }
            Prim::Null => (None, kind),
        };
        let mut n = match value {
            Some(v) => {
                let mut n = Node::leaf(path, v);
                n.meta = Some(format!("nrbf {}", meta.name()));
                n
            }
            None => Node::opaque(path, meta.name()),
        };
        n.origin = self.origin(start);
        Ok(n)
    }

    fn primitive_type(&mut self) -> Result<Prim> {
        Prim::from_code(self.u8()?)
    }

    fn item(&mut self, path: &str, depth: usize) -> Result<Item> {
        if depth > MAX_DEPTH {
            return Err(corrupt("the data nests too deeply"));
        }
        loop {
            let kind = self.u8()?;
            return Ok(match kind {
                // BinaryLibrary: remembered, then the next record is the item.
                12 => {
                    self.i32()?;
                    let name = self.string()?;
                    self.libraries.push(name);
                    continue;
                }
                1 => {
                    let id = self.i32()?;
                    let meta_id = self.i32()?;
                    let meta = self.classes.get(&meta_id).cloned().ok_or_else(|| corrupt("a class is used before it is defined"))?;
                    Item::Node(self.object(id, meta, path, depth)?)
                }
                4 | 5 => {
                    let id = self.i32()?;
                    let name = self.string()?;
                    let n = self.count()?;
                    let members = (0..n).map(|_| self.string()).collect::<Result<Vec<_>>>()?;
                    let types = self.member_types(n)?;
                    if kind == 5 {
                        self.i32()?;
                    }
                    let meta = Rc::new(ClassMeta { name, members, types });
                    self.classes.insert(id, meta.clone());
                    Item::Node(self.object(id, meta, path, depth)?)
                }
                2 | 3 => return Err(FormatError::Unsupported("a class without member types".into())),
                6 => {
                    let id = self.i32()?;
                    self.defined.insert(id, path.to_string());
                    Item::Node(self.primitive(Prim::Str, path.to_string())?)
                }
                7 => Item::Node(self.binary_array(path, depth)?),
                8 => {
                    let p = self.primitive_type()?;
                    Item::Node(self.primitive(p, path.to_string())?)
                }
                9 => {
                    let id = self.i32()?;
                    // An object can be defined after the field that points at it;
                    // `resolve_refs` names its place once the whole stream is read.
                    let mut n = Node::opaque(path.to_string(), format!("object {id}"));
                    n.meta = Some(format!("nrbf ref {id}"));
                    Item::Node(n)
                }
                10 => Item::Nulls(1),
                13 => Item::Nulls(self.u8()? as usize),
                14 => Item::Nulls(self.count()?),
                15 => {
                    let id = self.i32()?;
                    let len = self.count()?;
                    let p = self.primitive_type()?;
                    self.defined.insert(id, path.to_string());
                    let mut node = Node::new(path.to_string(), Kind::List);
                    node.meta = Some(format!("nrbf id {id}"));
                    node.summary = Some(format!("{}[{len}]", p.name()));
                    for k in 0..len {
                        node.children.push(self.primitive(p, join(path, &k.to_string()))?);
                    }
                    Item::Node(node)
                }
                16 | 17 => {
                    let id = self.i32()?;
                    let len = self.count()?;
                    self.defined.insert(id, path.to_string());
                    let mut node = Node::new(path.to_string(), Kind::List);
                    node.meta = Some(format!("nrbf id {id}"));
                    node.summary = Some(format!("{}[{len}]", if kind == 17 { "string" } else { "object" }));
                    self.elements(&mut node, len, depth)?;
                    Item::Node(node)
                }
                11 => Item::End,
                other => return Err(corrupt(format!("unknown record type {other}"))),
            });
        }
    }

    fn member_types(&mut self, n: usize) -> Result<Vec<BType>> {
        let codes = self.take(n)?.to_vec();
        let mut out = Vec::with_capacity(n);
        for c in codes {
            out.push(match c {
                0 => BType::Prim(Prim::Null),
                1 => BType::Str,
                2 => BType::Obj,
                3 => BType::SysClass,
                4 => BType::Class,
                5 => BType::ObjArray,
                6 => BType::StrArray,
                7 => BType::PrimArray,
                _ => return Err(corrupt("unknown member type")),
            });
        }
        // Extra info follows for every member, in order.
        for t in &mut out {
            match t {
                BType::Prim(p) => *p = self.primitive_type()?,
                BType::PrimArray => {
                    self.primitive_type()?;
                }
                BType::SysClass => {
                    self.string()?;
                }
                BType::Class => {
                    self.string()?;
                    self.i32()?;
                }
                _ => {}
            }
        }
        Ok(out)
    }

    fn object(&mut self, id: i32, meta: Rc<ClassMeta>, path: &str, depth: usize) -> Result<Node> {
        self.defined.insert(id, path.to_string());
        let mut node = Node::new(path.to_string(), Kind::Object);
        node.meta = Some(format!("nrbf id {id}"));
        node.summary = Some(short_class(&meta.name));
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (name, ty) in meta.members.iter().zip(&meta.types) {
            let mut seg = pretty_member(name);
            let dup = seen.entry(seg.clone()).or_insert(0);
            *dup += 1;
            if *dup > 1 {
                seg = format!("{seg}#{dup}");
            }
            let child_path = join(path, &seg);
            match ty {
                BType::Prim(p) => node.children.push(self.primitive(*p, child_path)?),
                _ => match self.item(&child_path, depth + 1)? {
                    Item::Node(n) => node.children.push(n),
                    Item::Nulls(c) => {
                        for _ in 0..c.min(1) {
                            node.children.push(Node::opaque(child_path.clone(), "null"));
                        }
                    }
                    Item::End => return Err(corrupt("the stream ends inside an object")),
                },
            }
        }
        Ok(node)
    }

    /// Reads `len` array slots, expanding runs of nulls.
    fn elements(&mut self, node: &mut Node, len: usize, depth: usize) -> Result<()> {
        let mut k = 0;
        while k < len {
            let path = join(&node.path, &k.to_string());
            match self.item(&path, depth + 1)? {
                Item::Node(n) => {
                    node.children.push(n);
                    k += 1;
                }
                Item::Nulls(c) => {
                    if c == 0 || k + c > len {
                        return Err(corrupt("a run of nulls overshoots its array"));
                    }
                    if c <= MAX_NULL_NODES {
                        for j in 0..c {
                            node.children.push(Node::opaque(join(&node.path, &(k + j).to_string()), "null"));
                        }
                    }
                    k += c;
                }
                Item::End => return Err(corrupt("the stream ends inside an array")),
            }
        }
        Ok(())
    }

    fn binary_array(&mut self, path: &str, depth: usize) -> Result<Node> {
        let id = self.i32()?;
        let array_type = self.u8()?;
        let rank = self.count()?;
        if rank == 0 || rank > 32 {
            return Err(corrupt("bad array rank"));
        }
        let mut total = 1usize;
        for _ in 0..rank {
            total = total.checked_mul(self.count()?).ok_or_else(|| corrupt("array is too large"))?;
        }
        if array_type >= 3 {
            for _ in 0..rank {
                self.i32()?;
            }
        }
        let code = self.u8()?;
        let elem = match code {
            0 => {
                // Primitive items follow with no record headers.
                BType::Prim(Prim::Null)
            }
            1 => BType::Str,
            2 => BType::Obj,
            3 => BType::SysClass,
            4 => BType::Class,
            5 => BType::ObjArray,
            6 => BType::StrArray,
            7 => BType::PrimArray,
            _ => return Err(corrupt("unknown array element type")),
        };
        let prim = match elem {
            BType::Prim(_) => Some(self.primitive_type()?),
            BType::PrimArray => {
                self.primitive_type()?;
                None
            }
            BType::SysClass => {
                self.string()?;
                None
            }
            BType::Class => {
                self.string()?;
                self.i32()?;
                None
            }
            _ => None,
        };
        self.defined.insert(id, path.to_string());
        let mut node = Node::new(path.to_string(), Kind::List);
        node.meta = Some(format!("nrbf id {id}"));
        node.summary = Some(format!("array[{total}]"));
        match prim {
            Some(p) => {
                for k in 0..total {
                    node.children.push(self.primitive(p, join(path, &k.to_string()))?);
                }
            }
            None => self.elements(&mut node, total, depth)?,
        }
        Ok(node)
    }

    fn document(&mut self) -> Result<Node> {
        if !self.s.starts_with(&HEADER) {
            return Err(corrupt("not a BinaryFormatter stream"));
        }
        self.i = HEADER.len();
        let mut root: Option<Node> = None;
        let mut extras: Vec<Node> = Vec::new();
        loop {
            let path = if root.is_none() { String::new() } else { format!("#{}", self.i) };
            match self.item(&path, 0)? {
                Item::End => break,
                Item::Node(n) => match root {
                    None => root = Some(n),
                    Some(_) => extras.push(n),
                },
                Item::Nulls(_) => {}
            }
        }
        let mut root = root.ok_or_else(|| corrupt("the stream holds no object"))?;
        graft(&mut root, extras, &self.defined);
        resolve_refs(&mut root, &self.defined);
        Ok(root)
    }
}

/// An object that is defined after the field pointing at it sits at the end
/// of the stream. Moves it into that field, so the data reads where it is used.
fn graft(root: &mut Node, extras: Vec<Node>, defined: &HashMap<i32, String>) {
    let mut pending: Vec<(i32, Node)> = Vec::new();
    for n in extras {
        match defined.iter().find(|(_, p)| **p == n.path) {
            Some((id, _)) => pending.push((*id, n)),
            None => root.children.push(n),
        }
    }
    loop {
        let before = pending.len();
        let mut rest = Vec::new();
        for (id, n) in pending {
            match ref_slot(root, id) {
                Some(slot) => {
                    let to = slot.path.clone();
                    *slot = repath(n, &to);
                }
                None => rest.push((id, n)),
            }
        }
        pending = rest;
        if pending.is_empty() || pending.len() == before {
            break;
        }
    }
    root.children.extend(pending.into_iter().map(|(_, n)| n));
}

fn ref_slot(node: &mut Node, id: i32) -> Option<&mut Node> {
    if node.meta.as_deref().and_then(|m| m.strip_prefix("nrbf ref ")).and_then(|n| n.parse::<i32>().ok()) == Some(id) {
        return Some(node);
    }
    node.children.iter_mut().find_map(|c| ref_slot(c, id))
}

/// Moves a subtree from one path prefix to another. Byte spans do not change.
fn repath(mut node: Node, to: &str) -> Node {
    fn go(n: &mut Node, from: &str, to: &str) {
        n.path = format!("{to}{}", &n.path[from.len()..]);
        for c in &mut n.children {
            go(c, from, to);
        }
    }
    let from = node.path.clone();
    go(&mut node, &from, to);
    node
}

/// Points every remaining reference at the place its object ended up.
fn resolve_refs(root: &mut Node, defined: &HashMap<i32, String>) {
    fn places(n: &Node, out: &mut HashMap<i32, String>) {
        if let Some(id) = n.meta.as_deref().and_then(|m| m.strip_prefix("nrbf id ")).and_then(|v| v.parse().ok()) {
            out.insert(id, n.path.clone());
        }
        for c in &n.children {
            places(c, out);
        }
    }
    fn fix(n: &mut Node, at: &HashMap<i32, String>) {
        let id = n.meta.as_deref().and_then(|m| m.strip_prefix("nrbf ref ")).and_then(|v| v.parse::<i32>().ok());
        if let Some(path) = id.and_then(|id| at.get(&id)) {
            n.summary = Some(if path.is_empty() { "the root object".into() } else { format!("same as {path}") });
        }
        for c in &mut n.children {
            fix(c, at);
        }
    }
    let mut at = defined.clone();
    places(root, &mut at);
    fix(root, &at);
}

/// `Game.Data.SaveData, Assembly-CSharp` reads as `SaveData`; generics keep
/// only their outer name.
fn short_class(name: &str) -> String {
    let base = name.split(['`', ',']).next().unwrap_or(name);
    base.rsplit(['.', '+']).next().unwrap_or(base).to_string()
}

/// C# auto-properties are stored as `<Gold>k__BackingField`.
fn pretty_member(name: &str) -> String {
    name.strip_prefix('<').and_then(|n| n.strip_suffix(">k__BackingField")).unwrap_or(name).to_string()
}

fn lp_string(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 5);
    let mut n = s.len();
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
    out.extend_from_slice(s.as_bytes());
    out
}

/// The bytes a new value takes, for the type the node already has.
fn encode(kind: &str, value: &Value) -> Result<Vec<u8>> {
    let range = |lo: i128, hi: i128, v: i64| {
        if (lo..=hi).contains(&(v as i128)) {
            Ok(())
        } else {
            Err(FormatError::Unsupported(format!("{v} does not fit a .NET {kind} ({lo} to {hi})")))
        }
    };
    Ok(match (kind, value) {
        ("string", Value::Str(s)) => lp_string(s),
        ("bool", Value::Bool(b)) => vec![*b as u8],
        ("byte", Value::Int(v)) => {
            range(0, 255, *v)?;
            vec![*v as u8]
        }
        ("sbyte", Value::Int(v)) => {
            range(-128, 127, *v)?;
            vec![*v as i8 as u8]
        }
        ("short", Value::Int(v)) => {
            range(i16::MIN as i128, i16::MAX as i128, *v)?;
            (*v as i16).to_le_bytes().to_vec()
        }
        ("ushort", Value::Int(v)) => {
            range(0, u16::MAX as i128, *v)?;
            (*v as u16).to_le_bytes().to_vec()
        }
        ("int", Value::Int(v)) => {
            range(i32::MIN as i128, i32::MAX as i128, *v)?;
            (*v as i32).to_le_bytes().to_vec()
        }
        ("uint", Value::Int(v)) => {
            range(0, u32::MAX as i128, *v)?;
            (*v as u32).to_le_bytes().to_vec()
        }
        ("long", Value::Int(v)) => v.to_le_bytes().to_vec(),
        ("ulong", Value::Int(v)) => {
            range(0, i64::MAX as i128, *v)?;
            (*v as u64).to_le_bytes().to_vec()
        }
        ("float", Value::Float(f)) if f.is_finite() => (*f as f32).to_le_bytes().to_vec(),
        ("double", Value::Float(f)) if f.is_finite() => f.to_le_bytes().to_vec(),
        _ => return Err(emend_tree::ValueError::NotEditable.into()),
    })
}

impl NrbfDoc {
    pub fn parse(bytes: Vec<u8>, file: &str) -> Result<Self> {
        let mut p = Parser::new(&bytes, file);
        let root = p.document()?;
        let unity = p.libraries.iter().any(|l| l.starts_with("Assembly-CSharp") || l.starts_with("UnityEngine"));
        let info = DocInfo {
            format: "nrbf",
            engine: if unity { "Unity (.NET)" } else { ".NET" }.into(),
            container: "BinaryFormatter".into(),
            game_title: None,
            notes: Vec::new(),
            signature: crate::Signing::None,
        };
        Ok(NrbfDoc { tree: Tree::new(root), bytes, file: file.to_string(), info })
    }
}

impl SaveFormat for NrbfFormat {
    fn id(&self) -> &'static str {
        "nrbf"
    }

    fn detect(&self, _path: &Path, bytes: &[u8]) -> bool {
        bytes.starts_with(&HEADER) && NrbfDoc::parse(bytes.to_vec(), "").is_ok()
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        Ok(Box::new(NrbfDoc::parse(bytes.to_vec(), &crate::file_name(ctx.path))?))
    }
}

impl SaveDoc for NrbfDoc {
    fn info(&self) -> &DocInfo {
        &self.info
    }

    fn tree(&self) -> &Tree {
        &self.tree
    }

    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        let node = self.tree.find(path).ok_or_else(|| FormatError::NoPath(path.into()))?;
        let (Some(old), Some(origin), Some(meta)) = (&node.value, &node.origin, &node.meta) else {
            return Err(FormatError::NoPath(path.into()));
        };
        if old.kind() != value.kind() {
            return Err(emend_tree::ValueError::NotEditable.into());
        }
        let kind = meta.strip_prefix("nrbf ").unwrap_or(meta);
        let new = encode(kind, value)?;
        let mut bytes = Vec::with_capacity(self.bytes.len() + new.len());
        bytes.extend_from_slice(&self.bytes[..origin.start]);
        bytes.extend_from_slice(&new);
        bytes.extend_from_slice(&self.bytes[origin.end..]);
        *self = NrbfDoc::parse(bytes, &self.file)?;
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

    fn lp(s: &str) -> Vec<u8> {
        lp_string(s)
    }

    /// A tiny stream: `class Save { int Gold; string Name; float Luck;
    /// int[] Slots; Save Next = null }`.
    fn sample() -> Vec<u8> {
        let mut b = HEADER.to_vec();
        // BinaryLibrary 2 "Assembly-CSharp"
        b.push(12);
        b.extend(2i32.to_le_bytes());
        b.extend(lp("Assembly-CSharp"));
        // ClassWithMembersAndTypes id 1
        b.push(5);
        b.extend(1i32.to_le_bytes());
        b.extend(lp("Game.Save"));
        b.extend(5i32.to_le_bytes());
        for m in ["<Gold>k__BackingField", "Name", "Luck", "Slots", "Next"] {
            b.extend(lp(m));
        }
        // types: Primitive, String, Primitive, PrimitiveArray, Class
        b.extend([0, 1, 0, 7, 4]);
        b.extend([8]); // Gold: int
        b.extend([11]); // Luck: float
        b.extend([8]); // Slots: int[]
        b.extend(lp("Game.Save"));
        b.extend(2i32.to_le_bytes());
        b.extend(2i32.to_le_bytes()); // library id
        // values
        b.extend(120i32.to_le_bytes());
        b.push(6); // BinaryObjectString id 3
        b.extend(3i32.to_le_bytes());
        b.extend(lp("Noa"));
        b.extend(0.1f32.to_le_bytes());
        b.push(15); // ArraySinglePrimitive id 4, 3 ints
        b.extend(4i32.to_le_bytes());
        b.extend(3i32.to_le_bytes());
        b.push(8);
        for v in [5i32, 6, 7] {
            b.extend(v.to_le_bytes());
        }
        b.push(10); // Next = null
        b.push(11);
        b
    }

    #[test]
    fn reads_classes_strings_and_arrays() {
        let doc = NrbfDoc::parse(sample(), "t").unwrap();
        let t = doc.tree();
        assert_eq!(doc.info().engine, "Unity (.NET)");
        assert_eq!(t.find("Gold").unwrap().value, Some(Value::Int(120)));
        assert_eq!(t.find("Name").unwrap().value, Some(Value::Str("Noa".into())));
        assert_eq!(t.find("Luck").unwrap().value, Some(Value::Float(0.1)));
        assert_eq!(t.find("Slots/2").unwrap().value, Some(Value::Int(7)));
        assert_eq!(t.root.summary.as_deref(), Some("Save"));
    }

    #[test]
    fn edits_splice_and_keep_the_rest() {
        let mut doc = NrbfDoc::parse(sample(), "t").unwrap();
        doc.set_value("Gold", &Value::Int(99999)).unwrap();
        doc.set_value("Name", &Value::Str("Noa the Bold".into())).unwrap();
        doc.set_value("Slots/0", &Value::Int(-1)).unwrap();
        doc.set_value("Luck", &Value::Float(2.5)).unwrap();
        let again = NrbfDoc::parse(doc.to_bytes().unwrap(), "t").unwrap();
        let t = again.tree();
        assert_eq!(t.find("Gold").unwrap().value, Some(Value::Int(99999)));
        assert_eq!(t.find("Name").unwrap().value, Some(Value::Str("Noa the Bold".into())));
        assert_eq!(t.find("Slots/0").unwrap().value, Some(Value::Int(-1)));
        assert_eq!(t.find("Slots/1").unwrap().value, Some(Value::Int(6)));
        assert_eq!(t.find("Luck").unwrap().value, Some(Value::Float(2.5)));
    }

    #[test]
    fn refuses_out_of_range_values() {
        let mut doc = NrbfDoc::parse(sample(), "t").unwrap();
        assert!(doc.set_value("Gold", &Value::Int(i64::from(i32::MAX) + 1)).is_err());
    }

    #[test]
    fn rejects_truncated_and_foreign_data() {
        let b = sample();
        assert!(NrbfDoc::parse(b[..b.len() - 5].to_vec(), "t").is_err());
        assert!(NrbfDoc::parse(b"not a stream at all".to_vec(), "t").is_err());
    }

    #[test]
    fn round_trips_unchanged() {
        let b = sample();
        let path = Path::new("x.dat");
        let doc = crate::open_with(path, &b, None).unwrap();
        crate::verify_roundtrip(path, doc.as_ref()).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), b);
    }
}
