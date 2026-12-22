import { invoke } from "@tauri-apps/api/core";

export type Kind = "Bool" | "Int" | "Float" | "Str" | "List" | "Map" | "Object" | "Opaque";
export type Lens = "Money" | "Hearts" | "RouteFlag" | "Progress" | "Stats" | "Items" | "Noise" | "Unsorted";
export type Layer = "Profile" | "GameNames" | "NameTokens" | "ValueShape" | "Grouping";

export interface SaveEntry { path: string; file_name: string; slot: string; modified: number; size: number }
export interface Game { name: string; engine: string; save_dir: string; folders: string[]; game_dir: string | null; saves: SaveEntry[]; last_played: number }
/** `engine` is "" for a web game, else the engine Emend cannot add to. */
export interface WebGame { dir: string; name: string; engine: string; notes: boolean; installed: boolean }
export interface Label { name: string; note: string; modified: number }
export interface LibraryOut { labels: Record<string, Label>; games: Game[]; removed: Game[]; folders: string[]; backup_count: number; backup_bytes: number; backup_keep: number; start_mode: ViewMode; last_save: string | null }
export interface Health { status: "healthy" | "readonly" | "unsupported"; detail: string | null; engine: string | null; thumbnail: string | null; version: string | null }
export interface Recap {
  path: string; save_dir: string; slot: string; game: string; engine: string; thumbnail: string | null;
  saved: number | null; game_version: string | null; engine_version: string | null; playtime: number | null;
  name: string | null; place: string | null; lines: { who: string | null; what: string }[];
  installed_version: string | null; since: { lines: number; places: [string, number][] } | null;
  same_build: boolean | null; wants_game_dir: boolean;
}
export interface Reason { layer: Layer; lens: Lens; text: string }
export interface Origin { file: string; start: number; end: number }
export interface Variable {
  path: string; name: string; key: string; label: string | null; kind: Kind; text: string; editable: boolean;
  meta: string | null; origin: Origin | null; lens: Lens; confidence: number; leaning: Lens;
  group: string | null; reasons: Reason[];
}
export interface DowseRow {
  path: string; name: string; key: string; label: string | null; kind: Kind;
  before: string | null; after: string | null; lens: Lens; confidence: number;
}
export interface DowseOut { rows: DowseRow[]; total: number }
export interface Rule { pattern: string; lens: Lens; on: boolean }
export interface Profile { game: string; rules: Rule[]; skipped: string[]; names: Record<string, string> }
export interface ProfileOut { profile: Profile; file: string }
export type Finding =
  | { kind: "class_missing"; class: string; objects: number; candidates: { name: string; score: number }[]; suggested: string | null }
  | { kind: "resume_missing"; steps_back: number | null; gone: boolean }
  | { kind: "new_variables"; names: string[] }
  | { kind: "leftovers"; names: string[] };
export type LoadFix = "old_names" | "recovery" | "loose_scripts";
export type LoadIssue =
  | { kind: "missing_names"; names: string[]; unsupported: string[] }
  | { kind: "newer_saves"; saves: number; save_version: string }
  | { kind: "loose_scripts"; files: string[]; freed: number }
  | { kind: "resume_lost"; saves: number; handler: boolean; added: string | null };
