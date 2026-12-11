//! Tauri command handlers. Each one forwards to the core crates; no save logic
//! lives here.

use base64::Engine;
use emend_classify::{classify, rule_name, Guess, Lens, Options, Reason, Rule};
use emend_formats::renpy_fix::{diagnose, position, Diagnosis, Finding, Script};
use emend_formats::renpy_rescue::{self, assess, belongs, Fix, Rescue};
use emend_formats::renpy_trace::{num_text, status, Atom, Flow, Group, Val};
use emend_formats::{open, verify_roundtrip, DocInfo, SaveDoc};
use emend_library::{Game, SaveEntry};
use emend_safe::{fingerprint, Backup, WritePlan};
use emend_tree::{Kind, Origin, SetValue, Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const DEFAULT_KEEP: usize = 10;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Config {
    folders: Vec<PathBuf>,
    last_save: Option<PathBuf>,
    /// Restore points kept per save; 0 keeps all.
    backup_keep: usize,
    /// The editor view a save opens in: "classic" or "smart".
    start_mode: String,
    /// Where each game is installed, by save folder, for Save Fix.
    game_dirs: HashMap<PathBuf, PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config { folders: Vec::new(), last_save: None, backup_keep: DEFAULT_KEEP, start_mode: "classic".into(), game_dirs: HashMap::new() }
    }
}

struct Session {
    path: PathBuf,
    fingerprint: u64,
    doc: Box<dyn SaveDoc>,
    read_only: Option<String>,
    game: Game,
}

struct AppState {
    sessions: Mutex<HashMap<u32, Session>>,
    next_id: AtomicU32,
    config: Mutex<Config>,
    config_path: PathBuf,
    backups: PathBuf,
    profiles: PathBuf,
    /// Game scripts read by Save Fix, by install folder.
    scripts: Mutex<HashMap<PathBuf, Arc<Script>>>,
    /// Choice flows read by Trace, by install folder.
    flows: Mutex<HashMap<PathBuf, Arc<Flow>>>,
}

impl AppState {
    fn save_config(&self, cfg: &Config) {
        if let Some(dir) = self.config_path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(cfg) {
            let _ = emend_safe::atomic_write(&self.config_path, text.as_bytes());
        }
    }
}

#[derive(Serialize)]
struct LibraryOut {
    games: Vec<Game>,
    folders: Vec<PathBuf>,
    backup_count: usize,
    backup_bytes: u64,
    backup_keep: usize,
    start_mode: String,
    last_save: Option<PathBuf>,
}

fn library_out(state: &AppState) -> LibraryOut {
    let cfg = state.config.lock().unwrap();
    let backups = emend_safe::list_backups(&state.backups);
    LibraryOut {
        games: emend_library::scan(&cfg.folders),
        folders: cfg.folders.clone(),
        backup_count: backups.len(),
        backup_bytes: backups.iter().map(|b| b.size).sum(),
        backup_keep: cfg.backup_keep,
        start_mode: cfg.start_mode.clone(),
        last_save: cfg.last_save.clone(),
    }
}

#[tauri::command]
async fn library(state: State<'_, AppState>) -> CmdResult<LibraryOut> {
    Ok(library_out(&state))
}

#[tauri::command]
async fn add_folder(state: State<'_, AppState>, path: PathBuf) -> CmdResult<LibraryOut> {
    {
        let mut cfg = state.config.lock().unwrap();
        if !cfg.folders.contains(&path) {
            cfg.folders.push(path);
        }
        state.save_config(&cfg);
    }
    Ok(library_out(&state))
}

#[tauri::command]
async fn remove_folder(state: State<'_, AppState>, path: PathBuf) -> CmdResult<LibraryOut> {
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.folders.retain(|f| f != &path);
        state.save_config(&cfg);
    }
    Ok(library_out(&state))
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    detail: Option<String>,
    engine: Option<String>,
    thumbnail: Option<String>,
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

#[tauri::command]
async fn save_health(path: PathBuf) -> CmdResult<Health> {
    let bytes = fs::read(&path).map_err(err)?;
    Ok(match open(&path, &bytes) {
        Ok(doc) => {
            let gate = verify_roundtrip(&path, doc.as_ref());
            Health {
                status: if gate.is_ok() { "healthy" } else { "readonly" },
                detail: gate.err(),
                engine: Some(doc.info().engine.clone()),
                thumbnail: doc.thumbnail().as_deref().map(data_url),
            }
        }
        Err(e) => Health { status: "unsupported", detail: Some(e.to_string()), engine: None, thumbnail: None },
    })
}

#[derive(Serialize)]
struct VarOut {
    path: String,
    name: String,
    /// The name profile rules match against.
    key: String,
    label: Option<String>,
    kind: Kind,
    text: String,
    editable: bool,
    meta: Option<String>,
    origin: Option<Origin>,
    lens: Lens,
    confidence: u8,
    leaning: Lens,
    group: Option<String>,
    reasons: Vec<Reason>,
}

