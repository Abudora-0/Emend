//! Tauri command handlers. Each one forwards to the core crates; no save logic
//! lives here.

mod ai;

use base64::Engine;
use emend_classify::{classify, rule_name, Guess, Lens, Options, Reason, Rule};
use emend_formats::recap::{self, Recap, Since};
use emend_formats::renpy_fix::{diagnose, position, Diagnosis, Finding, Script};
use emend_formats::renpy_gallery;
use emend_formats::renpy_repair;
use emend_formats::renpy_rescue::{self, assess, belongs, Fix, Rescue};
use emend_formats::renpy_trace::{num_text, parse_lock, status, Atom, Flow, Group, Val};
use emend_formats::renpy_walk;
use emend_formats::rpgmaker_gallery::{self, Table};
use emend_formats::web_walk;
use emend_library::unity::Unity;
use emend_safe::folder::{self, Baseline, Changes, Removal};
use emend_safe::suspects::{self, Suspect};
use emend_formats::{open, verify_roundtrip, DocInfo, SaveDoc};
use emend_library::{Game, SaveEntry};
use emend_safe::{fingerprint, Backup, WritePlan};
use emend_tree::{Kind, Origin, SetValue, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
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

/// What the user calls a save. Kept in Emend's config, never in the save.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Label {
    name: String,
    note: String,
    /// When the save had last changed as of labelling, to tell whether the game
    /// has since saved over that slot.
    modified: u64,
}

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
    labels: BTreeMap<PathBuf, Label>,
    /// Save folders of games the user took out of the library.
    hidden: BTreeSet<PathBuf>,
    /// Web games opened in Mods, by install folder. Their saves are not listed.
    web_games: BTreeSet<PathBuf>,
}

impl Config {
    /// Brings back every removed game under `folder`.
    fn unhide(&mut self, folder: &Path) {
        self.hidden.retain(|dir| !dir.starts_with(folder));
    }

