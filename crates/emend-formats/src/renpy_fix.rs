//! Save Fix for Ren'Py: compares a save with the game's current script and
//! repairs what a game update broke. Scripts and saves are only read as data;
//! nothing from either is ever run.

use crate::pickle::{Id, PObj, Pickle};
use crate::{corrupt, Result};
use emend_tree::Value;
use flate2::read::ZlibDecoder;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf, MAIN_SEPARATOR};

/// What the game's current script defines, gathered from `.rpy` sources,
/// compiled `.rpyc` files and `.rpa` archives.
#[derive(Default)]
pub struct Script {
    /// Class name to the attributes its methods assign with `self.x = ...`.
    pub classes: HashMap<String, HashSet<String>>,
    pub labels: HashSet<String>,
    /// Variables declared with `default`, in the main store.
    pub defaults: Vec<String>,
    /// Statement names from compiled scripts: (file, version, serial).
    pub nodes: HashSet<(String, i64, i64)>,
    /// Every identifier that appears anywhere in the script.
    pub words: HashSet<String>,
    pub version: Option<String>,
    /// `config.save_directory`, the name of the game's shared save folder.
    pub save_directory: Option<String>,
    pub files: usize,
    pub compiled: usize,
    pub unreadable: usize,
    /// Text of the game's own `.rpy` files, for Trace.
    pub sources: Vec<String>,
    /// The statements of compiled scripts that have no `.rpy` next to them.
    pub trees: Vec<crate::renpy_trace::Tree>,
    /// The label each compiled statement belongs to.
    pub node_label: HashMap<(String, i64, i64), String>,
    /// The compiled lines of dialogue in the game's own scripts, without
    /// translations.
    pub said: Vec<(String, i64, i64)>,
    /// How often each of those lines' text appears.
    pub lines: HashMap<String, u32>,
    /// Functions defined with `def`.
    pub defs: HashSet<String>,
    /// `(variable, shown name)` for each `Character` the game defines.
    pub characters: Vec<(String, String)>,
    /// What the game's own scripts show of its galleries.
    pub galleries: crate::renpy_gallery::Galleries,
    /// The game itself handles a save that fails to load.
    pub load_handler: bool,
    /// A loose script added to the game, by hand or by a mod, that does.
    pub added_handler: Option<String>,
    /// Loose compiled scripts in `game` that override a file inside an
    /// archive, with their sources, relative to `game`.
    pub overrides: Vec<String>,
    /// Statement names the game would have without those loose files.
    pub archive_nodes: HashSet<(String, i64, i64)>,
    pub(crate) in_engine: bool,
}

const MAX_FILE: u64 = 64 * 1024 * 1024;

impl Script {
    /// Reads the script under `root`: a game install folder or its `game` folder.
    pub fn read(root: &Path) -> Script {
        let game = if root.join("game").is_dir() { root.join("game") } else { root.to_path_buf() };
        let mut files = Vec::new();
        walk(&game, &mut files, 0);
        // The engine's own scripts define classes and labels saves use too.
        if let Some(common) = game.parent().map(|r| r.join("renpy").join("common")).filter(|c| c.is_dir()) {
            walk(&common, &mut files, 0);
        }
        // Emend's own fix files are not part of the game's script.
        files.retain(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(crate::renpy_rescue::PREFIX)));
        let mut s = Script::default();
        let loose = files.iter().filter(|p| ext(p) != "rpa").count();
        let sources: HashSet<PathBuf> = files.iter().filter(|p| is_source(&ext(p))).cloned().collect();
        let engine = game.parent().map(|r| r.join("renpy"));
        // A loose compiled script replaces the file of the same path in an archive.
        let compiled: HashMap<String, &PathBuf> = files
            .iter()
            .filter(|p| is_compiled(&ext(p)))
            .filter_map(|p| Some((p.strip_prefix(&game).ok()?.to_string_lossy().replace(MAIN_SEPARATOR, "/"), p)))
            .collect();
        let indexes: Vec<(&PathBuf, Vec<RpaEntry>)> = files
            .iter()
            .filter(|p| ext(p) == "rpa")
            .filter_map(|p| match rpa_entries(p) {
                Ok(entries) => Some((p, entries)),
                Err(_) => {
                    s.unreadable += 1;
                    None
                }
            })
            .collect();
        let archived: HashSet<&str> = indexes.iter().flat_map(|(_, e)| e.iter().map(|e| e.name.as_str())).collect();
        let overriding: HashSet<&PathBuf> = compiled
            .iter()
            .filter(|(name, _)| archived.contains(name.as_str()))
            .map(|(_, p)| *p)
            .collect();
        for (name, p) in compiled.iter().filter(|(_, p)| overriding.contains(*p)) {
            // The source has to go with it, or the game compiles it again.
            if sources.contains(&source_of(p)) {
                s.overrides.push(name.trim_end_matches('c').to_string());
            }
            s.overrides.push(name.clone());
        }
        s.overrides.sort();

