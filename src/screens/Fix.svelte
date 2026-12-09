<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Finding, type FixSave, type FixScan, type Game } from "../lib/api";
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

  const subtitle = $derived(
    [
      game?.name ?? "No Ren'Py game",
      scan?.game_version && `game ${scan.game_version}`,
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
      game's .exe and a folder called game. Emend only reads it.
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
          <span class="mono muted small" class:old={s.version && scan?.game_version && s.version !== scan.game_version}>{versionNote(s)}</span>
          <span class="state" class:bad={work || s.error} class:ok={!s.findings.length && !s.error}>
            {s.error ? "cannot read" : s.findings.length ? plural(s.findings.length, "finding", "findings") : "healthy"}
          </span>
        </button>
      {/each}
    </nav>

    <div class="main">
      {#if failure}
        <p class="msg error">{failure}</p>
      {:else if save}
        <div class="summary">
          <span><b>{counts.all}</b> {counts.all === 1 ? "finding" : "findings"}</span>
          <span><b>{counts.auto}</b> {counts.auto === 1 ? "fixes itself" : "fix themselves"}</span>
          <span><b>{counts.choice}</b> {counts.choice === 1 ? "needs you" : "need you"}</span>
          <span class="read mono muted">
            {loading ? "Reading the script..." : `Read ${plural(scan?.files ?? 0, "script file", "script files")} from the game folder`}{#if scan?.unreadable}, {scan.unreadable} unreadable{/if}
          </span>
          <button class="link" onclick={() => gameDir && load(gameDir, true)} disabled={loading}>Read again</button>
          <button class="link" onclick={locate}>Change folder</button>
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
                  probably refuse to load it. Emend cannot move a save to a new line yet, so an earlier save may be the way back.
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
      {:else if !loading}
        <p class="msg">No Ren'Py saves in this game's folder.</p>
      {/if}
    </div>

    <aside>
      <section>
        <div class="eyebrow">Repair plan</div>
        {#each plan as [from, to] (from)}
          <div class="step"><span class="tick">✓</span><span>Point <span class="code">{from}</span> at <span class="code">store.{to}</span></span></div>
        {:else}
          <p class="hint">{save?.findings.length ? "Nothing here needs a fixed copy." : "Pick a save with findings."}</p>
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
