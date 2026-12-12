//! Trace for Ren'Py: reads a game's script source as text, follows its
//! menus toward the conditions that unlock an ending, and says which
//! variables a save is short of. Nothing from the script is ever run.

use crate::pickle::{Id, PObj, Pickle};
use crate::renpy_fix::{attrs, first_str, str_of};
use crate::renpy_helpers::{self, Helper, Library, Param};
use emend_tree::Value;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

/// A value a script assigns or compares against.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Val {
    Num(f64),
    Bool(bool),
    Str(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Add { by: f64 },
    Set { to: Val },
}

/// One change a script makes to a variable, such as `$ aff_mika += 1`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Effect {
    pub var: String,
    #[serde(flatten)]
    pub op: Op,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum Cmp {
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
}

/// One part of a condition joined with `and`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Atom {
    Cmp { var: String, cmp: Cmp, value: f64 },
    Flag { var: String, want: bool },
    /// `var == "text"`, or `!=` when `eq` is false.
    Text { var: String, eq: bool, value: String },
    /// Anything Trace cannot read, shown but never staged.
    Unknown { text: String },
}

impl Atom {
    pub fn var(&self) -> Option<&str> {
        match self {
            Atom::Cmp { var, .. } | Atom::Flag { var, .. } | Atom::Text { var, .. } => Some(var),
            Atom::Unknown { .. } => None,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Atom::Cmp { var, cmp, value } => {
                let op = match cmp {
                    Cmp::Ge => ">=",
                    Cmp::Gt => ">",
                    Cmp::Le => "<=",
                    Cmp::Lt => "<",
                    Cmp::Eq => "==",
                    Cmp::Ne => "!=",
                };
                format!("{var} {op} {}", num_text(*value))
            }
            Atom::Flag { var, want: true } => var.clone(),
            Atom::Flag { var, want: false } => format!("not {var}"),
            Atom::Text { var, eq, value } => format!("{var} {} \"{value}\"", if *eq { "==" } else { "!=" }),
            Atom::Unknown { text } => text.clone(),
        }
    }
}

pub fn num_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Where a save stands on one condition.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// None when Trace cannot tell.
    pub met: Option<bool>,
    /// The value that would meet it, when it is not met.
    pub target: Option<Val>,
}

/// Compares what a save holds (`have`, None when the variable is missing)
/// with what a condition asks for.
pub fn status(atom: &Atom, have: Option<&Val>) -> Status {
    let truthy = |v: &Val| match v {
        Val::Bool(b) => *b,
        Val::Num(n) => *n != 0.0,
        Val::Str(s) => !s.is_empty(),
    };
    match atom {
        Atom::Unknown { .. } => Status { met: None, target: None },
        Atom::Flag { want, .. } => {
            let met = have.is_some_and(truthy) == *want;
            Status { met: Some(met), target: (!met).then_some(Val::Bool(*want)) }
        }
        Atom::Text { eq, value, .. } => {
            let same = matches!(have, Some(Val::Str(s)) if s == value);
            let met = same == *eq;
            // Only an equality has one value that meets it.
            Status { met: Some(met), target: (!met && *eq).then(|| Val::Str(value.clone())) }
        }
        Atom::Cmp { cmp, value, .. } => {
            let n = match have {
                Some(Val::Num(n)) => *n,
                None => 0.0,
                _ => return Status { met: None, target: None },
            };
            let met = match cmp {
                Cmp::Ge => n >= *value,
                Cmp::Gt => n > *value,
                Cmp::Le => n <= *value,
                Cmp::Lt => n < *value,
                Cmp::Eq => n == *value,
                Cmp::Ne => n != *value,
            };
            let step = if value.fract() == 0.0 { 1.0 } else { 0.01 };
            let to = match cmp {
                Cmp::Ge | Cmp::Le | Cmp::Eq => *value,
                Cmp::Gt | Cmp::Ne => value + step,
                Cmp::Lt => value - step,
            };
            Status { met: Some(met), target: (!met).then_some(Val::Num(to)) }
        }
    }
}

// ---- reading statements ----

#[derive(Clone, Debug)]
enum Stmt {
    Label(String),
    Menu { label: String, choices: Vec<ChoiceS> },
    If { label: String, branches: Vec<(Option<String>, Vec<Stmt>)> },
    Jump(String),
    /// A label and the arguments it is called with.
    Call(String, String),
    Return,
    Effect(Vec<Effect>),
    /// A method call, which may stand for assignments.
    Code(String),
    Random,
}

#[derive(Clone, Debug)]
struct ChoiceS {
    text: String,
    cond: Option<String>,
    body: Vec<Stmt>,
}

struct Line {
    indent: usize,
    text: String,
}

fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == '#' {
            return &line[..i];
        }
    }
    line
}

fn read_lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut in_triple = false;
    for raw in text.lines() {
        let triples = raw.matches("\"\"\"").count();
        if in_triple {
            in_triple = triples % 2 == 0;
            continue;
        }
        if triples % 2 == 1 {
            in_triple = true;
        }
        let line = strip_comment(raw).trim_end().replace('\t', "    ");
        let t = line.trim_start();
        if t.is_empty() {
            continue;
        }
        out.push(Line { indent: line.len() - t.len(), text: t.to_string() });
    }
    out
}

fn ident(s: &str) -> Option<&str> {
    let s = s.trim();
    let ok = !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit() || c == '_' || c == '.')
        && !s.ends_with('.')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    let engine = ["persistent.", "renpy.", "config.", "gui.", "preferences.", "store._"].iter().any(|p| s.starts_with(p));
    (ok && !engine).then_some(s)
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A dotted name ending in capitals, such as `Genre.SCIFI`.
fn enum_member(s: &str) -> bool {
    s.rsplit_once('.').is_some_and(|(owner, member)| {
        ident(owner).is_some() && member.len() > 1 && member.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    })
}

