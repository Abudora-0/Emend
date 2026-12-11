<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Finding, type FixSave, type FixScan, type Game, type LoadFix, type LoadIssue } from "../lib/api";
  import { initial } from "../lib/format";
  import { app } from "../lib/store.svelte";

  type Tone = "auto" | "choice" | "harmless";

  const games = $derived((app.library?.games ?? []).filter((g) => g.engine.startsWith("Ren'Py") && g.saves.length));

  let gameDir = $state<string | null>(null);
  let scan = $state<FixScan | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let selected = $state<string | null>(null);
  /** Chosen replacement per missing class; "" leaves it as is. */
  let picks = $state<Record<string, string>>({});
  let writing = $state(false);
  let written = $state<{ path: string; slot: string } | null>(null);

  const game = $derived<Game | undefined>(games.find((g) => g.save_dir === gameDir));
  const save = $derived<FixSave | undefined>(scan?.saves.find((s) => s.path === selected));

  $effect(() => {
    if (gameDir && games.some((g) => g.save_dir === gameDir)) return;
    const open = app.doc && games.find((g) => g.saves.some((s) => s.path === app.doc!.path));
    gameDir = (open ?? games[0])?.save_dir ?? null;
  });

  $effect(() => {
    if (gameDir) load(gameDir, false);
  });

  async function load(dir: string, rescan: boolean, keepWritten = false) {
    loading = true;
    failure = null;
    if (!keepWritten) written = null;
    if (!rescan && !keepWritten) scan = null;
    try {
      const out = await api.fixScan(dir, rescan);
      if (dir !== gameDir) return;
      scan = out;
      const keep = out.saves.find((s) => s.path === selected);
      selected = (keep ?? out.saves.find((s) => s.findings.some(needsWork)) ?? out.saves[0])?.path ?? null;
    } catch (e) {
      failure = errorText(e);
    } finally {
      loading = false;
    }
  }

  async function locate() {
    if (!gameDir) return;
    const dir = await openDialog({ directory: true, title: `Pick the folder where ${game?.name ?? "the game"} is installed` });
    if (typeof dir !== "string") return;
    try {
      await api.setGameDir(gameDir, dir);
      await load(gameDir, true);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function openGame() {
    const dir = await openDialog({ directory: true, title: "Pick the folder where a Ren'Py game is installed" });
    if (typeof dir !== "string") return;
    try {
      const saveDir = await api.openGame(dir);
      await app.refreshLibrary();
      if (saveDir === gameDir) await load(saveDir, true);
      else gameDir = saveDir;
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function resetFolder() {
    if (!gameDir) return;
    try {
      await api.resetGameDir(gameDir);
      await load(gameDir, true);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  function needsWork(f: Finding) {
    return f.kind === "class_missing" || (f.kind === "resume_missing" && f.steps_back === null);
  }

  function tone(f: Finding): Tone {
    if (f.kind === "class_missing") return f.suggested ? "auto" : "choice";
    if (f.kind === "resume_missing") return f.steps_back === null ? "choice" : "harmless";
    return "harmless";
  }

  const TAG: Record<Tone, string> = { auto: "Auto fix", choice: "Needs you", harmless: "Harmless" };

  /** The class each missing one should point at, defaulting to Emend's suggestion. */
  function pick(f: Extract<Finding, { kind: "class_missing" }>) {
    return picks[`${selected}|${f.class}`] ?? f.suggested ?? "";
  }

  const plan = $derived.by(() => {
    const out: [string, string][] = [];
    for (const f of save?.findings ?? []) {
      if (f.kind === "class_missing" && pick(f)) out.push([f.class, pick(f)]);
    }
    return out;
  });

  const counts = $derived.by(() => {
    const fs = save?.findings ?? [];
    return {
      all: fs.length,
      auto: fs.filter((f) => tone(f) === "auto").length,
      choice: fs.filter((f) => tone(f) === "choice").length,
    };
  });

  const list = (names: string[]) => names.slice(0, 5).join(", ") + (names.length > 5 ? ` and ${names.length - 5} more` : "");
  const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

  async function write() {
    if (!save || !plan.length) return;
    writing = true;
    try {
      written = await api.fixWrite(save.path, plan);
      app.notify("ok", `Saved the fixed copy as ${written.slot}. ${save.slot} was not touched.`);
      await Promise.all([app.refreshLibrary(), gameDir && load(gameDir, false, true)]);
    } catch (e) {
      app.notify("error", errorText(e));
    } finally {
      writing = false;
    }
  }

  let applying = $state<LoadFix | null>(null);

  const FIX_OF: Record<LoadIssue["kind"], LoadFix | null> = {
    missing_names: "old_names",
    loose_scripts: "loose_scripts",
    resume_lost: "recovery",
    newer_saves: null,
  };
  const FIX_NAME: Record<LoadFix, string> = {
    old_names: "Placeholder classes for missing names",
    recovery: "Recovery script for lost resume points",
    loose_scripts: "Overriding script files moved out",
  };

  const rescue = $derived(scan?.rescue ?? null);
  /** The chosen folder holds some other game, so nothing is compared with it. */
  const foreign = $derived(rescue?.matches === false);
  const gameVersion = $derived(foreign ? null : scan?.game_version);
  /** Fixes in place whose problem no longer shows, so they can still be undone. */
  const settled = $derived((rescue?.applied ?? []).filter((a) => !rescue?.issues.some((i) => FIX_OF[i.kind] === a)));
  const unknownError = $derived(rescue?.last_error && !rescue.last_error.recognised ? rescue.last_error : null);

  async function setFix(fix: LoadFix, on: boolean) {
    if (!gameDir) return;
    applying = fix;
    try {
      await api.rescueSet(gameDir, fix, on);
      app.notify("ok", on ? "Fix added. Start the game and load a save." : "Fix removed.");
      await load(gameDir, true);
    } catch (e) {
      app.notify("error", errorText(e));
    } finally {
      applying = null;
    }
  }

  async function copyReport(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      app.notify("ok", "Error report copied.");
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  const subtitle = $derived(
    [
      game?.name ?? "No Ren'Py game",
      gameVersion && `game ${gameVersion}`,
      save && (save.version ? `${save.slot} from game ${save.version}` : save.slot),
    ]
      .filter(Boolean)
      .join(" / "),
  );

  function versionNote(s: FixSave) {
    if (!s.version) return "game version unknown";
    return `made with game ${s.version}`;
  }
</script>

<div class="sub">
  <div class="tile">{initial(game?.name ?? "?")}</div>
  <div class="title">
    <span class="h">Save Fix</span>
    <span class="mono muted">{subtitle}</span>
  </div>
  <span class="pill first">Ren'Py first</span>
  {#if games.length}
    <select class="select pickgame" value={gameDir} onchange={(e) => (gameDir = e.currentTarget.value)} aria-label="Game">
      {#each games as g (g.save_dir)}<option value={g.save_dir}>{g.name}</option>{/each}
    </select>
  {/if}
  <button class="btn small opengame" onclick={openGame}>Open a game folder</button>
</div>

{#if !games.length}
  <div class="empty">
    <p class="h">No Ren'Py saves found.</p>
    <p class="muted">Save Fix repairs Ren'Py saves that a game update broke. RPG Maker support comes later.</p>
  </div>
{:else if scan && !scan.game_dir}
  <div class="empty">
    <p class="h">Where is {game?.name} installed?</p>
    <p class="muted">
      Save Fix compares each save with the game's current script, so it needs the game's folder: the one with the
      game's .exe and a folder called game. Emend changes nothing there unless you apply a load fix.
    </p>
    <button class="btn primary" onclick={locate}>Locate game folder</button>
  </div>
{:else}
  <div class="body">
    <nav class="saves" aria-label="Saves">
      <div class="eyebrow">Saves</div>
      {#if loading && !scan}
        <p class="hint">Reading the game's script. Large games take a few seconds.</p>
      {/if}
      {#each scan?.saves ?? [] as s (s.path)}
        {@const work = s.findings.filter(needsWork).length}
        <button class="save" class:on={s.path === selected} aria-current={s.path === selected ? "true" : undefined} onclick={() => { selected = s.path; written = null; }}>
          <span class="name">{s.slot}</span>
          <span class="mono muted small" class:old={s.version && gameVersion && s.version !== gameVersion}>{versionNote(s)}</span>
          <span class="state" class:bad={work || s.error} class:ok={!foreign && !s.findings.length && !s.error}>
            {s.error ? "cannot read" : foreign ? "not checked" : s.findings.length ? plural(s.findings.length, "finding", "findings") : "healthy"}
          </span>
        </button>
      {/each}
    </nav>

    <div class="main">
      {#if scan?.game_dir}
        <div class="against">
          <span class="mono muted">Compared with {scan.game_dir}</span>
          <button class="link" onclick={locate}>Change install folder</button>
          {#if scan.chosen}<button class="link" onclick={resetFolder}>Reset</button>{/if}
        </div>
      {/if}

      {#if foreign}
        <div class="card">
          <div class="head"><span class="ftitle">This folder looks like a different game</span><span class="tag choice">Check folder</span></div>
          <p>
            These saves do not match the script in that folder, so nothing is compared or offered. Pick where
            {game?.name} is installed, or open the other game on its own.
          </p>
        </div>
      {/if}

      {#if rescue && (rescue.issues.length || settled.length || unknownError)}
        <div class="eyebrow">Loading in this game</div>
        {#each rescue.issues as issue (issue.kind)}
          {@const fix = FIX_OF[issue.kind]}
          {@const on = !!fix && rescue.applied.includes(fix)}
          {@const handled = issue.kind === "resume_lost" && (issue.handler || !!issue.added)}
          {@const nothing = handled || (issue.kind === "missing_names" && !issue.names.length)}
          <div class="card">
            {#if issue.kind === "missing_names"}
              <div class="head">
                <span class="ftitle">Saves use names the game no longer has</span>
                <span class="tag sure">Confirmed</span>
              </div>
              <p>
                {#if issue.names.length}
                  <span class="code">{list(issue.names)}</span> {issue.names.length === 1 ? "is" : "are"} gone, often because a mod
                  was removed. Emend adds an empty stand-in for each, only where the game has none of its own.
                {/if}
                {#if issue.unsupported.length}
                  <span class="code">{list(issue.unsupported)}</span> cannot be recreated safely and {issue.unsupported.length === 1 ? "is" : "are"} left out.
                {/if}
              </p>
            {:else if issue.kind === "newer_saves"}
              <div class="head">
                <span class="ftitle">{plural(issue.saves, "save is", "saves are")} from a newer version</span>
                <span class="tag harmless">Advice</span>
              </div>
              <p>
                Made with game <span class="code">{issue.save_version}</span>, and this install is
                <span class="code">{scan?.game_version}</span>. No change here can load them. Get that version of the game or a newer one.
              </p>
            {:else if issue.kind === "loose_scripts"}
              <div class="head">
                <span class="ftitle">Loose scripts replace the game's own</span>
                <span class="tag unsure">Untested</span>
              </div>
              <p>
                <span class="code">{list(issue.files)}</span> override files in the game's archive. Without them,
                {plural(issue.freed, "stuck save", "stuck saves")} would match again. Emend moves them beside the game folder, and
                undo puts them back. If they belong to a mod, its changes are gone until then.
              </p>
            {:else if issue.kind === "resume_lost"}
              <div class="head">
                <span class="ftitle">{issue.saves ? plural(issue.saves, "save has", "saves have") : "The game reports saves with"} no place to resume</span>
                <span class="tag {handled ? 'harmless' : 'sure'}">{handled ? "Already handled" : "Confirmed"}</span>
              </div>
              <p>
                {#if issue.added}
                  <span class="code">{issue.added}</span> in the game folder already deals with this. It was added by hand or by a
                  mod, not by Emend, so Emend leaves it alone.
                {:else if issue.handler}
                  The game's scripts already say what to do when a save cannot resume, so Emend leaves that alone.
                {:else}
                  The lines they stopped at are gone from the script. Emend adds a script that resumes at the last line of
                  dialogue the save remembers, or at the start of that part of the story. A save stopped inside a side scene can
                  end at the main menu, and one with nothing recognisable left still fails to load.
                {/if}
              </p>
            {/if}
            {#if fix && (on || !nothing)}
              <div class="act">
                <button class="btn small" class:primary={!on} onclick={() => setFix(fix, !on)} disabled={applying !== null}>
                  {applying === fix ? "Working..." : on ? "Undo this fix" : "Apply fix"}
                </button>
                {#if on}<span class="hint">In place.</span>{/if}
              </div>
            {/if}
          </div>
        {/each}
        {#each settled as fix (fix)}
          <div class="card">
            <div class="head"><span class="ftitle">{FIX_NAME[fix]}</span><span class="tag harmless">In place</span></div>
            <div class="act">
              <button class="btn small" onclick={() => setFix(fix, false)} disabled={applying !== null}>
                {applying === fix ? "Working..." : "Undo this fix"}
              </button>
            </div>
          </div>
        {/each}
        {#if unknownError}
          <div class="card">
            {#if unknownError.during_load}
              <div class="head"><span class="ftitle">The game's last error is not one Emend can fix</span><span class="tag choice">Unknown</span></div>
              <p><span class="code">{unknownError.message}</span></p>
            {:else}
              <div class="head"><span class="ftitle">The game's last error is not about loading</span><span class="tag harmless">Not a save error</span></div>
              <p><span class="code">{unknownError.message}</span> did not happen while a save was loading, so Save Fix has nothing to change for it.</p>
            {/if}
            <div class="act">
              <button class="btn small" onclick={() => copyReport(unknownError.report)}>Copy error report</button>
              <span class="hint">From traceback.txt in the game folder.</span>
            </div>
          </div>
        {/if}
        {#if !foreign}<div class="eyebrow">This save</div>{/if}
      {/if}

      {#if failure}
        <p class="msg error">{failure}</p>
      {:else if save && !foreign}
        <div class="summary">
          <span><b>{counts.all}</b> {counts.all === 1 ? "finding" : "findings"}</span>
          <span><b>{counts.auto}</b> {counts.auto === 1 ? "fixes itself" : "fix themselves"}</span>
          <span><b>{counts.choice}</b> {counts.choice === 1 ? "needs you" : "need you"}</span>
          <span class="read mono muted">
            {loading ? "Reading the script..." : `Read ${plural(scan?.files ?? 0, "script file", "script files")} from the game folder`}{#if scan?.unreadable}, {scan.unreadable} unreadable{/if}
          </span>
          <button class="link" onclick={() => gameDir && load(gameDir, true)} disabled={loading}>Read again</button>
        </div>

        {#if save.error}
          <p class="msg error">Emend could not read this save: {save.error}</p>
        {:else if !save.findings.length}
          <div class="card">
            <div class="head"><span class="ftitle">Nothing to fix</span><span class="tag harmless">Healthy</span></div>
            <p>This save matches the game's current script. If it still will not load, the problem is not one Save Fix can see yet.</p>
          </div>
        {/if}

        {#each save.findings as f, i (i)}
          {@const t = tone(f)}
          <div class="card">
            {#if f.kind === "class_missing"}
              <div class="head">
                <span class="ftitle">{f.suggested ? "A class was renamed" : "A class is missing"}</span>
                <span class="tag {t}">{TAG[t]}</span>
              </div>
              <p>
                The save refers to <span class="code">{f.class}</span>{#if f.objects} in {plural(f.objects, "object", "objects")}{/if}, which the game no
                longer defines, so the game cannot load it.
                {#if f.suggested}This version calls it <span class="code">store.{f.suggested}</span>, which sets the same fields. Emend can point the save at the new name.{/if}
              </p>
              {#if rescue?.applied.includes("old_names")}
                <p class="hint">The stand-in added under "Loading in this game" covers this class, so it no longer blocks loading.</p>
              {/if}
              {#if f.candidates.length}
                <label class="choose">
                  <span class="hint">Point it at</span>
                  <select class="select small" value={pick(f)} onchange={(e) => (picks[`${selected}|${f.class}`] = e.currentTarget.value)}>
                    <option value="">Leave as is</option>
                    {#each f.candidates as c (c.name)}<option value={c.name}>store.{c.name}, {c.score}% of fields match</option>{/each}
                  </select>
                </label>
              {:else}
                <p class="hint">No class in the current script looks like it. An earlier save, or the game's developer, may help.</p>
              {/if}
            {:else if f.kind === "resume_missing"}
              <div class="head">
                <span class="ftitle">{f.steps_back === null ? "The resume point is gone" : "The resume point moved"}</span>
                <span class="tag {t}">{TAG[t]}</span>
              </div>
              {#if f.steps_back === null}
                <p>
                  The line this save stopped at, and every earlier point in its history, are gone from the script. Ren'Py will
                  probably refuse to load it. Changing the save cannot help; see "Loading in this game" above.
                </p>
              {:else}
                <p>
                  The line this save stopped at is gone. Ren'Py goes back {plural(f.steps_back, "step", "steps")} to the nearest point
                  that still exists, so you may see a few lines again. Nothing needs changing.
                </p>
              {/if}
            {:else if f.kind === "new_variables"}
              <div class="head">
                <span class="ftitle">{f.names.length === 1 ? "A new variable has no value" : `${f.names.length} new variables have no value`}</span>
                <span class="tag harmless">Harmless</span>
              </div>
              <p>
                <span class="code">{list(f.names)}</span> {f.names.length === 1 ? "was" : "were"} added after this save. The game fills in
                {f.names.length === 1 ? "its default" : "their defaults"} when the save loads, so nothing needs changing.
              </p>
            {:else if f.kind === "leftovers"}
              <div class="head">
                <span class="ftitle">{f.names.length === 1 ? "An old variable is left over" : `${f.names.length} old variables are left over`}</span>
                <span class="tag harmless">Harmless</span>
              </div>
              <p>
                <span class="code">{list(f.names)}</span> {f.names.length === 1 ? "is" : "are"} not used by the current script any more.
                {f.names.length === 1 ? "It does" : "They do"} no harm and {f.names.length === 1 ? "stays" : "stay"} in the save.
              </p>
            {/if}
          </div>
        {/each}
      {:else if !loading && !save}
        <p class="msg">No Ren'Py saves in this game's folder.</p>
      {/if}
    </div>

    <aside>
      <section>
        <div class="eyebrow">Repair plan</div>
        {#each plan as [from, to] (from)}
          <div class="step"><span class="tick">✓</span><span>Point <span class="code">{from}</span> at <span class="code">store.{to}</span></span></div>
        {:else}
          <p class="hint">
            {foreign ? "Pick the right game folder first." : save?.findings.length ? "Nothing here needs a fixed copy." : "Pick a save with findings."}
          </p>
        {/each}
        {#if save}
          <p class="hint">Your original {save.slot} is not touched. The fixed copy goes in the first free slot.</p>
        {/if}
        <div class="exp">
          <b>Experimental.</b> Emend repairs the data in the save. If the story changed a lot between versions, the position in
          the story can still be off. Try the fixed copy before you rely on it.
        </div>
        <button class="btn primary" onclick={write} disabled={!plan.length || writing}>
          {writing ? "Writing..." : "Create fixed copy"}
        </button>
        {#if written}
          <div class="done">
            <span>Saved as <b>{written.slot}</b>.</span>
            <button class="btn small" onclick={() => app.open(written!.path)}>Check it in the Editor</button>
          </div>
        {/if}
      </section>
    </aside>
  </div>
{/if}

<style>
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 14px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .tile { width: 34px; height: 34px; flex: none; border-radius: 9px; display: grid; place-items: center; background: var(--raised); font-weight: 700; }
  .title { display: flex; flex-direction: column; line-height: 1.25; min-width: 0; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .first { flex: none; border: 1px solid var(--line-strong); color: var(--muted); font-size: 11.5px; }
  .pickgame { margin-left: auto; width: 260px; flex: none; }
  .opengame { flex: none; }
  .first + .opengame { margin-left: auto; }
  .against { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; font-size: 11.5px; }
  .against .mono { overflow-wrap: anywhere; }
  .empty { margin: auto; max-width: 480px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 8px; }
  .empty p { margin: 0; line-height: 1.5; }
  .empty .btn { margin-top: 8px; }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: 240px minmax(0, 1fr) 320px; }
  .saves { min-height: 0; overflow: auto; border-right: 1px solid var(--line); padding: 16px 12px; display: flex; flex-direction: column; gap: 6px; }
  .saves .eyebrow { padding: 0 6px 4px; }
  .save { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; padding: 9px 10px; border-radius: 10px; border: 1px solid transparent; background: none; text-align: left; }
  .save:hover { background: var(--card); }
  .save.on { background: var(--card); border-color: var(--line-strong); }
  .save .name { font-weight: 600; font-size: 13.5px; }
  .small { font-size: 11px; }
  .old { color: var(--money); }
  .state { font-size: 12px; color: var(--muted); }
  .state.bad { color: var(--unsure); }
  .state.ok { color: var(--progress); }

  .main { min-width: 0; min-height: 0; overflow: auto; padding: 16px 22px; display: flex; flex-direction: column; gap: 12px; }
  .summary { display: flex; align-items: center; gap: 16px; flex-wrap: wrap; font-size: 13px; color: var(--muted); }
  .summary b { color: var(--text); font-family: var(--mono); font-weight: 500; }
  .read { margin-left: auto; font-size: 11.5px; }
  .link { border: 0; background: none; padding: 0; font-size: 12.5px; color: var(--muted); text-decoration: underline; text-underline-offset: 3px; }
  .link:hover:not(:disabled) { color: var(--text); }

  .card { padding: 16px; border-radius: 14px; background: var(--card); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 10px; }
  .card p { margin: 0; font-size: 13px; line-height: 1.55; color: var(--text-soft); }
  .head { display: flex; align-items: center; gap: 10px; }
  .ftitle { font-weight: 700; font-size: 14px; }
  .tag { margin-left: auto; padding: 2px 9px; border-radius: 999px; font-size: 11.5px; font-weight: 600; }
  .tag.auto { background: var(--butter-wash); color: var(--butter); }
  .tag.choice { background: #44303f; color: var(--unsure); }
  .tag.harmless { background: #243e48; color: var(--progress); }
  .tag.sure { background: var(--butter-wash); color: var(--butter); }
  .tag.unsure { background: var(--well); color: var(--money); }
  .act { display: flex; align-items: center; gap: 10px; }
  .code { font-family: var(--mono); font-size: 12px; padding: 1px 5px; border-radius: 5px; background: var(--well); color: var(--text); }
  .choose { display: flex; align-items: center; gap: 10px; }
  .choose .select { max-width: 380px; }
  .hint { margin: 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .msg { margin: 0; font-size: 13px; color: var(--muted); }
  .msg.error { color: #ffd0d0; }

  aside { min-height: 0; overflow: auto; border-left: 1px solid var(--line); padding: 16px; }
  section { display: flex; flex-direction: column; gap: 12px; padding: 16px; border-radius: 14px; background: var(--card); border: 1px solid var(--line); }
  .step { display: flex; gap: 8px; font-size: 13px; line-height: 1.5; color: var(--text-soft); }
  .tick { color: var(--progress); }
  .exp { padding: 10px 12px; border-radius: 10px; background: var(--well); font-size: 12px; line-height: 1.5; color: var(--muted); }
  .exp b { color: var(--money); }
  .done { display: flex; flex-direction: column; gap: 8px; align-items: flex-start; font-size: 13px; color: var(--progress); }
</style>
