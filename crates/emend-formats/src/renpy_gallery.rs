//! Gallery unlocking: what a Ren'Py game locks and how, and a drop-in that
//! opens the engine's galleries without touching what the story sees.

use crate::pickle::{Id, PObj, Pickle};
use crate::renpy_fix::{attrs, first_str, str_of};
use crate::renpy_rescue::{is_ours, remove_ours, write_ours};
use crate::Result;
use emend_tree::Value;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

const FILE: &str = "zz_emend_gallery.rpy";

/// A screen whose name has one of these words shows a gallery.
const WORDS: &[&str] = &["gallery", "replay", "album", "memories", "memory", "recollection", "cg", "extras"];

/// Variables with these in their name track the screen, not the player.
const SCREEN_STATE: &[&str] = &["page", "mode", "tab", "hover", "select", "show", "preview", "current", "index", "error", "debug"];

/// The dotted names a condition reads, leaving out what is inside strings.
fn names_in(cond: &str) -> impl Iterator<Item = &str> {
    cond.split(['"', '\'']).step_by(2).flat_map(|part| part.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')))
}

fn is_gallery_screen(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("gallery") || name.split('_').any(|w| WORDS.contains(&w))
}

/// What the game's script shows of its galleries.
#[derive(Debug, Default, Clone)]
pub struct Galleries {
    /// `Gallery()` and `MusicRoom()` objects, and `Replay()` buttons.
    pub galleries: usize,
    pub music_rooms: usize,
    pub replays: usize,
    pub screens: BTreeSet<String>,
    /// Conditions a gallery locks something behind, as `(screen, source)`.
    /// The screen is empty for a `Gallery` condition.
    pub conditions: BTreeSet<(String, String)>,
}

/// The string literal that starts `text`.
fn literal(text: &str) -> Option<String> {
    let text = text.trim_start();
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut out = String::new();
    let mut chars = text[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c if c == quote => return Some(out),
            c => out.push(c),
        }
    }
    None
}

/// Calls of `name(`, not of a longer name ending in it.
fn calls<'a>(line: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    line.match_indices(name)
        .filter(move |&(at, _)| !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        .map(move |(at, _)| &line[at + name.len()..])
}

impl Galleries {
    /// The conditions about what the player has done: ones reading `persistent`
    /// or a saved variable. Seen checks are left out, the mod answers those.
    pub fn locks(&self, defaults: &[String]) -> Vec<(&str, &str)> {
        let saved = |name: &str| {
            let lower = name.to_lowercase();
            name.starts_with("persistent.")
                || defaults.iter().any(|d| d == name) && (lower.contains("unlock") || !SCREEN_STATE.iter().any(|w| lower.contains(w)))
        };
        self.conditions
            .iter()
            .filter(|(_, c)| !c.contains("seen_") && names_in(c).any(saved))
            .map(|(s, c)| (s.as_str(), c.as_str()))
            .collect()
    }

    fn read_calls(&mut self, line: &str) {
        self.galleries += calls(line, "Gallery(").count();
        self.music_rooms += calls(line, "MusicRoom(").count();
        self.replays += calls(line, "Replay(").count();
        for (at, _) in line.match_indices(".condition(") {
            if let Some(c) = literal(&line[at + ".condition(".len()..]) {
                self.conditions.insert((String::new(), c));
            }
        }
    }

    pub(crate) fn read_source(&mut self, text: &str) {
        let mut screen: Option<String> = None;
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if !line.starts_with([' ', '\t']) {
                screen = t.strip_prefix("screen ").and_then(|rest| {
                    let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    is_gallery_screen(&name).then_some(name)
                });
                self.screens.extend(screen.clone());
                continue;
            }
            self.read_calls(t);
            let Some(screen) = &screen else { continue };
            let cond = ["if ", "elif ", "showif "].iter().find_map(|k| t.strip_prefix(k)).and_then(|c| c.strip_suffix(':'));
            if let Some(c) = cond {
                self.conditions.insert((screen.clone(), c.trim().to_string()));
            }
        }
    }

    /// The same, for a script that only ships compiled.
    pub(crate) fn read_compiled(&mut self, p: &Pickle) {
        for (id, obj) in p.objs.iter().enumerate() {
            match obj {
                PObj::Scalar { value: Value::Str(s), .. } => s.lines().for_each(|l| self.read_calls(l)),
                PObj::Inst { class, .. } if class.ends_with(".SLScreen") => {
                    let a = attrs(p, id);
                    let Some(name) = a.get("name").and_then(|&v| str_of(p, v)).filter(|n| is_gallery_screen(n)) else { continue };
                    let name = name.to_string();
                    self.read_conditions(p, id, &name);
                    self.screens.insert(name);
                }
                _ => {}
            }
        }
    }

    /// The conditions of every `if` under a compiled screen.
    fn read_conditions(&mut self, p: &Pickle, root: Id, screen: &str) {
        let mut seen = HashSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            match &p.objs[id] {
                PObj::Tuple(t) | PObj::List(t) => stack.extend(t),
                PObj::Inst { class, .. } => {
                    let a = attrs(p, id);
                    if class.ends_with(".SLIf") || class.ends_with(".SLShowIf") {
                        if let Some(PObj::List(entries)) = a.get("entries").map(|&e| &p.objs[e]) {
                            for &entry in entries {
                                let PObj::Tuple(pair) = &p.objs[entry] else { continue };
                                let cond = pair.first().and_then(|&c| first_str(p, c)).filter(|c| c != "True");
                                if let Some(c) = cond {
                                    self.conditions.insert((screen.to_string(), c));
                                }
                            }
                        }
                    }
                    stack.extend(a.values());
                }
                _ => {}
            }
        }
    }
}