/// `x += 1`, `x -= 2`, `x = 5`, `x = True`, `x = x + 1`.
fn effect(stmt: &str) -> Option<Effect> {
    let s = stmt.trim();
    for (sym, sign) in [("+=", 1.0), ("-=", -1.0)] {
        if let Some((l, r)) = s.split_once(sym) {
            return Some(Effect { var: ident(l)?.to_string(), op: Op::Add { by: sign * number(r)? } });
        }
    }
    let (l, r) = s.split_once('=')?;
    if r.starts_with('=') || l.ends_with(['<', '>', '!']) {
        return None;
    }
    let var = ident(l)?;
    let r = r.trim();
    let to = match r {
        "True" => Val::Bool(true),
        "False" => Val::Bool(false),
        _ if quoted_text(r).is_some_and(|(_, rest)| rest.is_empty()) => Val::Str(quoted_text(r).unwrap().0),
        _ if enum_member(r) => Val::Str(r.to_string()),
        _ => {
            if let Some(n) = number(r) {
                Val::Num(n)
            } else {
                // x = x + 1
                let rest = r.strip_prefix(var)?.trim_start();
                let (sign, n) = if let Some(n) = rest.strip_prefix('+') { (1.0, n) } else { (-1.0, rest.strip_prefix('-')?) };
                return Some(Effect { var: var.to_string(), op: Op::Add { by: sign * number(n)? } });
            }
        }
    };
    Some(Effect { var: var.to_string(), op: Op::Set { to } })
}

fn effects(code: &str) -> Vec<Effect> {
    code.split(';').filter_map(effect).collect()
}

/// [`ident`], also taking the `persistent` fields galleries are locked behind.
fn lock_ident(s: &str) -> Option<&str> {
    let s = s.trim();
    match s.strip_prefix("persistent.") {
        Some(field) => ident(field).map(|_| s),
        None => ident(s),
    }
}

fn atom(s: &str, ident: fn(&str) -> Option<&str>) -> Atom {
    let mut s = s.trim();
    while s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
    }
    let unknown = || Atom::Unknown { text: s.to_string() };
    if let Some(v) = s.strip_prefix("not ") {
        return ident(v).map_or_else(unknown, |v| Atom::Flag { var: v.to_string(), want: false });
    }
    for (sym, cmp) in [(">=", Cmp::Ge), ("<=", Cmp::Le), ("==", Cmp::Eq), ("!=", Cmp::Ne), (">", Cmp::Gt), ("<", Cmp::Lt)] {
        if let Some((l, r)) = s.split_once(sym) {
            let Some(var) = ident(l) else { return unknown() };
            if let (Some((value, "")), Cmp::Eq | Cmp::Ne) = (quoted_text(r.trim()), cmp) {
                return Atom::Text { var: var.to_string(), eq: cmp == Cmp::Eq, value };
            }
            return match (r.trim(), number(r)) {
                (_, Some(value)) => Atom::Cmp { var: var.to_string(), cmp, value },
                ("True", _) if cmp == Cmp::Eq => Atom::Flag { var: var.to_string(), want: true },
                ("False", _) if cmp == Cmp::Eq => Atom::Flag { var: var.to_string(), want: false },
                _ => unknown(),
            };
        }
    }
    if let Some((l, r)) = s.split_once(" is ") {
        return match (ident(l), r.trim()) {
            (Some(v), "True") => Atom::Flag { var: v.to_string(), want: true },
            (Some(v), "False") => Atom::Flag { var: v.to_string(), want: false },
            _ => unknown(),
        };
    }
    ident(s).map_or_else(unknown, |v| Atom::Flag { var: v.to_string(), want: true })
}

/// A condition split into the parts joined by `and`. A condition with `or`
/// stays whole and unreadable.
pub fn parse_cond(cond: &str) -> Vec<Atom> {
    split(cond, ident)
}

/// [`parse_cond`] for a gallery lock.
pub fn parse_lock(cond: &str) -> Vec<Atom> {
    split(cond, lock_ident)
}

fn split(cond: &str, ident: fn(&str) -> Option<&str>) -> Vec<Atom> {
    let c = cond.trim();
    if c.contains(" or ") {
        return vec![Atom::Unknown { text: c.to_string() }];
    }
    c.split(" and ").map(|part| atom(part, ident)).collect()
}

fn quoted_text(s: &str) -> Option<(String, &str)> {
    let q = s.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let mut out = String::new();
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == q {
            return Some((out, &s[i + 1..]));
        } else {
            out.push(c);
        }
    }
    None
}

struct Parser {
    lines: Vec<Line>,
    pos: usize,
    label: String,
    custom_menus: usize,
    library: Library,
}

/// Statements that only change what is on screen or heard.
const PASSIVE: &[&str] = &["show", "hide", "scene", "with", "play", "stop", "queue", "pause", "voice", "window", "nvl"];

fn first_word(text: &str) -> &str {
    text.split([' ', ':', '(']).next().unwrap_or("")
}

/// Whether any line sends the story somewhere else.
fn leaves(lines: &[String]) -> bool {
    lines.iter().any(|l| l.contains("renpy.jump(") || l.contains("renpy.call("))
}

/// The Python a label runs, when it goes straight through and returns: some
/// bookkeeping, or a few lines of dialogue that change nothing.
fn helper_body(body: &[Line]) -> Option<Vec<String>> {
    let indent = body.first()?.indent;
    let mut lines = Vec::new();
    // Set inside a `python:` or replay guard, or inside an ATL block.
    let (mut inside_python, mut inside_other) = (false, false);
    let mut returns = false;
    for line in body {
        let t = line.text.as_str();
        if line.indent > indent {
            if inside_python {
                lines.push(t.strip_prefix("$").unwrap_or(t).trim().to_string());
            } else if !inside_other {
                return None;
            }
            continue;
        }
        (inside_python, inside_other) = (false, false);
        returns = first_word(t) == "return";
        let say = t.split_once(' ').is_some_and(|(who, rest)| {
            who.chars().all(|c| c.is_alphanumeric() || c == '_') && rest.starts_with(['"', '\''])
        });
        if let Some(code) = t.strip_prefix('$') {
            lines.push(code.trim().to_string());
        } else if t == "python:" || t == "if not _in_replay:" || t == "if(not _in_replay):" {
            inside_python = true;
        } else if PASSIVE.contains(&first_word(t)) {
            inside_other = true;
        } else if !(returns || say || t == "pass" || t.starts_with(['"', '\''])) {
            return None;
        }
    }
    returns.then_some(lines)
}

fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(word)?;
    (rest.is_empty() || rest.starts_with([' ', ':', '('])).then_some(rest)
}

impl Parser {
    fn body_indent(&self, indent: usize) -> Option<usize> {
        self.lines.get(self.pos).map(|l| l.indent).filter(|&i| i > indent)
    }

