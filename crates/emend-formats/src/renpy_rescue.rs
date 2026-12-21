//! Works out why a Ren'Py game cannot load its saves, and fixes the causes it
//! recognises by changing the game folder in ways that can be undone. Saves are
//! never edited here.

use crate::renpy_fix::{Diagnosis, Script};
use crate::{FormatError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Every file Emend adds to a game starts with this.
pub const PREFIX: &str = "zz_emend_";
const NAMES_FILE: &str = "zz_emend_old_names.rpy";
const RECOVERY_FILE: &str = "zz_emend_load_recovery.rpy";
/// Where loose scripts are moved, beside `game` so Ren'Py does not load them.
const REMOVED_DIR: &str = "emend-removed-scripts";
const MARKER: &str = "# Added by Emend.";
const MAX_REPORT: u64 = 64 * 1024;
/// Fewer variables than this say nothing about which game a save is from.
const MIN_VARIABLES: usize = 5;

/// Resumes a save that has no point left in the script at the last line of
/// dialogue it remembers, and failing that at the start of that script file.
const RECOVERY_SCRIPT: &str = r#"# Added by Emend. Old saves can point at a script line that no longer exists,
# which stops the load with "Couldn't find a place to stop rolling back".
# This resumes nearby instead. To undo, delete this file and its .rpyc.

init 999 python:

    def zz_emend_resume_point():
        # A position is (file, version, serial), or just a label name. The
        # files tell which parts of the story the save went through.
        files = []
        for rollback in reversed(renpy.game.log.log):
            position = rollback.context.current
            if isinstance(position, tuple) and position[0] not in files:
                files.append(position[0])
        every = list(renpy.game.script.namemap.values())
        says = [n for n in every if type(n).__name__ in ("Say", "TranslateSay")]
        nearby = [n for n in says if n.filename in files[:1]]

        # The newest dialogue line that appears exactly once: in the same file
        # first, then anywhere, in case the file was renamed or removed.
        recent = [_last_say_what] + [h.what for h in reversed(_history_list)]
        for pool, lines in ((nearby, recent[:20]), (says, recent)):
            by_line = {}
            for n in pool:
                by_line.setdefault(n.what, []).append(n)
            for line in lines:
                found = by_line.get(line, []) if line else []
                if len(found) == 1:
                    return zz_emend_scene_before(found[0], [n for n in every if n.filename == found[0].filename]).name

        # Otherwise restart the newest script file that is still in the game.
        for filename in files:
            labels = [n for n in every if n.filename == filename and type(n).__name__ == "Label"]
            if labels:
                return min(labels, key=lambda n: n.linenumber).name

        return None

    # Step back to the last background change so the right picture is on screen.
    def zz_emend_scene_before(say, nodes):
        scenes = [n for n in nodes if type(n).__name__ == "Scene" and n.linenumber < say.linenumber]
        for scene in sorted(scenes, key=lambda n: n.linenumber, reverse=True)[:3]:
            node = scene
            for step in range(30):
                node = node.next
                if node is say:
                    return scene
                if node is None:
                    break
        return say

    def zz_emend_resume():
        target = zz_emend_resume_point()
        if target is None:
            return None
        renpy.session["zz_emend_target"] = target
        return "zz_emend_resume_here"

    config.load_failed_label = zz_emend_resume

# Resuming this way skips what a normal load does: variables added since the
# save get no value and the game's after_load never runs. Do both first.
label zz_emend_resume_here:
    $ renpy.execute_default_statement(False)
    call _after_load
    $ renpy.jump(renpy.session.pop("zz_emend_target"))
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    OldNames,
    Recovery,
    LooseScripts,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Issue {
    /// Saves refer to classes or functions the game no longer defines.
    MissingNames { names: Vec<String>, unsupported: Vec<String> },
    /// Stuck saves made by a newer version than the one installed.
    NewerSaves { saves: usize, save_version: String },
    /// Loose compiled scripts hide the archived ones that old saves match.
    LooseScripts { files: Vec<String>, freed: usize },
    /// Saves with no point left in the script. `handler` means the game deals
    /// with that itself, and `added` names a script someone added that does;
    /// either way Emend leaves it alone.
    ResumeLost { saves: usize, handler: bool, added: Option<String> },
}

#[derive(Clone, Debug, Serialize)]
pub struct LastError {
    /// The exception line from the game's `traceback.txt`.
    pub message: String,
    /// The start of that file, for reporting an error Emend does not know.
    pub report: String,
    pub recognised: bool,
    /// It happened while a save was loading.
    pub during_load: bool,
}

#[derive(Debug, Serialize)]
pub struct Rescue {
    /// The saves look like they belong to this game. Nothing is offered when
    /// they do not, apart from undoing what is already there.
    pub matches: bool,
    pub last_error: Option<LastError>,
    pub issues: Vec<Issue>,
    /// Fixes already in place.
    pub applied: Vec<Fix>,
    /// The recovery script in place was written by an earlier Emend.
    pub outdated: bool,
}

/// Whether the saves in `save_dir` come from the game in `game_dir`. Saves
/// inside the install are taken to be its own; elsewhere one of three things
/// has to say so.
pub fn belongs(game_dir: &Path, save_dir: &Path, script: &Script, saves: &[Diagnosis]) -> bool {
    if save_dir == game_dir.join("game").join("saves") || saves.is_empty() {
        return true;
    }
    // Ren'Py's shared save folder carries the game's own name for it.
    let named = script.save_directory.as_deref().is_some_and(|d| {
        !d.eq_ignore_ascii_case("saves") && save_dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(d))
    });
    if named || saves.iter().any(|d| d.shares_statement) {
        return true;
    }
    // Old saves may share no statement, but the script still names their
    // variables. Some are built at run time, so half is enough.
    let mut shares: Vec<usize> =
        saves.iter().filter(|d| d.variables.1 >= MIN_VARIABLES).map(|d| d.variables.0 * 100 / d.variables.1).collect();
    shares.sort_unstable();
    shares.get(shares.len() / 2).is_some_and(|&median| median >= 50)
}

