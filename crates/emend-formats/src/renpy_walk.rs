//! A drop-in walkthrough for a Ren'Py game: while a menu is up, a short hint
//! beside each choice says what picking it changes. The script reads the menu
//! as the game runs, so it keeps working after an update.

use crate::renpy_rescue::{is_ours, remove_ours, write_ours};
use crate::Result;
use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "zz_emend_walkthrough.rpy";

/// The parts of the script. Its screens sit on the overlay layer, which Ren'Py
/// never saves, and nothing is added to the store, so saves made with it load
/// without it. The Python is kept in plain files and indented into one block.
const PYTHON: [&str; 4] = [
    include_str!("walk/effects.py"),
    include_str!("walk/story.py"),
    include_str!("walk/menu.py"),
    include_str!("walk/seeall.py"),
];
const SCREENS: &str = include_str!("walk/screens.rpy");
/// The shapes both mods' screens are drawn with.
const ART: &str = include_str!("art.py");

/// Python files indented into the body of one block.
fn indented<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut code = String::new();
    for line in parts.into_iter().flat_map(|part| part.lines().chain([""])) {
        if !line.is_empty() {
            code.push_str("    ");
            code.push_str(line);
        }
        code.push('\n');
    }
    code
}

/// The block that has to come before any style or screen that draws with it.
pub(crate) fn art() -> String {
    format!("init -6 python in zz_emend_art:\n\n{}", indented([ART]))
}

/// The script, with the names to show for variables. A name of "" hides one.
pub fn script(names: &BTreeMap<String, String>) -> String {
    // A JSON string is also a Python string, so nothing from a game can end one.
    let mut entries = String::new();
    for (var, label) in names {
        let (var, label) = (serde_json::Value::from(var.as_str()), serde_json::Value::from(label.as_str()));
        entries.push_str(&format!("        {var}: {label},\n"));
    }
    let (art, code) = (art(), indented(PYTHON));
    let screens = SCREENS.replace("\r\n", "\n");
    format!(
        "# Added by Emend. Shows what each choice changes and adds a mod menu. \
         To undo, delete this file and its .rpyc.\n\n\
         {art}init -5 python in zz_emend_walk:\n\n    NAMES = {{\n{entries}    }}\n\n{code}{screens}"
    )
}

pub fn install(game_dir: &Path, names: &BTreeMap<String, String>) -> Result<()> {
    write_ours(&game_dir.join("game").join(FILE), &script(names))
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
    fn hints_never_become_text_tags() {
        // A name or value with braces or brackets must show as it is.
        let text = script(&BTreeMap::new());
        assert!(text.contains("substitute=False"));
        assert!(text.contains(r#"text.replace("{", "{{")"#));
    }

    #[test]
    fn every_part_is_one_indented_block() {
        let text = script(&BTreeMap::new());
        let block = text.split("\nstyle zz_emend_text").next().unwrap();
        let block = block.split("init -5 python in zz_emend_walk:\n").nth(1).unwrap();
        let loose: Vec<&str> =
            block.lines().filter(|l| !l.is_empty() && !l.starts_with("    ") && !l.starts_with('#')).collect();
        assert!(loose.is_empty(), "{loose:?}");
        assert!(text.contains("\n    def notes(") && text.contains("\nscreen zz_emend_walkthrough():"));
    }

    #[test]
    fn names_from_a_game_stay_inside_their_strings() {
        let names = BTreeMap::from([("aff".to_string(), "Mika\"\n    import os #".to_string())]);
        let text = script(&names);
        assert!(text.contains(r#""aff": "Mika\"\n    import os #","#));
        assert!(!text.contains("\n    import os"));
    }
}