/// Runs only while a gallery screen is being drawn or an engine gallery is
/// asked, and writes nothing, so story checks and saves behave as before.
const BODY: &str = r##"
    def in_gallery():
        if renpy.store._in_replay:
            return False
        screen = renpy.current_screen()
        if screen is None:
            return False
        name = screen.screen_name[0].lower()
        return "gallery" in name or any(word in WORDS for word in name.split("_"))

    def _unlocking(original):
        def seen(*args, **kwargs):
            if in_gallery():
                return True
            return original(*args, **kwargs)
        return seen

    for _name in ("seen_label", "seen_image", "seen_audio"):
        setattr(renpy, _name, _unlocking(getattr(renpy, _name)))

init 999 python:
    def zz_emend_open_galleries():
        # The button and image classes are private, so a throwaway gallery hands them over.
        probe = Gallery()
        probe.button("zz_emend")
        probe.image("zz_emend")
        button = probe.buttons["zz_emend"]
        type(button).check_unlock = lambda self: bool(self.images)
        type(button.images[0]).check_unlock = lambda self, all_prior: True
        MusicRoom.is_unlocked = lambda self, filename: True
        Replay.get_sensitive = lambda self: True

    zz_emend_open_galleries()
"##;

pub fn script() -> String {
    let words: Vec<String> = WORDS.iter().map(|w| format!("\"{w}\"")).collect();
    format!(
        "# Added by Emend. Opens the game's galleries. To undo, delete this file and its .rpyc.\n\n\
         init 999 python in zz_emend_gallery:\n\n    WORDS = ({})\n{BODY}",
        words.join(", ")
    )
}

pub fn install(game_dir: &Path) -> Result<()> {
    write_ours(&game_dir.join("game").join(FILE), &script())
}

pub fn remove(game_dir: &Path) -> Result<()> {
    remove_ours(&game_dir.join("game").join(FILE))
}

pub fn installed(game_dir: &Path) -> bool {
    is_ours(&game_dir.join("game").join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_gallery_screens_and_their_conditions() {
        let mut g = Galleries::default();
        g.read_source(concat!(
            "init python:\n    g = Gallery()\n    g.button(\"a\")\n    g.condition(\"persistent.won\")\n    mr = MusicRoom()\n",
            "screen cg_page():\n    if met_ann and day > 3:\n        textbutton \"x\" action Replay(\"scene\")\n    else:\n        null\n",
            "screen hud():\n    if gold > 3:\n        textbutton \"y\" action EndReplay()\n",
        ));
        assert_eq!((g.galleries, g.music_rooms, g.replays), (1, 1, 1));
        assert_eq!(g.screens.iter().collect::<Vec<_>>(), ["cg_page"]);
        let conditions: Vec<_> = g.conditions.iter().map(|(s, c)| (s.as_str(), c.as_str())).collect();
        assert_eq!(conditions, [("", "persistent.won"), ("cg_page", "met_ann and day > 3")]);
    }

    #[test]
    fn locks_leave_out_paging_and_seen_checks() {
        let mut g = Galleries::default();
        for c in ["gallery_page > 0", "renpy.seen_label(\"a\") or met_ann", "x == \"met_ann\"", "met_ann", "persistent.won", "page_unlocked"] {
            g.conditions.insert(("g".into(), c.into()));
        }
        let defaults = ["gallery_page".to_string(), "met_ann".into(), "page_unlocked".into()];
        let locks: Vec<_> = g.locks(&defaults).into_iter().map(|(_, c)| c).collect();
        assert_eq!(locks, ["met_ann", "page_unlocked", "persistent.won"]);
    }
}