        let mut override_nodes = HashSet::new();
        for p in &files {
            s.in_engine = engine.as_ref().is_some_and(|e| p.starts_with(e));
            match ext(p).as_str() {
                "rpy" | "rpym" => match fs::read_to_string(p) {
                    Ok(t) => {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let handled = s.load_handler;
                        s.add_source(&t);
                        if added_script(&name) && t.contains("load_failed_label") {
                            s.load_handler = handled;
                            s.added_handler = Some(name);
                        }
                    }
                    Err(_) => s.unreadable += 1,
                },
                "rpyc" | "rpymc" => {
                    let has_source = sources.contains(&source_of(p));
                    match fs::read(p) {
                        Ok(b) if overriding.contains(p) => {
                            let kept = std::mem::take(&mut s.nodes);
                            s.add_compiled(&b, has_source);
                            override_nodes.extend(std::mem::replace(&mut s.nodes, kept));
                        }
                        Ok(b) => s.add_compiled(&b, has_source),
                        Err(_) => s.unreadable += 1,
                    }
                }
                _ => continue,
            }
        }
        s.in_engine = false;
        for (path, entries) in &indexes {
            s.add_archive(path, entries, &compiled);
        }
        s.archive_nodes.extend(s.nodes.iter().cloned());
        s.nodes.extend(override_nodes);
        s.files += loose;
        s
    }

    pub fn is_empty(&self) -> bool {
        self.labels.is_empty() && self.classes.is_empty() && self.words.is_empty()
    }

    fn add_archive(&mut self, path: &Path, entries: &[RpaEntry], loose: &HashMap<String, &PathBuf>) {
        let Ok(mut f) = fs::File::open(path) else {
            self.unreadable += 1;
            return;
        };
        let sources: HashSet<&str> =
            entries.iter().map(|e| e.name.as_str()).filter(|n| is_source(&ext(Path::new(n)))).collect();
        for e in entries {
            let kind = ext(Path::new(&e.name));
            if !is_source(&kind) && !is_compiled(&kind) {
                continue;
            }
            let mut buf = vec![0; e.len as usize];
            if e.len > MAX_FILE || f.seek(SeekFrom::Start(e.offset)).is_err() || f.read_exact(&mut buf).is_err() {
                self.unreadable += 1;
                continue;
            }
            self.files += 1;
            if is_source(&kind) {
                self.add_source(&String::from_utf8_lossy(&buf));
            } else if loose.contains_key(&e.name) {
                // The game never runs this one, but would if the loose file went.
                let mut hidden = Script::default();
                hidden.add_compiled(&buf, true);
                self.archive_nodes.extend(hidden.nodes);
            } else {
                let has_source = sources.contains(e.name.trim_end_matches('c'));
                self.add_compiled(&buf, has_source);
            }
        }
    }

    fn add_source(&mut self, text: &str) {
        if !self.in_engine {
            self.galleries.read_source(text);
            self.sources.push(text.to_string());
            self.load_handler |= text.contains("load_failed_label");
        }
        self.add_words(text);
        self.add_classes(text);
        for line in text.lines() {
            let t = line.trim_start();
            if let Some(rest) = t.strip_prefix("label ") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect();
                if !name.is_empty() {
                    self.labels.insert(name);
                }
            } else if let Some(rest) = line.strip_prefix("default ") {
                // Only top level: an indented default belongs to a screen.
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect();
                if !name.is_empty() && !name.contains('.') && !name.starts_with('_') {
                    self.defaults.push(name);
                }
            } else if let Some(rest) = t.strip_prefix("define ").or_else(|| t.strip_prefix("$ ")) {
                if let Some((var, value)) = rest.split_once('=') {
                    self.add_character(var.trim(), value);
                }
                if let Some(rest) = rest.strip_prefix("config.version") {
                    if self.version.is_none() {
                        self.version = quoted(rest);
                    }
                } else if let Some(rest) = rest.strip_prefix("config.save_directory") {
                    if self.save_directory.is_none() {
                        self.save_directory = quoted(rest);
                    }
                }
            }
        }
    }

    /// Reads a compiled script: a header, then a zlib pickle of the statement tree.
    fn add_compiled(&mut self, bytes: &[u8], has_source: bool) {
        let Some(data) = rpyc_payload(bytes) else {
            self.unreadable += 1;
            return;
        };
        let Ok(p) = Pickle::parse(&data) else {
            self.unreadable += 1;
            return;
        };
        self.compiled += 1;
        if !has_source {
            self.trees.push(crate::renpy_trace::from_ast(&p));
            if !self.in_engine {
                self.galleries.read_compiled(&p);
            }
        }
        for (id, obj) in p.objs.iter().enumerate() {
            match obj {
                PObj::Scalar { value: Value::Str(s), .. } if !has_source => {
                    self.add_words(s);
                    self.load_handler |= !self.in_engine && s.contains("load_failed_label");
                    if s.contains("class ") || s.contains("def ") {
                        self.add_classes(s);
                    }
                }
                PObj::Inst { class, .. } if class.starts_with("renpy.ast.") => {
                    let a = attrs(&p, id);
                    let text = |k: &str| a.get(k).and_then(|&v| str_of(&p, v));
                    if let Some(key) = statement_name(&p, &a) {
                        if !self.in_engine
                            && matches!(class.as_str(), "renpy.ast.Say" | "renpy.ast.TranslateSay")
                            && !key.0.starts_with("game/tl/")
                        {
                            self.said.push(key.clone());
                            if let Some(what) = text("what") {
                                *self.lines.entry(what.to_string()).or_default() += 1;
                            }
                        }
                        self.nodes.insert(key);
                    }
                    let name = a.get("_name").or_else(|| a.get("name")).copied();
                    match name.map(|n| &p.objs[n]) {
                        Some(PObj::Scalar { value: Value::Str(s), .. }) if class == "renpy.ast.Label" => {
                            self.labels.insert(s.clone());
                            let mut under = Vec::new();
                            names_under(&p, id, &mut under);
                            for key in under {
                                self.node_label.insert(key, s.clone());
                            }
                        }
                        _ => {}
                    }
                    let store = text("store").unwrap_or("store");
                    if class == "renpy.ast.Default" && store == "store" {
                        if let Some(v) = text("varname").filter(|v| !v.starts_with('_')) {
                            self.defaults.push(v.to_string());
                        }
                    }
                    if class == "renpy.ast.Define" && store == "store" {
                        if let (Some(var), Some(code)) = (text("varname"), a.get("code").and_then(|&c| first_str(&p, c))) {
                            self.add_character(var, &code);
                        }
                    }
                    if class == "renpy.ast.Define" && store == "store.config" {
                        let value = || a.get("code").and_then(|&c| first_str(&p, c)).and_then(|s| quoted(&s));
                        match text("varname") {
                            Some("version") => self.version = self.version.take().or_else(value),
                            Some("save_directory") => self.save_directory = self.save_directory.take().or_else(value),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        self.add_flat_labels(&p);
    }

    /// A label written without an indented block owns the statements after it.
    fn add_flat_labels(&mut self, p: &Pickle) {
        let PObj::Tuple(parts) = &p.objs[p.root] else { return };
        let Some(PObj::List(statements)) = parts.get(1).map(|&l| &p.objs[l]) else { return };
        let mut label = None;
        for &statement in statements {
            let class = match &p.objs[statement] {
                PObj::Inst { class, .. } => class.as_str(),
                _ => continue,
            };
            if class == "renpy.ast.Label" {
                let a = attrs(p, statement);
                label = a.get("_name").or_else(|| a.get("name")).and_then(|&n| str_of(p, n));
            } else if let Some(label) = label {
                let mut under = Vec::new();
                names_under(p, statement, &mut under);
                for key in under {
                    self.node_label.entry(key).or_insert_with(|| label.to_string());
                }
            }
        }
    }

    /// Notes `var` when `value` creates a character with a fixed name.
    fn add_character(&mut self, var: &str, value: &str) {
        let value = value.trim();
        let Some(args) = ["Character(", "DynamicCharacter("].iter().find_map(|f| value.strip_prefix(f)) else { return };
        let args = args.trim_start();
        let args = args.strip_prefix("_(").unwrap_or(args).trim_start();
        // A first argument that is not a string is a variable, so no name yet.
        if args.starts_with(['"', '\'']) && var.chars().all(|c| c.is_alphanumeric() || c == '_') {
            if let Some(name) = quoted(args).filter(|n| !n.is_empty()) {
                self.characters.push((var.to_string(), name));
            }
        }
    }

    fn add_words(&mut self, text: &str) {
        for w in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            if w.len() > 1 && !w.chars().next().is_some_and(|c| c.is_ascii_digit()) && !self.words.contains(w) {
                self.words.insert(w.to_string());
            }
        }
    }

    /// Finds `class Name` blocks and the attributes they set on `self`.
    fn add_classes(&mut self, text: &str) {
        let mut current: Option<(String, usize)> = None;
        for line in text.lines() {
            let t = line.trim_start();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let indent = line.len() - t.len();
            if let Some((_, at)) = &current {
                if indent <= *at {
                    current = None;
                }
            }
            if let Some(rest) = t.strip_prefix("def ") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                self.defs.insert(name);
            }
            if let Some(rest) = t.strip_prefix("class ") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !name.is_empty() {
                    self.classes.entry(name.clone()).or_default();
                    current = Some((name, indent));
                }
                continue;
            }
            if let Some((name, _)) = &current {
                let mut rest = t;
                while let Some(i) = rest.find("self.") {
                    rest = &rest[i + 5..];
                    let attr: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    let after = rest[attr.len()..].trim_start();
                    if !attr.is_empty() && after.starts_with('=') && !after.starts_with("==") {
                        self.classes.get_mut(name).expect("class was added").insert(attr);
                    }
                }
            }
        }
    }
}

/// Patches and mods name their files to load last or say what they are for.
fn added_script(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.starts_with("zz") || lower.contains("recovery")
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// `.rpym` files are modules a game loads itself, with `renpy.load_module`.
fn is_source(ext: &str) -> bool {
    matches!(ext, "rpy" | "rpym")
}

fn is_compiled(ext: &str) -> bool {
    matches!(ext, "rpyc" | "rpymc")
}

/// Where the source of a compiled script would be.
fn source_of(p: &Path) -> PathBuf {
    p.with_extension(ext(p).trim_end_matches('c'))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 8 {
        return;
    }
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if p.is_dir() {
            // Saves and the engine's own cache are not part of the script.
            if name != "saves" && name != "cache" {
                walk(&p, out, depth + 1);
            }
        } else if (is_source(&ext(&p)) || is_compiled(&ext(&p)) || ext(&p) == "rpa")
            && e.metadata().is_ok_and(|m| m.len() <= if ext(&p) == "rpa" { u64::MAX } else { MAX_FILE })
        {
            out.push(p);
        }
    }
}

fn quoted(text: &str) -> Option<String> {
    let start = text.find(['"', '\''])?;
    let q = text[start..].chars().next()?;
    let rest = &text[start + 1..];
    Some(rest[..rest.find(q)?].to_string())
}

/// The statement pickle inside a `.rpyc`: slot 1 of a `RENPY RPC2` file, or
/// the whole file in the old format.
fn rpyc_payload(bytes: &[u8]) -> Option<Vec<u8>> {
    let body = if let Some(rest) = bytes.strip_prefix(b"RENPY RPC2") {
        let mut pos = 0;
        loop {
            let head = rest.get(pos..pos + 12)?;
            let num = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()) as usize;
            let (slot, start, len) = (num(0), num(4), num(8));
            if slot == 0 {
                return None;
            }
            if slot == 1 {
                break bytes.get(start..start + len)?;
            }
            pos += 12;
        }
    } else {
        bytes
    };
    let mut out = Vec::new();
    ZlibDecoder::new(body).take(MAX_FILE * 4).read_to_end(&mut out).ok()?;
    Some(out)
}

