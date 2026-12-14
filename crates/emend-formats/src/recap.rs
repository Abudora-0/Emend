//! "Where was I?": what a save says about the game and the moment it was made.
//! Everything here only reads.

use crate::pickle::{Id, PObj, Pickle};
use crate::renpy_fix::{attrs, int_of, str_of, Script};
use crate::{corrupt, Result};
use emend_tree::{Tree, Value};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const LINES: usize = 8;
const PLACES: usize = 8;

#[derive(Debug, Default, Serialize)]
pub struct Recap {
    /// Seconds since 1970, when the save records it.
    pub saved: Option<u64>,
    /// The version the game gave itself when the save was made.
    pub game_version: Option<String>,
    pub engine_version: Option<String>,
    /// Seconds played.
    pub playtime: Option<u64>,
    /// What the player called the save.
    pub name: Option<String>,
    /// The label, script file or map the save stopped in.
    pub place: Option<String>,
    /// The newest lines shown before saving, oldest first.
    pub lines: Vec<Line>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Line {
    pub who: Option<String>,
    pub what: String,
}

/// What the installed game has that the save could not have seen.
#[derive(Debug, PartialEq, Serialize)]
pub struct Since {
    /// Lines of dialogue written after the save.
    pub lines: usize,
    /// `(label, lines)`, the biggest first.
    pub places: Vec<(String, usize)>,
}

fn entry(save: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(save)).ok()?;
    let mut file = zip.by_name(name).ok()?;
    let mut out = Vec::new();
    file.read_to_end(&mut out).ok()?;
    Some(out)
}

fn metadata(save: &[u8]) -> serde_json::Value {
    entry(save, "json").and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()
}

fn text_of(v: Option<&serde_json::Value>) -> Option<String> {
    v.and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// The game version a Ren'Py save records, without reading the rest.
pub fn renpy_version(save: &[u8]) -> Option<String> {
    text_of(metadata(save).get("_version"))
}

/// Dialogue text without its `{...}` styling tags.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
        } else if chars.next_if_eq(&'{').is_some() {
            out.push('{');
        } else {
            chars.by_ref().find(|&d| d == '}');
        }
    }
    out.trim().to_string()
}

/// The elements of a list, plain or one of Ren'Py's own list classes.
fn items(p: &Pickle, id: Id) -> &[Id] {
    match &p.objs[id] {
        PObj::List(v) | PObj::Tuple(v) => v,
        PObj::Inst { items, .. } => items,
        _ => &[],
    }
}

fn store(p: &Pickle) -> HashMap<&str, Id> {
    let PObj::Tuple(parts) = &p.objs[p.root] else { return HashMap::new() };
    let entries = parts.first().and_then(|&r| p.entries(r)).unwrap_or(&[]);
    entries.iter().filter_map(|&(k, v)| Some((str_of(p, k)?.strip_prefix("store.")?, v))).collect()
}

/// The script file and statement the newest rollback entry resumes at.
fn stopped_at(p: &Pickle) -> Option<(String, i64, i64)> {
    let PObj::Tuple(parts) = &p.objs[p.root] else { return None };
    let log = attrs(p, *parts.get(1)?);
    let last = *items(p, *log.get("log")?).last()?;
    let current = *attrs(p, *attrs(p, last).get("context")?).get("current")?;
    let PObj::Tuple(t) = &p.objs[current] else { return None };
    let [file, version, serial] = t.as_slice() else { return None };
    Some((str_of(p, *file)?.to_string(), int_of(p, *version)?, int_of(p, *serial)?))
}

fn history(p: &Pickle, store: &HashMap<&str, Id>) -> Vec<Line> {
    let Some(&list) = store.get("_history_list") else { return Vec::new() };
    let mut lines: Vec<Line> = items(p, list)
        .iter()
        .rev()
        .filter_map(|&entry| {
            let a = attrs(p, entry);
            let what = plain(str_of(p, *a.get("what")?)?);
            if what.is_empty() {
                return None;
            }
            let who = a.get("who").and_then(|&w| str_of(p, w)).map(|w| {
                // A name kept as "[variable]" is read from the store.
                let var = w.strip_prefix('[').and_then(|w| w.strip_suffix(']'));
                var.and_then(|v| store.get(v)).and_then(|&v| str_of(p, v)).map_or_else(|| plain(w), plain)
            });
            Some(Line { who: who.filter(|w| !w.is_empty()), what })
        })
        .take(LINES)
        .collect();
    lines.reverse();
    lines
}