export interface Rescue {
  matches: boolean;
  last_error: { message: string; report: string; recognised: boolean; during_load: boolean } | null;
  issues: LoadIssue[];
  applied: LoadFix[];
  outdated: boolean;
}
export interface FixSave { path: string; file_name: string; slot: string; version: string | null; findings: Finding[]; error: string | null }
export interface FixScan {
  game_dir: string | null; game_version: string | null; files: number; compiled: number; unreadable: number; saves: FixSave[]; rescue: Rescue | null; chosen: boolean;
  ai_repair: boolean;
}
export type AiProvider = "groq" | "openrouter";
export interface AiAccount { has_key: boolean; model: string; default_model: string }
export interface AiSettings { enabled: boolean; groq: AiAccount; openrouter: AiAccount }
export interface AiDraft { error: string; request: string; instructions: string }
export type AiStep = { op: "set"; target: string; value: unknown } | { op: "extend"; target: string; items: string[] };
export interface AiAnswer { provider: string; explanation: string; steps: { step: AiStep; text: string }[] }
export type Effect = { var: string } & ({ op: "add"; by: number } | { op: "set"; to: number | boolean | string });
export interface TraceChoice { text: string; cond: string | null; effects: Effect[]; score: number; best: boolean }
export interface TraceGoal { id: number; title: string; target: string; cond: string; ending: boolean }
export interface TraceAtom {
  text: string; var: string | null; state: "met" | "short" | "unset" | "unknown";
  have: string | null; path: string | null; to: string | null;
}
export interface TraceOut {
  game_dir: string | null; files: number; custom_menus: number; goals: TraceGoal[]; goal: number | null;
  atoms: TraceAtom[]; position: string | null;
  groups: { label: string; menus: { choices: TraceChoice[] }[] }[];
  gains: { var: string; now: number | null; need: number | null; best: number }[];
  random: number;
}
export interface WalkName { var: string; name: string; auto: string; uses: number }
export interface Walkthrough { game_dir: string | null; installed: boolean; choices: number; names: WalkName[] }
export interface GalleryLock { screen: string; cond: string; atoms: TraceAtom[] }
export interface GalleryOut {
  game_dir: string | null; installed: boolean; custom: boolean; galleries: number; music_rooms: number; replays: number;
  screens: string[]; locks: GalleryLock[]; persistent: string | null;
  records: { class: string; total: number; locked: string[] | null }[];
}
export interface RoomNeed {
  name: string; state: "met" | "short" | "unknown"; have: string | null; path: string | null; to: string; variable: Variable | null;
}
export interface RoomsOut { readable: boolean; maps: string[]; entries: { map: string; event: string; needs: RoomNeed[] }[] }
export interface Removal { id: string; taken: number; moved: string[]; placed: [string, number][] }
export interface ModFiles { snapshot: number | null; removals: Removal[]; holding: string | null }
export interface Suspect { path: string; why: string; sure: boolean }
export interface Changes { added: string[]; changed: string[]; missing: string[] }
export interface Unity { backend: "Mono" | "IL2CPP"; loaders: { name: string; plugins: string[] }[]; proxies: string[] }
export type ViewMode = "classic" | "smart";
export interface About {
  version: string; data_dir: string; config_path: string; backups_dir: string;
  renpy_keys: string | null; renpy_can_sign: boolean;
}
export type Signing = "none" | "renewed" | "kept" | "nokey";
export interface DocInfo { format: string; engine: string; container: string; game_title: string | null; notes: string[]; signature: Signing }
export interface OpenOut {
  session: number; path: string; file_name: string; slot: string; size: number; game: Game; info: DocInfo;
  read_only: string | null; variables: Variable[]; running: string | null;
}
export interface WriteReport { target: string; backup: string | null; changed: string[]; size: number }
export interface Backup { path: string; source: string; game: string; created: number; size: number }

