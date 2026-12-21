//! Guessing which files a mod added, when there is no clean copy or snapshot to
//! compare with. It only points at files; taking them out is up to the player.

use crate::folder::list;
use emend_formats::renpy_fix::archived_files;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

#[derive(Debug, PartialEq, Serialize)]
pub struct Suspect {
    pub path: String,
    pub why: &'static str,
    /// Safe to pick without looking into it first.
    pub sure: bool,
}

/// Words in a file or folder name that mods use.
const MARKS: [&str; 6] = ["mod", "mods", "wt", "walkthrough", "walkthru", "cheat"];
/// Names of tools that are never part of a game.
const TOOLS: [&str; 3] = ["urm", "multimod", "unren"];
/// Mod loaders: the folder that gives one away, and what else it brings.
const LOADERS: [(&str, &[&str], &str); 2] = [
    ("bepinex", &["winhttp.dll", "doorstop_config.ini", ".doorstop_version"], "Part of the BepInEx mod loader"),
    ("melonloader", &["mods", "plugins", "userdata", "userlibs", "version.dll", "winmm.dll"], "Part of the MelonLoader mod loader"),
];
const SCRIPTS: [&str; 4] = ["rpy", "rpyc", "rpym", "rpymc"];

/// How much newer than the rest of the game a script has to be to stand out.
const LATE: Duration = Duration::from_secs(3 * 24 * 60 * 60);