    /// A blank name and note forget the label.
    fn set_label(&mut self, path: PathBuf, name: &str, note: &str, modified: u64) {
        let (name, note) = (name.trim().to_string(), note.trim().to_string());
        if name.is_empty() && note.is_empty() {
            self.labels.remove(&path);
        } else {
            self.labels.insert(path, Label { name, note, modified });
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config { folders: Vec::new(), last_save: None, backup_keep: DEFAULT_KEEP, start_mode: "classic".into(), game_dirs: HashMap::new(), labels: BTreeMap::new(), hidden: BTreeSet::new(), web_games: BTreeSet::new() }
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
    /// The folders of each game that keeps its saves in more than one.
    copies: Mutex<Vec<Vec<PathBuf>>>,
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

    /// Lists the games, remembering which folders make up each one.
    fn scan(&self, cfg: &Config) -> Vec<Game> {
        let games = emend_library::scan(&cfg.folders, &cfg.game_dirs);
        *self.copies.lock().unwrap() = games.iter().filter(|g| g.folders.len() > 1).map(|g| g.folders.clone()).collect();
        games
    }

    /// Every folder of the game whose saves are in `save_dir`.
    fn folders_of(&self, save_dir: &Path) -> Vec<PathBuf> {
        let copies = self.copies.lock().unwrap();
        let found = copies.iter().find(|folders| folders.iter().any(|f| f == save_dir));
        found.cloned().unwrap_or_else(|| vec![save_dir.to_path_buf()])
    }

    fn saves_of(&self, save_dir: &Path) -> Vec<SaveEntry> {
        emend_library::merged_saves(&self.folders_of(save_dir))
    }
}

#[derive(Serialize)]
struct LibraryOut {
    games: Vec<Game>,
    /// Games removed from the library that are still on disk.
    removed: Vec<Game>,
    folders: Vec<PathBuf>,
    backup_count: usize,
    backup_bytes: u64,
    backup_keep: usize,
    start_mode: String,
    last_save: Option<PathBuf>,
    labels: BTreeMap<PathBuf, Label>,
}

fn mtime(path: &Path) -> u64 {
    let changed = fs::metadata(path).and_then(|m| m.modified()).ok();
    changed.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn library_out(state: &AppState) -> LibraryOut {
    let cfg = state.config.lock().unwrap();
    let backups = emend_safe::list_backups(&state.backups);
    let (removed, games): (Vec<Game>, Vec<Game>) =
        state.scan(&cfg).into_iter().partition(|g| g.folders.iter().all(|f| cfg.hidden.contains(f)));
    // A label put on one copy of a save shows on whichever copy is listed.
    let mut labels = cfg.labels.clone();
    for g in games.iter().filter(|g| g.folders.len() > 1) {
        for s in &g.saves {
            if let Some(label) = g.folders.iter().find_map(|f| cfg.labels.get(&f.join(&s.file_name))) {
                labels.entry(s.path.clone()).or_insert_with(|| label.clone());
            }
        }
    }
    LibraryOut {
        games,
        removed,
        folders: cfg.folders.clone(),
        backup_count: backups.len(),
        backup_bytes: backups.iter().map(|b| b.size).sum(),
        backup_keep: cfg.backup_keep,
        start_mode: cfg.start_mode.clone(),
        last_save: cfg.last_save.clone(),
        labels,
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
        cfg.unhide(&path);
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

/// Forgets every folder the user added. Games Emend finds on its own stay, and
/// no file is touched.
#[tauri::command]
async fn clear_folders(state: State<'_, AppState>) -> CmdResult<LibraryOut> {
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.folders.clear();
        state.save_config(&cfg);
    }
    Ok(library_out(&state))
}

/// Takes games out of the library, or puts them back. No file is touched.
#[tauri::command]
async fn set_removed(state: State<'_, AppState>, save_dirs: Vec<PathBuf>, removed: bool) -> CmdResult<LibraryOut> {
    {
        let mut cfg = state.config.lock().unwrap();
        for dir in save_dirs {
            if removed {
                // A web game is only on the list because it was opened.
                cfg.web_games.remove(&dir);
                cfg.hidden.insert(dir);
            } else {
                cfg.hidden.remove(&dir);
            }
        }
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
    /// The game version the save records.
    version: Option<String>,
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
                version: recap::renpy_version(&bytes),
            }
        }
        Err(e) => Health { status: "unsupported", detail: Some(e.to_string()), engine: None, thumbnail: None, version: None },
    })
}

#[derive(Serialize)]
struct RecapOut {
    path: PathBuf,
    save_dir: PathBuf,
    slot: String,
    game: String,
    engine: String,
    thumbnail: Option<String>,
    #[serde(flatten)]
    recap: Recap,
    /// The version of the game installed now.
    installed_version: Option<String>,
    since: Option<Since>,
    /// Whether the installed RPG Maker game is the one that made the save.
    same_build: Option<bool>,
    /// A Ren'Py save whose game folder is not known yet.
    wants_game_dir: bool,
}

/// What a save says about where the player left off. Nothing is written.
#[tauri::command]
async fn recap(state: State<'_, AppState>, path: PathBuf) -> CmdResult<RecapOut> {
    let bytes = fs::read(&path).map_err(err)?;
    let doc = open(&path, &bytes).map_err(err)?;
    let game = game_of(&path, doc.as_ref()).ok_or("could not read the save folder")?;
    let save_dir = game.save_dir.clone();
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let modified = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    let mut out = RecapOut {
        slot: emend_library::slot_name(&file_name),
        game: game.name,
        engine: doc.info().engine.clone(),
        thumbnail: doc.thumbnail().as_deref().map(data_url),
        recap: Recap::default(),
        installed_version: None,
        since: None,
        same_build: None,
        wants_game_dir: false,
        save_dir,
        path,
    };
    match doc.info().format {
        "renpy-save" => {
            let script = match game_dir_for(&state, &out.save_dir) {
                Some(dir) => Some(script_for(&state, &dir, false).await?).filter(|s| !s.is_empty()),
                None => None,
            };
            out.recap = recap::renpy(&bytes, script.as_deref()).map_err(err)?;
            out.wants_game_dir = script.is_none();
            if let Some(script) = script {
                out.installed_version = script.version.clone();
                out.since = out.recap.saved.or(modified).and_then(|at| recap::since(&bytes, &script, at));
            }
        }
        "rpgmaker" => (out.recap, out.same_build) = recap::rpgmaker(&out.path, doc.tree()),
        _ => {}
    }
    out.recap.saved = out.recap.saved.or(modified);
    Ok(out)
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
    /// Names the user gave variables for the walkthrough; "" hides one.
    names: BTreeMap<String, String>,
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
/// The kind a new value at `path` must have.
fn edit_kind(doc: &dyn SaveDoc, path: &str) -> CmdResult<Kind> {
    match doc.tree().find(path) {
        Some(n) if n.is_editable() => Ok(n.kind),
        found => doc.unset_kind(path).ok_or_else(|| if found.is_some() { "this value cannot be edited" } else { "no such variable" }.into()),
    }
}

#[tauri::command]
fn check_value(state: State<'_, AppState>, session: u32, path: String, text: String) -> CmdResult<String> {
    let sessions = state.sessions.lock().unwrap();
    let s = sessions.get(&session).ok_or("this save is no longer open")?;
    let v = Value::parse_as(edit_kind(s.doc.as_ref(), &path)?, &text).map_err(err)?;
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
            let kind = edit_kind(s.doc.as_ref(), &e.path).map_err(|x| format!("{}: {x}", e.path))?;
            let value = Value::parse_as(kind, &e.text).map_err(|x| format!("{}: {x}", e.path))?;
            set.push(SetValue { path: e.path.clone(), value });
        }
        (s.path.clone(), s.fingerprint, s.game.name.clone(), set)
    };
    let target = target.unwrap_or_else(|| source.clone());
    let keep = state.config.lock().unwrap().backup_keep;
    // Emend's own edit leaves a label as current as it was.
    let labelled = state.config.lock().unwrap().labels.get(&target).is_some_and(|l| l.modified == mtime(&target));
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
    if labelled {
        let mut cfg = state.config.lock().unwrap();
        if let Some(l) = cfg.labels.get_mut(&target) {
            l.modified = mtime(&target);
        }
        state.save_config(&cfg);
    }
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

#[tauri::command]
async fn set_label(state: State<'_, AppState>, path: PathBuf, name: String, note: String) -> CmdResult<LibraryOut> {
    {
        let mut cfg = state.config.lock().unwrap();
        let modified = mtime(&path);
        if let (Some(dir), Some(file)) = (path.parent(), path.file_name()) {
            for folder in state.folders_of(dir) {
                cfg.labels.remove(&folder.join(file));
            }
        }
        cfg.set_label(path, &name, &note, modified);
        state.save_config(&cfg);
    }
    Ok(library_out(&state))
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
    // The folder asked about first, then the game's others.
    let mut folders = state.folders_of(save_dir);
    folders.sort_by_key(|f| f != save_dir);
    let chosen = {
        let cfg = state.config.lock().unwrap();
        folders.iter().find_map(|f| cfg.game_dirs.get(f).cloned())
    };
    chosen.or_else(|| folders.iter().filter(|f| f.ends_with("game/saves")).find_map(|f| Some(f.ancestors().nth(2)?.to_path_buf())))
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

/// The game's choices, worked out once and kept until `rescan`.
async fn flow_for(state: &AppState, game_dir: &Path, script: &Arc<Script>, rescan: bool) -> CmdResult<Arc<Flow>> {
    let cached = if rescan { None } else { state.flows.lock().unwrap().get(game_dir).cloned() };
    if let Some(f) = cached {
        return Ok(f);
    }
    let sc = script.clone();
    let f = Arc::new(tauri::async_runtime::spawn_blocking(move || Flow::parse(&sc.sources, &sc.trees)).await.map_err(err)?);
    state.flows.lock().unwrap().insert(game_dir.to_path_buf(), f.clone());
    Ok(f)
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
    /// A repair from Ask AI is in the game folder.
    ai_repair: bool,
}

/// Every Ren'Py save of a game as the screen lists it, and the diagnoses the
/// game-wide fixes are decided from.
fn check_saves(listed: Vec<SaveEntry>, script: &Script) -> (Vec<FixSave>, Vec<Diagnosis>) {
    let mut saves = Vec::new();
    let mut diagnoses = Vec::new();
    for s in listed.into_iter().filter(|s| s.file_name.ends_with(".save")) {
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
        let (_, diagnoses) = check_saves(state.saves_of(&save_dir), &script);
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
            ai_repair: false,
        });
    };
    let script = script_for(&state, &game_dir, rescan).await?;
    let (mut saves, diagnoses) = check_saves(state.saves_of(&save_dir), &script);
    let rescue = assess(&game_dir, &save_dir, &script, &diagnoses);
    if !rescue.matches {
        // Compared with another game's script, a finding means nothing.
        saves.iter_mut().for_each(|s| s.findings.clear());
    }
    let folders = state.folders_of(&save_dir);
    let chosen = {
        let cfg = state.config.lock().unwrap();
        folders.iter().any(|f| cfg.game_dirs.contains_key(f))
    };
    Ok(FixScan {
        chosen,
        rescue: Some(rescue),
        ai_repair: renpy_repair::installed(&game_dir),
        game_dir: Some(game_dir),
        game_version: script.version.clone(),
        files: script.files,
        compiled: script.compiled,
        unreadable: script.unreadable,
        saves,
    })
}