    /// Skips the indented lines under a statement.
    fn skip_body(&mut self, indent: usize) {
        while self.lines.get(self.pos).is_some_and(|l| l.indent > indent) {
            self.pos += 1;
        }
    }

    fn block(&mut self, indent: usize) -> Vec<Stmt> {
        let mut out = Vec::new();
        while let Some(line) = self.lines.get(self.pos) {
            if line.indent < indent {
                break;
            }
            if line.indent > indent {
                self.pos += 1;
                continue;
            }
            self.statement(&mut out, indent);
        }
        out
    }

    fn statement(&mut self, out: &mut Vec<Stmt>, indent: usize) {
        let text = self.lines[self.pos].text.clone();
        self.pos += 1;
        let t = text.trim_end_matches(':').trim();
        if let Some(rest) = keyword(t, "label") {
            let name: String = rest.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect();
            self.label = name.clone();
            let end = self.lines[self.pos..].iter().position(|l| l.indent <= indent).map_or(self.lines.len(), |n| self.pos + n);
            if let Some(lines) = helper_body(&self.lines[self.pos..end]).filter(|l| !leaves(l)) {
                let inside = rest.trim()[name.len()..].trim().strip_prefix('(').and_then(|r| r.strip_suffix(')'));
                let params = renpy_helpers::params(inside.unwrap_or(""));
                self.library.helpers.insert(name.clone(), Helper { params, lines });
            }
            out.push(Stmt::Label(name));
            // A label's lines run on into the statements after it.
            if let Some(i) = self.body_indent(indent) {
                let body = self.block(i);
                out.extend(body);
            }
        } else if keyword(t, "menu").is_some() {
            let label = self.label.clone();
            let mut choices = Vec::new();
            if let Some(i) = self.body_indent(indent) {
                while let Some(line) = self.lines.get(self.pos) {
                    if line.indent < i {
                        break;
                    }
                    let (head, ind) = (line.text.clone(), line.indent);
                    self.pos += 1;
                    if ind > i {
                        continue;
                    }
                    match head.strip_suffix(':').and_then(quoted_text) {
                        Some((text, rest)) => {
                            let cond = rest.trim().strip_prefix("if ").map(|c| c.trim().to_string());
                            let body = self.body_indent(ind).map(|b| self.block(b)).unwrap_or_default();
                            choices.push(ChoiceS { text, cond, body });
                        }
                        None => self.skip_body(ind),
                    }
                }
            }
            out.push(Stmt::Menu { label, choices });
        } else if let Some(rest) = keyword(t, "if") {
            let label = self.label.clone();
            let mut branches = vec![(Some(rest.trim().to_string()), self.body_indent(indent).map(|i| self.block(i)).unwrap_or_default())];
            while let Some(line) = self.lines.get(self.pos).filter(|l| l.indent == indent) {
                let head = line.text.trim_end_matches(':').trim().to_string();
                let cond = if let Some(c) = keyword(&head, "elif") {
                    Some(c.trim().to_string())
                } else if keyword(&head, "else").is_some() {
                    None
                } else {
                    break;
                };
                self.pos += 1;
                let body = self.body_indent(indent).map(|i| self.block(i)).unwrap_or_default();
                let last = cond.is_none();
                branches.push((cond, body));
                if last {
                    break;
                }
            }
            out.push(Stmt::If { label, branches });
        } else if keyword(t, "while").is_some() || keyword(t, "for").is_some() {
            let label = self.label.clone();
            let body = self.body_indent(indent).map(|i| self.block(i)).unwrap_or_default();
            out.push(Stmt::If { label, branches: vec![(Some("?".into()), body)] });
        } else if let Some(rest) = keyword(t, "jump") {
            let target = rest.trim();
            if !target.starts_with("expression") && ident(target).is_some() {
                out.push(Stmt::Jump(target.to_string()));
            }
        } else if let Some(rest) = keyword(t, "call") {
            let rest = rest.trim();
            if let Some(screen) = rest.strip_prefix("screen ") {
                let s = screen.to_lowercase();
                if ["choice", "menu", "decision"].iter().any(|w| s.contains(w)) {
                    self.custom_menus += 1;
                }
            } else {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect();
                if !name.is_empty() && name != "expression" {
                    let args = rest[name.len()..].trim_start();
                    let args = args.strip_prefix('(').and_then(|a| a.rsplit_once(')')).map_or("", |(a, _)| a);
                    out.push(Stmt::Call(name, args.to_string()));
                }
            }
            self.skip_body(indent);
        } else if keyword(t, "return").is_some() {
            out.push(Stmt::Return);
        } else if let Some(code) = text.strip_prefix("$ ").or_else(|| text.strip_prefix('$')) {
            self.python(out, code);
        } else if t == "python" || t == "python hide" {
            let mut code = Vec::new();
            while let Some(l) = self.lines.get(self.pos).filter(|l| l.indent > indent) {
                code.push(l.text.clone());
                self.pos += 1;
            }
            for l in code {
                self.python(out, &l);
            }
        } else {
            // Screens, styles, init blocks and the like never change the route.
            self.skip_body(indent);
        }
    }

    fn python(&mut self, out: &mut Vec<Stmt>, code: &str) {
        if code.contains("renpy.display_menu") {
            self.custom_menus += 1;
        }
        for (call, make) in [("renpy.jump(", true), ("renpy.call(", false)] {
            if let Some((name, _)) = code.split_once(call).and_then(|(_, r)| quoted_text(r)) {
                out.push(if make { Stmt::Jump(name) } else { Stmt::Call(name, String::new()) });
                return;
            }
        }
        if code.contains("random") {
            out.push(Stmt::Random);
        }
        let e = effects(code);
        if !e.is_empty() {
            out.push(Stmt::Effect(e));
        } else if renpy_helpers::method_call(code).is_some() {
            out.push(Stmt::Code(code.trim().to_string()));
        }
    }
}

// ---- reading a compiled script ----

/// The statements of one compiled script, for games that ship no source.
pub struct Tree(Vec<Stmt>, usize, Library);

