<script lang="ts">
  import EngineLogo from "../lib/EngineLogo.svelte";
  import GamePicker from "../lib/GamePicker.svelte";
  import ScreenHeader from "../lib/ScreenHeader.svelte";
  import RescanButton from "../lib/RescanButton.svelte";
  import Loading from "../lib/Loading.svelte";
  import Spinner from "../lib/Spinner.svelte";
  import AskAi from "../lib/AskAi.svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Finding, type FixSave, type FixScan, type Game, type LoadFix, type LoadIssue } from "../lib/api";
  import { app } from "../lib/store.svelte";

  type Tone = "auto" | "choice" | "harmless";

  const games = $derived((app.library?.games ?? []).filter((g) => g.engine.startsWith("Ren'Py") && g.saves.length));

  let gameDir = $state<string | null>(null);
  let scan = $state<FixScan | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let selected = $state<string | null>(null);
  /** Chosen replacement per missing class, used for every save that has it; "" leaves it as is. */
  let picks = $state<Record<string, string>>({});
  let writing = $state(false);
  let written = $state<{ path: string; slot: string } | null>(null);
  /** Saves the user took out of the batch. Every fixable save starts in it. */
  let skipped = $state<Record<string, boolean>>({});
  type Step = "waiting" | "working" | "done" | "failed";
  let steps = $state<Record<string, Step>>({});
  /** The slot each fixed copy was saved as. */
  let copies = $state<Record<string, string>>({});
  let showAllSaves = $state(false);
  const SHOWN = 8;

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
    return picks[f.class] ?? f.suggested ?? "";
  }

  function planFor(s: FixSave): [string, string][] {
    const out: [string, string][] = [];
    for (const f of s.findings) {
      if (f.kind !== "class_missing") continue;
      const to = pick(f);
      if (to) out.push([f.class, to]);
    }
    return out;
  }

  const modified = $derived(new Map((game?.saves ?? []).map((s) => [s.path, s.modified])));
  /** Newest first, so the save the player is on is fixed before the old ones. */
  const ordered = $derived([...(scan?.saves ?? [])].sort((a, b) => (modified.get(b.path) ?? 0) - (modified.get(a.path) ?? 0)));
  const newest = $derived(ordered[0]?.path ?? null);
  const fixable = $derived(ordered.filter((s) => !s.error && !copies[s.path] && planFor(s).length));
  const queue = $derived(fixable.filter((s) => !skipped[s.path]));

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

  /** Writes a fixed copy of each save, after adding the load fixes they need. One failing does not stop the rest. */
  async function fix(copying: FixSave[], needed: LoadFix[]) {
    const dir = gameDir;
    if (!dir || (!copying.length && !needed.length)) return;
    writing = true;
    written = null;
    let added = 0;
    for (const f of needed) {
      try {
        await api.rescueSet(dir, f, true);
        added++;
      } catch (e) {
        app.notify("error", errorText(e));
      }
    }
    steps = Object.fromEntries(copying.map((s) => [s.path, "waiting" as Step]));
    let ok = 0;
    for (const s of copying) {
      steps[s.path] = "working";
      try {
        const out = await api.fixWrite(s.path, planFor(s));
        copies[s.path] = out.slot;
        steps[s.path] = "done";
        written = out;
        ok++;
      } catch (e) {
        steps[s.path] = "failed";
        app.notify("error", `${s.slot}: ${errorText(e)}`);
      }
    }
    const failed = copying.length - ok + needed.length - added;
    const done = [ok && `${plural(ok, "fixed copy", "fixed copies")} written`, added && "load fix added to the game"].filter(Boolean).join(", ");
    if (done) app.notify(failed ? "error" : "ok", `${done[0].toUpperCase()}${done.slice(1)}${failed ? `, ${failed} failed` : ""}. Your saves were not changed.`);
    writing = false;
    await Promise.all([app.refreshLibrary(), load(dir, !!added, true)]);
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

  const inPlace = (f: LoadFix) => !!rescue?.applied.includes(f) && !(f === "recovery" && rescue.outdated);
  /** No point in the save's history is left in the script. */
  const lost = (s: FixSave) => s.findings.some((f) => f.kind === "resume_missing" && f.steps_back === null);
  const missing = (s: FixSave) => s.findings.flatMap((f) => (f.kind === "class_missing" ? [f.class] : []));
  /** The scene it stopped in was removed, with nothing left to resume by. */
  const gone = (s: FixSave) => s.findings.some((f) => f.kind === "resume_missing" && f.gone);
  const lostSaves = $derived((scan?.saves ?? []).filter((s) => lost(s) && !gone(s)));
  const goneSaves = $derived((scan?.saves ?? []).filter(gone).length);
  const newerSaves = $derived(rescue?.issues.find((i) => i.kind === "newer_saves")?.saves ?? 0);
  /** The game, or a script someone added, already resumes lost saves. */
  const handled = $derived(!!rescue?.issues.some((i) => i.kind === "resume_lost" && (i.handler || !!i.added)));

  /** The load fixes these saves need that are not in place yet. Moving scripts out is left to the user. */
  function loadFixes(saves: FixSave[]): LoadFix[] {
    const out: LoadFix[] = [];
    for (const issue of rescue?.issues ?? []) {
      if (issue.kind === "resume_lost" && !issue.handler && !issue.added && !inPlace("recovery") && saves.some((s) => lost(s) && !gone(s))) out.push("recovery");
      if (issue.kind === "missing_names" && issue.names.length && !inPlace("old_names") && saves.some((s) => missing(s).length > planFor(s).length)) out.push("old_names");
    }
    return out;
  }

  const pending = $derived(loadFixes(scan?.saves ?? []));
  const here = $derived(save ? { copy: fixable.find((s) => s.path === save.path), load: loadFixes([save]) } : null);

  function status(s: FixSave): { text: string; tone: "ok" | "bad" | "" } {
    if (copies[s.path]) return { text: `Fixed as ${copies[s.path]}`, tone: "ok" };
    if (s.error) return { text: "Cannot read", tone: "bad" };
    if (foreign) return { text: "Not checked", tone: "" };
    if (missing(s).length && !inPlace("old_names")) {
      return { text: planFor(s).length >= missing(s).length ? "Needs a fixed copy" : "Needs a choice", tone: "bad" };
    }
    if (gone(s) && !handled) return { text: "Its scene was removed", tone: "bad" };
    if (lost(s) && !handled) {
      return inPlace("recovery") ? { text: "Covered by the load fix", tone: "ok" } : { text: "Will not load", tone: "bad" };
    }
    return { text: "Loads", tone: "ok" };
  }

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

<ScreenHeader title="Save Fix" subtitle={subtitle}>
  {#snippet lead()}<EngineLogo engine={game?.engine} name={game?.name ?? "?"} size={40} />{/snippet}
  {#snippet actions()}
    {#if games.length}
      <div class="pickgame"><GamePicker {games} value={gameDir} pick={(dir) => (gameDir = dir)} /></div>
    {/if}
    <RescanButton busy={loading} onclick={() => gameDir && load(gameDir, true, true)} />
    <button class="btn small" onclick={openGame}>Open a game folder</button>
  {/snippet}
</ScreenHeader>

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
      <div class="eyebrow">Saves <span class="count">{scan?.saves.length ?? 0}</span></div>
      {#if loading && !scan}
        <Loading title="Reading the game's script" hint="Large games take a few seconds." />
      {/if}
      {#each showAllSaves ? ordered : ordered.slice(0, SHOWN) as s (s.path)}
        {@const can = fixable.includes(s)}
        {@const state = status(s)}
        <div class="save" class:on={s.path === selected}>
          {#if can}
            <input class="check" type="checkbox" checked={!skipped[s.path]} aria-label="Fix {s.slot}" onchange={(e) => (skipped[s.path] = !e.currentTarget.checked)} disabled={writing} />
          {:else}
            <span class="check-gap"></span>
          {/if}
          <button class="pick" aria-current={s.path === selected ? "true" : undefined} onclick={() => { selected = s.path; written = null; }}>
            <span class="name">{s.slot}{#if s.path === newest}<span class="newest">Newest</span>{/if}</span>
            <span class="muted small" class:old={s.version && gameVersion && s.version !== gameVersion}>{versionNote(s)}</span>
            <span class="state" class:bad={state.tone === "bad"} class:ok={state.tone === "ok"}>
              {#if steps[s.path] === "working"}<Spinner size={11} /> Fixing{:else}{state.text}{/if}
            </span>
          </button>
        </div>
      {/each}
      {#if ordered.length > SHOWN}
        <button class="link more" onclick={() => (showAllSaves = !showAllSaves)}>{showAllSaves ? "Show fewer" : `Show ${ordered.length - SHOWN} more`}</button>
      {/if}
    </nav>

    <div class="main">
      {#if scan?.game_dir}
        <div class="against">
          <span class="muted small">Compared with {scan.game_dir}</span>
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
                  end at the main menu, and one with nothing recognisable left still fails to load. One script covers every save of this game.
                {/if}
              </p>
            {/if}
            {#if fix === "recovery" && on && rescue.outdated}
              <p>The script in place is from an older Emend, which left some saves crashing after they resumed.</p>
            {/if}
            {#if fix && (on || !nothing)}
              <div class="act">
                {#if fix === "recovery" && on && rescue.outdated}
                  <button class="btn small primary" onclick={() => setFix(fix, true)} disabled={applying !== null}>Update the fix</button>
                {/if}
                <button class="btn small" class:primary={!on} onclick={() => setFix(fix, !on)} disabled={applying !== null}>
                  {applying === fix ? "Working..." : on ? "Undo this fix" : "Apply fix"}
                </button>
                {#if on && !(fix === "recovery" && rescue.outdated)}<span class="hint">In place.</span>{/if}
              </div>
            {/if}
          </div>
        {/each}
        {#each settled as done (done)}
          <div class="card">
            <div class="head"><span class="ftitle">{FIX_NAME[done]}</span><span class="tag harmless">In place</span></div>
            <div class="act">
              {#if done === "recovery" && rescue.outdated}
                <button class="btn small primary" onclick={() => setFix(done, true)} disabled={applying !== null}>Update the fix</button>
              {/if}
              <button class="btn small" onclick={() => setFix(done, false)} disabled={applying !== null}>
                {applying === done ? "Working..." : "Undo this fix"}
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
              <p><span class="code">{unknownError.message}</span> did not happen while a save was loading, so no load fix applies. Ask AI, below, can look into it.</p>
            {/if}
            <div class="act">
              <button class="btn small" onclick={() => copyReport(unknownError.report)}>Copy error report</button>
              <span class="hint">From traceback.txt in the game folder.</span>
            </div>
          </div>
        {/if}
      {/if}

      {#if scan && gameDir && !foreign}
        {#key gameDir}
          <AskAi saveDir={gameDir} installed={scan.ai_repair} onchange={() => gameDir && load(gameDir, true, true)} />
        {/key}
      {/if}
      {#if save && !foreign && here}
        <div class="thissave">
          <div class="eyebrow">This save: {save.slot}</div>
          {#if here.copy || here.load.length}
            <button class="btn small primary" onclick={() => fix(here.copy ? [here.copy] : [], here.load)} disabled={writing || applying !== null}>Fix only this save</button>
          {/if}
        </div>
        {#if here.load.includes("recovery")}
          <p class="hint">Its fix is a small script in the game folder. It only acts on a save that cannot load, so it covers the other lost saves too.</p>
        {:else if lost(save) && !gone(save) && inPlace("recovery")}
          <p class="hint">The load fix covers this save. Start the game and load it.</p>
        {/if}
      {/if}

      {#if failure}
        <p class="msg error">{failure}</p>
      {:else if save && !foreign}
        <div class="summary">
          <span><b>{counts.all}</b> {counts.all === 1 ? "finding" : "findings"}</span>
          <span><b>{counts.auto}</b> {counts.auto === 1 ? "fixes itself" : "fix themselves"}</span>
          <span><b>{counts.choice}</b> {counts.choice === 1 ? "needs you" : "need you"}</span>
          <span class="read muted">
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
                  <select class="select small" value={pick(f)} onchange={(e) => (picks[f.class] = e.currentTarget.value)}>
                    <option value="">Leave as is</option>
                    {#each f.candidates as c (c.name)}<option value={c.name}>store.{c.name}, {c.score}% of fields match</option>{/each}
                  </select>
                </label>
                <p class="hint">Your choice applies to every save that has this class.</p>
              {:else}
                <p class="hint">No class in the current script looks like it. An earlier save, or the game's developer, may help.</p>
              {/if}
            {:else if f.kind === "resume_missing"}
              <div class="head">
                <span class="ftitle">{f.steps_back === null ? "The resume point is gone" : "The resume point moved"}</span>
                <span class="tag {t}">{TAG[t]}</span>
              </div>
              {#if f.gone}
                <p>
                  The scene this save stopped in was removed from the game, and none of its recent lines are left, so there is
                  nowhere to resume it. No fix can bring it back. Load an earlier save instead.
                </p>
              {:else if f.steps_back === null}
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
        {#if lostSaves.length && !handled}
          <p class="step">
            <span class="tick">{inPlace("recovery") ? "\u2713" : "1"}</span>
            <span>
              Load fix for {plural(lostSaves.length, "save that lost its place", "saves that lost their place")}.
              {inPlace("recovery") ? "In place." : "One script in the game folder covers them all."}
            </span>
          </p>
        {/if}
        {#if fixable.length}
          <p class="hint">
            {plural(queue.length, "save", "saves")} will get a fixed copy, newest first. Your originals are not touched. Each copy goes in the first free slot.
          </p>
          <div class="queue">
            {#each fixable as s (s.path)}
              {@const step = steps[s.path]}
              <div class="job" class:off={skipped[s.path]}>
                <span class="slot">{s.slot}</span>
                <span class="what">
                  {#each planFor(s) as [from, to] (from)}<span class="code">{from}</span> to <span class="code">store.{to}</span>{/each}
                </span>
                <span class="st" class:bad={step === "failed"}>
                  {#if step === "working"}<Spinner size={12} />{:else if step === "done"}Done{:else if step === "failed"}Failed{:else if skipped[s.path]}Skipped{/if}
                </span>
              </div>
            {/each}
          </div>
        {/if}
        {#if goneSaves && !handled}
          <p class="hint">{plural(goneSaves, "save stopped", "saves stopped")} in a scene the game removed. {goneSaves === 1 ? "It" : "They"} cannot be fixed.</p>
        {/if}
        {#if newerSaves}
          <p class="hint">{plural(newerSaves, "save is", "saves are")} from a newer game version and cannot be fixed here.</p>
        {/if}
        {#if !fixable.length && !pending.length}
          <p class="hint">
            {!scan ? "Waiting for the check to finish." : foreign ? "Pick the right game folder first." : "Nothing left to fix. Start the game and load a save."}
          </p>
        {/if}
        <div class="exp">
          <b>Experimental.</b> Emend repairs what it can. If the story changed a lot between versions, the position in
          the story can still be off. Try a fixed save before you rely on it.
        </div>
        <button class="btn primary" onclick={() => fix([...queue], pending)} disabled={(!queue.length && !pending.length) || writing || applying !== null}>
          {#if writing}<Spinner size={14} /> Fixing...{:else}{queue.length || pending.length ? "Fix all saves" : "Nothing to fix"}{/if}
        </button>
        {#if written && !writing}
          <div class="done">
            <span>Latest copy saved as <b>{written.slot}</b>.</span>
            <button class="btn small" onclick={() => app.open(written!.path)}>Check it in the Editor</button>
          </div>
        {/if}
      </section>
    </aside>
  </div>
{/if}

<style>
  .pickgame { width: 240px; flex: none; }
  .thissave { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .against { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; font-size: 11.5px; }
  .against .muted { overflow-wrap: anywhere; }
  .empty { margin: auto; max-width: 480px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 8px; }
  .empty p { margin: 0; line-height: 1.5; }
  .empty .btn { margin-top: 8px; }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: 240px minmax(0, 1fr) 320px; }
  .saves { min-height: 0; overflow: auto; border-right: 1px solid var(--line); padding: 16px 12px; display: flex; flex-direction: column; gap: 6px; }
  .saves .eyebrow { padding: 0 6px 4px; }
  .save { display: flex; align-items: flex-start; gap: 8px; padding: 6px 8px; border-radius: 10px; border: 1px solid transparent; }
  .save:hover { background: var(--card); }
  .save.on { background: var(--card); border-color: var(--line-strong); }
  .save .check, .check-gap { margin-top: 3px; width: 18px; height: 18px; flex: none; }
  .pick { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 2px; padding: 0; border: 0; background: none; text-align: left; }
  .save .name { display: flex; align-items: center; gap: 8px; font-weight: 600; font-size: 13.5px; }
  .newest { padding: 1px 7px; border-radius: 999px; background: var(--bone); color: var(--on-bone); font-size: 10.5px; font-weight: 700; }
  .count { margin-left: 4px; font-weight: 500; color: var(--muted); }
  .more { align-self: flex-start; margin: 6px 6px 0; }
  .state { display: inline-flex; align-items: center; gap: 6px; }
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

  .card { padding: 16px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 10px; }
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
  section { display: flex; flex-direction: column; gap: 12px; padding: 16px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); }
  .step { display: flex; gap: 8px; font-size: 13px; line-height: 1.5; color: var(--text-soft); }
  .tick { color: var(--progress); }
  .exp { padding: 10px 12px; border-radius: 6px; background: var(--well); font-size: 12px; line-height: 1.5; color: var(--muted); }
  .exp b { color: var(--money); }
  .queue { display: flex; flex-direction: column; border: 1px solid var(--line); border-radius: 10px; overflow: hidden; }
  .job { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: 10px; align-items: center; padding: 8px 10px; border-bottom: 1px solid var(--line-soft); font-size: 12.5px; }
  .job:last-child { border-bottom: 0; }
  .job.off { opacity: 0.5; }
  .job .slot { font-weight: 600; }
  .job .what { color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .job .st { font-size: 12px; color: var(--progress); display: inline-flex; }
  .job .st.bad { color: var(--unsure); }
  .done { display: flex; flex-direction: column; gap: 8px; align-items: flex-start; font-size: 13px; color: var(--progress); }
</style>