#[derive(Serialize)]
struct OpenOut {
    session: u32,
    path: PathBuf,
    file_name: String,
    slot: String,
    size: u64,
    game: Game,
    info: DocInfo,
    read_only: Option<String>,
    variables: Vec<VarOut>,
    running: Option<String>,
}

/// The last path segment; an item index is shown on the nearest named parent,
/// so `store/seen_rooms/__args__/0/1` reads as `seen_rooms[1]`.
fn var_name(path: &str) -> String {
    let last = emend_tree::last_segment(path);
    if !last.chars().all(|c| c.is_ascii_digit()) {
        return last;
    }
    let base = path
        .split('/')
        .rev()
        .skip(1)
        .find(|s| !s.chars().all(|c| c.is_ascii_digit()) && !matches!(*s, "@a" | "_data" | "__args__"));
    match base {
        Some(b) => format!("{}[{last}]", b.replace("~1", "/").replace("~0", "~")),
        None => last,
    }
}

fn variables(doc: &dyn SaveDoc, opts: &Options) -> Vec<VarOut> {
    let mut guesses = classify(doc.tree(), &doc.info().engine, opts);
    doc.tree()
        .variables()
        .into_iter()
        .map(|n| {
            let g = guesses.remove(&n.path).unwrap_or(Guess {
                lens: Lens::Unsorted,
                confidence: 0,
                leaning: Lens::Unsorted,
                group: None,
                reasons: Vec::new(),
            });
            VarOut {
                path: n.path.clone(),
                name: var_name(&n.path),
                key: rule_name(n),
                label: n.label.clone(),
                kind: n.kind,
                text: n.text(),
                editable: n.is_editable(),
                meta: n.meta.clone(),
                origin: n.origin.clone(),
                lens: g.lens,
                confidence: g.confidence,
                leaning: g.leaning,
                group: g.group,
                reasons: g.reasons,
            }
        })
        .collect()
}

/// Per game rules for Smart mode, kept in `profiles/<game>.emend.json`.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Profile {
    game: String,
    rules: Vec<Rule>,
    /// Paths the user chose to leave unsorted, so they are not asked again.
    skipped: Vec<String>,
}

impl Profile {
    fn options(&self) -> Options {
        Options { rules: self.rules.clone(), ..Options::default() }
    }
}

fn profile_file(game: &str) -> String {
    let mut slug = String::new();
    for c in game.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    format!("{}.emend.json", if slug.is_empty() { "game" } else { slug })
}

impl AppState {
    fn load_profile(&self, game: &str) -> Profile {
        let mut p: Profile = fs::read_to_string(self.profiles.join(profile_file(game)))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        p.game = game.to_string();
        p
    }

    fn store_profile(&self, p: &Profile) -> CmdResult<()> {
        fs::create_dir_all(&self.profiles).map_err(err)?;
        let text = serde_json::to_string_pretty(p).map_err(err)?;
        emend_safe::atomic_write(&self.profiles.join(profile_file(&p.game)), text.as_bytes()).map_err(err)
    }
}

/// The game a save belongs to, named the way the save itself names it when it can.
fn game_of(path: &Path, doc: &dyn SaveDoc) -> Option<Game> {
    let mut game = emend_library::game_for_save(path)?;
    if let Some(title) = &doc.info().game_title {
        game.name = title.clone();
    }
    if game.engine == "Unknown" || game.engine == "RPG Maker" {
        game.engine = doc.info().engine.clone();
    }
    Some(game)
}

#[derive(Serialize)]
struct ProfileOut {
    profile: Profile,
    file: String,
}

#[tauri::command]
fn profile(state: State<'_, AppState>, game: String) -> ProfileOut {
    ProfileOut { file: profile_file(&game), profile: state.load_profile(&game) }
}

#[tauri::command]
fn save_profile(state: State<'_, AppState>, profile: Profile) -> CmdResult<ProfileOut> {
    if profile.game.trim().is_empty() {
        return Err("the profile has no game".into());
    }
    state.store_profile(&profile)?;
    Ok(ProfileOut { file: profile_file(&profile.game), profile })
}

/// Classifies an open save again, after its game's profile changed.
#[tauri::command]
fn reclassify(state: State<'_, AppState>, session: u32) -> CmdResult<Vec<VarOut>> {
    let sessions = state.sessions.lock().unwrap();
    let s = sessions.get(&session).ok_or("this save is no longer open")?;
    Ok(variables(s.doc.as_ref(), &state.load_profile(&s.game.name).options()))
}