fn ai_path(state: &AppState) -> PathBuf {
    state.config_path.with_file_name("ai.json")
}

#[tauri::command]
fn ai_settings(state: State<'_, AppState>) -> ai::SettingsView {
    ai::Settings::load(&ai_path(&state)).view()
}

#[tauri::command]
fn ai_enable(state: State<'_, AppState>, on: bool) -> CmdResult<ai::SettingsView> {
    let mut settings = ai::Settings::load(&ai_path(&state));
    settings.enabled = on;
    settings.save(&ai_path(&state))?;
    Ok(settings.view())
}

#[tauri::command]
fn ai_account(state: State<'_, AppState>, provider: String, key: Option<String>, model: Option<String>) -> CmdResult<ai::SettingsView> {
    let mut settings = ai::Settings::load(&ai_path(&state));
    settings.set_account(&provider, key, model)?;
    settings.save(&ai_path(&state))?;
    Ok(settings.view())
}

/// The last error the game wrote down, with this PC's folders left out.
fn last_error(game_dir: &Path) -> String {
    let report = fs::read_to_string(game_dir.join("traceback.txt")).unwrap_or_default();
    let mut text = renpy_repair::error_part(report.trim_start_matches('\u{feff}'));
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    for (folder, name) in [(game_dir.to_string_lossy().into_owned(), "<game>"), (home, "<user>")] {
        if !folder.is_empty() {
            text = text.replace(&folder, name).replace(&folder.replace('\\', "/"), name);
        }
    }
    text
}

fn newest_save(saves: Vec<SaveEntry>) -> CmdResult<Box<dyn SaveDoc>> {
    let newest = saves
        .into_iter()
        .filter(|s| s.file_name.ends_with(".save"))
        .max_by_key(|s| s.modified)
        .ok_or("there is no save to read")?;
    open(&newest.path, &fs::read(&newest.path).map_err(err)?).map_err(err)
}

#[derive(Serialize)]
struct AiDraft {
    error: String,
    /// Exactly what Send would send, beside the fixed instructions.
    request: String,
    instructions: &'static str,
}

/// Puts together what would be sent for an error. Nothing leaves the PC here.
#[tauri::command]
async fn ai_prepare(state: State<'_, AppState>, save_dir: PathBuf, error: Option<String>) -> CmdResult<AiDraft> {
    let game_dir = game_dir_for(&state, &save_dir).ok_or("the game folder is not known")?;
    let error = error.unwrap_or_else(|| last_error(&game_dir));
    let mut request = String::new();
    if !error.trim().is_empty() {
        let script = script_for(&state, &game_dir, false).await?;
        let doc = newest_save(state.saves_of(&save_dir))?;
        request = renpy_repair::context(&error, doc.tree(), &script.sources);
    }
    Ok(AiDraft { error, request, instructions: renpy_repair::INSTRUCTIONS })
}

#[derive(Serialize)]
struct AiStep {
    step: renpy_repair::Step,
    text: String,
}

#[derive(Serialize)]
struct AiAnswer {
    provider: &'static str,
    explanation: String,
    steps: Vec<AiStep>,
}

#[tauri::command]
async fn ai_ask(state: State<'_, AppState>, save_dir: PathBuf, request: String) -> CmdResult<AiAnswer> {
    let settings = ai::Settings::load(&ai_path(&state));
    let (provider, advice) = tauri::async_runtime::spawn_blocking(move || settings.ask(&request)).await.map_err(err)??;
    renpy_repair::check_names(&advice.steps, newest_save(state.saves_of(&save_dir))?.tree()).map_err(err)?;
    let steps = advice.steps.into_iter().map(|step| AiStep { text: step.describe(), step }).collect();
    Ok(AiAnswer { provider, explanation: advice.explanation, steps })
}

/// Adds an approved repair to the game folder. The saves are not touched.
#[tauri::command]
fn ai_apply(state: State<'_, AppState>, save_dir: PathBuf, steps: Vec<renpy_repair::Step>) -> CmdResult<()> {
    let game_dir = game_dir_for(&state, &save_dir).ok_or("the game folder is not known")?;
    renpy_repair::install(&game_dir, &steps).map_err(err)
}

