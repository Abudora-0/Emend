import { api, errorText, type LibraryOut, type OpenOut, type Variable } from "./api";

export type Screen = "library" | "editor" | "review" | "dowse" | "fix" | "trace" | "profile";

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
  screen = $state<Screen>("library");
  library = $state<LibraryOut | null>(null);
  doc = $state<OpenOut | null>(null);
  staged = $state<Staged[]>([]);
  mode = $state<"classic" | "smart">("classic");
  search = $state("");
  selected = $state<string | null>(null);
  toast = $state<Toast | null>(null);
  busy = $state(false);
  writes = $state<{ at: number; changed: number; backup: string | null; target: string }[]>([]);
  question = $state<Question | null>(null);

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

  async refreshLibrary() {
    try {
      this.library = await api.library();
    } catch (e) {
      this.notify("error", errorText(e));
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