struct RpaEntry {
    name: String,
    offset: u64,
    len: u64,
}

/// Lists the files in a Ren'Py archive (RPA-2.0 and RPA-3.x).
fn rpa_entries(path: &Path) -> Result<Vec<RpaEntry>> {
    let mut f = fs::File::open(path)?;
    let mut head = [0u8; 64];
    let n = f.read(&mut head)?;
    let line = String::from_utf8_lossy(&head[..n]);
    let line = line.lines().next().unwrap_or("");
    let parts: Vec<&str> = line.split_whitespace().collect();
    let (offset, key) = match parts.as_slice() {
        [v, off, key, ..] if v.starts_with("RPA-3.") => (u64::from_str_radix(off, 16), u64::from_str_radix(key, 16).unwrap_or(0)),
        [v, off, ..] if *v == "RPA-2.0" => (u64::from_str_radix(off, 16), 0),
        _ => return Err(corrupt("not a Ren'Py archive")),
    };
    let offset = offset.map_err(|_| corrupt("bad archive header"))?;
    f.seek(SeekFrom::Start(offset))?;
    let mut packed = Vec::new();
    f.take(MAX_FILE).read_to_end(&mut packed)?;
    let mut index = Vec::new();
    ZlibDecoder::new(Cursor::new(packed)).take(MAX_FILE).read_to_end(&mut index)?;
    let p = Pickle::parse(&index)?;
    let mut out = Vec::new();
    let PObj::Dict(files) = &p.objs[p.root] else { return Err(corrupt("bad archive index")) };
    for &(k, v) in files {
        let Some(name) = str_of(&p, k) else { continue };
        let PObj::List(parts) = &p.objs[v] else { continue };
        // A file split in several parts or with an inline prefix is not a script we need.
        let [part] = parts.as_slice() else { continue };
        let PObj::Tuple(t) = &p.objs[*part] else { continue };
        let (Some(o), Some(l)) = (t.first().and_then(|&i| int_of(&p, i)), t.get(1).and_then(|&i| int_of(&p, i))) else {
            continue;
        };
        let empty_prefix = |i: Id| match &p.objs[i] {
            PObj::Other { text, .. } => text == "bytes (0)" || text.starts_with("byte string (0 "),
            PObj::Scalar { value: Value::Str(s), .. } => s.is_empty(),
            _ => false,
        };
        if t.get(2).is_some_and(|&i| !empty_prefix(i)) {
            continue;
        }
        out.push(RpaEntry { name: name.replace('\\', "/"), offset: (o as u64) ^ key, len: (l as u64) ^ key });
    }
    Ok(out)
}