/// What the game folder and the diagnosed saves say is stopping loads.
pub fn assess(game_dir: &Path, save_dir: &Path, script: &Script, saves: &[Diagnosis]) -> Rescue {
    if !belongs(game_dir, save_dir, script, saves) {
        let (applied, outdated) = (applied(game_dir), outdated(game_dir));
        return Rescue { matches: false, last_error: None, issues: Vec::new(), applied, outdated };
    }
    let last_error = last_error(game_dir);
    let mut issues = Vec::new();

    let mut names = BTreeSet::new();
    let mut unsupported = BTreeSet::new();
    let mut add = |module: &str, name: &str| {
        let space = module.strip_prefix("store").unwrap_or("").trim_start_matches('.');
        let full = if space.is_empty() { name.to_string() } else { format!("{space}.{name}") };
        if is_identifier(name) && (space.is_empty() || space.split('.').all(is_identifier)) {
            names.insert(full);
        } else {
            unsupported.insert(full);
        }
    };
    for d in saves {
        for (module, name) in &d.undefined {
            add(module, name);
        }
    }
    if let Some(name) = last_error.as_ref().and_then(|e| missing_name(&e.message)) {
        if !script.classes.contains_key(&name) && !script.defs.contains(&name) {
            add("store", &name);
        }
    }
    if !names.is_empty() || !unsupported.is_empty() {
        issues.push(Issue::MissingNames { names: names.into_iter().collect(), unsupported: unsupported.into_iter().collect() });
    }

    let newer = |d: &&Diagnosis| match (&d.save_version, &script.version) {
        (Some(save), Some(game)) => version_key(save) > version_key(game),
        _ => false,
    };
    let stuck: Vec<&Diagnosis> = saves.iter().filter(|d| d.stuck).collect();
    let too_new: Vec<&&Diagnosis> = stuck.iter().filter(|d| newer(d)).collect();
    if let Some(version) = too_new.iter().filter_map(|d| d.save_version.clone()).max_by_key(|v| version_key(v)) {
        issues.push(Issue::NewerSaves { saves: too_new.len(), save_version: version });
    }
    let freed = stuck.iter().filter(|d| !newer(d) && d.stuck_by_override).count();
    if freed > 0 {
        issues.push(Issue::LooseScripts { files: script.overrides.clone(), freed });
    }
    let lost = stuck.len() - too_new.len();
    let said_so = last_error.as_ref().is_some_and(|e| is_rollback(&e.message));
    if lost > 0 || (said_so && stuck.is_empty()) {
        issues.push(Issue::ResumeLost { saves: lost, handler: script.load_handler, added: script.added_handler.clone() });
    }

    Rescue { matches: true, last_error, issues, applied: applied(game_dir), outdated: outdated(game_dir) }
}