/// Reads the statement tree out of a `.rpyc` pickle, as data.
pub(crate) fn from_ast(p: &Pickle) -> Tree {
    let mut parser = Parser { lines: Vec::new(), pos: 0, label: String::new(), custom_menus: 0, library: Library::default() };
    for obj in &p.objs {
        if let PObj::Scalar { value: Value::Str(s), .. } = obj {
            if s.contains("class ") && s.contains("self.") {
                parser.library.scan_methods(s);
            }
        }
    }
    let mut out = Vec::new();
    if let PObj::Tuple(parts) = &p.objs[p.root] {
        if let Some(&list) = parts.get(1) {
            ast_block(p, list, &mut parser, &mut out);
        }
    }
    Tree(out, parser.custom_menus, parser.library)
}

/// A value of a `Parameter`'s or argument's source, `None` when there is none.
fn ast_source(p: &Pickle, id: Id) -> Option<String> {
    match &p.objs[id] {
        PObj::Global(..) | PObj::None => None,
        _ => first_str(p, id),
    }
}

/// The parameters of a compiled label: pairs in Ren'Py 7, a dict of
/// `Parameter` objects in Ren'Py 8.
fn ast_params(p: &Pickle, id: Id) -> Vec<Param> {
    let Some(&list) = attrs(p, id).get("parameters") else { return Vec::new() };
    match &p.objs[list] {
        PObj::List(items) | PObj::Tuple(items) => items
            .iter()
            .filter_map(|&i| {
                let PObj::Tuple(pair) = &p.objs[i] else { return None };
                Some((str_of(p, *pair.first()?)?.to_string(), pair.get(1).and_then(|&d| ast_source(p, d))))
            })
            .collect(),
        PObj::Dict(pairs) | PObj::Inst { entries: pairs, .. } => pairs
            .iter()
            .filter_map(|&(k, v)| Some((str_of(p, k)?.to_string(), attrs(p, v).get("default").and_then(|&d| ast_source(p, d)))))
            .collect(),
        _ => Vec::new(),
    }
}

/// The arguments of a compiled `call`, written out as they were in the source.
fn ast_args(p: &Pickle, id: Id) -> String {
    let Some(PObj::List(items)) = attrs(p, id).get("arguments").map(|&v| &p.objs[v]) else { return String::new() };
    let args = items.iter().filter_map(|&i| {
        let PObj::Tuple(pair) = &p.objs[i] else { return None };
        let value = ast_source(p, *pair.get(1)?)?;
        Some(match pair.first().and_then(|&n| str_of(p, n)) {
            Some(name) => format!("{name}={value}"),
            None => value,
        })
    });
    args.collect::<Vec<_>>().join(", ")
}

/// [`helper_body`] for the statements of a compiled label.
fn ast_helper(p: &Pickle, block: Id, lines: &mut Vec<String>) -> bool {
    let PObj::List(items) = &p.objs[block] else { return false };
    items.iter().all(|&id| {
        let PObj::Inst { class, .. } = &p.objs[id] else { return false };
        let a = attrs(p, id);
        match class.as_str() {
            "renpy.ast.Python" => {
                let source = a.get("code").and_then(|&c| first_str(p, c)).unwrap_or_default();
                lines.extend(source.lines().map(|l| l.trim().to_string()));
                true
            }
            "renpy.ast.If" => {
                let Some(PObj::List(entries)) = a.get("entries").map(|&v| &p.objs[v]) else { return false };
                let [entry] = entries.as_slice() else { return false };
                let PObj::Tuple(pair) = &p.objs[*entry] else { return false };
                let guard = pair.first().and_then(|&c| first_str(p, c));
                guard.is_some_and(|g| g.trim_matches(['(', ')']) == "not _in_replay")
                    && pair.get(1).is_some_and(|&b| ast_helper(p, b, lines))
            }
            "renpy.ast.UserStatement" => {
                a.get("line").and_then(|&v| str_of(p, v)).is_some_and(|l| PASSIVE.contains(&first_word(l)))
            }
            other => ["Return", "Pass", "Say", "TranslateSay", "Translate", "EndTranslate", "Label", "Show", "Hide", "Scene", "With"]
                .iter()
                .any(|k| other.strip_prefix("renpy.ast.") == Some(k)),
        }
    })
}

/// Whether a compiled block ends by returning.
fn ast_returns(p: &Pickle, block: Id) -> bool {
    let PObj::List(items) = &p.objs[block] else { return false };
    items.last().is_some_and(|&id| matches!(&p.objs[id], PObj::Inst { class, .. } if class == "renpy.ast.Return"))
}

fn ast_block(p: &Pickle, list: Id, ps: &mut Parser, out: &mut Vec<Stmt>) {
    if let PObj::List(items) = &p.objs[list] {
        for &id in items {
            ast_stmt(p, id, ps, out);
        }
    }
}

/// A condition's source, with `True` (an `else` branch or a plain choice) as None.
fn ast_cond(p: &Pickle, id: Id) -> Option<String> {
    first_str(p, id).filter(|c| c != "True")
}

