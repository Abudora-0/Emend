//! Finds games and their saves on this computer: Ren'Py's shared save folder
//! plus any folders the user adds.

pub mod unity;

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, Serialize)]
pub struct SaveEntry {
    pub path: PathBuf,
    pub file_name: String,
    pub slot: String,
    pub modified: u64,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Game {
    pub name: String,
    pub engine: String,
    pub save_dir: PathBuf,
    /// The game install folder, when the saves sit inside it.
    pub game_dir: Option<PathBuf>,
    pub saves: Vec<SaveEntry>,
    pub last_played: u64,
}

const SAVE_EXTS: &[&str] = &["save", "rpgsave", "rmmzsave", "nson", "sav", "savefile", "es3", "qt"];

/// Files that are never saves, so they are not looked inside.
const ASSET_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "mp3", "ogg", "wav", "mp4", "webm", "m4a", "ttf", "otf", "woff", "woff2", "dll",
    "exe", "pak", "dat", "js", "css", "html", "xmp", "ico", "md5", "cache", "pma", "db", "old", "rpgmvp", "rpgmvo", "rpgmvm",
    "txt", "log", "info", "rpa", "rpyc", "rpy", "rar", "zip", "meta", "xml", "ini", "cfg", "bak", "json", "so", "pdb",
];

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Unity games keep saves as `.json` in a folder with "save" in its name, or
/// in a file named like `GameData.json`.
fn json_save(path: &Path) -> bool {
    let in_save_dir = path
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .any(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase().contains("save"));
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    in_save_dir || stem.contains("save") || stem.ends_with("data")
}

pub fn is_save_file(path: &Path) -> bool {
    let ext = extension(path);
    SAVE_EXTS.contains(&ext.as_str())
        || path.file_name().is_some_and(|n| n == "persistent")
        || (ext == "json" && json_save(path))
}

/// .NET BinaryFormatter data, which games save under any extension they like.
fn is_binary_formatter(path: &Path, size: u64) -> bool {
    use std::io::Read;
    if !(24..=256 * 1024 * 1024).contains(&size) || ASSET_EXTS.contains(&extension(path).as_str()) {
        return false;
    }
    let mut head = [0u8; 9];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == [0, 1, 0, 0, 0, 255, 255, 255, 255]
}

/// What the saves in a folder say about the engine.
fn engine_of(saves: &[SaveEntry]) -> &'static str {
    let ext = |s: &SaveEntry| extension(&s.path);
    match saves.first().map(ext).as_deref() {
        Some("save") | Some("") if saves.iter().any(|s| s.file_name == "persistent" || s.file_name.ends_with("-LT1.save")) => "Ren'Py",
        Some("save") => "Ren'Py",
        Some("rpgsave") => "RPG Maker MV",
        Some("rmmzsave") => "RPG Maker MZ",
        Some("nson") => "Naninovel (Unity)",
        Some("es3") => "Unity (Easy Save)",
        Some("sav" | "savefile" | "qt" | "json") => "Other",
        Some(_) => "Unity (.NET)",
        None => "Unknown",
    }
}

/// Human slot name from a save file name.
pub fn slot_name(file_name: &str) -> String {
    let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s);
    if file_name == "persistent" {
        return "Persistent data".into();
    }
    if let Some(name) = unity_slot(stem) {
        return name;
    }
    // Ren'Py: 1-3-LT1, auto-2-LT1, quick-1-LT1. Some games put their own prefix
    // in front, as in b1-auto-1-LT1.
    let slot = stem.rsplit_once("-LT").filter(|(_, v)| digits(v)).map_or(stem, |(s, _)| s);
    if let Some(name) = renpy_slot(slot) {
        return name;
    }
    if let Some((prefix, rest)) = slot.split_once('-') {
        if let Some(name) = renpy_slot(rest) {
            return format!("{name} ({prefix})");
        }
    }
    // RPG Maker: file3, file0 (MZ autosave), global, config
    match stem {
        "global" => return "Global info".into(),
        "config" => return "Settings".into(),
        "file0" => return "Autosave".into(),
        _ => {}
    }
    if let Some(n) = stem.strip_prefix("file").filter(|n| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty()) {
        return format!("Slot {n}");
    }
    slot.to_string()
}