/// Puts one fix in place.
pub fn apply(game_dir: &Path, fix: Fix, rescue: &Rescue) -> Result<()> {
    let game = game_dir.join("game");
    let nothing = || FormatError::Unsupported("there is nothing for this fix to do".into());
    match fix {
        Fix::OldNames => {
            let names = rescue
                .issues
                .iter()
                .find_map(|i| match i {
                    Issue::MissingNames { names, .. } if !names.is_empty() => Some(names),
                    _ => None,
                })
                .ok_or_else(nothing)?;
            write_ours(&game.join(NAMES_FILE), &names_script(names))
        }
        Fix::Recovery => {
            let needed = rescue.issues.iter().any(|i| matches!(i, Issue::ResumeLost { handler: false, added: None, .. }));
            if !needed && !rescue.outdated {
                return Err(nothing());
            }
            write_ours(&game.join(RECOVERY_FILE), RECOVERY_SCRIPT)
        }
        Fix::LooseScripts => {
            let files = rescue
                .issues
                .iter()
                .find_map(|i| match i {
                    Issue::LooseScripts { files, .. } => Some(files),
                    _ => None,
                })
                .ok_or_else(nothing)?;
            move_all(&game, &game_dir.join(REMOVED_DIR), files)
        }
    }
}

/// Takes a fix out again.
pub fn undo(game_dir: &Path, fix: Fix) -> Result<()> {
    let game = game_dir.join("game");
    match fix {
        Fix::OldNames => remove_ours(&game.join(NAMES_FILE)),
        Fix::Recovery => remove_ours(&game.join(RECOVERY_FILE)),
        Fix::LooseScripts => {
            let removed = game_dir.join(REMOVED_DIR);
            let files = relative_files(&removed, &removed);
            move_all(&removed, &game, &files)?;
            remove_empty_dirs(&removed);
            Ok(())
        }
    }
}

fn outdated(game_dir: &Path) -> bool {
    let path = game_dir.join("game").join(RECOVERY_FILE);
    is_ours(&path) && fs::read_to_string(&path).is_ok_and(|t| t.replace("\r\n", "\n") != RECOVERY_SCRIPT)
}

fn applied(game_dir: &Path) -> Vec<Fix> {
    let game = game_dir.join("game");
    let removed = game_dir.join(REMOVED_DIR);
    let mut out = Vec::new();
    if is_ours(&game.join(NAMES_FILE)) {
        out.push(Fix::OldNames);
    }
    if is_ours(&game.join(RECOVERY_FILE)) {
        out.push(Fix::Recovery);
    }
    if !relative_files(&removed, &removed).is_empty() {
        out.push(Fix::LooseScripts);
    }
    out
}