#[tauri::command]
fn export_profile(state: State<'_, AppState>, game: String, path: PathBuf) -> CmdResult<()> {
    let text = serde_json::to_string_pretty(&state.load_profile(&game)).map_err(err)?;
    emend_safe::atomic_write(&path, text.as_bytes()).map_err(err)
}

/// Reads a profile file someone shared and adopts its rules for `game`.
#[tauri::command]
fn import_profile(state: State<'_, AppState>, game: String, path: PathBuf) -> CmdResult<ProfileOut> {
    let text = fs::read_to_string(&path).map_err(err)?;
    let mut p: Profile = serde_json::from_str(&text).map_err(|e| format!("not an Emend profile: {e}"))?;
    p.game = game;
    state.store_profile(&p)?;
    Ok(ProfileOut { file: profile_file(&p.game), profile: p })
}

#[derive(Serialize)]
struct DowseRow {
    path: String,
    name: String,
    key: String,
    label: Option<String>,
    kind: Kind,
    before: Option<String>,
    after: Option<String>,
    lens: Lens,
    confidence: u8,
}

#[derive(Serialize)]
struct DowseOut {
    rows: Vec<DowseRow>,
    /// Variables in the newer save.
    total: usize,
}

/// Compares two saves of a game and lists every variable that moved. Both are
/// only read.
#[tauri::command]
async fn dowse(state: State<'_, AppState>, before: PathBuf, after: PathBuf) -> CmdResult<DowseOut> {
    let read = |p: &Path| -> CmdResult<Box<dyn SaveDoc>> {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = fs::read(p).map_err(|e| format!("{name}: {e}"))?;
        open(p, &bytes).map_err(|e| format!("{name}: {e}"))
    };
    let (old, new) = (read(&before)?, read(&after)?);
    let engine = &new.info().engine;
    let opts = game_of(&after, new.as_ref()).map(|g| state.load_profile(&g.name).options()).unwrap_or_default();
    let mut old_guess = classify(old.tree(), engine, &opts);
    let mut new_guess = classify(new.tree(), engine, &opts);
    let rows = emend_tree::diff(old.tree(), new.tree())
        .into_iter()
        .map(|d| {
            let node = d.after.or(d.before).expect("a diff has at least one side");
            let guess = new_guess.remove(d.path).or_else(|| old_guess.remove(d.path));
            DowseRow {
                path: d.path.to_string(),
                name: var_name(d.path),
                key: rule_name(node),
                label: node.label.clone(),
                kind: node.kind,
                before: d.before.map(|n| n.text()),
                after: d.after.map(|n| n.text()),
                lens: guess.as_ref().map_or(Lens::Unsorted, |g| g.lens),
                confidence: guess.map_or(0, |g| g.confidence),
            }
        })
        .collect();
    Ok(DowseOut { rows, total: new.tree().variables().len() })
}

fn running(game: &Game) -> Option<String> {
    emend_safe::running_game(game.game_dir.as_deref(), Some(&game.name))
}

fn open_session(state: &AppState, path: &Path) -> CmdResult<OpenOut> {
    let bytes = fs::read(path).map_err(err)?;
    let doc = open(path, &bytes).map_err(err)?;
    let read_only = verify_roundtrip(path, doc.as_ref()).err();
    let game = game_of(path, doc.as_ref()).ok_or("could not read the save folder")?;
    let opts = state.load_profile(&game.name).options();
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = OpenOut {
        session: 0,
        path: path.to_path_buf(),
        slot: emend_library::slot_name(&file_name),
        file_name,
        size: bytes.len() as u64,
        info: doc.info().clone(),
        read_only: read_only.clone(),
        variables: variables(doc.as_ref(), &opts),
        running: running(&game),
        game: game.clone(),
    };
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    state.sessions.lock().unwrap().insert(
        id,
        Session { path: path.to_path_buf(), fingerprint: fingerprint(&bytes), doc, read_only, game },
    );
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.last_save = Some(path.to_path_buf());
        state.save_config(&cfg);
    }
    Ok(OpenOut { session: id, ..out })
}

#[tauri::command]
async fn open_save(state: State<'_, AppState>, path: PathBuf) -> CmdResult<OpenOut> {
    open_session(&state, &path)
}

#[tauri::command]
fn close_save(state: State<'_, AppState>, session: u32) {
    state.sessions.lock().unwrap().remove(&session);
}

/// Parses an edit the way the writer will, so the UI can reject it early.
#[tauri::command]
fn check_value(state: State<'_, AppState>, session: u32, path: String, text: String) -> CmdResult<String> {
    let sessions = state.sessions.lock().unwrap();
    let s = sessions.get(&session).ok_or("this save is no longer open")?;
    let node = s.doc.tree().find(&path).ok_or("no such variable")?;
    if !node.is_editable() {
        return Err("this value cannot be edited".into());
    }
    let v = Value::parse_as(node.kind, &text).map_err(err)?;
    Ok(v.text())
}