/// Naninovel and similar: GameSave001, QuickSave002, GlobalSave.
fn unity_slot(stem: &str) -> Option<String> {
    let lower = stem.to_ascii_lowercase();
    let n = |prefix: &str| lower.strip_prefix(prefix).filter(|r| digits(r)).map(|r| r.trim_start_matches('0').to_string());
    if let Some(r) = n("gamesave") {
        return Some(format!("Slot {}", if r.is_empty() { "0" } else { &r }));
    }
    if let Some(r) = n("quicksave") {
        return Some(format!("Quick {}", if r.is_empty() { "0" } else { &r }));
    }
    match lower.as_str() {
        "globalsave" => Some("Global data".into()),
        "settings" => Some("Settings".into()),
        _ => None,
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A Ren'Py slot name without prefix or suffix: `1-3`, `auto-2`, `quick-1`.
fn renpy_slot(slot: &str) -> Option<String> {
    let (page, n) = slot.split_once('-')?;
    if !digits(n) {
        return None;
    }
    Some(match page {
        "auto" => format!("Auto {n}"),
        "quick" => format!("Quick {n}"),
        "_reload" => format!("Reload {n}"),
        // Ren'Py writes one of these when the game crashes.
        "_tracesave" => format!("Crash snapshot {n}"),
        "1" => format!("Slot {n}"),
        p if digits(p) => format!("Page {p}, slot {n}"),
        _ => return None,
    })
}

/// "MidnightOrchard-1712345" reads as "Midnight Orchard".
pub fn pretty_game_name(dir_name: &str) -> String {
    let base = match dir_name.rsplit_once('-') {
        Some((b, tail)) if !b.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) => b,
        _ => dir_name,
    };
    let chars: Vec<char> = base.chars().map(|c| if c == '_' { ' ' } else { c }).collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let p = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            // fooBar, and the B in ABar
            if p.is_lowercase() || (p.is_uppercase() && next_lower) {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

fn modified(meta: &fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn saves_in(dir: &Path) -> Vec<SaveEntry> {
    let mut out: Vec<SaveEntry> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let meta = e.metadata().ok()?;
            if !meta.is_file() || !(is_save_file(&path) || is_binary_formatter(&path, meta.len())) {
                return None;
            }
            let file_name = e.file_name().to_string_lossy().into_owned();
            Some(SaveEntry { slot: slot_name(&file_name), modified: modified(&meta), size: meta.len(), file_name, path })
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.modified));
    out
}

fn game(name: String, engine: &str, save_dir: PathBuf, game_dir: Option<PathBuf>) -> Option<Game> {
    let saves = saves_in(&save_dir);
    if saves.is_empty() {
        return None;
    }
    let last_played = saves.iter().map(|s| s.modified).max().unwrap_or(0);
    Some(Game { name, engine: engine.into(), save_dir, game_dir, saves, last_played })
}

fn rpg_title(game_dir: &Path) -> Option<String> {
    let text = ["data/System.json", "www/data/System.json"]
        .iter()
        .find_map(|p| fs::read_to_string(game_dir.join(p)).ok())?;
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    v.get("gameTitle")?.as_str().map(str::to_string).filter(|s| !s.is_empty())
}

/// Folder names that say what is inside, not which game it belongs to.
const GENERIC_DIRS: &[&str] = &["saves", "save", "savedata", "savegames", "savedir", "save dir", "naninoveldata", "data", "game"];

/// "Lust Theory - [Completed]" reads as "Lust Theory".
fn strip_tag(name: &str) -> &str {
    match name.rfind(" - [") {
        Some(i) if name.ends_with(']') => &name[..i],
        _ => name,
    }
}

/// A season, version or old/new folder such as `S3`, `v1.2` or `save v1`.
fn looks_like_version(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(lower.as_str(), "old" | "new" | "other" | "backup" | "sub")
        || (name.chars().count() <= 10 && lower.starts_with(['s', 'v']) && lower.chars().any(|c| c.is_ascii_digit()))
}

/// The game a save folder belongs to, named after the nearest folder that is
/// not just `saves`. A season or version folder keeps its parent's name too.
pub fn display_name(dir: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for a in dir.ancestors() {
        let name = folder_name(a);
        if name.is_empty() {
            break;
        }
        if GENERIC_DIRS.contains(&name.trim().to_ascii_lowercase().as_str()) {
            continue;
        }
        parts.push(name);
        if parts.len() == 2 || !looks_like_version(&parts[0]) {
            break;
        }
    }
    if parts.is_empty() {
        return pretty_game_name(&folder_name(dir));
    }
    parts.reverse();
    parts.iter().map(|n| pretty_game_name(strip_tag(n))).collect::<Vec<_>>().join(" / ")
}

fn folder_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Looks for known save layouts inside `root`, a few levels deep.
fn scan_folder(root: &Path, depth: usize, out: &mut Vec<Game>) {
    let name = || display_name(root);
    let found = [
        ("game/saves", "Ren'Py"),
        ("www/save", "RPG Maker MV"),
        ("save", "RPG Maker"),
    ]
    .iter()
    .find_map(|(sub, engine)| {
        let dir = root.join(sub);
        dir.is_dir().then(|| {
            let engine = if *engine == "RPG Maker" {
                if saves_in(&dir).iter().any(|s| s.file_name.ends_with(".rmmzsave")) { "RPG Maker MZ" } else { "RPG Maker MV" }
            } else {
                engine
            };
            let title = if engine.starts_with("RPG") { rpg_title(root) } else { None };
            game(title.unwrap_or_else(name), engine, dir, Some(root.to_path_buf()))
        })
    })
    .flatten();
    if let Some(g) = found {
        out.push(g);
        return;
    }
    // A folder that itself holds saves.
    if let Some(g) = game(name(), "Unknown", root.to_path_buf(), None) {
        let engine = engine_of(&g.saves);
        out.push(Game { engine: engine.into(), ..g });
        return;
    }
    if depth == 0 {
        return;
    }
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            scan_folder(&e.path(), depth - 1, out);
        }
    }
}