/// An empty class per missing name, only where the game has none of its own.
/// The names come from save files and the result is run by the game, so only
/// plain identifiers ever reach it.
fn names_script(names: &[String]) -> String {
    let mut out = format!(
        "{MARKER} Gives old saves the names this version of the game no longer\n# defines, so they load. To undo, delete this file and its .rpyc.\n"
    );
    let safe = names.iter().filter(|n| n.split('.').all(is_identifier));
    for full in safe {
        let (space, name) = full.rsplit_once('.').map_or(("", full.as_str()), |(s, n)| (s, n));
        let block = if space.is_empty() { "init 999 python:".to_string() } else { format!("init 999 python in {space}:") };
        out.push_str(&format!("\n{block}\n    if \"{name}\" not in globals():\n        class {name}(object):\n            pass\n"));
    }
    out
}

/// A name that is safe to write into a script as a class name.
fn is_identifier(name: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
        "else", "except", "exec", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not",
        "or", "pass", "print", "raise", "return", "try", "while", "with", "yield",
    ];
    name.len() <= 200
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&name)
}

pub(crate) fn is_ours(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|t| t.starts_with(MARKER))
}

pub(crate) fn write_ours(path: &Path, text: &str) -> Result<()> {
    if path.exists() && !is_ours(path) {
        return Err(FormatError::Unsupported(format!("{} exists and Emend did not write it", path.display())));
    }
    fs::write(path, text)?;
    // A compiled copy of an earlier version would otherwise be kept.
    let _ = fs::remove_file(path.with_extension("rpyc"));
    Ok(())
}

pub(crate) fn remove_ours(path: &Path) -> Result<()> {
    if !is_ours(path) {
        return Err(FormatError::Unsupported("that file is not there to remove".into()));
    }
    fs::remove_file(path)?;
    let _ = fs::remove_file(path.with_extension("rpyc"));
    Ok(())
}

/// Moves every file, or none: a failure puts back the ones already moved.
/// Nothing is ever overwritten.
fn move_all(from: &Path, to: &Path, files: &[String]) -> Result<()> {
    if let Some(taken) = files.iter().find(|f| to.join(f).exists()) {
        return Err(FormatError::Unsupported(format!("{taken} already exists where it would be moved")));
    }
    for (i, file) in files.iter().enumerate() {
        let target = to.join(file);
        let moved = target.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::rename(from.join(file), &target));
        if let Err(e) = moved {
            for done in &files[..i] {
                let _ = fs::rename(to.join(done), from.join(done));
            }
            return Err(e.into());
        }
    }
    Ok(())
}

fn relative_files(root: &Path, dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(relative_files(root, &p));
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
        }
    }
    out
}

fn remove_empty_dirs(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            remove_empty_dirs(&e.path());
        }
    }
    let _ = fs::remove_dir(dir);
}

/// The exception in the `traceback.txt` Ren'Py leaves in the game folder.
fn last_error(game_dir: &Path) -> Option<LastError> {
    let path: PathBuf = game_dir.join("traceback.txt");
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(MAX_REPORT).read_to_end(&mut bytes).ok()?;
    let report = String::from_utf8_lossy(&bytes).into_owned();
    let message = exception_line(&report)?.to_string();
    let recognised = missing_name(&message).is_some() || is_rollback(&message);
    // Loads from the game's menus and from its own script both pass here.
    let during_load = recognised || report.contains("renpy.load(") || report.contains("in load_game");
    Some(LastError { message, report, recognised, during_load })
}

/// The first unindented `SomethingError: ...` or `Exception: ...` line.
fn exception_line(report: &str) -> Option<&str> {
    report.lines().find(|line| {
        line.split_once(':').is_some_and(|(kind, _)| {
            (kind.ends_with("Error") || kind.ends_with("Exception")) && kind.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        })
    })
}

/// `X` from `Can't get attribute 'X' on <module 'store'>` or `on StoreModule`.
fn missing_name(message: &str) -> Option<String> {
    let rest = message.split_once("Can't get attribute '")?.1;
    let (name, after) = rest.split_once('\'')?;
    (after.contains("StoreModule") || after.contains("'store")).then(|| name.to_string())
}