fn words(name: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (lower && c.is_uppercase()) {
            out.push(String::new());
        }
        lower = c.is_lowercase();
        if c.is_alphanumeric() {
            out.last_mut().expect("never empty").extend(c.to_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

fn marked(name: &str) -> bool {
    words(name).iter().any(|w| MARKS.contains(&w.as_str()) || w.ends_with("mod") || w.ends_with("mods"))
}

fn tool(name: &str) -> bool {
    words(name).iter().any(|w| TOOLS.iter().any(|t| w.ends_with(t)))
}

/// A path without its extension, and the extension, both lowercase.
fn split(rel: &str) -> (String, String) {
    let lower = rel.to_lowercase();
    match lower.rsplit_once('.') {
        Some((stem, ext)) if !ext.contains('/') => (stem.to_string(), ext.to_string()),
        _ => (lower, String::new()),
    }
}

/// Ren'Py's `game/` folder, which may sit one folder down in what was picked.
fn game_folder(root: &Path) -> String {
    if root.join("game").is_dir() {
        return "game/".into();
    }
    let inner = fs::read_dir(root).into_iter().flatten().flatten().find(|e| e.path().join("game").is_dir());
    inner.map_or_else(|| "game/".into(), |e| format!("{}/game/", e.file_name().to_string_lossy().to_lowercase()))
}

/// The time the middle script or archive of the game was written.
fn build_time(times: &BTreeMap<&String, SystemTime>) -> Option<SystemTime> {
    let mut all: Vec<SystemTime> = times.values().copied().collect();
    all.sort_unstable();
    (all.len() >= 3).then(|| all[all.len() / 2])
}

pub fn suspects(root: &Path) -> io::Result<Vec<Suspect>> {
    // The engine's own folders hold no mods.
    let files: Vec<String> = list(root)?
        .into_keys()
        .filter(|rel| {
            let rel = rel.to_lowercase();
            !rel.starts_with("renpy/") && !rel.starts_with("lib/")
        })
        .collect();
    let mut found: BTreeMap<String, Suspect> = BTreeMap::new();
    let mut add = |path: &str, why: &'static str, sure: bool| {
        let s = found.entry(path.to_string()).or_insert_with(|| Suspect { path: path.to_string(), why, sure });
        if sure && !s.sure {
            (s.why, s.sure) = (why, true);
        }
    };

    for (folder, extra, why) in LOADERS {
        if !files.iter().any(|f| f.to_lowercase().starts_with(&format!("{folder}/"))) {
            continue;
        }
        for f in &files {
            let lower = f.to_lowercase();
            let first = lower.split('/').next().unwrap_or("");
            if first == folder || extra.contains(&first) {
                add(f, why, true);
            }
        }
    }

    // Ren'Py: scripts and archives carry the time the game was built.
    let game = game_folder(root);
    let script_or_archive = |rel: &str| {
        let (stem, ext) = split(rel);
        stem.starts_with(&game) && (ext == "rpa" || SCRIPTS.contains(&ext.as_str()))
    };
    let mut times = BTreeMap::new();
    for f in files.iter().filter(|f| script_or_archive(f)) {
        times.insert(f, fs::metadata(root.join(f))?.modified()?);
    }
    let name_of = |rel: &str| rel.rsplit('/').next().unwrap_or(rel).to_string();
    let plain: BTreeMap<&String, SystemTime> =
        times.iter().filter(|(f, _)| !marked(&name_of(f))).map(|(&f, &t)| (f, t)).collect();
    let built = build_time(&plain);
    let late = |rel: &String| built.zip(times.get(rel)).is_some_and(|(b, &t)| t.duration_since(b).is_ok_and(|d| d > LATE));
    // A game still being patched has many late scripts, so the date says nothing.
    let telling = plain.keys().filter(|f| late(f)).count() * 10 <= plain.len() * 3;

    let mut archived = HashSet::new();
    for f in files.iter().filter(|f| split(f).1 == "rpa") {
        if marked(&name_of(f)) || tool(&name_of(f)) {
            continue;
        }
        // An archive that cannot be read just tells us nothing.
        for name in archived_files(&root.join(f)).unwrap_or_default() {
            let (stem, ext) = split(&name);
            if SCRIPTS.contains(&ext.as_str()) {
                archived.insert(format!("{game}{stem}"));
            }
        }
    }

    for f in &files {
        let name = name_of(f);
        let (stem, ext) = split(f);
        let script = SCRIPTS.contains(&ext.as_str());
        let (folders, _) = f.rsplit_once('/').unwrap_or(("", f));
        // A mod's folder sits right in the game. One deeper may be the developer's.
        let inside = f.to_lowercase();
        let top = if inside.starts_with(&game) { game.len() } else { 0 };
        let first = f[top..].split_once('/').map_or("", |(first, _)| first);
        if name.to_lowercase().starts_with("zz_emend") {
            add(f, "Added by Emend", true);
        } else if tool(&name) {
            add(f, "A modding tool", true);
        } else if folders.split('/').any(marked) {
            add(f, "Inside a mod's folder", marked(first) || late(f));
        } else if marked(&name) {
            // Mods are often named with a z so they load last.
            add(f, "Named like a mod", late(f) || (script && name.starts_with(['z', 'Z'])));
        }
        if !stem.starts_with(&game) {
            continue;
        }
        if script && archived.contains(&stem) {
            add(f, "Replaces a file in the game's archive; taking it out brings the original back", late(f));
        }
        if times.contains_key(f) && telling && late(f) {
            add(f, "Newer than the rest of the game: a mod, or a game file a mod replaced", false);
        } else if script && name.starts_with("zz") {
            add(f, "Named to load last, as mods do", false);
        }
    }

    // A script and its compiled file go together.
    let pairs: Vec<(String, &'static str, bool)> = found.values().map(|s| (s.path.clone(), s.why, s.sure)).collect();
    for (path, why, sure) in pairs {
        let (stem, ext) = split(&path);
        let other = match ext.as_str() {
            "rpy" => "rpyc",
            "rpyc" => "rpy",
            "rpym" => "rpymc",
            "rpymc" => "rpym",
            _ => continue,
        };
        let partner = format!("{stem}.{other}");
        if let Some(f) = files.iter().find(|f| f.to_lowercase() == partner) {
            found.entry(f.clone()).or_insert_with(|| Suspect { path: f.clone(), why, sure });
        }
    }
    Ok(found.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, days: u64) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + days * 86_400);
        fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn mod_files_stand_out_from_the_game() {
        let root = std::env::temp_dir().join(format!("emend-suspects-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for f in ["game/script.rpyc", "game/day1.rpyc", "game/day2.rpyc", "game/day3.rpyc", "game/gui.rpyc",
            "game/options.rpyc", "game/screens.rpyc", "game/images/model.png", "renpy/common/mod.rpy"] {
            write(&root, f, 0);
        }
        write(&root, "game/AuthorMod.rpa", 40);
        write(&root, "game/WitcherMod/a.png", 40);
        write(&root, "game/0x52_URM.rpa", 0);
        write(&root, "game/extra.rpy", 40);
        write(&root, "game/extra.rpyc", 40);
        write(&root, "BepInEx/plugins/x.dll", 0);
        write(&root, "winhttp.dll", 0);

        let found = suspects(&root).unwrap();
        let sure: Vec<&str> = found.iter().filter(|s| s.sure).map(|s| s.path.as_str()).collect();
        let maybe: Vec<&str> = found.iter().filter(|s| !s.sure).map(|s| s.path.as_str()).collect();
        assert_eq!(sure, ["BepInEx/plugins/x.dll", "game/0x52_URM.rpa", "game/AuthorMod.rpa", "game/WitcherMod/a.png", "winhttp.dll"]);
        assert_eq!(maybe, ["game/extra.rpy", "game/extra.rpyc"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn names_split_into_words() {
        assert_eq!(words("JGNeonMod_v2"), ["jgneon", "mod", "v2"]);
        assert!(marked("SanchoMod") && marked("day2_wt") && !marked("model") && !marked("modern_city"));
    }
}