fn ast_stmt(p: &Pickle, id: Id, ps: &mut Parser, out: &mut Vec<Stmt>) {
    let PObj::Inst { class, .. } = &p.objs[id] else { return };
    let a = attrs(p, id);
    let flag = |k: &str| matches!(a.get(k).map(|&v| &p.objs[v]), Some(PObj::Scalar { value: Value::Bool(true), .. }));
    let text = |k: &str| a.get(k).and_then(|&v| str_of(p, v)).map(str::to_string);
    let block = |ps: &mut Parser, k: &str| {
        let mut body = Vec::new();
        if let Some(&b) = a.get(k) {
            ast_block(p, b, ps, &mut body);
        }
        body
    };
    match class.as_str() {
        "renpy.ast.Label" => {
            let Some(name) = text("_name").or_else(|| text("name")) else { return };
            ps.label = name.clone();
            let mut lines = Vec::new();
            if a.get("block").is_some_and(|&b| ast_returns(p, b) && ast_helper(p, b, &mut lines)) && !leaves(&lines) {
                let params = a.get("parameters").map(|&v| ast_params(p, v)).unwrap_or_default();
                ps.library.helpers.insert(name.clone(), Helper { params, lines });
            }
            out.push(Stmt::Label(name));
            let body = block(ps, "block");
            out.extend(body);
        }
        "renpy.ast.Menu" => {
            let label = ps.label.clone();
            let mut choices = Vec::new();
            if let Some(PObj::List(items)) = a.get("items").map(|&v| &p.objs[v]) {
                for &item in items {
                    let PObj::Tuple(t) = &p.objs[item] else { continue };
                    let (Some(&head), Some(&cond), Some(&body)) = (t.first(), t.get(1), t.get(2)) else { continue };
                    let Some(text) = str_of(p, head) else { continue };
                    let mut stmts = Vec::new();
                    ast_block(p, body, ps, &mut stmts);
                    choices.push(ChoiceS { text: text.to_string(), cond: ast_cond(p, cond), body: stmts });
                }
            }
            out.push(Stmt::Menu { label, choices });
        }
        "renpy.ast.If" => {
            let label = ps.label.clone();
            let mut branches = Vec::new();
            if let Some(PObj::List(entries)) = a.get("entries").map(|&v| &p.objs[v]) {
                for &entry in entries {
                    let PObj::Tuple(t) = &p.objs[entry] else { continue };
                    let (Some(&cond), Some(&body)) = (t.first(), t.get(1)) else { continue };
                    let mut stmts = Vec::new();
                    ast_block(p, body, ps, &mut stmts);
                    branches.push((ast_cond(p, cond), stmts));
                }
            }
            out.push(Stmt::If { label, branches });
        }
        "renpy.ast.While" => {
            let label = ps.label.clone();
            let body = block(ps, "block");
            out.push(Stmt::If { label, branches: vec![(Some("?".into()), body)] });
        }
        "renpy.ast.Jump" if !flag("expression") => out.extend(text("target").map(Stmt::Jump)),
        "renpy.ast.Call" if !flag("expression") => {
            let args = a.get("arguments").map(|&v| ast_args(p, v)).unwrap_or_default();
            out.extend(text("label").map(|label| Stmt::Call(label, args)));
        }
        "renpy.ast.Return" => out.push(Stmt::Return),
        "renpy.ast.Python" => {
            if let Some(src) = a.get("code").and_then(|&c| first_str(p, c)) {
                for line in src.lines() {
                    ps.python(out, line.trim());
                }
            }
        }
        _ => {}
    }
}

// ---- the flow graph ----

/// The assignments a line makes, itself or through a setter method.
fn line_effects(line: &str, library: &Library) -> Vec<Effect> {
    let direct = effects(line);
    if direct.is_empty() {
        library.method_lines(line).iter().filter_map(|l| effect(l)).collect()
    } else {
        direct
    }
}

/// Puts in place of each helper call and method call what it changes.
fn expand(stmts: Vec<Stmt>, library: &Library) -> Vec<Stmt> {
    let mut out = Vec::new();
    for s in stmts {
        let found = match s {
            Stmt::Call(label, args) => match library.helper_lines(&label, &args) {
                Some(lines) => lines.iter().flat_map(|l| line_effects(l, library)).collect(),
                None => {
                    out.push(Stmt::Call(label, args));
                    continue;
                }
            },
            Stmt::Code(line) => line_effects(&line, library),
            Stmt::Menu { label, choices } => {
                let choices = choices.into_iter().map(|c| ChoiceS { body: expand(c.body, library), ..c }).collect();
                out.push(Stmt::Menu { label, choices });
                continue;
            }
            Stmt::If { label, branches } => {
                let branches: Vec<_> = branches.into_iter().map(|(c, body)| (c, expand(body, library))).collect();
                // One that only picks what is said or shown splits nothing.
                if branches.iter().any(|(_, body)| !body.is_empty()) {
                    out.push(Stmt::If { label, branches });
                }
                continue;
            }
            other => {
                out.push(other);
                continue;
            }
        };
        if !found.is_empty() {
            out.push(Stmt::Effect(found));
        }
    }
    out
}

#[derive(Debug)]
enum Kind {
    Label,
    Menu,
    Choice { text: String, cond: Option<String>, after: Option<usize> },
    If,
    Jump(String),
    Call(String),
    Return,
    Effect(Vec<Effect>),
    Random,
}

#[derive(Debug)]
struct Node {
    kind: Kind,
    succ: Vec<usize>,
    label: String,
}

/// A condition that sends the story to another label, such as the check
/// before an ending.
#[derive(Clone, Debug, Serialize)]
pub struct Goal {
    pub id: usize,
    /// The label the condition leads to.
    pub target: String,
    /// The label the check sits in.
    pub in_label: String,
    pub cond: String,
    pub atoms: Vec<Atom>,
    /// The target's name looks like an ending.
    pub ending: bool,
}

#[derive(Default)]
pub struct Flow {
    nodes: Vec<Node>,
    label_node: HashMap<String, usize>,
    goals: Vec<Goal>,
    gates: Vec<usize>,
    pub custom_menus: usize,
}

const ENDING_WORDS: [&str; 9] = ["end", "epilog", "finale", "credit", "route", "true", "good", "bad", "best"];

impl Flow {
    /// Builds the flow of a game from its `.rpy` sources and the compiled
    /// scripts that have none.
    pub fn parse(sources: &[String], trees: &[Tree]) -> Flow {
        let mut flow = Flow::default();
        let mut raw = Vec::new();
        // A helper or method can be in another file than its use, so every file
        // is read before any of them is built.
        let mut library = Library::default();
        let mut files = Vec::new();
        for text in sources {
            let mut p = Parser { lines: read_lines(text), pos: 0, label: String::new(), custom_menus: 0, library: Library::default() };
            let stmts = p.block(p.lines.first().map_or(0, |l| l.indent));
            p.library.scan_methods(text);
            library.merge(&p.library);
            flow.custom_menus += p.custom_menus;
            files.push(stmts);
        }
        for Tree(stmts, custom, more) in trees {
            library.merge(more);
            flow.custom_menus += custom;
            files.push(stmts.clone());
        }
        for stmts in files {
            flow.build(&expand(stmts, &library), None, &mut raw);
        }
        // Jumps and calls can point at labels in any file.
        for i in 0..flow.nodes.len() {
            let target = match &flow.nodes[i].kind {
                Kind::Jump(t) | Kind::Call(t) => flow.label_node.get(t).copied(),
                _ => continue,
            };
            flow.nodes[i].succ.extend(target);
        }
        let mut seen = HashSet::new();
        for (gate, label, target, cond) in raw {
            let atoms = parse_cond(&cond);
            if atoms.iter().all(|a| matches!(a, Atom::Unknown { .. })) || !seen.insert((target.clone(), cond.clone())) {
                continue;
            }
            let lower = target.to_lowercase();
            let ending = ENDING_WORDS.iter().any(|w| lower.contains(w));
            flow.goals.push(Goal { id: 0, target, in_label: label, cond, atoms, ending });
            flow.gates.push(gate);
        }
        // Checks the story can reach from `start` come first, endings before
        // other checks, otherwise in script order.
        let live = flow.label_node.get("start").map(|&s| {
            let mut seen = HashSet::from([s]);
            let mut stack = vec![s];
            while let Some(n) = stack.pop() {
                for &t in &flow.nodes[n].succ {
                    if seen.insert(t) {
                        stack.push(t);
                    }
                }
            }
            seen
        });
        let mut order: Vec<usize> = (0..flow.goals.len()).collect();
        order.sort_by_key(|&i| (live.as_ref().is_some_and(|l| !l.contains(&flow.gates[i])), !flow.goals[i].ending));
        order.truncate(60);
        flow.goals = order.iter().map(|&i| flow.goals[i].clone()).collect();
        flow.gates = order.iter().map(|&i| flow.gates[i]).collect();
        for (i, g) in flow.goals.iter_mut().enumerate() {
            g.id = i;
        }
        flow
    }

