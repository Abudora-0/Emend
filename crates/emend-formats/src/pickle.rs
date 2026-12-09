//! A Python pickle reader that never executes the pickle. Opcodes are walked on a
//! symbolic stack: classes stay names, REDUCE builds a placeholder object, and
//! every scalar remembers the opcode span it came from. An edit re-encodes that
//! one opcode and fixes the enclosing protocol 4 frame length.

use crate::{corrupt, Result};
use emend_tree::{join, Kind, Node, Origin, Value};
use std::collections::HashMap;

pub type Id = usize;

#[derive(Clone, Debug, PartialEq)]
pub struct OpRef {
    pub code: u8,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub enum PObj {
    None,
    Scalar { value: Value, op: OpRef },
    /// Something kept as is: bytes, very large ints, persistent ids.
    Other { text: String, op: Option<OpRef> },
    Tuple(Vec<Id>),
    List(Vec<Id>),
    Dict(Vec<(Id, Id)>),
    Set(Vec<Id>),
    Global(String, String),
    Inst {
        class: String,
        args: Option<Id>,
        state: Option<Id>,
        items: Vec<Id>,
        entries: Vec<(Id, Id)>,
    },
}

#[derive(Clone, Debug)]
struct Frame {
    len_pos: usize,
    body_start: usize,
    len: usize,
}

/// A class reference and the bytes that spell its name: a GLOBAL opcode, or
/// the string a STACK_GLOBAL took its name from.
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalRef {
    pub module: String,
    pub name: String,
    pub op: OpRef,
}

pub struct Pickle {
    pub proto: u8,
    pub objs: Vec<PObj>,
    pub root: Id,
    pub globals: Vec<GlobalRef>,
    frames: Vec<Frame>,
}

#[derive(Clone, Copy)]
enum Slot {
    Mark,
    Obj(Id),
}

mod op {
    pub const MARK: u8 = b'(';
    pub const STOP: u8 = b'.';
    pub const POP: u8 = b'0';
    pub const POP_MARK: u8 = b'1';
    pub const DUP: u8 = b'2';
    pub const FLOAT: u8 = b'F';
    pub const INT: u8 = b'I';
    pub const BININT: u8 = b'J';
    pub const BININT1: u8 = b'K';
    pub const LONG: u8 = b'L';
    pub const BININT2: u8 = b'M';
    pub const NONE: u8 = b'N';
    pub const PERSID: u8 = b'P';
    pub const BINPERSID: u8 = b'Q';
    pub const REDUCE: u8 = b'R';
    pub const STRING: u8 = b'S';
    pub const BINSTRING: u8 = b'T';
    pub const SHORT_BINSTRING: u8 = b'U';
    pub const UNICODE: u8 = b'V';
    pub const BINUNICODE: u8 = b'X';
    pub const APPEND: u8 = b'a';
    pub const BUILD: u8 = b'b';
    pub const GLOBAL: u8 = b'c';
    pub const DICT: u8 = b'd';
    pub const EMPTY_DICT: u8 = b'}';
    pub const APPENDS: u8 = b'e';
    pub const GET: u8 = b'g';
    pub const BINGET: u8 = b'h';
    pub const INST: u8 = b'i';
    pub const LONG_BINGET: u8 = b'j';
    pub const LIST: u8 = b'l';
    pub const EMPTY_LIST: u8 = b']';
    pub const OBJ: u8 = b'o';
    pub const PUT: u8 = b'p';
    pub const BINPUT: u8 = b'q';
    pub const LONG_BINPUT: u8 = b'r';
    pub const SETITEM: u8 = b's';
    pub const TUPLE: u8 = b't';
    pub const EMPTY_TUPLE: u8 = b')';
    pub const SETITEMS: u8 = b'u';
    pub const BINFLOAT: u8 = b'G';
    pub const PROTO: u8 = 0x80;
    pub const NEWOBJ: u8 = 0x81;
    pub const EXT1: u8 = 0x82;
    pub const EXT2: u8 = 0x83;
    pub const EXT4: u8 = 0x84;
    pub const TUPLE1: u8 = 0x85;
    pub const TUPLE2: u8 = 0x86;
    pub const TUPLE3: u8 = 0x87;
    pub const NEWTRUE: u8 = 0x88;
    pub const NEWFALSE: u8 = 0x89;
    pub const LONG1: u8 = 0x8a;
    pub const LONG4: u8 = 0x8b;
    pub const BINBYTES: u8 = b'B';
    pub const SHORT_BINBYTES: u8 = b'C';
    pub const SHORT_BINUNICODE: u8 = 0x8c;
    pub const BINUNICODE8: u8 = 0x8d;
    pub const BINBYTES8: u8 = 0x8e;
    pub const EMPTY_SET: u8 = 0x8f;
    pub const ADDITEMS: u8 = 0x90;
    pub const FROZENSET: u8 = 0x91;
    pub const NEWOBJ_EX: u8 = 0x92;
    pub const STACK_GLOBAL: u8 = 0x93;
    pub const MEMOIZE: u8 = 0x94;
    pub const FRAME: u8 = 0x95;
    pub const BYTEARRAY8: u8 = 0x96;
    pub const NEXT_BUFFER: u8 = 0x97;
    pub const READONLY_BUFFER: u8 = 0x98;
}

pub fn op_name(code: u8) -> &'static str {
    use op::*;
    match code {
        FLOAT => "FLOAT",
        INT => "INT",
        BININT => "BININT",
        BININT1 => "BININT1",
        BININT2 => "BININT2",
        LONG => "LONG",
        LONG1 => "LONG1",
        LONG4 => "LONG4",
        STRING => "STRING",
        BINSTRING => "BINSTRING",
        SHORT_BINSTRING => "SHORT_BINSTRING",
        UNICODE => "UNICODE",
        BINUNICODE => "BINUNICODE",
        SHORT_BINUNICODE => "SHORT_BINUNICODE",
        BINUNICODE8 => "BINUNICODE8",
        BINFLOAT => "BINFLOAT",
        NEWTRUE => "NEWTRUE",
        NEWFALSE => "NEWFALSE",
        _ => "opcode",
    }
}

