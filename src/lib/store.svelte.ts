import { type AiSettings, api, errorText, type Game, type Health, type LibraryOut, type OpenOut, type Variable, type ViewMode } from "./api";

export type Screen = "library" | "editor" | "review" | "dowse" | "fix" | "trace" | "mods" | "profile" | "settings";

export interface Staged {
  path: string;
  from: string;
  to: string;
  variable: Variable;
  included: boolean;
}

export interface Toast {
  kind: "ok" | "error";
  text: string;
}

export interface Question {
  title: string;
  text: string;
  ok: string;
  danger: boolean;
  answer: (yes: boolean) => void;
}

class AppState {
  #screen = $state<Screen>("library");
  /** The screen shown before this one, so Back has somewhere to go. */
  previous = $state<Screen | null>(null);
  library = $state<LibraryOut | null>(null);
  doc = $state<OpenOut | null>(null);
  staged = $state<Staged[]>([]);
  mode = $state<ViewMode>("classic");
  /** Ask AI's settings, which also decide whether the app can go online. */
  ai = $state<AiSettings | null>(null);
  search = $state("");
  selected = $state<string | null>(null);
  toast = $state<Toast | null>(null);
  busy = $state(false);
  /** Keyed by path, time and size, so a changed save is read again. */
  health = $state<Record<string, Health | "loading">>({});
  writes = $state<{ at: number; changed: number; backup: string | null; target: string }[]>([]);
  question = $state<Question | null>(null);
  scanning = $state(false);
  /** When the library was last read from disk, in milliseconds. */
  scannedAt = $state<number | null>(null);
  /** A pattern handed to the Profile screen, such as from Dowse. */
  profileDraft = $state("");

  get screen(): Screen {
    return this.#screen;
  }

  set screen(next: Screen) {
    if (next === this.#screen) return;
    this.previous = this.#screen;
    this.#screen = next;
  }

  /** Goes back to the screen before this one, or to `fallback`. */
  back(fallback: Screen = "library") {
    const to = this.previous && this.previous !== this.#screen ? this.previous : fallback;
    this.screen = to;
  }

  /** Asks in an in-app dialog; the webview's own confirm() does nothing here. */
  ask(title: string, text: string, ok: string, danger = false): Promise<boolean> {
    this.question?.answer(false);
    return new Promise((resolve) => {
      this.question = {
        title,
        text,
        ok,
        danger,
        answer: (yes) => {
          this.question = null;
          resolve(yes);
        },
      };
    });
  }

  stagedFor(path: string): Staged | undefined {
    return this.staged.find((s) => s.path === path);
  }

  stage(v: Variable, to: string) {
    const existing = this.stagedFor(v.path);
    if (existing) {
      if (to === existing.from) this.unstage(v.path);
      else existing.to = to;
    } else if (to !== v.text) {
      this.staged.push({ path: v.path, from: v.text, to, variable: v, included: true });
    }
  }

  /**
   * Stages suggested values and shows them in the Editor for review. `variable`
   * stands in for one the save does not hold yet.
   */
  stageAll(values: { path: string | null; to: string | null; variable?: Variable | null }[]) {
    let n = 0;
    for (const { path, to, variable } of values) {
      const v = variable ?? this.doc?.variables.find((x) => x.path === path);
      if (v && to !== null) {
        this.stage(v, to);
        n++;
      }
    }
    if (n) {
      this.screen = "editor";
      this.notify("ok", `Staged ${n} ${n === 1 ? "change" : "changes"}. Nothing is written until you review it.`);
    }
  }

  unstage(path: string) {
    this.staged = this.staged.filter((s) => s.path !== path);
  }

  notify(kind: Toast["kind"], text: string) {
    this.toast = { kind, text };
    const current = this.toast;
    setTimeout(() => {
      if (this.toast === current) this.toast = null;
    }, kind === "error" ? 9000 : 6000);
  }

  /**
   * Sets how many restore points each save keeps. Asks first when that
   * deletes some. Returns true when the limit changed.
   */
  async setBackupKeep(limit: number): Promise<boolean> {
    if (limit === this.library?.backup_keep) return false;
    let gone = 0;
    if (limit) {
      const per = new Map<string, number>();
      for (const b of await api.backups().catch(() => [])) per.set(b.source, (per.get(b.source) ?? 0) + 1);
      for (const c of per.values()) gone += Math.max(0, c - limit);
    }
    const s = gone === 1 ? "" : "s";
    const text = `Keeping the newest ${limit} per save deletes ${gone} older restore point${s}. This cannot be undone.`;
    if (gone && !(await this.ask("Delete old restore points?", text, "Delete", true))) return false;
    try {
      this.library = await api.setBackupKeep(limit);
      if (gone) this.notify("ok", `Deleted ${gone} old restore point${s}.`);
      return true;
    } catch (e) {
      this.notify("error", errorText(e));
      return false;
    }
  }

  /** Takes every one of `games` off the list, after asking. Settings brings them back. */
  async clearGames(games: Game[]) {
    const n = games.length;
    if (!n) return;
    const web = games.some((g) => g.engine === "Web game") ? " Web games have to be opened again." : "";
    const text = `No game or save file is deleted. You can bring them back with Restore all in Settings.${web}`;
    const what = n === 1 ? "this game" : `all ${n} games`;
    if (!(await this.ask(`Take ${what} off the list?`, text, "Clear all", true))) return;
    try {
      this.library = await api.setRemoved(games.flatMap((g) => g.folders), true);
      this.notify("ok", `Cleared ${n === 1 ? "1 game" : `${n} games`}. Their files are untouched.`);
    } catch (e) {
      this.notify("error", errorText(e));
    }
  }

  /** Takes a game out of the library. Settings brings it back. */
  async removeGame(g: Game) {
    try {
      this.library = await api.setRemoved(g.folders, true);
      this.notify("ok", `Removed ${g.name} from the library. Its files are untouched; restore it in Settings.`);
    } catch (e) {
      this.notify("error", errorText(e));
    }
  }

  async clearFolders() {
    const n = this.library?.folders.length ?? 0;
    if (!n) return;
    const text = `Emend forgets the ${n === 1 ? "folder" : `${n} folders`} you added. No game or save file is deleted, and games Emend finds on its own stay.`;
    if (!(await this.ask("Clear all added folders?", text, "Clear all", true))) return;
    try {
      this.library = await api.clearFolders();
      this.notify("ok", "Cleared the added folders.");
    } catch (e) {
      this.notify("error", errorText(e));
    }
  }

  async refreshLibrary() {
    this.scanning = true;
    try {
      this.library = await api.library();
      this.scannedAt = Date.now();
    } catch (e) {
      this.notify("error", errorText(e));
    } finally {
      this.scanning = false;
    }
  }

  async open(path: string): Promise<boolean> {
    const n = this.staged.length;
    if (n && !(await this.ask("Open another save?", `The ${n} staged change${n === 1 ? "" : "s"} will be dropped.`, "Discard and open", true))) {
      return false;
    }
    this.busy = true;
    try {
      const doc = await api.openSave(path);
      if (this.doc) api.closeSave(this.doc.session).catch(() => {});
      this.doc = doc;
      this.staged = [];
      this.selected = null;
      this.screen = "editor";
      return true;
    } catch (e) {
      this.notify("error", `Could not open ${path.split(/[\/]/).pop()}: ${errorText(e)}`);
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const app = new AppState();