#[tauri::command]
fn game_running(state: State<'_, AppState>, session: u32) -> Option<String> {
    let game = state.sessions.lock().unwrap().get(&session).map(|s| s.game.clone())?;
    running(&game)
}

#[derive(Deserialize)]
struct EditIn {
    path: String,
    text: String,
}

#[derive(Serialize)]
struct WriteOut {
    report: emend_safe::WriteReport,
    reopened: OpenOut,
}

#[tauri::command]
async fn write_save(
    state: State<'_, AppState>,
    session: u32,
    edits: Vec<EditIn>,
    target: Option<PathBuf>,
) -> CmdResult<WriteOut> {
    let (source, opened, game_name, set) = {
        let sessions = state.sessions.lock().unwrap();
        let s = sessions.get(&session).ok_or("this save is no longer open")?;
        if let Some(why) = &s.read_only {
            return Err(format!("this save is read-only: {why}"));
        }
        let mut set = Vec::with_capacity(edits.len());
        for e in &edits {
            let node = s.doc.tree().find(&e.path).ok_or_else(|| format!("no variable at {}", e.path))?;
            let value = Value::parse_as(node.kind, &e.text).map_err(|x| format!("{}: {x}", e.path))?;
            set.push(SetValue { path: e.path.clone(), value });
        }
        (s.path.clone(), s.fingerprint, s.game.name.clone(), set)
    };
    let target = target.unwrap_or_else(|| source.clone());
    let keep = state.config.lock().unwrap().backup_keep;
    let report = emend_safe::write_save(&WritePlan {
        source: &source,
        target: &target,
        backups: &state.backups,
        game: &game_name,
        opened,
        edits: &set,
        keep,
    })
    .map_err(err)?;
    state.sessions.lock().unwrap().remove(&session);
    let reopened = open_session(&state, &target)?;
    Ok(WriteOut { report, reopened })
}

#[tauri::command]
async fn backups(state: State<'_, AppState>) -> CmdResult<Vec<Backup>> {
    Ok(emend_safe::list_backups(&state.backups))
}

#[tauri::command]
async fn restore_backup(state: State<'_, AppState>, path: PathBuf) -> CmdResult<Option<PathBuf>> {
    let b = emend_safe::list_backups(&state.backups)
        .into_iter()
        .find(|b| b.path == path)
        .ok_or("that restore point no longer exists")?;
    let keep = state.config.lock().unwrap().backup_keep;
    emend_safe::restore(&state.backups, &b, keep).map_err(err)
}

/// Sets how many restore points each save keeps and deletes the extra ones now.
#[tauri::command]
async fn set_backup_keep(state: State<'_, AppState>, keep: usize) -> CmdResult<LibraryOut> {
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.backup_keep = keep;
        state.save_config(&cfg);
    }
    emend_safe::prune_all(&state.backups, keep).map_err(err)?;
    Ok(library_out(&state))
}

#[tauri::command]
async fn set_start_mode(state: State<'_, AppState>, mode: String) -> CmdResult<LibraryOut> {
    if mode != "classic" && mode != "smart" {
        return Err(format!("unknown view {mode}"));
    }
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.start_mode = mode;
        state.save_config(&cfg);
    }
    Ok(library_out(&state))
}

#[derive(Serialize)]
struct AboutOut {
    version: &'static str,
    data_dir: PathBuf,
    config_path: PathBuf,
    backups_dir: PathBuf,
    renpy_keys: Option<PathBuf>,
    renpy_can_sign: bool,
}

#[tauri::command]
async fn about(state: State<'_, AppState>) -> CmdResult<AboutOut> {
    let keys_path = emend_formats::renpy_sign::Keys::default_path().filter(|p| p.is_file());
    let can_sign = keys_path
        .as_deref()
        .and_then(emend_formats::renpy_sign::Keys::load)
        .is_some_and(|k| k.can_sign());
    Ok(AboutOut {
        version: env!("CARGO_PKG_VERSION"),
        data_dir: state.backups.parent().map(Path::to_path_buf).unwrap_or_default(),
        config_path: state.config_path.clone(),
        backups_dir: state.backups.clone(),
        renpy_keys: keys_path,
        renpy_can_sign: can_sign,
    })
}

/// Opens one of Emend's own folders in the file manager. Other paths are refused.
#[tauri::command]
fn reveal(state: State<'_, AppState>, path: PathBuf) -> CmdResult<()> {
    let data = state.backups.parent().map(Path::to_path_buf).unwrap_or_default();
    let config = state.config_path.parent().map(Path::to_path_buf).unwrap_or_default();
    if !(path.starts_with(&data) || path.starts_with(&config)) {
        return Err("Emend only opens its own folders".into());
    }
    let dir = if path.is_dir() { path } else { path.parent().map(Path::to_path_buf).unwrap_or(path) };
    fs::create_dir_all(&dir).map_err(err)?;
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = "xdg-open";
    std::process::Command::new(opener).arg(&dir).spawn().map_err(err)?;
    Ok(())
}