/// Reads a Ren'Py save. With the game's script the place is named by its label.
pub fn renpy(save: &[u8], script: Option<&Script>) -> Result<Recap> {
    let log = entry(save, "log").ok_or_else(|| corrupt("the save has no log entry"))?;
    let p = Pickle::parse(&log)?;
    let meta = metadata(save);
    let store = store(&p);
    let engine_version = entry(save, "renpy_version")
        .map(|v| String::from_utf8_lossy(&v).trim().trim_start_matches("Ren'Py").trim().to_string())
        .filter(|v| !v.is_empty());
    let runtime = meta.get("_game_runtime").and_then(|v| v.as_f64()).or_else(|| {
        match &p.objs[*store.get("_game_runtime")?] {
            PObj::Scalar { value: Value::Float(f), .. } => Some(*f),
            _ => None,
        }
    });
    let place = stopped_at(&p).map(|key| {
        let label = script.and_then(|s| s.node_label.get(&key)).cloned();
        label.unwrap_or_else(|| key.0.rsplit('/').next().unwrap_or(&key.0).to_string())
    });
    Ok(Recap {
        saved: meta.get("_ctime").and_then(|v| v.as_f64()).map(|s| s as u64),
        game_version: text_of(meta.get("_version")),
        engine_version,
        playtime: runtime.filter(|s| *s >= 1.0).map(|s| s as u64),
        name: text_of(meta.get("_save_name")),
        place,
        lines: history(&p, &store),
    })
}

/// Counts the dialogue compiled after `saved`, in seconds since 1970. Ren'Py
/// stamps each statement's name with the time it was first compiled and keeps
/// the name across updates. None when this game's names cannot be trusted:
/// the save stopped at a statement the script no longer has, or nothing in the
/// script is older than the save.
pub fn since(save: &[u8], script: &Script, saved: u64) -> Option<Since> {
    let log = entry(save, "log")?;
    let p = Pickle::parse(&log).ok()?;
    if !script.nodes.contains(&stopped_at(&p)?) {
        return None;
    }
    let saved = i64::try_from(saved).ok()?;
    // A line stamped in the future means the game was built with a wrong clock.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    if script.said.iter().any(|key| key.1 > now + 86_400) {
        return None;
    }
    let (new, old): (Vec<_>, Vec<_>) = script.said.iter().partition(|key| key.1 > saved);
    if old.is_empty() {
        return None;
    }
    let mut places: HashMap<&str, usize> = HashMap::new();
    for key in &new {
        let place = script.node_label.get(*key).map_or(key.0.as_str(), String::as_str);
        *places.entry(place).or_default() += 1;
    }
    let mut places: Vec<(String, usize)> = places.into_iter().map(|(n, c)| (n.to_string(), c)).collect();
    places.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    places.truncate(PLACES);
    Some(Since { lines: new.len(), places })
}

fn number(tree: &Tree, path: &str) -> Option<i64> {
    match tree.find(path)?.value {
        Some(Value::Int(n)) => Some(n),
        Some(Value::Float(f)) => Some(f as i64),
        _ => None,
    }
}