export const api = {
  library: () => invoke<LibraryOut>("library"),
  addFolder: (path: string) => invoke<LibraryOut>("add_folder", { path }),
  removeFolder: (path: string) => invoke<LibraryOut>("remove_folder", { path }),
  clearFolders: () => invoke<LibraryOut>("clear_folders"),
  setRemoved: (saveDirs: string[], removed: boolean) => invoke<LibraryOut>("set_removed", { saveDirs, removed }),
  saveHealth: (path: string) => invoke<Health>("save_health", { path }),
  recap: (path: string) => invoke<Recap>("recap", { path }),
  openSave: (path: string) => invoke<OpenOut>("open_save", { path }),
  closeSave: (session: number) => invoke<void>("close_save", { session }),
  checkValue: (session: number, path: string, text: string) => invoke<string>("check_value", { session, path, text }),
  gameRunning: (session: number) => invoke<string | null>("game_running", { session }),
  writeSave: (session: number, edits: { path: string; text: string }[], target: string | null) =>
    invoke<{ report: WriteReport; reopened: OpenOut }>("write_save", { session, edits, target }),
  backups: () => invoke<Backup[]>("backups"),
  restoreBackup: (path: string) => invoke<string | null>("restore_backup", { path }),
  setBackupKeep: (keep: number) => invoke<LibraryOut>("set_backup_keep", { keep }),
  setLabel: (path: string, name: string, note: string) => invoke<LibraryOut>("set_label", { path, name, note }),
  setStartMode: (mode: ViewMode) => invoke<LibraryOut>("set_start_mode", { mode }),
  dowse: (before: string, after: string) => invoke<DowseOut>("dowse", { before, after }),
  profile: (game: string) => invoke<ProfileOut>("profile", { game }),
  saveProfile: (profile: Profile) => invoke<ProfileOut>("save_profile", { profile }),
  reclassify: (session: number) => invoke<Variable[]>("reclassify", { session }),
  exportProfile: (game: string, path: string) => invoke<void>("export_profile", { game, path }),
  importProfile: (game: string, path: string) => invoke<ProfileOut>("import_profile", { game, path }),
  fixScan: (saveDir: string, rescan: boolean) => invoke<FixScan>("fix_scan", { saveDir, rescan }),
  setGameDir: (saveDir: string, dir: string) => invoke<void>("set_game_dir", { saveDir, dir }),
  resetGameDir: (saveDir: string) => invoke<void>("reset_game_dir", { saveDir }),
  openGame: (dir: string) => invoke<string>("open_game", { dir }),
  rescueSet: (saveDir: string, fix: LoadFix, on: boolean) => invoke<void>("rescue_set", { saveDir, fix, on }),
  fixWrite: (path: string, renames: [string, string][]) => invoke<{ path: string; slot: string }>("fix_write", { path, renames }),
  aiSettings: () => invoke<AiSettings>("ai_settings"),
  aiEnable: (on: boolean) => invoke<AiSettings>("ai_enable", { on }),
  aiAccount: (provider: AiProvider, key: string | null, model: string | null) => invoke<AiSettings>("ai_account", { provider, key, model }),
  aiPrepare: (saveDir: string, error: string | null) => invoke<AiDraft>("ai_prepare", { saveDir, error }),
  aiAsk: (saveDir: string, request: string) => invoke<AiAnswer>("ai_ask", { saveDir, request }),
  aiApply: (saveDir: string, steps: AiStep[]) => invoke<void>("ai_apply", { saveDir, steps }),
  aiRemove: (saveDir: string) => invoke<void>("ai_remove", { saveDir }),
  trace: (session: number, goal: number | null, rescan: boolean) => invoke<TraceOut>("trace", { session, goal, rescan }),
  walkthrough: (saveDir: string, game: string, rescan: boolean) => invoke<Walkthrough>("walkthrough", { saveDir, game, rescan }),
  webGame: (dir: string) => invoke<WebGame | null>("web_game", { dir }),
  webGames: () => invoke<WebGame[]>("web_games"),
  webWalkthroughSet: (dir: string, on: boolean) => invoke<void>("web_walkthrough_set", { dir, on }),
  webForget: (dir: string) => invoke<void>("web_forget", { dir }),
  walkthroughSet: (saveDir: string, game: string, on: boolean) => invoke<void>("walkthrough_set", { saveDir, game, on }),
  walkthroughName: (saveDir: string, game: string, name: string, shown: string | null) =>
    invoke<void>("walkthrough_name", { saveDir, game, var: name, name: shown }),
  gallery: (saveDir: string, session: number | null, rescan: boolean) => invoke<GalleryOut>("gallery", { saveDir, session, rescan }),
  gallerySet: (saveDir: string, on: boolean) => invoke<void>("gallery_set", { saveDir, on }),
  recollection: (saveDir: string, session: number | null) => invoke<RoomsOut>("recollection", { saveDir, session }),
  gameFolder: (saveDir: string) => invoke<string | null>("game_folder", { saveDir }),
  unity: (root: string) => invoke<Unity | null>("unity", { root }),
  modFiles: (root: string) => invoke<ModFiles>("mod_files", { root }),
  modSnapshot: (root: string) => invoke<ModFiles>("mod_snapshot", { root }),
  modCompare: (root: string, clean: string | null) => invoke<Changes>("mod_compare", { root, clean }),
  modSuspects: (root: string) => invoke<Suspect[]>("mod_suspects", { root }),
  modTakeOut: (root: string, out: string[], clean: string | null, restore: string[]) =>
    invoke<ModFiles>("mod_take_out", { root, out, clean, restore }),
  modPutBack: (root: string, id: string) => invoke<ModFiles>("mod_put_back", { root, id }),
  about: () => invoke<About>("about"),
  reveal: (path: string) => invoke<void>("reveal", { path }),
  launchPath: () => invoke<string | null>("launch_path"),
  siblingSaves: (session: number) => invoke<SaveEntry[]>("sibling_saves", { session }),
};

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