    pub fn goals(&self) -> &[Goal] {
        &self.goals
    }

    /// What each choice in the game does before the story branches again, one
    /// list per choice. Mirrors what the walkthrough mod reads while playing.
    pub fn choice_effects(&self) -> Vec<Vec<Effect>> {
        let mut out = Vec::new();
        for choice in &self.nodes {
            let Kind::Choice { after, .. } = &choice.kind else { continue };
            let mut found = Vec::new();
            let mut at = choice.succ.first().copied();
            for _ in 0..400 {
                let Some(i) = at.filter(|i| Some(*i) != *after) else { break };
                match &self.nodes[i].kind {
                    Kind::Effect(e) => found.extend(e.iter().cloned()),
                    Kind::Random | Kind::Label | Kind::Jump(_) => {}
                    _ => break,
                }
                at = self.nodes[i].succ.first().copied();
            }
            if !found.is_empty() {
                out.push(found);
            }
        }
        out
    }

    /// Every variable the story changes, in a choice or anywhere else.
    pub fn changed(&self) -> BTreeSet<&str> {
        self.nodes
            .iter()
            .filter_map(|n| match &n.kind {
                Kind::Effect(e) => Some(e),
                _ => None,
            })
            .flatten()
            .map(|e| e.var.as_str())
            .collect()
    }

    fn add(&mut self, kind: Kind, succ: Vec<usize>, label: &str) -> usize {
        self.nodes.push(Node { kind, succ, label: label.to_string() });
        self.nodes.len() - 1
    }

    /// Adds `stmts` so each one leads to the next, the last to `next`.
    /// Returns where the block starts.
    fn build(&mut self, stmts: &[Stmt], next: Option<usize>, goals: &mut Vec<(usize, String, String, String)>) -> Option<usize> {
        let mut next = next;
        // Labels apply to the statements after them, so the name is tracked
        // forward first.
        let mut names = Vec::with_capacity(stmts.len());
        let mut current = String::new();
        for s in stmts {
            match s {
                Stmt::Label(n) => current = n.clone(),
                Stmt::Menu { label, .. } | Stmt::If { label, .. } => current = label.clone(),
                _ => {}
            }
            names.push(current.clone());
        }
        for (s, name) in stmts.iter().zip(&names).rev() {
            let succ: Vec<usize> = next.into_iter().collect();
            let id = match s {
                Stmt::Label(n) => {
                    let id = self.add(Kind::Label, succ, n);
                    self.label_node.insert(n.clone(), id);
                    id
                }
                Stmt::Effect(e) => self.add(Kind::Effect(e.clone()), succ, name),
                // `expand` leaves none behind.
                Stmt::Code(_) => continue,
                Stmt::Random => self.add(Kind::Random, succ, name),
                Stmt::Jump(t) => self.add(Kind::Jump(t.clone()), Vec::new(), name),
                Stmt::Call(t, _) => self.add(Kind::Call(t.clone()), succ, name),
                Stmt::Return => self.add(Kind::Return, Vec::new(), name),
                Stmt::Menu { label, choices } => {
                    let mut ids = Vec::new();
                    for c in choices {
                        let entry = self.build(&c.body, next, goals).or(next);
                        let kind = Kind::Choice { text: c.text.clone(), cond: c.cond.clone(), after: next };
                        ids.push(self.add(kind, entry.into_iter().collect(), label));
                    }
                    self.add(Kind::Menu, ids, label)
                }
                Stmt::If { label, branches } => {
                    let mut ids: Vec<usize> = Vec::new();
                    for (_, body) in branches {
                        ids.extend(self.build(body, next, goals).or(next));
                    }
                    if branches.last().is_some_and(|(c, _)| c.is_some()) {
                        ids.extend(next);
                    }
                    let id = self.add(Kind::If, ids, label);
                    for (cond, body) in branches {
                        let target = body.iter().find_map(|b| match b {
                            Stmt::Jump(t) | Stmt::Call(t, _) => Some(t.clone()),
                            _ => None,
                        });
                        if let (Some(c), Some(t)) = (cond, target) {
                            goals.push((id, label.clone(), t, c.clone()));
                        }
                    }
                    id
                }
            };
            next = Some(id);
        }
        next
    }

    /// The menus between `from` (a label, or the start of the game) and the
    /// check that `goal` stands for, with what each choice does.
    pub fn route(&self, goal: usize, from: Option<&str>) -> Route {
        let (Some(g), Some(&gate)) = (self.goals.get(goal), self.gates.get(goal)) else { return Route::default() };
        let start = from
            .and_then(|l| self.label_node.get(l))
            .or_else(|| self.label_node.get("start"))
            .copied();
        let Some(start) = start else { return Route::default() };

        // What can still reach the check.
        let mut back: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            for &s in &n.succ {
                back[s].push(i);
            }
        }
        let mut reaches = HashSet::from([gate]);
        let mut stack = vec![gate];
        while let Some(n) = stack.pop() {
            for &p in &back[n] {
                if reaches.insert(p) {
                    stack.push(p);
                }
            }
        }

        // The route in the order the story meets it.
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![start];
        while let Some(n) = stack.pop() {
            if !seen.insert(n) || !reaches.contains(&n) {
                continue;
            }
            order.push(n);
            stack.extend(self.nodes[n].succ.iter().rev());
        }