#[tauri::command]
fn ai_remove(state: State<'_, AppState>, save_dir: PathBuf) -> CmdResult<()> {
    let game_dir = game_dir_for(&state, &save_dir).ok_or("the game folder is not known")?;
    renpy_repair::remove(&game_dir).map_err(err)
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

/// A save's variables by the name a script uses, with their tree paths.
type SaveValues = HashMap<String, (String, Val)>;

fn save_values(doc: &dyn SaveDoc) -> SaveValues {
    let mut values = HashMap::new();
    for n in doc.tree().variables() {
        let val = match &n.value {
            Some(emend_tree::Value::Bool(b)) => Val::Bool(*b),
            Some(emend_tree::Value::Int(i)) => Val::Num(*i as f64),
            Some(emend_tree::Value::Float(f)) => Val::Num(*f),
            Some(emend_tree::Value::Str(t)) => Val::Str(t.clone()),
            _ => continue,
        };
        let name = n.path.strip_prefix("store/").unwrap_or(&n.path).replace('/', ".");
        values.insert(name, (n.path.clone(), val));
    }
    values
}

/// A part of a condition, checked against the open save.
fn atom_out(a: &Atom, values: &SaveValues) -> TraceAtom {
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
}

/// Follows the choices in the game's script toward one of its endings and
/// says what the open save is short of. Nothing is written.
#[tauri::command]
async fn trace(state: State<'_, AppState>, session: u32, goal: Option<usize>, rescan: bool) -> CmdResult<TraceOut> {
    let (path, log, values) = {
        let sessions = state.sessions.lock().unwrap();
        let s = sessions.get(&session).ok_or("this save is no longer open")?;
        (s.path.clone(), s.doc.payload(), save_values(s.doc.as_ref()))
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
    let flow = flow_for(&state, &game_dir, &script, rescan).await?;

    let check = |a: &Atom| atom_out(a, &values);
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

#[derive(Serialize)]
struct WebGameOut {
    dir: PathBuf,
    name: String,
    /// The engine of a folder Emend has no walkthrough for, or "" for a web game.
    engine: String,
    /// The game's code has choices that can be explained before picking one.
    notes: bool,
    installed: bool,
}

fn web_game_out(dir: &Path) -> Option<WebGameOut> {
    if let Some(game) = web_walk::detect(dir) {
        let (name, notes, installed) = (game.name, game.notes, game.installed);
        return Some(WebGameOut { dir: dir.to_path_buf(), name, engine: String::new(), notes, installed });
    }
    let engine = web_walk::engine_of(dir)?.to_string();
    let name = dir.file_name()?.to_string_lossy().into_owned();
    Some(WebGameOut { dir: dir.to_path_buf(), name, engine, notes: false, installed: false })
}

/// What a folder picked in Mods holds. `None` leaves it to the Ren'Py reader.
/// A web game is remembered, so the mod can be taken out again later.
#[tauri::command]
async fn web_game(state: State<'_, AppState>, dir: PathBuf) -> CmdResult<Option<WebGameOut>> {
    if dir.join("renpy").is_dir() || dir.file_name().is_some_and(|n| n == "game") {
        return Ok(None);
    }
    let out = tauri::async_runtime::spawn_blocking(move || web_game_out(&dir)).await.map_err(err)?;
    if let Some(game) = out.as_ref().filter(|g| g.engine.is_empty()) {
        let mut cfg = state.config.lock().unwrap();
        cfg.web_games.insert(game.dir.clone());
        state.save_config(&cfg);
    }
    Ok(out)
}

#[tauri::command]
async fn web_games(state: State<'_, AppState>) -> CmdResult<Vec<WebGameOut>> {
    let dirs = state.config.lock().unwrap().web_games.clone();
    tauri::async_runtime::spawn_blocking(move || dirs.iter().filter_map(|d| web_game_out(d)).collect()).await.map_err(err)
}

/// Adds or removes the walkthrough in a web game.
#[tauri::command]
async fn web_walkthrough_set(dir: PathBuf, on: bool) -> CmdResult<()> {
    let change = move || if on { web_walk::install(&dir) } else { web_walk::remove(&dir) };
    tauri::async_runtime::spawn_blocking(change).await.map_err(err)?.map_err(err)
}

/// Takes a web game off the list. Its folder is left as it is.
#[tauri::command]
async fn web_forget(state: State<'_, AppState>, dir: PathBuf) -> CmdResult<()> {
    let mut cfg = state.config.lock().unwrap();
    cfg.web_games.remove(&dir);
    state.save_config(&cfg);
    Ok(())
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
    let (_, diagnoses) = check_saves(state.saves_of(&save_dir), &script);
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

#[derive(Serialize)]
struct WalkName {
    var: String,
    /// What the hint says.
    name: String,
    /// What it would say without the user's correction.
    auto: String,
    /// Choices that change this variable.
    uses: usize,
}

#[derive(Serialize)]
struct Walkthrough {
    game_dir: Option<PathBuf>,
    installed: bool,
    /// Choices that get a hint.
    choices: usize,
    names: Vec<WalkName>,
}

/// The variables the hints can mention, in the order a player would look them up.
fn walk_names(flow: &Flow, script: &Script, profile: &Profile) -> (usize, Vec<WalkName>) {
    let choices = flow.choice_effects();
    let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
    for effects in &choices {
        let vars: BTreeSet<&str> = effects.iter().map(|e| e.var.as_str()).collect();
        for v in vars {
            *uses.entry(v).or_default() += 1;
        }
    }
    let mut names: Vec<WalkName> = uses
        .into_iter()
        .map(|(var, uses)| {
            let auto = emend_classify::readable_name(var, &script.characters, &profile.rules);
            let name = profile.names.get(var).cloned().unwrap_or_else(|| auto.clone());
            WalkName { var: var.to_string(), name, auto, uses }
        })
        .collect();
    names.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.var.cmp(&b.var)));
    (choices.len(), names)
}

/// Every name the mod is given: one for each variable the story changes, for
/// its menu, with the user's corrections over them.
fn mod_names(flow: &Flow, script: &Script, profile: &Profile) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = flow
        .changed()
        .into_iter()
        .map(|var| (var.to_string(), emend_classify::readable_name(var, &script.characters, &profile.rules)))
        .collect();
    out.extend(profile.names.clone());
    out
}

/// Writes the mod with the names as they stand.
async fn install_walkthrough(state: &AppState, game_dir: &Path, game: &str) -> CmdResult<()> {
    let script = script_for(state, game_dir, false).await?;
    let flow = flow_for(state, game_dir, &script, false).await?;
    renpy_walk::install(game_dir, &mod_names(&flow, &script, &state.load_profile(game))).map_err(err)
}

async fn read_walkthrough(state: &AppState, game_dir: &Path, game: &str, rescan: bool) -> CmdResult<Walkthrough> {
    let script = script_for(state, game_dir, rescan).await?;
    let flow = flow_for(state, game_dir, &script, rescan).await?;
    let profile = state.load_profile(game);
    let (choices, names) = walk_names(&flow, &script, &profile);
    let installed = renpy_walk::installed(game_dir);
    Ok(Walkthrough { game_dir: Some(game_dir.to_path_buf()), installed, choices, names })
}

#[tauri::command]
async fn walkthrough(state: State<'_, AppState>, save_dir: PathBuf, game: String, rescan: bool) -> CmdResult<Walkthrough> {
    let Some(game_dir) = game_dir_for(&state, &save_dir) else {
        return Ok(Walkthrough { game_dir: None, installed: false, choices: 0, names: Vec::new() });
    };
    read_walkthrough(&state, &game_dir, &game, rescan).await
}

/// Adds or removes the walkthrough mod in the game folder.
#[tauri::command]
async fn walkthrough_set(state: State<'_, AppState>, save_dir: PathBuf, game: String, on: bool) -> CmdResult<()> {
    let game_dir = game_dir_for(&state, &save_dir).ok_or("the game folder is not known")?;
    if !on {
        return renpy_walk::remove(&game_dir).map_err(err);
    }
    let script = script_for(&state, &game_dir, true).await?;
    if script.is_empty() {
        return Err("Emend could not read a game script in that folder".into());
    }
    install_walkthrough(&state, &game_dir, &game).await
}

/// Keeps the user's name for a variable, or drops it with `None`, and rewrites
/// the mod if it is in the game.
#[tauri::command]
async fn walkthrough_name(state: State<'_, AppState>, save_dir: PathBuf, game: String, var: String, name: Option<String>) -> CmdResult<()> {
    if game.trim().is_empty() {
        return Err("the profile has no game".into());
    }
    let mut profile = state.load_profile(&game);
    match name {
        Some(n) => profile.names.insert(var, n.trim().to_string()),
        None => profile.names.remove(&var),
    };
    state.store_profile(&profile)?;
    if let Some(game_dir) = game_dir_for(&state, &save_dir).filter(|d| renpy_walk::installed(d)) {
        install_walkthrough(&state, &game_dir, &game).await?;
    }
    Ok(())
}

#[derive(Serialize)]
struct GalleryLock {
    /// The gallery screen, or "" for a `Gallery` condition.
    screen: String,
    cond: String,
    atoms: Vec<TraceAtom>,
}

#[derive(Default, Serialize)]
struct GalleryOut {
    game_dir: Option<PathBuf>,
    installed: bool,
    /// The game has no gallery, so the script builds one from its scenes.
    custom: bool,
    galleries: usize,
    music_rooms: usize,
    replays: usize,
    screens: Vec<String>,
    locks: Vec<GalleryLock>,
    records: Vec<GalleryRecords>,
    /// The game's persistent data, which some locks read.
    persistent: Option<PathBuf>,
}

/// One of the game's own kinds of unlockable, such as its scenes.
#[derive(Serialize)]
struct GalleryRecords {
    class: String,
    total: usize,
    /// Those not unlocked yet; `None` when the persistent data does not say.
    locked: Option<Vec<String>>,
}

/// What each persistent field that lists unlocked things holds, by lowercase
/// field name. A list holds strings; a set is saved with its members as keys.
fn unlock_lists<'a>(values: impl Iterator<Item = (&'a str, Option<&'a emend_tree::Value>)>) -> Vec<(String, BTreeSet<String>)> {
    let mut lists: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (path, value) in values {
        let Some((field, rest)) = path.strip_prefix("persistent/").map(|p| p.split_once('/').unwrap_or((p, ""))) else {
            continue;
        };
        if !field.to_lowercase().contains("unlock") {
            continue;
        }
        let list = lists.entry(field.to_lowercase()).or_default();
        match value {
            Some(emend_tree::Value::Str(s)) => {
                list.insert(s.clone());
            }
            Some(emend_tree::Value::Bool(true)) if rest.contains("__state__/") => {
                list.extend(rest.rsplit('/').next().map(str::to_string));
            }
            _ => {}
        }
    }
    lists.into_iter().collect()
}