/// The install folder of the game whose saves are in `save_dir`: the one the
/// user picked, or the folder around `game/saves`.
fn game_dir_for(state: &AppState, save_dir: &Path) -> Option<PathBuf> {
    if let Some(d) = state.config.lock().unwrap().game_dirs.get(save_dir) {
        return Some(d.clone());
    }
    let game = save_dir.parent().filter(|_| save_dir.file_name().is_some_and(|n| n == "saves"))?;
    game.file_name().filter(|n| *n == "game").and(game.parent()).map(Path::to_path_buf)
}

/// The game's script, read once and kept until `rescan`.
async fn script_for(state: &AppState, game_dir: &Path, rescan: bool) -> CmdResult<Arc<Script>> {
    let cached = if rescan { None } else { state.scripts.lock().unwrap().get(game_dir).cloned() };
    if let Some(s) = cached {
        return Ok(s);
    }
    let dir = game_dir.to_path_buf();
    let s = Arc::new(tauri::async_runtime::spawn_blocking(move || Script::read(&dir)).await.map_err(err)?);
    state.scripts.lock().unwrap().insert(game_dir.to_path_buf(), s.clone());
    Ok(s)
}

#[derive(Serialize)]
struct FixSave {
    path: PathBuf,
    file_name: String,
    slot: String,
    version: Option<String>,
    findings: Vec<Finding>,
    error: Option<String>,
}

#[derive(Serialize)]
struct FixScan {
    game_dir: Option<PathBuf>,
    /// The install folder was picked by hand, so it can be reset.
    chosen: bool,
    game_version: Option<String>,
    files: usize,
    compiled: usize,
    unreadable: usize,
    saves: Vec<FixSave>,
    rescue: Option<Rescue>,
}

/// Every Ren'Py save in `save_dir` as the screen lists it, and the diagnoses
/// the game-wide fixes are decided from.
fn check_saves(save_dir: &Path, script: &Script) -> (Vec<FixSave>, Vec<Diagnosis>) {
    let mut saves = Vec::new();
    let mut diagnoses = Vec::new();
    for s in emend_library::saves_in(save_dir).into_iter().filter(|s| s.file_name.ends_with(".save")) {
        let mut save = FixSave { path: s.path, file_name: s.file_name, slot: s.slot, version: None, findings: Vec::new(), error: None };
        match fs::read(&save.path).map_err(err).and_then(|b| diagnose(&b, script).map_err(err)) {
            Ok(d) => {
                save.version = d.save_version.clone();
                save.findings = d.findings.clone();
                diagnoses.push(d);
            }
            Err(e) => save.error = Some(e),
        }
        saves.push(save);
    }
    (saves, diagnoses)
}

/// Adds or removes one load fix in the game folder. What it does is worked out
/// again here from the game and the saves, never taken from the screen.
#[tauri::command]
async fn rescue_set(state: State<'_, AppState>, save_dir: PathBuf, fix: Fix, on: bool) -> CmdResult<()> {
    let game_dir = game_dir_for(&state, &save_dir).ok_or("the game folder is not known")?;
    if fix == Fix::LooseScripts && emend_safe::running_game(Some(&game_dir), None).is_some() {
        return Err("close the game first, then try again".into());
    }
    if on {
        let script = script_for(&state, &game_dir, true).await?;
        let (_, diagnoses) = check_saves(&save_dir, &script);
        let rescue = assess(&game_dir, &save_dir, &script, &diagnoses);
        if !rescue.matches {
            return Err("these saves do not look like they come from the game in that folder".into());
        }
        renpy_rescue::apply(&game_dir, fix, &rescue).map_err(err)?;
    } else {
        renpy_rescue::undo(&game_dir, fix).map_err(err)?;
    }
    state.scripts.lock().unwrap().remove(&game_dir);
    state.flows.lock().unwrap().remove(&game_dir);
    Ok(())
}