/// The names of the files inside a Ren'Py archive.
pub fn archived_files(path: &Path) -> Result<Vec<String>> {
    Ok(rpa_entries(path)?.into_iter().map(|e| e.name).collect())
}

pub(crate) fn str_of(p: &Pickle, id: Id) -> Option<&str> {
    match &p.objs[id] {
        PObj::Scalar { value: Value::Str(s), .. } => Some(s),
        _ => None,
    }
}

pub(crate) fn int_of(p: &Pickle, id: Id) -> Option<i64> {
    match &p.objs[id] {
        PObj::Scalar { value: Value::Int(i), .. } => Some(*i),
        _ => None,
    }
}

/// The first string inside an object, such as the source of a PyCode.
pub(crate) fn first_str(p: &Pickle, id: Id) -> Option<String> {
    let mut stack = vec![id];
    let mut seen = HashSet::new();
    while let Some(i) = stack.pop() {
        if !seen.insert(i) {
            continue;
        }
        match &p.objs[i] {
            PObj::Scalar { value: Value::Str(s), .. } => return Some(s.clone()),
            PObj::Tuple(t) | PObj::List(t) => stack.extend(t.iter().rev()),
            PObj::Inst { args, state, .. } => {
                stack.extend(state.iter());
                stack.extend(args.iter());
            }
            _ => {}
        }
    }
    None
}