fn persistent_unlocks(path: &Path) -> Vec<(String, BTreeSet<String>)> {
    let Some(doc) = fs::read(path).ok().and_then(|b| emend_formats::open(path, &b).ok()) else { return Vec::new() };
    let nodes = doc.tree().variables();
    unlock_lists(nodes.iter().map(|n| (n.path.as_str(), n.value.as_ref())))
}

fn gallery_records(g: &renpy_gallery::Galleries, persistent: Option<&Path>) -> Vec<GalleryRecords> {
    let lists = persistent.map(persistent_unlocks).unwrap_or_default();
    g.record_keys()
        .into_iter()
        .map(|(class, keys)| {
            // The list for a class is named after it, or holds some of its keys.
            let name = class.to_lowercase();
            let mine: Vec<_> =
                lists.iter().filter(|(f, l)| f.contains(&name) || keys.iter().any(|k| l.contains(k))).collect();
            let locked = (!mine.is_empty())
                .then(|| keys.iter().filter(|k| !mine.iter().any(|(_, l)| l.contains(*k))).cloned().collect());
            GalleryRecords { class: class.to_string(), total: keys.len(), locked }
        })
        .collect()
}

/// What the game locks in its galleries, checked against the open save or
/// persistent file when it belongs to `save_dir`. Nothing is written.
#[tauri::command]
async fn gallery(state: State<'_, AppState>, save_dir: PathBuf, session: Option<u32>, rescan: bool) -> CmdResult<GalleryOut> {
    let Some(game_dir) = game_dir_for(&state, &save_dir) else { return Ok(GalleryOut::default()) };
    let script = script_for(&state, &game_dir, rescan).await?;
    let folders = state.folders_of(&save_dir);
    // The open document's values, and whether it is the persistent file.
    let open = session.and_then(|id| {
        let sessions = state.sessions.lock().unwrap();
        let s = sessions.get(&id).filter(|s| folders.iter().any(|f| s.path.parent() == Some(f)))?;
        Some((s.doc.info().format == "renpy-persistent", save_values(s.doc.as_ref())))
    });
    let (persistent_open, values) = open.map_or((None, SaveValues::new()), |(p, v)| (Some(p), v));
    // A save holds no persistent data, and the persistent file no save variables.
    let check = |a: &Atom| {
        let mut out = atom_out(a, &values);
        let held = a.var().is_some_and(|v| persistent_open == Some(v.starts_with("persistent.")));
        if !held {
            out.state = "unknown";
            out.to = None;
        }
        out
    };
    let g = &script.galleries;
    let locks = g
        .locks(&script.defaults)
        .into_iter()
        .map(|(screen, cond)| GalleryLock {
            screen: screen.to_string(),
            cond: cond.to_string(),
            atoms: parse_lock(cond).iter().map(check).collect(),
        })
        .collect();
    let persistent = state.saves_of(&save_dir).into_iter().find(|s| s.file_name == "persistent").map(|s| s.path);
    Ok(GalleryOut {
        records: gallery_records(g, persistent.as_deref()),
        installed: renpy_gallery::installed(&game_dir),
        custom: g.is_empty(),
        game_dir: Some(game_dir),
        galleries: g.galleries,
        music_rooms: g.music_rooms,
        replays: g.replays,
        screens: g.screens.iter().cloned().collect(),
        locks,
        persistent,
    })
}