        let mut in_choice = HashSet::new();
        let mut groups: Vec<Group> = Vec::new();
        let mut gain: HashMap<String, f64> = HashMap::new();
        let mut random = 0;
        let add_gain = |gain: &mut HashMap<String, f64>, e: &Effect| {
            if let Op::Add { by } = e.op {
                if by > 0.0 && g.atoms.iter().any(|a| matches!(a, Atom::Cmp { var, cmp: Cmp::Ge | Cmp::Gt, .. } if *var == e.var)) {
                    *gain.entry(e.var.clone()).or_default() += by;
                }
            }
        };
        for &n in &order {
            let node = &self.nodes[n];
            match &node.kind {
                Kind::Random => random += 1,
                Kind::Menu => {
                    let mut choices = Vec::new();
                    for &c in &node.succ {
                        let Kind::Choice { text, cond, .. } = &self.nodes[c].kind else { continue };
                        let mut effs = Vec::new();
                        let mut at = self.nodes[c].succ.first().copied();
                        while let Some(i) = at.filter(|_| effs.len() < 24) {
                            match &self.nodes[i].kind {
                                Kind::Effect(e) => {
                                    in_choice.insert(i);
                                    effs.extend(e.iter().cloned());
                                }
                                Kind::Random => {}
                                _ => break,
                            }
                            at = self.nodes[i].succ.first().copied();
                        }
                        let score = effs.iter().map(|e| score(&g.atoms, e)).sum();
                        choices.push(Choice { text: text.clone(), cond: cond.clone(), effects: effs, score, best: false });
                    }
                    let top = choices.iter().map(|c| c.score).max().unwrap_or(0);
                    if top > 0 {
                        if let Some(c) = choices.iter_mut().find(|c| c.score == top) {
                            c.best = true;
                        }
                    }
                    // The best pick's gain counts toward the total.
                    for var in g.atoms.iter().filter_map(Atom::var) {
                        let by = |c: &Choice| -> f64 {
                            c.effects.iter().filter(|e| e.var == var).map(|e| if let Op::Add { by } = e.op { by } else { 0.0 }).sum()
                        };
                        let m = choices.iter().map(by).fold(0.0, f64::max);
                        if m > 0.0 {
                            *gain.entry(var.to_string()).or_default() += m;
                        }
                    }
                    if !choices.is_empty() {
                        if groups.last().is_none_or(|gr| gr.label != node.label) {
                            groups.push(Group { label: node.label.clone(), menus: Vec::new() });
                        }
                        groups.last_mut().unwrap().menus.push(MenuOut { choices });
                    }
                }
                _ => {}
            }
        }
        for &n in &order {
            if let (Kind::Effect(e), false) = (&self.nodes[n].kind, in_choice.contains(&n)) {
                e.iter().for_each(|e| add_gain(&mut gain, e));
            }
        }
        let mut gains: Vec<Gain> = gain.into_iter().map(|(var, by)| Gain { var, by }).collect();
        gains.sort_by(|a, b| a.var.cmp(&b.var));
        Route { groups, gains, random }
    }
}

/// How much one effect helps toward every condition of the goal.
fn score(atoms: &[Atom], e: &Effect) -> i32 {
    atoms
        .iter()
        .map(|a| match (a, &e.op) {
            (Atom::Cmp { var, cmp: Cmp::Ge | Cmp::Gt, .. }, Op::Add { by }) if *var == e.var => *by as i32,
            (Atom::Cmp { var, cmp: Cmp::Le | Cmp::Lt, .. }, Op::Add { by }) if *var == e.var => -*by as i32,
            (Atom::Cmp { var, cmp, value }, Op::Set { to: Val::Num(n) }) if *var == e.var => {
                let ok = match cmp {
                    Cmp::Ge => n >= value,
                    Cmp::Gt => n > value,
                    Cmp::Le => n <= value,
                    Cmp::Lt => n < value,
                    Cmp::Eq => n == value,
                    Cmp::Ne => n != value,
                };
                if ok { 50 } else { -50 }
            }
            (Atom::Flag { var, want }, Op::Set { to: Val::Bool(b) }) if *var == e.var => {
                if b == want { 50 } else { -50 }
            }
            (Atom::Text { var, eq, value }, Op::Set { to: Val::Str(s) }) if *var == e.var => {
                if (s == value) == *eq { 50 } else { -50 }
            }
            _ => 0,
        })
        .sum()
}

