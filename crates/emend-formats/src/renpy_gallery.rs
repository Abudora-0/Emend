//! Gallery unlocking: what a Ren'Py game locks and how, and a drop-in that
//! puts Unlock and Lock buttons in its galleries without touching what the
//! story sees. A game with no gallery at all gets one built from its scenes.

use crate::pickle::{Id, PObj, Pickle};
use crate::renpy_fix::{attrs, first_str, str_of};
use crate::renpy_rescue::{is_ours, remove_ours, write_ours};
use crate::Result;
use emend_tree::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

const FILE: &str = "zz_emend_gallery.rpy";

/// A screen whose name has one of these words shows a gallery.
const WORDS: &[&str] = &["gallery", "replay", "album", "memories", "memory", "recollection", "cg", "extras"];

/// Record classes with these in their name are rewards. Unlocking one can grant
/// an achievement, so they stay as they are.
const REWARDS: &[&str] = &["trophy", "achievement", "medal"];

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
    /// Classes of the game's own that define an `unlocked` property.
    unlocked_in: BTreeSet<String>,
    /// Each class of the game and the class it extends.
    bases: BTreeMap<String, String>,
    /// First arguments of constructor calls, by class name.
    keys: BTreeMap<String, BTreeSet<String>>,
    /// Classes that set `locked` or `unlocked` as a plain attribute.
    assigned: BTreeSet<String>,
    /// Screens that read `.unlocked` or `.locked`, and screens that start replays.
    testing: BTreeSet<String>,
    replaying: BTreeSet<String>,
    /// Screens with something to unlock on them.
    stocked: BTreeSet<String>,
}