/// Adds or removes the gallery mod in the game folder.
#[tauri::command]
async fn gallery_set(state: State<'_, AppState>, save_dir: PathBuf, on: bool) -> CmdResult<()> {
    let game_dir = game_dir_for(&state, &save_dir).ok_or("the game folder is not known")?;
    if !on {
        return renpy_gallery::remove(&game_dir).map_err(err);
    }
    let script = script_for(&state, &game_dir, false).await?;
    renpy_gallery::install(&game_dir, &script.galleries).map_err(err)
}

#[derive(Serialize)]
struct RoomNeed {
    name: String,
    /// "met", "short" or "unknown" (no save of this game is open).
    state: &'static str,
    have: Option<String>,
    path: Option<String>,
    to: String,
    /// Stands in for a switch or variable the save does not hold yet.
    variable: Option<VarOut>,
}

#[derive(Serialize)]
struct RoomEntry {
    map: String,
    event: String,
    needs: Vec<RoomNeed>,
}

#[derive(Default, Serialize)]
struct RoomsOut {
    /// The game's data folder was found and read.
    readable: bool,
    maps: Vec<String>,
    entries: Vec<RoomEntry>,
}

fn room_need(doc: Option<&dyn SaveDoc>, need: rpgmaker_gallery::Need) -> RoomNeed {
    let (table, to) = match need.table {
        Table::Switches => ("switches", "true".to_string()),
        Table::Variables => ("variables", need.at_least.to_string()),
    };
    let mut out = RoomNeed { name: need.name, state: "unknown", have: None, path: None, to, variable: None };
    let Some(doc) = doc else { return out };
    // MV wraps its arrays in `@a`, MZ does not.
    let arrays = [format!("{table}/_data/@a"), format!("{table}/_data")];
    let Some(array) = arrays.into_iter().find(|a| doc.tree().find(a).is_some_and(|n| n.kind == Kind::List)) else {
        return out;
    };
    let path = format!("{array}/{}", need.id);
    if let Some(kind) = doc.unset_kind(&path) {
        out.state = "short";
        out.variable = Some(VarOut {
            path: path.clone(),
            name: need.id.to_string(),
            key: out.name.clone(),
            label: Some(out.name.clone()),
            kind,
            text: "unset".into(),
            editable: true,
            meta: None,
            origin: None,
            lens: Lens::Unsorted,
            confidence: 0,
            leaning: Lens::Unsorted,
            group: None,
            reasons: Vec::new(),
        });
    } else if let Some(value) = doc.tree().find(&path).and_then(|n| n.value.as_ref()) {
        let met = match value {
            Value::Bool(b) => Some(*b),
            Value::Int(i) => Some(*i >= need.at_least),
            Value::Float(f) => Some(*f >= need.at_least as f64),
            Value::Str(_) => None,
        };
        out.state = met.map_or("unknown", |met| if met { "met" } else { "short" });
        out.have = Some(value.text());
    } else {
        return out;
    }
    out.path = Some(path);
    out
}