#[derive(Clone, Debug, Serialize)]
pub struct Choice {
    pub text: String,
    /// A condition the choice is only offered under.
    pub cond: Option<String>,
    pub effects: Vec<Effect>,
    pub score: i32,
    pub best: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct MenuOut {
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Group {
    pub label: String,
    pub menus: Vec<MenuOut>,
}

/// What the best picks add up to for one number the goal needs.
#[derive(Clone, Debug, Serialize)]
pub struct Gain {
    pub var: String,
    pub by: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Route {
    pub groups: Vec<Group>,
    pub gains: Vec<Gain>,
    /// Random events found on the way.
    pub random: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = r#"
default aff_mika = 0
label start:
    $ aff_mika = 0
    "Hello."
    menu:
        "Help carry the boxes":
            $ aff_mika += 1
            $ mika_met = True
        "Walk past":
            $ ren_met = True
    jump cafe_scene

label cafe_scene:
    menu:
        "Order what she ordered":
            $ aff_mika += 2
            $ mika_cafe = True
        "Order coffee":
            $ aff_mika += 1
        "Ask for tea":
            pass
    menu:
        "Win her the plush" if gold >= 300:
            $ aff_mika += 2
            $ mika_fair = True
            $ gold -= 300
        "Skip the games":
            $ mika_fair = False
    if aff_mika >= 4 and mika_fair:
        jump good_end
    else:
        jump bad_end

label good_end:
    "Good."
    return

label bad_end:
    return
"#;

    fn flow() -> Flow {
        Flow::parse(&[GAME.to_string()], &[])
    }

    #[test]
    fn effects_read_the_usual_forms() {
        let e = |s: &str| effect(s).map(|e| (e.var, e.op));
        assert_eq!(e("x += 2"), Some(("x".into(), Op::Add { by: 2.0 })));
        assert_eq!(e("x -= 300"), Some(("x".into(), Op::Add { by: -300.0 })));
        assert_eq!(e("x = x + 1"), Some(("x".into(), Op::Add { by: 1.0 })));
        assert_eq!(e("flag = True"), Some(("flag".into(), Op::Set { to: Val::Bool(true) })));
        assert_eq!(e("n = 5"), Some(("n".into(), Op::Set { to: Val::Num(5.0) })));
        assert_eq!(e("name = \"Noa\""), Some(("name".into(), Op::Set { to: Val::Str("Noa".into()) })));
        assert_eq!(e("name = \"Noa\" + x"), None);
        assert_eq!(e("a == 1"), None);
        assert_eq!(e("persistent.seen = True"), None);
    }

    #[test]
    fn conditions_split_into_atoms() {
        let a = parse_cond("aff_mika >= 8 and mika_fair and not ren_met");
        assert_eq!(a.len(), 3);
        assert_eq!(a[0], Atom::Cmp { var: "aff_mika".into(), cmp: Cmp::Ge, value: 8.0 });
        assert_eq!(a[1], Atom::Flag { var: "mika_fair".into(), want: true });
        assert_eq!(a[2], Atom::Flag { var: "ren_met".into(), want: false });
        assert_eq!(parse_cond("path == \"mira\"")[0], Atom::Text { var: "path".into(), eq: true, value: "mira".into() });
        assert!(matches!(parse_cond("a or b")[0], Atom::Unknown { .. }));
        assert_eq!(parse_cond("mika.points > 2")[0].var(), Some("mika.points"));
        assert_eq!(parse_cond("persistent.won")[0].var(), None);
        assert_eq!(parse_lock("not persistent.won")[0], Atom::Flag { var: "persistent.won".into(), want: false });
    }

    #[test]
    fn status_says_what_would_meet_a_condition() {
        let ge = Atom::Cmp { var: "x".into(), cmp: Cmp::Ge, value: 8.0 };
        assert_eq!(status(&ge, Some(&Val::Num(5.0))), Status { met: Some(false), target: Some(Val::Num(8.0)) });
        assert_eq!(status(&ge, Some(&Val::Num(9.0))).met, Some(true));
        let gt = Atom::Cmp { var: "x".into(), cmp: Cmp::Gt, value: 8.0 };
        assert_eq!(status(&gt, None).target, Some(Val::Num(9.0)));
        let flag = Atom::Flag { var: "f".into(), want: true };
        assert_eq!(status(&flag, Some(&Val::Bool(false))).target, Some(Val::Bool(true)));
        assert_eq!(status(&flag, None).met, Some(false));
        let path = Atom::Text { var: "p".into(), eq: true, value: "mira".into() };
        assert_eq!(status(&path, Some(&Val::Str("kira".into()))).target, Some(Val::Str("mira".into())));
        assert_eq!(status(&path, Some(&Val::Str("mira".into()))).met, Some(true));
    }

    #[test]
    fn finds_the_ending_check_as_a_goal() {
        let f = flow();
        let g = &f.goals()[0];
        assert_eq!((g.target.as_str(), g.in_label.as_str(), g.ending), ("good_end", "cafe_scene", true));
        assert_eq!(g.atoms.len(), 2);
    }

    #[test]
    fn route_lists_menus_and_marks_the_best_picks() {
        let f = flow();
        let r = f.route(0, None);
        let labels: Vec<_> = r.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["start", "cafe_scene"]);
        let cafe = &r.groups[1];
        assert_eq!(cafe.menus.len(), 2);
        let best = |m: &MenuOut| m.choices.iter().position(|c| c.best);
        assert_eq!(best(&cafe.menus[0]), Some(0));
        assert_eq!(best(&cafe.menus[1]), Some(0));
        assert_eq!(cafe.menus[1].choices[0].cond.as_deref(), Some("gold >= 300"));
        // 1 + 2 + 2 from the best picks.
        assert_eq!(r.gains.iter().find(|g| g.var == "aff_mika").map(|g| g.by), Some(5.0));
    }

    #[test]
    fn route_from_a_later_label_skips_earlier_menus() {
        let f = flow();
        let r = f.route(0, Some("cafe_scene"));
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].label, "cafe_scene");
    }

    #[test]
    fn choice_effects_stop_where_the_story_branches() {
        let game = "label start:\n    menu:\n        \"a\":\n            $ x += 1\n            jump on\n        \"b\":\n            if x:\n                $ y = 1\n    $ z = 1\nlabel on:\n    $ w = 2\n    return\n";
        let found: Vec<Vec<String>> =
            Flow::parse(&[game.to_string()], &[]).choice_effects().iter().map(|c| c.iter().map(|e| e.var.clone()).collect()).collect();
        assert_eq!(found, [["x", "w"]]);
    }

    #[test]
    fn choice_effects_go_through_helper_labels_and_methods() {
        let game = concat!(
            "init python:\n    class Friend:\n        def aff_chg(self, value):\n            self._affection += value\n",
            "label Change(who, value=1):\n    if not _in_replay:\n        $ who.aff_chg(value)\n    return\n",
            "label scene_one:\n    \"Hi.\"\n    return\n",
            "label start:\n    menu:\n        \"a\":\n            call Change(mika) from _a\n            call Change(ann, -2)\n",
            "        \"b\":\n            $ mika.aff_chg(3)\n",
            "        \"c\":\n            call scene_one\n            $ x = 1\n",
        );
        let found: Vec<Vec<(String, Op)>> = Flow::parse(&[game.to_string()], &[])
            .choice_effects()
            .into_iter()
            .map(|c| c.into_iter().map(|e| (e.var, e.op)).collect())
            .collect();
        let add = |var: &str, by| (var.to_string(), Op::Add { by });
        // "c" goes on after a call that only speaks and returns.
        assert_eq!(found.len(), 3);
        assert!(found.contains(&vec![("x".to_string(), Op::Set { to: Val::Num(1.0) })]));
        assert!(found.contains(&vec![add("mika.affection", 1.0), add("ann.affection", -2.0)]));
        assert!(found.contains(&vec![add("mika.affection", 3.0)]));
    }

    #[test]
    fn counts_menus_it_cannot_read() {
        let f = Flow::parse(&["label start:\n    $ r = renpy.display_menu([(\"a\", 1)])\n    call screen choice_box\n".to_string()], &[]);
        assert_eq!(f.custom_menus, 2);
    }
}