/// Ren'Py words a lost resume point two ways, depending on where it notices.
fn is_rollback(message: &str) -> bool {
    message.contains("Couldn't find a place to stop rolling back")
        || message.contains("Could not load the game. Perhaps the script changed")
}

/// Numbers compared one by one, then any letters, so `1.06b` is after `1.06`
/// and `0.10` after `0.9`.
fn version_key(version: &str) -> (Vec<u64>, String) {
    let numbers = version.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    let letters = version.chars().filter(char::is_ascii_alphabetic).collect();
    (numbers, letters)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_game(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("emend-rescue-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("game/mods")).unwrap();
        root
    }

    fn save(version: &str, stuck: bool) -> Diagnosis {
        Diagnosis {
            save_version: Some(version.into()),
            game_version: None,
            findings: Vec::new(),
            undefined: Vec::new(),
            stuck,
            stuck_by_override: false,
            shares_statement: false,
            variables: (0, 0),
        }
    }

    fn inside(root: &Path) -> PathBuf {
        root.join("game").join("saves")
    }

    #[test]
    fn names_from_saves_cannot_inject_code() {
        let root = temp_game("inject");
        let mut d = save("1.0", false);
        d.undefined = vec![
            ("store".into(), "OldShop".into()),
            ("store.mymod".into(), "Helper".into()),
            ("store".into(), "x(object): pass\n    import os\n    class y".into()),
            ("store".into(), "None".into()),
            ("store.a b".into(), "Z".into()),
        ];
        let r = assess(&root, &inside(&root), &Script::default(), &[d]);
        let Some(Issue::MissingNames { names, unsupported }) = r.issues.first() else { panic!("{:?}", r.issues) };
        assert_eq!(names, &["OldShop", "mymod.Helper"]);
        assert_eq!(unsupported.len(), 3);
        apply(&root, Fix::OldNames, &r).unwrap();
        let text = fs::read_to_string(root.join("game").join(NAMES_FILE)).unwrap();
        assert!(text.contains("class OldShop(object):") && text.contains("init 999 python in mymod:"));
        assert!(!text.contains("import os") && !text.contains("class None"));
        undo(&root, Fix::OldNames).unwrap();
        assert!(!root.join("game").join(NAMES_FILE).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn another_games_saves_get_no_fixes() {
        let root = temp_game("other-game");
        let elsewhere = root.join("elsewhere").join("OtherGame-123");
        let script = Script { save_directory: Some("ThisGame-1".into()), ..Script::default() };
        let mut other = save("1.0", true);
        other.undefined = vec![("store".into(), "TheirShop".into())];
        other.variables = (1, 40);
        let r = assess(&root, &elsewhere, &script, std::slice::from_ref(&other));
        assert!(!r.matches && r.issues.is_empty());
        assert!(apply(&root, Fix::OldNames, &r).is_err());

        // Any one sign is enough.
        let same = |dir: &Path, d: &Diagnosis| belongs(&root, dir, &script, std::slice::from_ref(d));
        assert!(same(&root.join("elsewhere").join("thisgame-1"), &other));
        assert!(same(&elsewhere, &Diagnosis { shares_statement: true, ..save("1.0", false) }));
        assert!(same(&elsewhere, &Diagnosis { variables: (30, 40), ..save("1.0", false) }));
        assert!(!same(&elsewhere, &Diagnosis { variables: (2, 2), ..save("1.0", false) }));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_is_offered_only_when_the_game_has_no_handler() {
        let root = temp_game("recovery");
        let stuck = [save("0.4", true)];
        let r = assess(&root, &inside(&root), &Script::default(), &stuck);
        assert_eq!(r.issues, [Issue::ResumeLost { saves: 1, handler: false, added: None }]);
        apply(&root, Fix::Recovery, &r).unwrap();
        let after = assess(&root, &inside(&root), &Script::default(), &stuck);
        assert!(after.applied == [Fix::Recovery] && !after.outdated);

        // One from an earlier Emend is offered again.
        fs::write(root.join("game").join(RECOVERY_FILE), format!("{MARKER} old\n")).unwrap();
        let old = assess(&root, &inside(&root), &Script::default(), &[]);
        assert!(old.outdated);
        apply(&root, Fix::Recovery, &old).unwrap();
        assert!(!assess(&root, &inside(&root), &Script::default(), &stuck).outdated);
        undo(&root, Fix::Recovery).unwrap();

        let script = Script { load_handler: true, ..Script::default() };
        let r = assess(&root, &inside(&root), &script, &stuck);
        assert!(apply(&root, Fix::Recovery, &r).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn newer_saves_are_reported_instead_of_fixed() {
        let root = temp_game("newer");
        let script = Script { version: Some("1.06b".into()), ..Script::default() };
        let r = assess(&root, &inside(&root), &script, &[save("1.07", true)]);
        assert_eq!(r.issues, [Issue::NewerSaves { saves: 1, save_version: "1.07".into() }]);
        assert!(version_key("0.10") > version_key("0.9") && version_key("1.06b") > version_key("1.06"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loose_scripts_move_out_and_back() {
        let root = temp_game("loose");
        fs::write(root.join("game/mods/a.rpyc"), b"mod").unwrap();
        let mut d = save("1.0", true);
        d.stuck_by_override = true;
        let script = Script { overrides: vec!["mods/a.rpyc".into()], ..Script::default() };
        let r = assess(&root, &inside(&root), &script, &[d]);
        apply(&root, Fix::LooseScripts, &r).unwrap();
        assert!(!root.join("game/mods/a.rpyc").exists());
        assert_eq!(assess(&root, &inside(&root), &Script::default(), &[]).applied, [Fix::LooseScripts]);
        undo(&root, Fix::LooseScripts).unwrap();
        assert_eq!(fs::read(root.join("game/mods/a.rpyc")).unwrap(), b"mod");
        assert!(!root.join(REMOVED_DIR).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn never_overwrites_or_removes_files_it_did_not_write() {
        let root = temp_game("foreign");
        let path = root.join("game").join(RECOVERY_FILE);
        fs::write(&path, "# mine").unwrap();
        let r = assess(&root, &inside(&root), &Script::default(), &[save("1.0", true)]);
        assert!(apply(&root, Fix::Recovery, &r).is_err());
        assert!(undo(&root, Fix::Recovery).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# mine");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn knows_both_wordings_of_a_lost_resume_point() {
        assert!(is_rollback("Exception: Couldn't find a place to stop rolling back. Perhaps the script changed?"));
        assert!(is_rollback("Exception: Could not load the game. Perhaps the script changed in an incompatible way."));
        assert!(!is_rollback("KeyError: 'demo_gold'"));
    }

    #[test]
    fn reads_the_game_traceback() {
        let root = temp_game("traceback");
        fs::write(
            root.join("traceback.txt"),
            "I'm sorry, but an uncaught exception occurred.\n\nWhile running game code:\n  File \"x.py\", line 1\nAttributeError: Can't get attribute 'SanchoShop' on <module 'store'>\n",
        )
        .unwrap();
        let r = assess(&root, &inside(&root), &Script::default(), &[]);
        assert!(r.last_error.unwrap().recognised);
        assert!(matches!(r.issues.first(), Some(Issue::MissingNames { names, .. }) if names == &["SanchoShop"]));

        fs::write(root.join("traceback.txt"), "KeyError: 'gold'\n").unwrap();
        let r = assess(&root, &inside(&root), &Script::default(), &[]);
        assert!(!r.last_error.unwrap().recognised && r.issues.is_empty());
        assert_eq!(missing_name("AttributeError: Can't get attribute 'A' on StoreModule"), Some("A".into()));
        fs::remove_dir_all(root).unwrap();
    }
}