/// What the recollection room of an RPG Maker game waits for, checked against
/// the open save when it is one of `save_dir`. Nothing is written.
#[tauri::command]
async fn recollection(state: State<'_, AppState>, save_dir: PathBuf, session: Option<u32>) -> CmdResult<RoomsOut> {
    let Some(data) = rpgmaker_gallery::data_dir(&save_dir) else { return Ok(RoomsOut::default()) };
    let rooms = tauri::async_runtime::spawn_blocking(move || rpgmaker_gallery::read(&data)).await.map_err(err)?;
    let Some(rooms) = rooms else { return Ok(RoomsOut::default()) };
    let sessions = state.sessions.lock().unwrap();
    let doc = session.and_then(|id| sessions.get(&id)).filter(|s| s.path.parent() == Some(&save_dir)).map(|s| s.doc.as_ref());
    let entries = rooms
        .entries
        .into_iter()
        .map(|e| RoomEntry { map: e.map, event: e.event, needs: e.needs.into_iter().map(|n| room_need(doc.map(|d| d as _), n)).collect() })
        .collect();
    Ok(RoomsOut { readable: true, maps: rooms.maps, entries })
}

/// A game folder as it was before a mod went in.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    root: PathBuf,
    taken: u64,
    files: folder::Files,
}

#[derive(Serialize)]
struct ModFiles {
    /// When the snapshot was taken, if there is one.
    snapshot: Option<u64>,
    removals: Vec<Removal>,
    holding: Option<PathBuf>,
}

fn snapshot_path(state: &AppState, root: &Path) -> PathBuf {
    let name = format!("{:016x}.json", fingerprint(root.to_string_lossy().to_lowercase().as_bytes()));
    state.config_path.with_file_name("snapshots").join(name)
}

fn load_snapshot(state: &AppState, root: &Path) -> Option<Snapshot> {
    serde_json::from_slice(&fs::read(snapshot_path(state, root)).ok()?).ok()
}

fn mod_files_out(state: &AppState, root: &Path) -> ModFiles {
    let removals = folder::removals(root);
    let holding = folder::holding_dir(root).ok().filter(|d| d.is_dir());
    ModFiles { snapshot: load_snapshot(state, root).map(|s| s.taken), removals, holding }
}

/// Folder work can take minutes on a big game.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> std::io::Result<T> + Send + 'static) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(err)?.map_err(err)
}

/// Before files move: the game must be closed, and what was read from it forgotten.
fn about_to_change(state: &AppState, root: &Path) -> CmdResult<()> {
    if let Some(name) = emend_safe::running_game(Some(root), None) {
        return Err(format!("{name} is running; close the game first"));
    }
    state.scripts.lock().unwrap().remove(root);
    state.flows.lock().unwrap().remove(root);
    Ok(())
}

/// The install folder behind a save folder, when Emend can tell.
#[tauri::command]
async fn game_folder(state: State<'_, AppState>, save_dir: PathBuf) -> CmdResult<Option<PathBuf>> {
    Ok(game_dir_for(&state, &save_dir))
}

/// What a Unity game folder holds in the way of mod loaders; `None` for others.
#[tauri::command]
async fn unity(root: PathBuf) -> CmdResult<Option<Unity>> {
    tauri::async_runtime::spawn_blocking(move || emend_library::unity::detect(&root)).await.map_err(err)
}

#[tauri::command]
async fn mod_files(state: State<'_, AppState>, root: PathBuf) -> CmdResult<ModFiles> {
    if !root.is_dir() {
        return Err("that folder is not there".into());
    }
    Ok(mod_files_out(&state, &root))
}

/// Records every file of the game, to compare with after a mod goes in.
#[tauri::command]
async fn mod_snapshot(state: State<'_, AppState>, root: PathBuf) -> CmdResult<ModFiles> {
    folder::holding_dir(&root).map_err(err)?;
    let dir = root.clone();
    let files = blocking(move || folder::snapshot(&dir)).await?;
    let taken = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let path = snapshot_path(&state, &root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(err)?;
    }
    let text = serde_json::to_vec(&Snapshot { root: root.clone(), taken, files }).map_err(err)?;
    emend_safe::atomic_write(&path, &text).map_err(err)?;
    Ok(mod_files_out(&state, &root))
}

/// What differs from the clean copy, or from the snapshot when none is given.
#[tauri::command]
async fn mod_compare(state: State<'_, AppState>, root: PathBuf, clean: Option<PathBuf>) -> CmdResult<Changes> {
    match clean {
        Some(clean) => {
            if !clean.is_dir() || clean.starts_with(&root) || root.starts_with(&clean) {
                return Err("pick a clean copy that is a separate folder".into());
            }
            blocking(move || folder::compare(&root, &Baseline::Copy(&clean))).await
        }
        None => {
            let snapshot = load_snapshot(&state, &root).ok_or("there is no snapshot of this game")?;
            blocking(move || folder::compare(&root, &Baseline::Snapshot(&snapshot.files))).await
        }
    }
}

/// Files that look added by a mod, for a game with no clean copy to compare with.
#[tauri::command]
async fn mod_suspects(root: PathBuf) -> CmdResult<Vec<Suspect>> {
    if !root.is_dir() {
        return Err("that folder is not there".into());
    }
    blocking(move || suspects::suspects(&root)).await
}

/// Moves added files beside the game, and brings changed ones back from the
/// clean copy. Both can be undone.
#[tauri::command]
async fn mod_take_out(
    state: State<'_, AppState>,
    root: PathBuf,
    out: Vec<String>,
    clean: Option<PathBuf>,
    restore: Vec<String>,
) -> CmdResult<ModFiles> {
    about_to_change(&state, &root)?;
    let dir = root.clone();
    blocking(move || folder::take_out(&dir, &out, clean.as_deref(), &restore)).await?;
    Ok(mod_files_out(&state, &root))
}

#[tauri::command]
async fn mod_put_back(state: State<'_, AppState>, root: PathBuf, id: String) -> CmdResult<ModFiles> {
    about_to_change(&state, &root)?;
    let dir = root.clone();
    blocking(move || folder::put_back(&dir, &id)).await?;
    Ok(mod_files_out(&state, &root))
}