/// Attributes of an object: its state dict, or the slot dict of a
/// `(dict, slots)` state, as Ren'Py's statement nodes use.
pub(crate) fn attrs(p: &Pickle, id: Id) -> HashMap<String, Id> {
    let mut out = HashMap::new();
    let PObj::Inst { state, entries, .. } = &p.objs[id] else { return out };
    let mut add = |pairs: &[(Id, Id)]| {
        for &(k, v) in pairs {
            if let Some(name) = str_of(p, k) {
                out.insert(name.to_string(), v);
            }
        }
    };
    add(entries);
    if let Some(s) = state {
        match &p.objs[*s] {
            PObj::Dict(e) => add(e),
            PObj::Tuple(t) => {
                for &part in t {
                    if let PObj::Dict(e) = &p.objs[part] {
                        add(e);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Candidate {
    pub name: String,
    /// Share of the saved object's attributes the class also sets, 0 to 100.
    pub score: u8,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finding {
    /// The save stores objects of a class the script no longer defines. The
    /// game cannot load it until the save points at a class that exists.
    ClassMissing { class: String, objects: usize, candidates: Vec<Candidate>, suggested: Option<String> },
    /// The statement the save resumes at is gone. Ren'Py rolls back to the
    /// newest earlier point that still exists, if there is one.
    /// `gone` means nothing the save remembers is left, so no fix can place it.
    ResumeMissing { steps_back: Option<usize>, gone: bool },
    /// Variables the game added since; it fills in their defaults on load.
    NewVariables { names: Vec<String> },
    /// Variables the script no longer mentions.
    Leftovers { names: Vec<String> },
}

#[derive(Debug, Serialize)]
pub struct Diagnosis {
    pub save_version: Option<String>,
    pub game_version: Option<String>,
    pub findings: Vec<Finding>,
    /// Store classes and functions the save refers to that the script does not
    /// define, as `(module, name)`.
    #[serde(skip)]
    pub undefined: Vec<(String, String)>,
    /// No point in the save's history exists in the script.
    #[serde(skip)]
    pub stuck: bool,
    /// Stuck, but would load without the loose files overriding the archives.
    #[serde(skip)]
    pub stuck_by_override: bool,
    /// The save stopped at, or passed, a statement this script has. Names are
    /// stamped with the time they were first compiled, so only the same game
    /// shares them.
    #[serde(skip)]
    pub shares_statement: bool,
    /// How many of the save's own variables the script mentions, and how many
    /// it has.
    #[serde(skip)]
    pub variables: (usize, usize),
}

/// Names the engine keeps in the store on its own.
const ENGINE_NAMES: &[&str] = &[
    "save_name", "main_menu", "mouse_visible", "suppress_overlay", "default_mouse", "nvl_list", "nvl_variant",
    "menu", "adv", "nvl", "narrator", "centered", "vcentered", "extend", "name_only", "predict_say", "say",
    "renpy", "config", "gui", "persistent", "store", "ui", "im", "layout", "build", "director", "iap",
    "achievement", "updater", "voice", "sv", "preferences", "style", "theme", "anim", "achievements",
];

/// Compares a Ren'Py save with the game's current script.
pub fn diagnose(save: &[u8], script: &Script) -> Result<Diagnosis> {
    let mut zip = zip::ZipArchive::new(Cursor::new(save)).map_err(|_| corrupt("the save is not a zip file"))?;
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut e = zip.by_name(name).ok()?;
        let mut b = Vec::new();
        e.read_to_end(&mut b).ok()?;
        Some(b)
    };
    let log = read("log").ok_or_else(|| corrupt("the save has no log entry"))?;
    let save_version = read("json")
        .and_then(|j| serde_json::from_slice::<serde_json::Value>(&j).ok())
        .and_then(|j| j.get("_version").and_then(|v| v.as_str().map(str::to_string)));
    let p = Pickle::parse(&log)?;
    let mut findings = Vec::new();

    // Objects grouped by store class, with the attributes they carry.
    let mut objects: HashMap<String, (usize, HashSet<String>)> = HashMap::new();
    for (id, o) in p.objs.iter().enumerate() {
        if let PObj::Inst { class, .. } = o {
            if class.starts_with("store.") {
                let e = objects.entry(class.clone()).or_default();
                e.0 += 1;
                e.1.extend(attrs(&p, id).into_keys());
            }
        }
    }
    let used: HashSet<String> = p
        .globals
        .iter()
        .filter(|g| g.module == "store")
        .map(|g| g.name.clone())
        .collect();
    // A name the script never mentions is gone. One it mentions may be a
    // function or an alias, which this check cannot tell apart, so it is left alone.
    let mut missing: Vec<&String> =
        used.iter().filter(|n| !script.classes.contains_key(*n) && !script.words.contains(*n)).collect();
    missing.sort();
    if !script.classes.is_empty() {
        for name in missing {
            let class = format!("store.{name}");
            let (count, fields) = objects.get(&class).cloned().unwrap_or_default();
            let mut candidates: Vec<Candidate> = script
                .classes
                .iter()
                .filter(|(c, _)| !used.contains(*c))
                .map(|(c, attrs)| {
                    let shared = fields.iter().filter(|f| attrs.contains(*f)).count();
                    let score = if fields.is_empty() { 0 } else { (shared * 100 / fields.len()) as u8 };
                    Candidate { name: c.clone(), score }
                })
                .filter(|c| c.score > 0)
                .collect();
            candidates.sort_by(|a, b| b.score.cmp(&a.score).then(a.name.cmp(&b.name)));
            candidates.truncate(6);
            let suggested = match candidates.as_slice() {
                [best, rest @ ..] if best.score >= 60 && rest.first().is_none_or(|n| n.score + 20 <= best.score) => {
                    Some(best.name.clone())
                }
                _ => None,
            };
            findings.push(Finding::ClassMissing { class, objects: count, candidates, suggested });
        }
    }

    let resume = resume_check(&p, script, &script.nodes);
    if let Some(steps_back) = resume {
        let gone = steps_back.is_none() && nothing_left(&p, script);
        findings.push(Finding::ResumeMissing { steps_back, gone });
    }
    let stuck = resume == Some(None);
    let stuck_by_override =
        stuck && !script.overrides.is_empty() && !matches!(resume_check(&p, script, &script.archive_nodes), Some(None));
    let undefined = if script.is_empty() {
        Vec::new()
    } else {
        p.globals
            .iter()
            .filter(|g| g.module == "store" || g.module.starts_with("store."))
            .filter(|g| !script.classes.contains_key(&g.name) && !script.defs.contains(&g.name))
            .map(|g| (g.module.clone(), g.name.clone()))
            .collect()
    };

    let roots = store_names(&p);
    let own: Vec<&String> = roots.iter().filter(|n| !n.starts_with('_') && !ENGINE_NAMES.contains(&n.as_str())).collect();
    let variables = (own.iter().filter(|n| script.words.contains(n.as_str())).count(), own.len());
    let shares_statement = shares_statement(&p, script);
    if !script.is_empty() {
        let have: HashSet<&str> = roots.iter().map(String::as_str).collect();
        let mut new: Vec<String> = script.defaults.iter().filter(|d| !have.contains(d.as_str())).cloned().collect();
        new.sort();
        new.dedup();
        if !new.is_empty() {
            findings.push(Finding::NewVariables { names: new });
        }
        let mut old: Vec<String> = roots
            .iter()
            .filter(|n| !n.starts_with('_') && !ENGINE_NAMES.contains(&n.as_str()) && !script.words.contains(*n))
            .cloned()
            .collect();
        old.sort();
        if !old.is_empty() {
            findings.push(Finding::Leftovers { names: old });
        }
    }

    Ok(Diagnosis {
        save_version,
        game_version: script.version.clone(),
        findings,
        undefined,
        stuck,
        stuck_by_override,
        shares_statement,
        variables,
    })
}

/// Top level store variable names in a save.
fn store_names(p: &Pickle) -> Vec<String> {
    let PObj::Tuple(parts) = &p.objs[p.root] else { return Vec::new() };
    let Some(entries) = parts.first().and_then(|&r| p.entries(r)) else { return Vec::new() };
    entries
        .iter()
        .filter_map(|&(k, _)| str_of(p, k))
        .filter_map(|k| k.strip_prefix("store."))
        .filter(|k| !k.contains('.'))
        .map(str::to_string)
        .collect()
}

/// Checks the statement each rollback entry would resume at, newest first.
/// None when the newest one exists or the script has no statement names.
/// Some(Some(n)) when Ren'Py has to go back n entries, Some(None) when no
/// entry can be resumed.
fn resume_check(p: &Pickle, script: &Script, nodes: &HashSet<(String, i64, i64)>) -> Option<Option<usize>> {
    if nodes.is_empty() {
        return None;
    }
    let PObj::Tuple(parts) = &p.objs[p.root] else { return None };
    let log = *parts.get(1)?;
    let entries = attrs(p, log);
    let PObj::List(rollbacks) = &p.objs[*entries.get("log")?] else { return None };
    let exists = |rb: Id| -> Option<bool> {
        let ctx = *attrs(p, rb).get("context")?;
        let current = *attrs(p, ctx).get("current")?;
        Some(match &p.objs[current] {
            PObj::Tuple(t) if t.len() == 3 => {
                let key = (str_of(p, t[0])?.to_string(), int_of(p, t[1])?, int_of(p, t[2])?);
                nodes.contains(&key)
            }
            PObj::Scalar { value: Value::Str(s), .. } => script.labels.contains(s),
            _ => return None,
        })
    };
    let newest: Vec<Id> = rollbacks.iter().rev().copied().collect();
    match exists(*newest.first()?)? {
        true => None,
        false => Some(newest.iter().position(|&rb| exists(rb) == Some(true))),
    }
}

/// Nothing to resume by: none of the files the save passed through is still in
/// the script, and none of its dialogue appears there exactly once. Mirrors
/// what the recovery script looks for.
fn nothing_left(p: &Pickle, script: &Script) -> bool {
    let PObj::Tuple(parts) = &p.objs[p.root] else { return false };
    let (Some(&roots), Some(&log)) = (parts.first(), parts.get(1)) else { return false };
    if script.lines.is_empty() {
        return false;
    }
    let files: HashSet<&str> = script.nodes.iter().map(|n| n.0.as_str()).collect();
    let passed = attrs(p, log).get("log").is_some_and(|&list| {
        let PObj::List(rollbacks) = &p.objs[list] else { return false };
        rollbacks.iter().any(|&rb| {
            let current = attrs(p, rb).get("context").and_then(|&c| attrs(p, c).get("current").copied());
            let Some(PObj::Tuple(t)) = current.map(|c| &p.objs[c]) else { return false };
            t.first().and_then(|&f| str_of(p, f)).is_some_and(|f| files.contains(f))
        })
    });
    if passed {
        return false;
    }
    let root = |name: &str| p.entries(roots)?.iter().find(|&&(k, _)| str_of(p, k) == Some(name)).map(|&(_, v)| v);
    let history: &[Id] = match root("store._history_list").map(|l| &p.objs[l]) {
        Some(PObj::List(items)) | Some(PObj::Inst { items, .. }) => items,
        _ => &[],
    };
    !history
        .iter()
        .filter_map(|&entry| attrs(p, entry).get("what").copied())
        .chain(root("store._last_say_what"))
        .any(|what| str_of(p, what).is_some_and(|w| script.lines.get(w) == Some(&1)))
}

/// True when any rollback entry is a statement of this game's script. The
/// engine's own statements do not count, every game on that engine has them.
fn shares_statement(p: &Pickle, script: &Script) -> bool {
    let PObj::Tuple(parts) = &p.objs[p.root] else { return false };
    let Some(&log) = parts.get(1) else { return false };
    let Some(&list) = attrs(p, log).get("log") else { return false };
    let PObj::List(rollbacks) = &p.objs[list] else { return false };
    rollbacks.iter().any(|&rb| {
        let current = attrs(p, rb).get("context").and_then(|&c| attrs(p, c).get("current").copied());
        let Some(PObj::Tuple(t)) = current.map(|c| &p.objs[c]) else { return false };
        let [file, version, serial] = t.as_slice() else { return false };
        let (Some(file), Some(version), Some(serial)) = (str_of(p, *file), int_of(p, *version), int_of(p, *serial)) else {
            return false;
        };
        let key = (file.to_string(), version, serial);
        !file.starts_with("renpy/") && (script.nodes.contains(&key) || script.archive_nodes.contains(&key))
    })
}

/// A compiled statement's name, `(file, version, serial)`. Ren'Py 8.2 and
/// later keep it in three fields, older ones in a tuple.
fn statement_name(p: &Pickle, a: &HashMap<String, Id>) -> Option<(String, i64, i64)> {
    let (file, version, serial) = match (a.get("filename"), a.get("name_version"), a.get("name_serial")) {
        (Some(&f), Some(&v), Some(&s)) => (f, v, s),
        _ => match &p.objs[*a.get("_name").or_else(|| a.get("name"))?] {
            PObj::Tuple(t) if t.len() == 3 => (t[0], t[1], t[2]),
            _ => return None,
        },
    };
    Some((str_of(p, file)?.to_string(), int_of(p, version)?, int_of(p, serial)?))
}

/// The name of every statement nested under `root`.
fn names_under(p: &Pickle, root: Id, out: &mut Vec<(String, i64, i64)>) {
    let mut stack = vec![root];
    let mut seen = HashSet::new();
    while let Some(i) = stack.pop() {
        if !seen.insert(i) {
            continue;
        }
        match &p.objs[i] {
            PObj::Tuple(t) | PObj::List(t) | PObj::Set(t) => stack.extend(t.iter()),
            PObj::Dict(e) => stack.extend(e.iter().flat_map(|&(k, v)| [k, v])),
            PObj::Inst { class, args, state, items, entries } => {
                if class.starts_with("renpy.ast.") {
                    out.extend(statement_name(p, &attrs(p, i)));
                }
                stack.extend(state.iter().chain(args.iter()).chain(items.iter()));
                stack.extend(entries.iter().flat_map(|&(k, v)| [k, v]));
            }
            _ => {}
        }
    }
}

/// The label a save is stopped in: where its newest rollback point sits in
/// the compiled script. None when the script has no compiled statements.
pub fn position(log: &[u8], script: &Script) -> Option<String> {
    let p = Pickle::parse(log).ok()?;
    let PObj::Tuple(parts) = &p.objs[p.root] else { return None };
    let entries = attrs(&p, *parts.get(1)?);
    let PObj::List(rollbacks) = &p.objs[*entries.get("log")?] else { return None };
    let ctx = *attrs(&p, *attrs(&p, *rollbacks.last()?).get("context")?).get("current")?;
    match &p.objs[ctx] {
        PObj::Tuple(t) if t.len() == 3 => {
            let key = (str_of(&p, t[0])?.to_string(), int_of(&p, t[1])?, int_of(&p, t[2])?);
            script.node_label.get(&key).cloned()
        }
        PObj::Scalar { value: Value::Str(s), .. } => Some(s.clone()),
        _ => None,
    }
}

/// Points every reference to `from` (a store class name) at `to` in a save's
/// log pickle and returns the new pickle.
pub fn rename_class(log: &[u8], from: &str, to: &str) -> Result<Vec<u8>> {
    let mut data = log.to_vec();
    // Each pass rewrites one reference; the pickle is parsed again so frame
    // lengths and offsets stay right.
    for _ in 0..64 {
        let p = Pickle::parse(&data)?;
        let Some(g) = p.globals.iter().find(|g| g.module == "store" && g.name == from) else {
            return Ok(data);
        };
        data = p.rename_global(&data, g, to)?;
    }
    Err(corrupt("too many references to rename"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_classes_labels_and_defaults() {
        let mut s = Script::default();
        s.add_source(
            "define config.version = \"1.2\"\ndefault aff_mika = 0\nlabel start:\n    \"Hi\"\ninit python:\n    class Relationship(object):\n        def __init__(self):\n            self.points = 0\n            self.met = False\n        def ok(self):\n            return self.points == 1\n    x = 1\n",
        );
        assert_eq!(s.version.as_deref(), Some("1.2"));
        assert_eq!(s.defaults, ["aff_mika"]);
        assert!(s.labels.contains("start"));
        let attrs = &s.classes["Relationship"];
        assert!(attrs.contains("points") && attrs.contains("met") && attrs.len() == 2);
        assert!(s.words.contains("aff_mika"));
    }

    #[test]
    fn characters_with_a_fixed_name_are_collected() {
        let mut s = Script::default();
        s.add_source(
            "define mk = Character(\"Mika\", color=\"#fff\")\ndefine a = Character(_('Ann'))\ndefine mc = Character(player_name)\n$ n = Character(None)\n",
        );
        assert_eq!(s.characters, [("mk".to_string(), "Mika".to_string()), ("a".to_string(), "Ann".to_string())]);
    }

    fn unhex(h: &str) -> Vec<u8> {
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
    }

    // ({"store.mika": Affinity(points=5), "store.ren": Affinity(points=7)}, None)
    const PROTO2: &str = "80027d710028580a00000073746f72652e6d696b6171016373746f72650a416666696e6974790a7102298171037d71045806000000706f696e747371054b057362580900000073746f72652e72656e71066802298171077d710868054b077362754e8671092e";
    const PROTO4: &str = "80049555000000000000007d94288c0a73746f72652e6d696b61948c0573746f7265948c08416666696e6974799493942981947d948c06706f696e7473944b0573628c0973746f72652e72656e9468042981947d9468074b077362754e86942e";

    #[test]
    fn renames_a_class_in_both_protocols() {
        for hex in [PROTO2, PROTO4] {
            let fixed = rename_class(&unhex(hex), "Affinity", "Relationship").unwrap();
            let p = Pickle::parse(&fixed).unwrap();
            let names: Vec<_> = p.globals.iter().map(|g| format!("{}.{}", g.module, g.name)).collect();
            assert_eq!(names, ["store.Relationship"]);
            let classes: Vec<_> = (0..p.objs.len()).filter_map(|i| p.class_of(i)).collect();
            assert_eq!(classes, ["store.Relationship", "store.Relationship"]);
            let points: Vec<_> = (0..p.objs.len()).filter_map(|i| attrs(&p, i).get("points").and_then(|&v| int_of(&p, v))).collect();
            assert_eq!(points, [5, 7]);
        }
    }

    #[test]
    fn suggests_the_class_with_the_same_fields() {
        let mut script = Script::default();
        script.add_source(concat!(
            "init python:\n",
            "    class Relationship:\n",
            "        def __init__(self):\n",
            "            self.points = 0\n",
            "    class Shop:\n",
            "        def __init__(self):\n",
            "            self.stock = []\n",
        ));
        // diagnose needs a zip; check the scoring through a save built in memory.
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("log", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, &unhex(PROTO4)).unwrap();
        let save = zip.finish().unwrap().into_inner();
        let d = diagnose(&save, &script).unwrap();
        let Some(Finding::ClassMissing { class, objects, suggested, .. }) = d.findings.first() else {
            panic!("expected a missing class, got {:?}", d.findings);
        };
        assert_eq!((class.as_str(), *objects, suggested.as_deref()), ("store.Affinity", 2, Some("Relationship")));
    }

    #[test]
    fn quoted_reads_either_quote() {
        assert_eq!(quoted(" = '0.9b'"), Some("0.9b".into()));
        assert_eq!(quoted(" = \"1.2\" # note"), Some("1.2".into()));
    }
}