/// `%APPDATA%\RenPy`, where Ren'Py keeps a copy of every game's saves.
pub fn renpy_appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("RenPy")).filter(|p| p.is_dir())
}

pub fn scan(folders: &[PathBuf]) -> Vec<Game> {
    let mut out = Vec::new();
    if let Some(renpy) = renpy_appdata() {
        for e in fs::read_dir(renpy).into_iter().flatten().flatten() {
            let dir = e.path();
            let name = folder_name(&dir);
            if dir.is_dir() && name != "tokens" {
                if let Some(g) = game(pretty_game_name(&name), "Ren'Py", dir, None) {
                    out.push(g);
                }
            }
        }
    }
    for f in folders {
        scan_folder(f, 5, &mut out);
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.last_played));
    out.dedup_by(|a, b| a.save_dir == b.save_dir);
    out
}

/// The game a single save file belongs to, for saves opened directly.
pub fn game_for_save(path: &Path) -> Option<Game> {
    let dir = path.parent()?;
    let mut out = Vec::new();
    // saves/ inside game/ inside the install folder, or save/ inside the install folder
    let candidates = [dir.parent().and_then(Path::parent), dir.parent()];
    for root in candidates.into_iter().flatten() {
        scan_folder(root, 0, &mut out);
        if let Some(g) = out.pop().filter(|g| g.save_dir == dir) {
            return Some(g);
        }
    }
    let appdata = renpy_appdata();
    let engine = if appdata.as_deref().is_some_and(|a| dir.starts_with(a)) { "Ren'Py" } else { "Unknown" };
    game(display_name(dir), engine, dir.to_path_buf(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_names_skip_generic_folders() {
        let n = |p: &str| display_name(Path::new(p));
        assert_eq!(n("D:/Saves/Acting Lessons - [Completed]/saves"), "Acting Lessons");
        assert_eq!(n("D:/Saves/Lust Theory - [Completed]/S3/saves"), "Lust Theory / S3");
        assert_eq!(n("D:/Saves/Boxman - [Completed]/Boxman/NaninovelData/Saves"), "Boxman");
        assert_eq!(n("D:/Saves/Massage Parlor - [Completed]/save v1"), "Massage Parlor / save v1");
        assert_eq!(n("D:/Games/Boxman/saves"), "Boxman");
    }

    #[test]
    fn slot_names() {
        assert_eq!(slot_name("1-3-LT1.save"), "Slot 3");
        assert_eq!(slot_name("2-1-LT1.save"), "Page 2, slot 1");
        assert_eq!(slot_name("auto-1-LT1.save"), "Auto 1");
        assert_eq!(slot_name("quick-2-LT1.save"), "Quick 2");
        assert_eq!(slot_name("file3.rpgsave"), "Slot 3");
        assert_eq!(slot_name("file0.rmmzsave"), "Autosave");
        assert_eq!(slot_name("persistent"), "Persistent data");
        assert_eq!(slot_name("_tracesave-2-LT1.save"), "Crash snapshot 2");
        assert_eq!(slot_name("b1-auto-10-LT1.save"), "Auto 10 (b1)");
        assert_eq!(slot_name("b1-2-3-LT1.save"), "Page 2, slot 3 (b1)");
        assert_eq!(slot_name("b1-1-4-LT1.save"), "Slot 4 (b1)");
        assert_eq!(slot_name("b1_gallery_ch01d01_s03b-LT1.save"), "b1_gallery_ch01d01_s03b");
        assert_eq!(slot_name("my-notes.save"), "my-notes");
    }

    #[test]
    fn game_names() {
        assert_eq!(pretty_game_name("MidnightOrchard-1712345"), "Midnight Orchard");
        assert_eq!(pretty_game_name("lantern_court"), "lantern court");
        assert_eq!(pretty_game_name("Game-v2"), "Game-v2");
        assert_eq!(pretty_game_name("ACollegeofThirst-1705683006"), "A Collegeof Thirst");
        assert_eq!(pretty_game_name("LogoutDeniedVN-1773600296"), "Logout Denied VN");
    }

    #[test]
    fn finds_fixture_games() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let mut games = Vec::new();
        scan_folder(&fixtures, 3, &mut games);
        let find = |n: &str| games.iter().find(|g| g.name == n).unwrap_or_else(|| panic!("{n} missing"));
        assert_eq!(find("Lantern Court").engine, "RPG Maker MV");
        assert_eq!(find("Tidewater").engine, "RPG Maker MZ");
        assert_eq!(find("renpy8").engine, "Ren'Py");
        assert_eq!(find("renpy8").saves.len(), 3);
        let save = fixtures.join("rpgmaker-mz/save/file1.rmmzsave");
        assert_eq!(game_for_save(&save).unwrap().name, "Tidewater");
    }
}