/// The game's `data` folder, next to the folder of `save` or under `www`.
fn data_file(save: &Path, name: &str) -> Option<serde_json::Value> {
    let game = save.parent()?.parent()?;
    let text = [game.join("data"), game.join("www/data")]
        .iter()
        .find_map(|d| std::fs::read_to_string(d.join(name)).ok())?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Reads an RPG Maker save from its tree. These record no version string, only
/// the editor's revision number, so the second value says whether the game
/// installed beside the save is the one that made it.
pub fn rpgmaker(save: &Path, tree: &Tree) -> (Recap, Option<bool>) {
    let place = number(tree, "map/_mapId").map(|id| {
        let maps = data_file(save, "MapInfos.json");
        let name = maps.as_ref().and_then(|m| text_of(m.get(id as usize)?.get("name")));
        name.unwrap_or_else(|| format!("Map {id}"))
    });
    let recap = Recap {
        playtime: number(tree, "system/_framesOnSave").filter(|f| *f >= 60).map(|f| f as u64 / 60),
        place,
        ..Recap::default()
    };
    let installed = data_file(save, "System.json").and_then(|s| s.get("versionId")?.as_i64());
    let same = installed.zip(number(tree, "system/_versionId")).map(|(a, b)| a == b);
    (recap, same)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A save with only what a recap reads, as protocol 2 pickle opcodes.
    fn save(json: &str, log: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [("json", json.as_bytes()), ("log", log), ("renpy_version", b"Ren'Py 8.1.3")] {
            zip.start_file(name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn text(out: &mut Vec<u8>, s: &str) {
        out.push(b'X');
        out.extend((s.len() as u32).to_le_bytes());
        out.extend(s.bytes());
    }

    /// `(store, log)` where the log's last entry stopped at
    /// `("game/day.rpy", 100, 7)` and one history line was shown.
    fn log() -> Vec<u8> {
        let mut o = vec![0x80, 2];
        // The store: {"store._history_list": [{who, what}], "store.mc": "Sam"}
        o.extend(b"}(");
        text(&mut o, "store._history_list");
        o.extend(b"](crenpy.character\nHistoryEntry\n)\x81}(");
        text(&mut o, "who");
        text(&mut o, "[mc]");
        text(&mut o, "what");
        text(&mut o, "{i}Hello{/i} {{there}");
        o.extend(b"ube");
        text(&mut o, "store.mc");
        text(&mut o, "Sam");
        o.push(b'u');
        // The log: an object holding a list of rollback entries.
        o.extend(b"crenpy.python\nRollbackLog\n)\x81}(");
        text(&mut o, "log");
        o.extend(b"](crenpy.python\nRollback\n)\x81}(");
        text(&mut o, "context");
        o.extend(b"crenpy.execution\nContext\n)\x81}(");
        text(&mut o, "current");
        text(&mut o, "game/day.rpy");
        o.extend(b"Kd");
        o.extend(b"K\x07\x87");
        o.extend(b"ububeub");
        o.extend(b"\x86.");
        o
    }

    #[test]
    fn reads_version_place_and_lines() {
        let bytes = save(r#"{"_version": "0.5", "_game_runtime": 3720.5, "_save_name": " "}"#, &log());
        let r = renpy(&bytes, None).unwrap();
        assert_eq!(r.game_version.as_deref(), Some("0.5"));
        assert_eq!(r.engine_version.as_deref(), Some("8.1.3"));
        assert_eq!(r.playtime, Some(3720));
        assert_eq!(r.name, None);
        assert_eq!(r.place.as_deref(), Some("day.rpy"));
        assert_eq!(r.lines, [Line { who: Some("Sam".into()), what: "Hello {there}".into() }]);
    }

    #[test]
    fn counts_only_dialogue_newer_than_the_save() {
        let bytes = save("{}", &log());
        let key = |version, serial| ("game/day.rpy".to_string(), version, serial);
        let mut script = Script::default();
        assert_eq!(since(&bytes, &script, 200), None);
        script.nodes.insert(key(100, 7));
        script.said = vec![key(100, 7), key(300, 8), key(300, 9)];
        script.node_label.insert(key(300, 8), "day_two".into());
        let found = since(&bytes, &script, 200).unwrap();
        assert_eq!(found.lines, 2);
        assert_eq!(found.places, [("day_two".to_string(), 1), ("game/day.rpy".to_string(), 1)]);
        // Recompiled from scratch: every name is newer than the save.
        assert_eq!(since(&bytes, &script, 50), None);
        script.said.push(key(4_000_000_000, 10));
        assert_eq!(since(&bytes, &script, 200), None);
    }
}