struct Vm<'a> {
    data: &'a [u8],
    pos: usize,
    proto: u8,
    objs: Vec<PObj>,
    stack: Vec<Slot>,
    memo: HashMap<u32, Id>,
    frames: Vec<Frame>,
    globals: Vec<GlobalRef>,
}

impl Pickle {
    pub fn parse(data: &[u8]) -> Result<Pickle> {
        let mut vm = Vm {
            data,
            pos: 0,
            proto: 0,
            objs: Vec::new(),
            stack: Vec::new(),
            memo: HashMap::new(),
            frames: Vec::new(),
            globals: Vec::new(),
        };
        let root = vm.run()?;
        Ok(Pickle { proto: vm.proto, objs: vm.objs, root, globals: vm.globals, frames: vm.frames })
    }

    /// Rewrites one class reference to a new class name in the same module.
    pub fn rename_global(&self, data: &[u8], g: &GlobalRef, name: &str) -> Result<Vec<u8>> {
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            return Err(corrupt("not a class name"));
        }
        let bytes = if g.op.code == op::GLOBAL {
            format!("c{}\n{name}\n", g.module).into_bytes()
        } else {
            encode_scalar(&g.op, self.proto, &Value::Str(name.to_string()))?
        };
        Ok(self.splice(data, &g.op, &bytes))
    }

    /// Replaces the opcode at `at` with `new` and fixes the frame around it.
    pub fn splice(&self, data: &[u8], at: &OpRef, new: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + new.len());
        out.extend_from_slice(&data[..at.start]);
        out.extend_from_slice(new);
        out.extend_from_slice(&data[at.end..]);
        let delta = new.len() as i64 - (at.end - at.start) as i64;
        if let Some(f) = self
            .frames
            .iter()
            .find(|f| f.body_start <= at.start && at.start < f.body_start + f.len)
        {
            let len = (f.len as i64 + delta) as u64;
            out[f.len_pos..f.len_pos + 8].copy_from_slice(&len.to_le_bytes());
        }
        out
    }

    pub fn class_of(&self, id: Id) -> Option<&str> {
        match &self.objs[id] {
            PObj::Inst { class, .. } => Some(class),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn str_of(&self, id: Id) -> Option<&str> {
        match &self.objs[id] {
            PObj::Scalar { value: Value::Str(s), .. } => Some(s),
            _ => None,
        }
    }

    /// Key/value pairs of a dict or of a dict-like object.
    pub fn entries(&self, id: Id) -> Option<&[(Id, Id)]> {
        match &self.objs[id] {
            PObj::Dict(e) => Some(e),
            PObj::Inst { entries, .. } => Some(entries),
            _ => None,
        }
    }

    pub fn key_text(&self, key: Id, index: usize) -> String {
        match &self.objs[key] {
            PObj::Scalar { value, .. } => value.text(),
            PObj::None => "None".into(),
            _ => format!("#{index}"),
        }
    }

    /// Builds the tree for one object. Containers reached a second time become
    /// a reference node, which also breaks cycles.
    pub fn to_node(&self, id: Id, path: String, file: &str, seen: &mut HashMap<Id, String>) -> Node {
        match &self.objs[id] {
            PObj::Scalar { value, op } => {
                let mut n = Node::leaf(path, value.clone());
                n.meta = Some(op_name(op.code).into());
                n.origin = Some(Origin { file: file.into(), start: op.start, end: op.end });
                // py2 text strings and protocol 0 STRING are shown but not edited
                if op.code == op::STRING {
                    n.value = None;
                    n.kind = Kind::Opaque;
                    n.summary = Some(value.text());
                }
                return n;
            }
            PObj::None => return Node::opaque(path, "None"),
            PObj::Other { text, op } => {
                let mut n = Node::opaque(path, text.clone());
                if let Some(op) = op {
                    n.meta = Some(op_name(op.code).into());
                    n.origin = Some(Origin { file: file.into(), start: op.start, end: op.end });
                }
                return n;
            }
            PObj::Global(m, name) => return Node::opaque(path, format!("class {m}.{name}")),
            _ => {}
        }
        if let Some(first) = seen.get(&id) {
            return Node::opaque(path, format!("same object as {first}"));
        }
        seen.insert(id, path.clone());

        let mut node;
        match &self.objs[id] {
            PObj::Tuple(items) | PObj::List(items) => {
                node = Node::new(path, Kind::List);
                if matches!(self.objs[id], PObj::Tuple(_)) {
                    node.meta = Some("tuple".into());
                }
                for (i, &c) in items.iter().enumerate() {
                    node.children.push(self.to_node(c, join(&node.path, &i.to_string()), file, seen));
                }
            }
            PObj::Set(items) => {
                node = Node::new(path, Kind::List);
                node.meta = Some("set".into());
                for (i, &c) in items.iter().enumerate() {
                    node.children.push(self.frozen(c, join(&node.path, &i.to_string()), file, seen));
                }
            }
            PObj::Dict(entries) => {
                node = Node::new(path, Kind::Map);
                self.push_entries(&mut node, entries, file, seen);
            }
            PObj::Inst { class, args, state, items, entries } => {
                node = Node::new(path, Kind::Object);
                node.summary = Some(class.rsplit('.').next().unwrap_or(class).to_string());
                node.meta = Some(class.clone());
                for (i, &c) in items.iter().enumerate() {
                    node.children.push(self.to_node(c, join(&node.path, &i.to_string()), file, seen));
                }
                self.push_entries(&mut node, entries, file, seen);
                if let Some(s) = *state {
                    self.push_state(&mut node, s, file, seen);
                }
                if node.children.is_empty() {
                    if let Some(a) = *args {
                        if !matches!(&self.objs[a], PObj::Tuple(t) if t.is_empty()) {
                            let child = self.to_node(a, join(&node.path, "__args__"), file, seen);
                            node.children.push(child);
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
        node
    }

    fn push_entries(&self, node: &mut Node, entries: &[(Id, Id)], file: &str, seen: &mut HashMap<Id, String>) {
        for (i, &(k, v)) in entries.iter().enumerate() {
            let p = join(&node.path, &self.key_text(k, i));
            node.children.push(self.to_node(v, p, file, seen));
        }
    }

    fn push_state(&self, node: &mut Node, state: Id, file: &str, seen: &mut HashMap<Id, String>) {
        match &self.objs[state] {
            PObj::Dict(e) => self.push_entries(node, e, file, seen),
            // (dict_state, slot_state) from objects with __slots__
            PObj::Tuple(t) if t.len() == 2 => {
                for &part in t {
                    if let PObj::Dict(e) = &self.objs[part] {
                        self.push_entries(node, e, file, seen);
                    }
                }
            }
            PObj::None => {}
            _ => {
                let child = self.to_node(state, join(&node.path, "__state__"), file, seen);
                node.children.push(child);
            }
        }
    }

    /// Set members are shown read-only: editing one could merge two members.
    fn frozen(&self, id: Id, path: String, file: &str, seen: &mut HashMap<Id, String>) -> Node {
        let mut n = self.to_node(id, path, file, seen);
        if let Some(v) = n.value.take() {
            n.kind = Kind::Opaque;
            n.summary = Some(v.text());
        }
        n
    }
}

/// Encodes a new scalar in the same opcode family as the one it replaces.
pub fn encode_scalar(old: &OpRef, proto: u8, value: &Value) -> Result<Vec<u8>> {
    use op::*;
    let bad = || corrupt("value does not fit the original encoding");
    let mut out = Vec::new();
    match value {
        Value::Bool(b) => match old.code {
            NEWTRUE | NEWFALSE => out.push(if *b { NEWTRUE } else { NEWFALSE }),
            INT => out.extend_from_slice(if *b { b"I01\n" } else { b"I00\n" }),
            _ => return Err(bad()),
        },
        Value::Int(n) => match old.code {
            BININT | BININT1 | BININT2 | LONG1 | LONG4 => {
                let n = *n;
                if (0..=0xff).contains(&n) {
                    out.extend_from_slice(&[BININT1, n as u8]);
                } else if (0..=0xffff).contains(&n) {
                    out.push(BININT2);
                    out.extend_from_slice(&(n as u16).to_le_bytes());
                } else if i32::try_from(n).is_ok() {
                    out.push(BININT);
                    out.extend_from_slice(&(n as i32).to_le_bytes());
                } else if proto >= 2 {
                    let bytes = long_bytes(n);
                    out.extend_from_slice(&[LONG1, bytes.len() as u8]);
                    out.extend_from_slice(&bytes);
                } else {
                    out.extend_from_slice(format!("L{n}L\n").as_bytes());
                }
            }
            INT => out.extend_from_slice(format!("I{n}\n").as_bytes()),
            LONG => out.extend_from_slice(format!("L{n}L\n").as_bytes()),
            _ => return Err(bad()),
        },
        Value::Float(f) => {
            if !f.is_finite() {
                return Err(bad());
            }
            match old.code {
                BINFLOAT => {
                    out.push(BINFLOAT);
                    out.extend_from_slice(&f.to_be_bytes());
                }
                FLOAT => out.extend_from_slice(format!("F{}\n", emend_tree::float_text(*f)).as_bytes()),
                _ => return Err(bad()),
            }
        }
        Value::Str(s) => {
            let b = s.as_bytes();
            match old.code {
                SHORT_BINUNICODE | BINUNICODE | BINUNICODE8 => {
                    if b.len() < 256 && (old.code == SHORT_BINUNICODE || (proto >= 4 && old.code != BINUNICODE)) {
                        out.extend_from_slice(&[SHORT_BINUNICODE, b.len() as u8]);
                    } else if let Ok(len) = u32::try_from(b.len()) {
                        out.push(BINUNICODE);
                        out.extend_from_slice(&len.to_le_bytes());
                    } else {
                        out.push(BINUNICODE8);
                        out.extend_from_slice(&(b.len() as u64).to_le_bytes());
                    }
                    out.extend_from_slice(b);
                }
                // Non-ASCII text in a Python 2 byte string would be raw UTF-8 that
                // Python 2 code mishandles, so write it as unicode instead.
                SHORT_BINSTRING | BINSTRING if !s.is_ascii() => {
                    out.push(BINUNICODE);
                    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
                    out.extend_from_slice(b);
                }
                SHORT_BINSTRING | BINSTRING => {
                    if b.len() < 256 {
                        out.extend_from_slice(&[SHORT_BINSTRING, b.len() as u8]);
                    } else {
                        let len = i32::try_from(b.len()).map_err(|_| bad())?;
                        out.push(BINSTRING);
                        out.extend_from_slice(&len.to_le_bytes());
                    }
                    out.extend_from_slice(b);
                }
                UNICODE => {
                    out.push(UNICODE);
                    out.extend_from_slice(&raw_unicode_escape(s));
                    out.push(b'\n');
                }
                _ => return Err(bad()),
            }
        }
    }
    Ok(out)
}

/// Minimal little-endian two's complement, as Python's encode_long writes it.
fn long_bytes(n: i64) -> Vec<u8> {
    let mut b = n.to_le_bytes().to_vec();
    while b.len() > 1 {
        let last = b[b.len() - 1];
        let prev_high = b[b.len() - 2] & 0x80 != 0;
        if (last == 0 && !prev_high) || (last == 0xff && prev_high) {
            b.pop();
        } else {
            break;
        }
    }
    b
}

fn raw_unicode_escape(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        let u = c as u32;
        match c {
            '\\' | '\0' | '\n' | '\r' | '\u{1a}' => out.extend_from_slice(format!("\\u{u:04x}").as_bytes()),
            _ if u < 0x100 => out.push(u as u8),
            _ if u < 0x10000 => out.extend_from_slice(format!("\\u{u:04x}").as_bytes()),
            _ => out.extend_from_slice(format!("\\U{u:08x}").as_bytes()),
        }
    }
    out
}

fn decode_raw_unicode_escape(b: &[u8]) -> Option<String> {
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() && (b[i + 1] == b'u' || b[i + 1] == b'U') {
            let n = if b[i + 1] == b'u' { 4 } else { 8 };
            let hex = std::str::from_utf8(b.get(i + 2..i + 2 + n)?).ok()?;
            out.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
            i += 2 + n;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    Some(out)
}

fn le_signed(b: &[u8]) -> Option<i64> {
    if b.is_empty() {
        return Some(0);
    }
    if b.len() > 8 {
        return None;
    }
    let neg = b[b.len() - 1] & 0x80 != 0;
    let mut buf = if neg { [0xff; 8] } else { [0; 8] };
    buf[..b.len()].copy_from_slice(b);
    Some(i64::from_le_bytes(buf))
}

impl<'a> Vm<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len());
        let end = end.ok_or_else(|| corrupt("pickle ends early"))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn len32(&mut self) -> Result<usize> {
        Ok(self.u32()? as usize)
    }

    fn len64(&mut self) -> Result<usize> {
        usize::try_from(self.u64()?).map_err(|_| corrupt("length too large"))
    }

    fn line(&mut self) -> Result<&'a [u8]> {
        let rest = &self.data[self.pos..];
        let n = rest.iter().position(|&b| b == b'\n').ok_or_else(|| corrupt("pickle line not terminated"))?;
        self.pos += n + 1;
        Ok(&rest[..n])
    }

    fn line_str(&mut self) -> Result<&'a str> {
        std::str::from_utf8(self.line()?).map_err(|_| corrupt("pickle line is not text"))
    }

    fn alloc(&mut self, o: PObj) -> Id {
        self.objs.push(o);
        self.objs.len() - 1
    }

    fn push(&mut self, o: PObj) {
        let id = self.alloc(o);
        self.stack.push(Slot::Obj(id));
    }

    fn pop(&mut self) -> Result<Id> {
        match self.stack.pop() {
            Some(Slot::Obj(id)) => Ok(id),
            _ => Err(corrupt("pickle stack underflow")),
        }
    }

    fn top(&self) -> Result<Id> {
        match self.stack.last() {
            Some(Slot::Obj(id)) => Ok(*id),
            _ => Err(corrupt("pickle stack underflow")),
        }
    }

    fn pop_mark(&mut self) -> Result<Vec<Id>> {
        let at = self
            .stack
            .iter()
            .rposition(|s| matches!(s, Slot::Mark))
            .ok_or_else(|| corrupt("pickle mark missing"))?;
        let items = self.stack[at + 1..]
            .iter()
            .map(|s| match s {
                Slot::Obj(id) => *id,
                Slot::Mark => unreachable!(),
            })
            .collect();
        self.stack.truncate(at);
        Ok(items)
    }

    fn memo_get(&self, idx: u32) -> Result<Id> {
        self.memo.get(&idx).copied().ok_or_else(|| corrupt("pickle memo entry missing"))
    }

    fn memo_put(&mut self, idx: u32) -> Result<()> {
        let id = self.top()?;
        self.memo.insert(idx, id);
        Ok(())
    }

    fn scalar(&mut self, value: Value, code: u8, start: usize) {
        let op = OpRef { code, start, end: self.pos };
        self.push(PObj::Scalar { value, op });
    }

    fn other(&mut self, text: impl Into<String>, code: u8, start: usize) {
        let op = OpRef { code, start, end: self.pos };
        self.push(PObj::Other { text: text.into(), op: Some(op) });
    }

    fn global_name(&self, id: Id) -> String {
        match &self.objs[id] {
            PObj::Global(m, n) => format!("{m}.{n}"),
            PObj::Inst { class, .. } => class.clone(),
            _ => "?".into(),
        }
    }

    fn append(&mut self, target: Id, items: Vec<Id>) -> Result<()> {
        match &mut self.objs[target] {
            PObj::List(l) | PObj::Set(l) => l.extend(items),
            PObj::Inst { items: l, .. } => l.extend(items),
            _ => return Err(corrupt("append to a non-list")),
        }
        Ok(())
    }

    fn set_items(&mut self, target: Id, flat: Vec<Id>) -> Result<()> {
        if !flat.len().is_multiple_of(2) {
            return Err(corrupt("odd number of dict items"));
        }
        let pairs = flat.chunks(2).map(|c| (c[0], c[1]));
        match &mut self.objs[target] {
            PObj::Dict(e) => e.extend(pairs),
            PObj::Inst { entries, .. } => entries.extend(pairs),
            _ => return Err(corrupt("set item on a non-dict")),
        }
        Ok(())
    }

    fn reduce(&mut self, callable: Id, args: Id) -> PObj {
        let tuple = match &self.objs[args] {
            PObj::Tuple(t) => t.clone(),
            _ => Vec::new(),
        };
        let (module, name) = match &self.objs[callable] {
            PObj::Global(m, n) => (m.as_str(), n.as_str()),
            _ => ("", "?"),
        };
        match (module, name) {
            ("copy_reg" | "copyreg", "_reconstructor") if tuple.len() == 3 => PObj::Inst {
                class: self.global_name(tuple[0]),
                args: Some(tuple[2]),
                state: None,
                items: Vec::new(),
                entries: Vec::new(),
            },
            ("__builtin__" | "builtins", "set" | "frozenset") => {
                let items = tuple
                    .first()
                    .and_then(|&l| match &self.objs[l] {
                        PObj::List(items) => Some(items.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                PObj::Set(items)
            }
            ("_codecs", "encode") => PObj::Other { text: "bytes".into(), op: None },
            _ => PObj::Inst {
                class: format!("{module}.{name}"),
                args: Some(args),
                state: None,
                items: Vec::new(),
                entries: Vec::new(),
            },
        }
    }

    fn run(&mut self) -> Result<Id> {
        use op::*;
        loop {
            let start = self.pos;
            let code = self.u8()?;
            match code {
                PROTO => {
                    self.proto = self.u8()?;
                    if self.proto > 5 {
                        return Err(corrupt(format!("unsupported pickle protocol {}", self.proto)));
                    }
                }
                FRAME => {
                    let len = self.len64()?;
                    self.frames.push(Frame { len_pos: start + 1, body_start: self.pos, len });
                }
                STOP => return self.pop(),
                MARK => self.stack.push(Slot::Mark),
                POP => {
                    self.stack.pop().ok_or_else(|| corrupt("pickle stack underflow"))?;
                }
                POP_MARK => {
                    self.pop_mark()?;
                }
                DUP => {
                    let id = self.top()?;
                    self.stack.push(Slot::Obj(id));
                }
                NONE => self.push(PObj::None),
                NEWTRUE => self.scalar(Value::Bool(true), code, start),
                NEWFALSE => self.scalar(Value::Bool(false), code, start),
                INT => {
                    let s = self.line_str()?;
                    match s {
                        "01" => self.scalar(Value::Bool(true), code, start),
                        "00" => self.scalar(Value::Bool(false), code, start),
                        _ => match s.parse::<i64>() {
                            Ok(n) => self.scalar(Value::Int(n), code, start),
                            Err(_) => self.other(s.to_string(), code, start),
                        },
                    }
                }
                LONG => {
                    let s = self.line_str()?;
                    match s.trim_end_matches('L').parse::<i64>() {
                        Ok(n) => self.scalar(Value::Int(n), code, start),
                        Err(_) => self.other(s.trim_end_matches('L').to_string(), code, start),
                    }
                }
                BININT => {
                    let n = self.i32()?;
                    self.scalar(Value::Int(n as i64), code, start);
                }
                BININT1 => {
                    let n = self.u8()?;
                    self.scalar(Value::Int(n as i64), code, start);
                }
                BININT2 => {
                    let n = self.u16()?;
                    self.scalar(Value::Int(n as i64), code, start);
                }
                LONG1 | LONG4 => {
                    let n = if code == LONG1 { self.u8()? as usize } else { self.len32()? };
                    let b = self.take(n)?;
                    match le_signed(b) {
                        Some(v) => self.scalar(Value::Int(v), code, start),
                        None => self.other(format!("large integer ({n} bytes)"), code, start),
                    }
                }
                FLOAT => {
                    let s = self.line_str()?;
                    let f = s.parse::<f64>().map_err(|_| corrupt("bad float"))?;
                    self.scalar(Value::Float(f), code, start);
                }
                BINFLOAT => {
                    let f = f64::from_be_bytes(self.take(8)?.try_into().unwrap());
                    self.scalar(Value::Float(f), code, start);
                }
                STRING => {
                    let s = self.line_str()?.to_string();
                    let inner = s.get(1..s.len().saturating_sub(1)).unwrap_or("").to_string();
                    self.scalar(Value::Str(inner), code, start);
                }
                BINSTRING | SHORT_BINSTRING => {
                    let n = if code == SHORT_BINSTRING {
                        self.u8()? as usize
                    } else {
                        usize::try_from(self.i32()?).map_err(|_| corrupt("negative string length"))?
                    };
                    let b = self.take(n)?;
                    match std::str::from_utf8(b) {
                        Ok(s) => self.scalar(Value::Str(s.to_string()), code, start),
                        Err(_) => self.other(format!("byte string ({n} bytes)"), code, start),
                    }
                }
                UNICODE => {
                    let b = self.line()?;
                    let s = decode_raw_unicode_escape(b).ok_or_else(|| corrupt("bad unicode escape"))?;
                    self.scalar(Value::Str(s), code, start);
                }
                BINUNICODE | SHORT_BINUNICODE | BINUNICODE8 => {
                    let n = match code {
                        SHORT_BINUNICODE => self.u8()? as usize,
                        BINUNICODE => self.len32()?,
                        _ => self.len64()?,
                    };
                    let b = self.take(n)?;
                    match std::str::from_utf8(b) {
                        Ok(s) => self.scalar(Value::Str(s.to_string()), code, start),
                        // lone surrogates written with surrogatepass
                        Err(_) => self.other(format!("text with invalid UTF-8 ({n} bytes)"), code, start),
                    }
                }
                BINBYTES | SHORT_BINBYTES | BINBYTES8 | BYTEARRAY8 => {
                    let n = match code {
                        SHORT_BINBYTES => self.u8()? as usize,
                        BINBYTES => self.len32()?,
                        _ => self.len64()?,
                    };
                    self.take(n)?;
                    self.other(format!("bytes ({n})"), code, start);
                }
                EMPTY_TUPLE => self.push(PObj::Tuple(Vec::new())),
                TUPLE => {
                    let items = self.pop_mark()?;
                    self.push(PObj::Tuple(items));
                }
                TUPLE1 | TUPLE2 | TUPLE3 => {
                    let n = (code - TUPLE1 + 1) as usize;
                    let mut items = Vec::with_capacity(n);
                    for _ in 0..n {
                        items.push(self.pop()?);
                    }
                    items.reverse();
                    self.push(PObj::Tuple(items));
                }
                EMPTY_LIST => self.push(PObj::List(Vec::new())),
                LIST => {
                    let items = self.pop_mark()?;
                    self.push(PObj::List(items));
                }
                APPEND => {
                    let v = self.pop()?;
                    let t = self.top()?;
                    self.append(t, vec![v])?;
                }
                APPENDS => {
                    let items = self.pop_mark()?;
                    let t = self.top()?;
                    self.append(t, items)?;
                }
                EMPTY_DICT => self.push(PObj::Dict(Vec::new())),
                DICT => {
                    let flat = self.pop_mark()?;
                    let id = self.alloc(PObj::Dict(Vec::new()));
                    self.set_items(id, flat)?;
                    self.stack.push(Slot::Obj(id));
                }
                SETITEM => {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    let t = self.top()?;
                    self.set_items(t, vec![k, v])?;
                }
                SETITEMS => {
                    let flat = self.pop_mark()?;
                    let t = self.top()?;
                    self.set_items(t, flat)?;
                }
                EMPTY_SET => self.push(PObj::Set(Vec::new())),
                ADDITEMS => {
                    let items = self.pop_mark()?;
                    let t = self.top()?;
                    self.append(t, items)?;
                }
                FROZENSET => {
                    let items = self.pop_mark()?;
                    self.push(PObj::Set(items));
                }
                GLOBAL => {
                    let m = self.line_str()?.to_string();
                    let n = self.line_str()?.to_string();
                    let op = OpRef { code, start, end: self.pos };
                    self.globals.push(GlobalRef { module: m.clone(), name: n.clone(), op });
                    self.push(PObj::Global(m, n));
                }
                STACK_GLOBAL => {
                    let n = self.pop()?;
                    let m = self.pop()?;
                    let name = |vm: &Self, id| match &vm.objs[id] {
                        PObj::Scalar { value: Value::Str(s), .. } => Ok(s.clone()),
                        _ => Err(corrupt("STACK_GLOBAL needs strings")),
                    };
                    let (module, class) = (name(self, m)?, name(self, n)?);
                    if let PObj::Scalar { op, .. } = &self.objs[n] {
                        let op = op.clone();
                        self.globals.push(GlobalRef { module: module.clone(), name: class.clone(), op });
                    }
                    self.push(PObj::Global(module, class));
                }
                REDUCE => {
                    let args = self.pop()?;
                    let callable = self.pop()?;
                    let o = self.reduce(callable, args);
                    self.push(o);
                }
                NEWOBJ | NEWOBJ_EX => {
                    if code == NEWOBJ_EX {
                        self.pop()?;
                    }
                    let args = self.pop()?;
                    let cls = self.pop()?;
                    let class = self.global_name(cls);
                    self.push(PObj::Inst { class, args: Some(args), state: None, items: Vec::new(), entries: Vec::new() });
                }
                INST => {
                    let m = self.line_str()?.to_string();
                    let n = self.line_str()?.to_string();
                    let args = self.pop_mark()?;
                    let args = self.alloc(PObj::Tuple(args));
                    self.push(PObj::Inst {
                        class: format!("{m}.{n}"),
                        args: Some(args),
                        state: None,
                        items: Vec::new(),
                        entries: Vec::new(),
                    });
                }
                OBJ => {
                    let mut items = self.pop_mark()?;
                    if items.is_empty() {
                        return Err(corrupt("OBJ without a class"));
                    }
                    let cls = items.remove(0);
                    let class = self.global_name(cls);
                    let args = self.alloc(PObj::Tuple(items));
                    self.push(PObj::Inst { class, args: Some(args), state: None, items: Vec::new(), entries: Vec::new() });
                }
                BUILD => {
                    let s = self.pop()?;
                    let t = self.top()?;
                    if let PObj::Inst { state, .. } = &mut self.objs[t] {
                        *state = Some(s);
                    }
                }
                PUT => {
                    let idx = self.line_str()?.parse::<u32>().map_err(|_| corrupt("bad PUT index"))?;
                    self.memo_put(idx)?;
                }
                BINPUT => {
                    let idx = self.u8()? as u32;
                    self.memo_put(idx)?;
                }
                LONG_BINPUT => {
                    let idx = self.u32()?;
                    self.memo_put(idx)?;
                }
                MEMOIZE => {
                    let idx = self.memo.len() as u32;
                    self.memo_put(idx)?;
                }
                GET => {
                    let idx = self.line_str()?.parse::<u32>().map_err(|_| corrupt("bad GET index"))?;
                    let id = self.memo_get(idx)?;
                    self.stack.push(Slot::Obj(id));
                }
                BINGET => {
                    let idx = self.u8()? as u32;
                    let id = self.memo_get(idx)?;
                    self.stack.push(Slot::Obj(id));
                }
                LONG_BINGET => {
                    let idx = self.u32()?;
                    let id = self.memo_get(idx)?;
                    self.stack.push(Slot::Obj(id));
                }
                PERSID => {
                    let s = self.line_str()?.to_string();
                    self.other(format!("persistent id {s}"), code, start);
                }
                BINPERSID => {
                    self.pop()?;
                    self.other("persistent id", code, start);
                }
                EXT1 | EXT2 | EXT4 => {
                    match code {
                        EXT1 => {
                            self.u8()?;
                        }
                        EXT2 => {
                            self.u16()?;
                        }
                        _ => {
                            self.u32()?;
                        }
                    }
                    self.other("registered extension", code, start);
                }
                NEXT_BUFFER => self.other("out-of-band buffer", code, start),
                READONLY_BUFFER => {}
                _ => return Err(corrupt(format!("unknown pickle opcode 0x{code:02x} at byte {start}"))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // pickle.dumps({'gold': 120, 'met': True, 'name': 'Noa', 'rate': 0.5}, protocol=2)
    const P2: &[u8] = b"\x80\x02}q\x00(X\x04\x00\x00\x00goldq\x01KxX\x03\x00\x00\x00metq\x02\x88X\x04\x00\x00\x00nameq\x03X\x03\x00\x00\x00Noaq\x04X\x04\x00\x00\x00rateq\x05G?\xe0\x00\x00\x00\x00\x00\x00u.";

    fn leaf(p: &Pickle, key: &str) -> (Value, OpRef) {
        let entries = p.entries(p.root).unwrap();
        let &(_, v) = entries.iter().find(|(k, _)| p.str_of(*k) == Some(key)).unwrap();
        match &p.objs[v] {
            PObj::Scalar { value, op } => (value.clone(), op.clone()),
            _ => panic!(),
        }
    }

    #[test]
    fn reads_protocol_2_dict() {
        let p = Pickle::parse(P2).unwrap();
        assert_eq!(p.proto, 2);
        assert_eq!(leaf(&p, "gold").0, Value::Int(120));
        assert_eq!(leaf(&p, "met").0, Value::Bool(true));
        assert_eq!(leaf(&p, "name").0, Value::Str("Noa".into()));
        assert_eq!(leaf(&p, "rate").0, Value::Float(0.5));
    }

    #[test]
    fn widens_int_on_edit() {
        let p = Pickle::parse(P2).unwrap();
        let (_, op) = leaf(&p, "gold");
        let new = encode_scalar(&op, p.proto, &Value::Int(50000)).unwrap();
        assert_eq!(new, b"M\x50\xc3");
        let data = p.splice(P2, &op, &new);
        let p2 = Pickle::parse(&data).unwrap();
        assert_eq!(leaf(&p2, "gold").0, Value::Int(50000));
        assert_eq!(leaf(&p2, "name").0, Value::Str("Noa".into()));
    }

    #[test]
    fn long_bytes_match_python() {
        assert_eq!(long_bytes(1 << 40), vec![0, 0, 0, 0, 0, 1]);
        assert_eq!(long_bytes(-(1 << 40)), vec![0, 0, 0, 0, 0, 0xff]);
        assert_eq!(long_bytes(128), vec![0x80, 0]);
        assert_eq!(le_signed(&[0x80, 0]), Some(128));
    }

    #[test]
    fn truncated_input_errors() {
        for n in 0..P2.len() {
            assert!(Pickle::parse(&P2[..n]).is_err(), "prefix {n} should fail");
        }
    }

    #[test]
    fn raw_unicode_escape_round_trips() {
        let s = "a\\b\n\u{e9}\u{3042}\u{1f600}";
        assert_eq!(decode_raw_unicode_escape(&raw_unicode_escape(s)).unwrap(), s);
    }
}