/// Forgets the folder picked for these saves.
#[tauri::command]
fn reset_game_dir(state: State<'_, AppState>, save_dir: PathBuf) {
    let folders = state.folders_of(&save_dir);
    let mut cfg = state.config.lock().unwrap();
    cfg.game_dirs.retain(|dir, _| !folders.contains(dir));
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
    cfg.hidden.remove(shared.as_ref().unwrap_or(&own));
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
    state
        .scan(&cfg)
        .into_iter()
        .find(|g| g.folders.contains(&save_dir))
        .map(|g| g.save_dir)
        .ok_or_else(|| "that game's saves could not be listed".into())
}

/// A slot name next to `file` that no save uses yet, in any of the game's
/// folders, on the first page with room, so the game's load screen shows it.
fn free_slot(file: &Path, folders: &[PathBuf]) -> Option<PathBuf> {
    let dir = file.parent()?;
    let name = file.file_name()?.to_string_lossy().into_owned();
    let suffix = name.rfind("-LT").map_or(".save", |i| &name[i..]);
    (1..=99)
        .flat_map(|page| (1..=6).map(move |slot| (page, slot)))
        .map(|(page, slot)| format!("{page}-{slot}{suffix}"))
        .find(|name| !dir.join(name).exists() && !folders.iter().any(|f| f.join(name).exists()))
        .map(|name| dir.join(name))
}

#[derive(Serialize)]
struct FixWritten {
    path: PathBuf,
    slot: String,
}

/// Writes a repaired copy of a Ren'Py save into a free slot. The original is
/// never touched, and the copy is read back before it is reported.
#[tauri::command]
async fn fix_write(state: State<'_, AppState>, path: PathBuf, renames: Vec<(String, String)>) -> CmdResult<FixWritten> {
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
    let folders = path.parent().map(|dir| state.folders_of(dir)).unwrap_or_default();
    let target = free_slot(&path, &folders).ok_or("no free save slot left in this folder")?;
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
    sessions.get(&session).map(|s| state.saves_of(&s.game.save_dir)).unwrap_or_default()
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
                copies: Mutex::default(),
                flows: Mutex::new(HashMap::new()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library,
            add_folder,
            remove_folder,
            set_removed,
            clear_folders,
            save_health,
            recap,
            open_save,
            close_save,
            check_value,
            game_running,
            write_save,
            backups,
            restore_backup,
            set_backup_keep,
            set_label,
            game_folder,
            unity,
            mod_files,
            mod_snapshot,
            mod_compare,
            mod_suspects,
            mod_take_out,
            mod_put_back,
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
            ai_settings,
            ai_enable,
            ai_account,
            ai_prepare,
            ai_ask,
            ai_apply,
            ai_remove,
            trace,
            walkthrough,
            walkthrough_set,
            walkthrough_name,
            web_game,
            web_games,
            web_walkthrough_set,
            web_forget,
            gallery,
            gallery_set,
            recollection,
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
    fn labels_are_trimmed_kept_and_forgotten_when_blank() {
        let mut cfg = Config::default();
        cfg.set_label("a.save".into(), "  Before the fight ", "", 7);
        let again: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(again.labels[Path::new("a.save")], Label { name: "Before the fight".into(), note: String::new(), modified: 7 });
        cfg.set_label("a.save".into(), " ", "", 8);
        assert!(cfg.labels.is_empty());
        // A config written before labels existed still loads.
        assert!(serde_json::from_str::<Config>("{}").unwrap().labels.is_empty());
    }

    #[test]
    fn unlock_lists_read_both_lists_and_saved_sets() {
        use emend_tree::Value::{Bool, Str};
        let rows = [
            ("persistent/rec_all_unlocked/__state__/0/beach", Some(Bool(true))),
            ("persistent/rec_all_unlocked/__state__/0/pool", Some(Bool(false))),
            ("persistent/_changed/rec_all_unlocked", None),
            ("persistent/music_unlocked/0", Some(Str("theme".into()))),
            ("persistent/gold", Some(Bool(true))),
        ];
        let lists = unlock_lists(rows.iter().map(|(p, v)| (*p, v.as_ref())));
        let lists: Vec<_> = lists.iter().map(|(f, l)| (f.as_str(), l.iter().map(String::as_str).collect::<Vec<_>>())).collect();
        assert_eq!(lists, [("music_unlocked", vec!["theme"]), ("rec_all_unlocked", vec!["beach"])]);
    }

    #[test]
    fn corrected_names_win_and_are_kept() {
        let game = "label start:\n    menu:\n        \"a\":\n            $ gold += 1\n".to_string();
        let flow = Flow::parse(&[game], &[]);
        let mut profile = Profile::default();
        profile.names.insert("gold".into(), "Coins".into());
        profile.names.insert("gone".into(), "Old".into());
        let (choices, names) = walk_names(&flow, &Script::default(), &profile);
        assert_eq!((choices, names[0].name.as_str(), names[0].auto.as_str()), (1, "Coins", "Gold"));
        let given = mod_names(&flow, &Script::default(), &profile);
        assert_eq!((given["gold"].as_str(), given["gone"].as_str()), ("Coins", "Old"));
    }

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
        let next = free_slot(&dir.join("auto-3-LT1.save"), &[]).unwrap();
        assert_eq!(next.file_name().unwrap(), "1-3-LT1.save");
        // A slot the game's other folder uses is taken too.
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("1-3-LT1.save"), b"x").unwrap();
        let next = free_slot(&dir.join("auto-3-LT1.save"), std::slice::from_ref(&other)).unwrap();
        assert_eq!(next, dir.join("1-4-LT1.save"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn var_names_show_the_named_parent() {
        assert_eq!(var_name("store/seen_rooms/__args__/0/1"), "seen_rooms[1]");
        assert_eq!(var_name("store/gold"), "gold");
    }
}