/// Reads the game's current script and checks every save in `save_dir`
/// against it. Nothing is written.
#[tauri::command]
async fn fix_scan(state: State<'_, AppState>, save_dir: PathBuf, rescan: bool) -> CmdResult<FixScan> {
    let Some(game_dir) = game_dir_for(&state, &save_dir) else {
        return Ok(FixScan {
            game_dir: None,
            chosen: false,
            game_version: None,
            files: 0,
            compiled: 0,
            unreadable: 0,
            saves: Vec::new(),
            rescue: None,
        });
    };
    let script = script_for(&state, &game_dir, rescan).await?;
    let (mut saves, diagnoses) = check_saves(&save_dir, &script);
    let rescue = assess(&game_dir, &save_dir, &script, &diagnoses);
    if !rescue.matches {
        // Compared with another game's script, a finding means nothing.
        saves.iter_mut().for_each(|s| s.findings.clear());
    }
    let chosen = state.config.lock().unwrap().game_dirs.contains_key(&save_dir);
    Ok(FixScan {
        chosen,
        rescue: Some(rescue),
        game_dir: Some(game_dir),
        game_version: script.version.clone(),
        files: script.files,
        compiled: script.compiled,
        unreadable: script.unreadable,
        saves,
    })
}

#[derive(Serialize)]
struct TraceGoal {
    id: usize,
    title: String,
    target: String,
    cond: String,
    ending: bool,
}

#[derive(Serialize)]
struct TraceAtom {
    text: String,
    var: Option<String>,
    /// "met", "short" (a value to change), "unset" (not in the save) or "unknown".
    state: &'static str,
    have: Option<String>,
    /// The save's variable, when it has one.
    path: Option<String>,
    /// What would meet the condition, as the Editor takes it.
    to: Option<String>,
}

#[derive(Serialize)]
struct TraceGain {
    var: String,
    now: Option<f64>,
    need: Option<f64>,
    best: f64,
}

#[derive(Serialize)]
struct TraceOut {
    game_dir: Option<PathBuf>,
    files: usize,
    custom_menus: usize,
    goals: Vec<TraceGoal>,
    goal: Option<usize>,
    atoms: Vec<TraceAtom>,
    position: Option<String>,
    groups: Vec<Group>,
    gains: Vec<TraceGain>,
    random: usize,
}

fn val_text(v: &Val) -> String {
    match v {
        Val::Num(n) => num_text(*n),
        Val::Bool(b) => b.to_string(),
        Val::Str(s) => s.clone(),
    }
}