fn identifier(text: &str) -> &str {
    &text[..text.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(text.len())]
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

/// Whether a line of a screen puts something lockable on it.
fn holds_locks(text: &str) -> bool {
    text.contains("unlock") || text.contains("make_button(") || calls(text, "Replay(").next().is_some()
}

/// Whether what follows a name gives it a value.
fn assigns(rest: &str) -> bool {
    rest.trim_start().strip_prefix('=').is_some_and(|v| !v.starts_with('='))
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

    /// Whether the script holds no gallery of any kind.
    pub fn is_empty(&self) -> bool {
        self.galleries == 0
            && self.music_rooms == 0
            && self.replays == 0
            && self.screens.is_empty()
            && self.record_screens().is_empty()
            && self.records().is_empty()
    }

    /// The classes whose `unlocked` the mod answers, directly or by inheritance.
    pub fn records(&self) -> BTreeSet<&str> {
        let mut out: BTreeSet<&str> = self.unlocked_in.iter().map(String::as_str).collect();
        loop {
            let more: Vec<&str> = self
                .bases
                .iter()
                .filter(|(c, b)| out.contains(b.as_str()) && !out.contains(c.as_str()))
                .map(|(c, _)| c.as_str())
                .collect();
            if more.is_empty() {
                return out;
            }
            out.extend(more);
        }
    }

    fn is_reward(&self, class: &str) -> bool {
        // Bounded, in case a script names two classes as each other's base.
        std::iter::successors(Some(class), |c| self.bases.get(*c).map(String::as_str)).take(16).any(|c| {
            let c = c.to_lowercase();
            REWARDS.iter().any(|w| c.contains(w))
        })
    }

    /// Each record class the mod opens, with what the script makes of it.
    pub fn record_keys(&self) -> Vec<(&str, &BTreeSet<String>)> {
        self.records().into_iter().filter(|c| !self.is_reward(c)).filter_map(|c| Some((c, self.keys.get(c)?))).collect()
    }

    /// Gallery screens that their names do not give away.
    fn record_screens(&self) -> Vec<&str> {
        self.testing
            .intersection(&self.replaying)
            .map(String::as_str)
            .filter(|n| !is_gallery_screen(n) && identifier(n) == *n)
            .collect()
    }

    fn read_classes(&mut self, text: &str) {
        let mut class: Option<(String, usize)> = None;
        let mut decorated = false;
        for line in text.lines() {
            let t = line.trim_start();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let indent = line.len() - t.len();
            if class.as_ref().is_some_and(|(_, at)| indent <= *at) {
                class = None;
            }
            if let Some(rest) = t.strip_prefix("class ") {
                let name = identifier(rest);
                if let Some(base) = rest[name.len()..].trim_start().strip_prefix('(') {
                    let base = base.split([',', ')']).next().unwrap_or("").trim().rsplit('.').next().unwrap_or("");
                    if !base.is_empty() && base != "object" {
                        self.bases.insert(name.to_string(), base.to_string());
                    }
                }
                class = Some((name.to_string(), indent));
            } else if let Some((name, _)) = &class {
                if decorated && t.starts_with("def unlocked(") || t.starts_with("unlocked = property(") {
                    self.unlocked_in.insert(name.clone());
                }
                if ["self.locked", "self.unlocked"].iter().any(|a| t.strip_prefix(a).is_some_and(assigns)) {
                    self.assigned.insert(name.clone());
                }
            }
            decorated = t == "@property";
        }
    }

    fn read_calls(&mut self, line: &str) {
        for (at, _) in line.match_indices('(') {
            let name = line[..at].rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("");
            if name.starts_with(char::is_uppercase) {
                if let Some(key) = literal(&line[at + 1..]) {
                    self.keys.entry(name.to_string()).or_default().insert(key);
                }
            }
        }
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
        self.read_classes(text);
        let mut screen: Option<String> = None;
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            self.read_calls(t);
            if !line.starts_with([' ', '\t']) {
                screen = t.strip_prefix("screen ").map(|rest| identifier(rest).to_string());
                self.screens.extend(screen.clone().filter(|n| is_gallery_screen(n)));
                continue;
            }
            let Some(screen) = &screen else { continue };
            if t.contains(".unlocked") || t.contains(".locked") {
                self.testing.insert(screen.clone());
            }
            if calls(t, "Replay(").next().is_some() {
                self.replaying.insert(screen.clone());
            }
            if holds_locks(t) {
                self.stocked.insert(screen.clone());
            }
            if !is_gallery_screen(screen) {
                continue;
            }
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
                PObj::Scalar { value: Value::Str(s), .. } => {
                    if s.contains("class ") {
                        self.read_classes(s);
                    }
                    s.lines().for_each(|l| self.read_calls(l));
                }
                PObj::Inst { class, .. } if class.ends_with(".SLScreen") => {
                    let a = attrs(p, id);
                    let Some(name) = a.get("name").and_then(|&v| str_of(p, v)) else { continue };
                    let name = name.to_string();
                    self.read_screen(p, id, &name);
                    if is_gallery_screen(&name) {
                        self.screens.insert(name);
                    }
                }
                _ => {}
            }
        }
    }

    /// What a compiled screen tests and starts.
    fn read_screen(&mut self, p: &Pickle, root: Id, screen: &str) {
        let gallery = is_gallery_screen(screen);
        let mut seen = HashSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            match &p.objs[id] {
                PObj::Scalar { value: Value::Str(s), .. } => {
                    if s.contains(".unlocked") || s.contains(".locked") {
                        self.testing.insert(screen.to_string());
                    }
                    if calls(s, "Replay(").next().is_some() {
                        self.replaying.insert(screen.to_string());
                    }
                    if holds_locks(s) {
                        self.stocked.insert(screen.to_string());
                    }
                }
                PObj::Tuple(t) | PObj::List(t) => stack.extend(t),
                PObj::Dict(pairs) => stack.extend(pairs.iter().map(|&(_, v)| v)),
                PObj::Inst { class, args, .. } => {
                    stack.extend(args.iter());
                    let a = attrs(p, id);
                    if gallery && (class.ends_with(".SLIf") || class.ends_with(".SLShowIf")) {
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

/// The mod's parts. It answers only while a gallery is drawn or asked, and the
/// one thing it keeps is which of its two buttons is on.
const PYTHON: &str = include_str!("gallery/mod.py");
const SCREENS: &str = include_str!("gallery/screens.rpy");

/// For a game without a gallery: a gallery of the pictures its story shows,
/// grouped into scenes. It is read from the running game, so it keeps working
/// after an update.
const SCENES_PYTHON: &str = include_str!("gallery/scenes.py");
const SCENES_SCREENS: &str = include_str!("gallery/scenes.rpy");
const SCENES_SCREEN: &str = "zz_emend_scenes";

/// A Python tuple of strings, escaped so that nothing from a game can end one.
fn tuple(items: &[&str]) -> String {
    let items: String = items.iter().map(|&i| format!("{}, ", serde_json::Value::from(i))).collect();
    format!("({})", items.trim_end_matches(' '))
}

pub fn script(g: &Galleries) -> String {
    let custom = g.is_empty();
    let mut code = String::new();
    let scenes = if custom { SCENES_PYTHON } else { "" };
    for line in PYTHON.lines().chain(scenes.lines()) {
        if !line.is_empty() {
            code.push_str("    ");
            code.push_str(line);
        }
        code.push('\n');
    }
    // Where the buttons go. A gallery's name alone is not enough: a game may
    // call the icon that opens it `memory_icon`. `_gallery` is the image viewer.
    let screens: BTreeSet<&str> = g
        .screens
        .intersection(&g.stocked)
        .map(String::as_str)
        .chain(g.record_screens())
        .chain(custom.then_some(SCENES_SCREEN))
        .filter(|n| !n.starts_with('_'))
        .collect();
    let added = if custom { SCENES_SCREENS.replace("\r\n", "\n") } else { String::new() };
    let art = crate::renpy_walk::art();
    format!(
        "# Added by Emend. Adds Unlock and Lock buttons to the game's galleries, or a gallery of its scenes \
         when it has none. To undo, delete this file and its .rpyc.\n\n\
         {art}init 999 python in zz_emend_gallery:\n\n    WORDS = {}\n    REWARDS = {}\n    SCREENS = {}\n    ATTRIBUTES = {}\n\n{code}{}",
        tuple(WORDS),
        tuple(REWARDS),
        tuple(&screens.into_iter().collect::<Vec<_>>()),
        tuple(&g.assigned.iter().map(String::as_str).collect::<Vec<_>>()),
        SCREENS.replace("\r\n", "\n") + &added
    )
}

pub fn install(game_dir: &Path, g: &Galleries) -> Result<()> {
    write_ours(&game_dir.join("game").join(FILE), &script(g))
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
    fn finds_galleries_built_on_record_classes() {
        let mut g = Galleries::default();
        g.read_source(concat!(
            "init python:\n",
            "    class Record(object):\n",
            "        @property\n",
            "        def unlocked(self):\n",
            "            return self.key in persistent.done\n",
            "    class Scene(Record):\n        pass\n",
            "    class Trophy(Record):\n        pass\n",
            "    class Quest(object):\n        def unlocked(self):\n            return True\n",
            "define a = Scene(\"beach\")\n",
            "define b = Scene('pool', 2)\n",
            "define t = Trophy(\"first\")\n",
            "screen memories_hub():\n    null\n",
            "screen scene_list():\n    if a.unlocked:\n        textbutton \"x\" action a.Replay()\n",
            "screen hud():\n    if a.unlocked:\n        text \"y\"\n",
        ));
        assert_eq!(g.records().into_iter().collect::<Vec<_>>(), ["Record", "Scene", "Trophy"]);
        let keys: Vec<_> = g.record_keys().into_iter().map(|(c, k)| (c, k.iter().cloned().collect::<Vec<_>>())).collect();
        assert_eq!(keys, [("Scene", vec!["beach".to_string(), "pool".into()])]);
        // memories_hub holds nothing to unlock, so it gets no buttons.
        assert!(script(&g).contains("SCREENS = (\"scene_list\",)"));
    }

    #[test]
    fn finds_plain_lock_attributes() {
        let mut g = Galleries::default();
        g.read_source(concat!(
            "init python:\n",
            "    class Scene():\n",
            "        def __init__(self, label, locked=True):\n",
            "            self.locked = locked\n",
            "    class Door():\n",
            "        def check(self):\n",
            "            return self.locked == 1\n",
        ));
        assert!(script(&g).contains("ATTRIBUTES = (\"Scene\",)"));
    }

    #[test]
    fn script_keeps_python_indented_and_starts_locked() {
        let text = script(&Galleries::default());
        let block = text.split("\ninit 999 python:\n").next().unwrap();
        let block = block.split("init 999 python in zz_emend_gallery:\n").nth(1).unwrap();
        assert!(block.lines().all(|l| l.is_empty() || l.starts_with("    ")), "{block}");
        assert!(text.contains("return bool(renpy.store.persistent.zz_emend_gallery_unlock)"));
    }

    #[test]
    fn a_game_without_galleries_gets_one_built_from_its_scenes() {
        let g = Galleries::default();
        assert!(g.is_empty());
        let text = script(&g);
        assert!(text.contains("SCREENS = (\"zz_emend_scenes\",)"), "{text}");
        assert!(text.contains("\n    def scenes():") && text.contains("\nscreen zz_emend_scenes():"));
        assert!(text.contains("config.interact_callbacks.append(zz_emend_gallery.update_opener)"));
        // The new Python is part of the same indented block as the rest.
        let block = text.split("\ninit 999 python:\n").next().unwrap();
        assert!(block.contains("    def update_opener():") && !block.contains("\ndef "), "{block}");
    }

    #[test]
    fn a_game_with_a_gallery_keeps_to_the_buttons() {
        for source in [
            "init python:\n    g = Gallery()\n",
            "screen cg_page():\n    textbutton \"x\" action Replay(\"scene\")\n",
            "screen memories():\n    null\n",
            "init python:\n    class Scene(object):\n        @property\n        def unlocked(self):\n            return True\ndefine a = Scene(\"a\")\n",
        ] {
            let mut g = Galleries::default();
            g.read_source(source);
            assert!(!g.is_empty(), "{source}");
            let text = script(&g);
            assert!(!text.contains("zz_emend_scenes") && !text.contains("def scenes("), "{source}");
        }
    }

    #[test]
    fn scene_names_from_a_game_never_become_text_tags() {
        let text = script(&Galleries::default());
        assert!(text.contains(r#"text.replace("{", "{{")"#));
        assert!(text.contains("substitute False"));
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