fn humanize(label: &str) -> String {
    let t = label.replace(['_', '.'], " ");
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Follows the choices in the game's script toward one of its endings and
/// says what the open save is short of. Nothing is written.
#[tauri::command]
async fn trace(state: State<'_, AppState>, session: u32, goal: Option<usize>, rescan: bool) -> CmdResult<TraceOut> {
    let (path, log, values) = {
        let sessions = state.sessions.lock().unwrap();
        let s = sessions.get(&session).ok_or("this save is no longer open")?;
        let mut values: HashMap<String, (String, Val)> = HashMap::new();
        for n in s.doc.tree().variables() {
            let val = match &n.value {
                Some(emend_tree::Value::Bool(b)) => Val::Bool(*b),
                Some(emend_tree::Value::Int(i)) => Val::Num(*i as f64),
                Some(emend_tree::Value::Float(f)) => Val::Num(*f),
                Some(emend_tree::Value::Str(t)) => Val::Str(t.clone()),
                None => continue,
            };
            let name = n.path.strip_prefix("store/").unwrap_or(&n.path).replace('/', ".");
            values.insert(name, (n.path.clone(), val));
        }
        (s.path.clone(), s.doc.payload(), values)
    };
    let empty = |game_dir| TraceOut {
        game_dir,
        files: 0,
        custom_menus: 0,
        goals: Vec::new(),
        goal: None,
        atoms: Vec::new(),
        position: None,
        groups: Vec::new(),
        gains: Vec::new(),
        random: 0,
    };
    let Some(game_dir) = path.parent().and_then(|d| game_dir_for(&state, d)) else { return Ok(empty(None)) };
    let script = script_for(&state, &game_dir, rescan).await?;
    let cached = if rescan { None } else { state.flows.lock().unwrap().get(&game_dir).cloned() };
    let flow = match cached {
        Some(f) => f,
        None => {
            let sc = script.clone();
            let f = Arc::new(tauri::async_runtime::spawn_blocking(move || Flow::parse(&sc.sources, &sc.trees)).await.map_err(err)?);
            state.flows.lock().unwrap().insert(game_dir.clone(), f.clone());
            f
        }
    };

    let check = |a: &Atom| {
        let have = a.var().and_then(|v| values.get(v));
        let st = status(a, have.map(|(_, v)| v));
        let state = match (st.met, a.var(), have) {
            (None, ..) => "unknown",
            (Some(true), ..) => "met",
            (Some(false), Some(_), None) => "unset",
            _ => "short",
        };
        TraceAtom {
            text: a.text(),
            var: a.var().map(str::to_string),
            state,
            have: have.map(|(_, v)| val_text(v)),
            path: have.map(|(p, _)| p.clone()),
            to: st.target.as_ref().map(val_text),
        }
    };
    let goals = flow.goals();
    // Unless one is asked for, the first ending the save has not reached.
    let pick = goal.filter(|g| *g < goals.len()).or_else(|| {
        goals.iter().find(|g| g.ending && g.atoms.iter().any(|a| status(a, a.var().and_then(|v| values.get(v)).map(|(_, v)| v)).met == Some(false))).map(|g| g.id)
    });
    let pick = pick.or((!goals.is_empty()).then_some(0));
    let position = position(&log, &script);
    let (atoms, route) = match pick {
        Some(i) => (goals[i].atoms.iter().map(check).collect(), flow.route(i, position.as_deref())),
        None => (Vec::new(), Default::default()),
    };
    let gains = route
        .gains
        .iter()
        .map(|g| {
            let need = pick.and_then(|i| {
                goals[i].atoms.iter().find_map(|a| match a {
                    Atom::Cmp { var, value, .. } if *var == g.var => Some(*value),
                    _ => None,
                })
            });
            let now = match values.get(&g.var) {
                Some((_, Val::Num(n))) => Some(*n),
                _ => None,
            };
            TraceGain { var: g.var.clone(), now, need, best: g.by }
        })
        .collect();
    Ok(TraceOut {
        game_dir: Some(game_dir),
        files: script.files,
        custom_menus: flow.custom_menus,
        goals: goals
            .iter()
            .map(|g| TraceGoal { id: g.id, title: humanize(&g.target), target: g.target.clone(), cond: g.cond.clone(), ending: g.ending })
            .collect(),
        goal: pick,
        atoms,
        position,
        groups: route.groups,
        gains,
        random: route.random,
    })
}

/// The install folder for a picked folder, which may be its `game` folder.
fn install_root(dir: PathBuf) -> CmdResult<PathBuf> {
    let root = if dir.file_name().is_some_and(|n| n == "game") { dir.parent().map(Path::to_path_buf) } else { Some(dir) };
    root.filter(|r| r.join("game").is_dir())
        .ok_or_else(|| "That folder has no game folder inside. Pick the folder that holds the game's .exe.".into())
}

/// Remembers where the game whose saves are in `save_dir` is installed, if
/// the saves look like they come from it.
#[tauri::command]
async fn set_game_dir(state: State<'_, AppState>, save_dir: PathBuf, dir: PathBuf) -> CmdResult<()> {
    let root = install_root(dir)?;
    let script = script_for(&state, &root, true).await?;
    if script.is_empty() {
        return Err("Emend could not read a game script in that folder".into());
    }
    let (_, diagnoses) = check_saves(&save_dir, &script);
    if !belongs(&root, &save_dir, &script, &diagnoses) {
        return Err("These saves do not look like they come from that game, so the folder was not set. \
                    To look at that game instead, use \"Open a game folder\"."
            .into());
    }
    let mut cfg = state.config.lock().unwrap();
    cfg.game_dirs.insert(save_dir, root);
    state.save_config(&cfg);
    Ok(())
}

/// Forgets the folder picked for these saves.
#[tauri::command]
fn reset_game_dir(state: State<'_, AppState>, save_dir: PathBuf) {
    let mut cfg = state.config.lock().unwrap();
    cfg.game_dirs.remove(&save_dir);
    state.save_config(&cfg);
}

/// Adds the game installed in `dir` and returns its save folder as the
/// library lists it.
#[tauri::command]
async fn open_game(state: State<'_, AppState>, dir: PathBuf) -> CmdResult<PathBuf> {
    let root = install_root(dir)?;
    let has_saves = |d: &Path| emend_library::saves_in(d).iter().any(|s| s.file_name.ends_with(".save"));
    let own = root.join("game").join("saves");
    // Without saves of its own, the game may keep them in Ren'Py's shared folder.
    let shared = if has_saves(&own) {
        None
    } else {
        let script = script_for(&state, &root, true).await?;
        // The name comes from the game's script: one folder, nothing like "..".
        let name = script.save_directory.as_deref().filter(|n| {
            matches!(Path::new(n).components().collect::<Vec<_>>().as_slice(), [std::path::Component::Normal(_)])
        });
        let found = name.and_then(|n| Some(emend_library::renpy_appdata()?.join(n))).filter(|d| has_saves(d));
        Some(found.ok_or("No saves were found for that game. Save once in the game, or add the folder that holds its saves in Library.")?)
    };
    let mut cfg = state.config.lock().unwrap();
    let save_dir = match shared {
        Some(d) => {
            cfg.game_dirs.insert(d.clone(), root);
            d
        }
        None => {
            cfg.game_dirs.remove(&own);
            if !cfg.folders.contains(&root) {
                cfg.folders.push(root);
            }
            own
        }
    };
    state.save_config(&cfg);
    emend_library::scan(&cfg.folders)
        .into_iter()
        .find(|g| g.save_dir == save_dir)
        .map(|g| g.save_dir)
        .ok_or_else(|| "that game's saves could not be listed".into())
}

/// A slot name next to `file` that no save uses yet, on the first page with
/// room, so the game's load screen shows it.
fn free_slot(file: &Path) -> Option<PathBuf> {
    let dir = file.parent()?;
    let name = file.file_name()?.to_string_lossy().into_owned();
    let suffix = name.rfind("-LT").map_or(".save", |i| &name[i..]);
    (1..=99)
        .flat_map(|page| (1..=6).map(move |slot| (page, slot)))
        .map(|(page, slot)| dir.join(format!("{page}-{slot}{suffix}")))
        .find(|p| !p.exists())
}

#[derive(Serialize)]
struct FixWritten {
    path: PathBuf,
    slot: String,
}

/// Writes a repaired copy of a Ren'Py save into a free slot. The original is
/// never touched, and the copy is read back before it is reported.
#[tauri::command]
async fn fix_write(path: PathBuf, renames: Vec<(String, String)>) -> CmdResult<FixWritten> {
    if renames.is_empty() {
        return Err("nothing to repair".into());
    }
    let bytes = fs::read(&path).map_err(err)?;
    let mut doc = open(&path, &bytes).map_err(err)?;
    let before = doc.tree().variables().len();
    for (from, to) in &renames {
        doc.rename_class(from.trim_start_matches("store."), to.trim_start_matches("store.")).map_err(err)?;
    }
    let out = doc.to_bytes().map_err(err)?;
    let target = free_slot(&path).ok_or("no free save slot left in this folder")?;
    emend_safe::atomic_write(&target, &out).map_err(err)?;
    let check = fs::read(&target).map_err(err).and_then(|b| open(&target, &b).map_err(err));
    match check {
        Ok(d) if d.tree().variables().len() == before => {}
        _ => {
            let _ = fs::remove_file(&target);
            return Err("the fixed copy did not read back the same, so it was removed".into());
        }
    }
    let file_name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(FixWritten { slot: emend_library::slot_name(&file_name), path: target })
}

/// A save path passed on the command line, as "Open with Emend" will do.
#[tauri::command]
fn launch_path() -> Option<PathBuf> {
    std::env::args_os().skip(1).map(PathBuf::from).find(|p| p.is_file())
}

#[tauri::command]
fn sibling_saves(state: State<'_, AppState>, session: u32) -> Vec<SaveEntry> {
    let sessions = state.sessions.lock().unwrap();
    sessions.get(&session).map(|s| emend_library::saves_in(&s.game.save_dir)).unwrap_or_default()
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            if let Some(p) = args.iter().skip(1).map(PathBuf::from).find(|p| p.is_file()) {
                let _ = app.emit("open-path", p);
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            let config_path = app.path().app_config_dir()?.join("config.json");
            let profiles = config_path.with_file_name("profiles");
            let config = fs::read_to_string(&config_path)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            app.manage(AppState {
                sessions: Mutex::new(HashMap::new()),
                next_id: AtomicU32::new(0),
                config: Mutex::new(config),
                config_path,
                backups: data.join("backups"),
                profiles,
                scripts: Mutex::new(HashMap::new()),
                flows: Mutex::new(HashMap::new()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library,
            add_folder,
            remove_folder,
            save_health,
            open_save,
            close_save,
            check_value,
            game_running,
            write_save,
            backups,
            restore_backup,
            set_backup_keep,
            set_start_mode,
            dowse,
            profile,
            save_profile,
            reclassify,
            export_profile,
            import_profile,
            fix_scan,
            set_game_dir,
            reset_game_dir,
            open_game,
            fix_write,
            rescue_set,
            trace,
            about,
            reveal,
            launch_path,
            sibling_saves,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Emend");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_files_are_slugs() {
        assert_eq!(profile_file("Midnight Orchard"), "midnight-orchard.emend.json");
        assert_eq!(profile_file("The Velan Reach: Book One!"), "the-velan-reach-book-one.emend.json");
        assert_eq!(profile_file("???"), "game.emend.json");
    }

    #[test]
    fn fixed_copies_take_a_free_slot() {
        let dir = std::env::temp_dir().join(format!("emend-slot-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for n in ["1-1-LT1.save", "1-2-LT1.save"] {
            fs::write(dir.join(n), b"x").unwrap();
        }
        let next = free_slot(&dir.join("auto-3-LT1.save")).unwrap();
        assert_eq!(next.file_name().unwrap(), "1-3-LT1.save");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn var_names_show_the_named_parent() {
        assert_eq!(var_name("store/seen_rooms/__args__/0/1"), "seen_rooms[1]");
        assert_eq!(var_name("store/gold"), "gold");
    }
}
