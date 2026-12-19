<script lang="ts">
  import ScreenHeader from "../lib/ScreenHeader.svelte";
  import GamePicker from "../lib/GamePicker.svelte";
  import Fold from "../lib/Fold.svelte";
  import Spinner from "../lib/Spinner.svelte";
  import { api, errorText, type DowseOut, type DowseRow, type Game, type SaveEntry } from "../lib/api";
  import { delta, grouped, LENS, LENS_ORDER, when } from "../lib/format";
  import { app } from "../lib/store.svelte";

  const SHOWN = 400;

  const games = $derived((app.library?.games ?? []).filter((g) => g.saves.length > 1));

  let gameDir = $state<string | null>(null);
  let beforePath = $state<string | null>(null);
  let afterPath = $state<string | null>(null);
  let result = $state<DowseOut | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let showNoise = $state(false);
  let selected = $state<string | null>(null);
  let valueBefore = $state("");
  let valueAfter = $state("");

  const game = $derived<Game | undefined>(games.find((g) => g.save_dir === gameDir));
  const slots = $derived(game?.saves.filter((s) => s.slot !== "Persistent data") ?? []);
  const saveFor = (p: string | null) => game?.saves.find((s) => s.path === p);

  /** The open save's game first, else the most recently played one. */
  $effect(() => {
    if (gameDir && games.some((g) => g.save_dir === gameDir)) return;
    const open = app.doc && games.find((g) => g.saves.some((s) => s.path === app.doc!.path));
    pickGame((open ?? games[0])?.save_dir ?? null);
  });

  /** Compares the open save with the one before it, or the newest two. */
  function pickGame(dir: string | null) {
    gameDir = dir;
    const list = games.find((g) => g.save_dir === dir)?.saves.filter((s) => s.slot !== "Persistent data") ?? [];
    const at = Math.max(0, list.findIndex((s) => s.path === app.doc?.path));
    afterPath = list[at]?.path ?? null;
    beforePath = list[at + 1]?.path ?? list[at - 1]?.path ?? null;
  }

  $effect(() => {
    const [b, a] = [beforePath, afterPath];
    result = null;
    failure = null;
    selected = null;
    if (!b || !a || b === a) return;
    loading = true;
    api.dowse(b, a).then(
      (r) => {
        if (b === beforePath && a === afterPath) result = r;
      },
      (e) => (failure = errorText(e)),
    ).finally(() => (loading = false));
  });

  const rows = $derived.by(() => {
    const order = (r: DowseRow) => LENS_ORDER.indexOf(r.lens);
    return [...(result?.rows ?? [])].sort((a, b) => order(a) - order(b) || a.name.localeCompare(b.name));
  });
  const visible = $derived(showNoise ? rows : rows.filter((r) => r.lens !== "Noise"));
  const noise = $derived(rows.length - rows.filter((r) => r.lens !== "Noise").length);
  const counts = $derived({
    changed: visible.filter((r) => r.before !== null && r.after !== null).length,
    added: visible.filter((r) => r.before === null).length,
    removed: visible.filter((r) => r.after === null).length,
  });

  function change(r: DowseRow): string {
    if (r.before === null) return "new";
    if (r.after === null) return "gone";
    if (r.kind === "Bool" && /^(true|false)$/.test(r.before)) return r.after === "true" ? "flag on" : "flag off";
    if (r.kind === "Int" || r.kind === "Float") return delta(r.kind, r.before, r.after);
    return r.kind === "Str" ? "text" : "changed";
  }

  function same(text: string | null, wanted: string): boolean {
    if (text === null) return false;
    const w = wanted.trim().replace(/,/g, "");
    const n = Number(w);
    if (w !== "" && Number.isFinite(n) && text !== "" && Number.isFinite(Number(text))) return Number(text) === n;
    return text.trim().toLowerCase() === wanted.trim().toLowerCase();
  }

  /** Rows matching the typed values. An empty box matches anything. */
  const matches = $derived.by(() => {
    const b = valueBefore.trim();
    const a = valueAfter.trim();
    if (!b && !a) return [];
    return rows.filter((r) => (!b || same(r.before, b)) && (!a || same(r.after, a)));
  });

  function note(r: DowseRow): string {
    // Two flags flipping together is normal; two counters moving the same way is not.
    const telling = (r.kind === "Int" || r.kind === "Float") && ![r.before, r.after].every((t) => t === "0" || t === "1");
    const twins = telling ? matches.filter((m) => m !== r && m.before === r.before && m.after === r.after) : [];
    const unnamed = r.lens === "Unsorted" && /^(v_?)?\d+$|^v\d+/i.test(r.name);
    if (twins.length) return `same values as ${twins[0].name}. Linked copy?`;
    if (valueBefore.trim() && valueAfter.trim()) return unnamed ? "exact match, no name" : `exact match, reads as ${LENS[r.lens].label.toLowerCase()}`;
    return `moved ${r.before ?? "nothing"} to ${r.after ?? "nothing"}`;
  }

  /** Where a nested variable lives, such as player_status/events/1 for peculiar_key. */
  function parent(path: string): string {
    const parts = path.split("/").slice(0, -1).filter((p) => p !== "__args__" && p !== "@a" && p !== "_data");
    if (parts[0] === "store") parts.shift();
    return parts.join("/").replace(/~1/g, "/").replace(/~0/g, "~");
  }

  /** Opens the newer save and hands the variable's name to the Profile screen. */
  async function nameIt(r: DowseRow) {
    if (!afterPath || !(await app.open(afterPath))) return;
    app.profileDraft = r.key.trim().replace(/\s+/g, "*");
    app.screen = "profile";
  }

  function swap() {
    [beforePath, afterPath] = [afterPath, beforePath];
  }

  async function openAfter() {
    const after = saveFor(afterPath);
    if (!after) return;
    const name = rows.find((r) => r.path === selected)?.name;
    if (await app.open(after.path)) app.search = name ?? "";
  }

  const narrowing = $derived(!!(valueBefore.trim() || valueAfter.trim()));
  /** Where the user is: 1 picks the saves, 2 reads what moved, 3 narrows it with values. */
  const round = $derived(!result ? 1 : narrowing ? 3 : 2);
  const STEPS = ["Pick two saves", "See what moved", "Narrow with a value"];

  const label = (s: SaveEntry) => `${s.slot}, ${when(s.modified)}`;
</script>

<ScreenHeader title="Dowse" subtitle="Compare two saves and see what moved." back>
  {#snippet actions()}
    {#if saveFor(afterPath)}
      <button class="btn small" onclick={openAfter}>
        Open {saveFor(afterPath)?.slot} in Editor{#if selected}, at {rows.find((r) => r.path === selected)?.name}{/if}
      </button>
    {/if}
  {/snippet}
</ScreenHeader>

{#if !games.length}
  <div class="empty">
    <p class="h">Nothing to compare yet.</p>
    <p class="muted">Dowse needs a game with two or more saves. Add its folder in the Library.</p>
  </div>
{:else}
  <div class="body">
    <div class="main">
      <div class="pick">
        <div class="game">
          <span class="eyebrow">Game</span>
          <GamePicker {games} value={gameDir} pick={pickGame} align="left" />
        </div>
        <label>
          <span class="eyebrow">Before</span>
          <select class="select" bind:value={beforePath}>
            {#each slots as s (s.path)}<option value={s.path}>{label(s)}</option>{/each}
          </select>
        </label>
        <button class="swap" onclick={swap} aria-label="Swap before and after" title="Swap before and after">&#8646;</button>
        <label>
          <span class="eyebrow">After</span>
          <select class="select" bind:value={afterPath}>
            {#each slots as s (s.path)}<option value={s.path}>{label(s)}</option>{/each}
          </select>
        </label>
      </div>

      <ol class="steps" aria-label="Progress">
        {#each STEPS as s, i (s)}
          <li class:done={round > i + 1} class:now={round === i + 1}><span class="n">{round > i + 1 ? "\u2713" : i + 1}</span>{s}</li>
        {/each}
      </ol>

      <div class="stats">
        {#if loading}
          <Spinner size={14} /><span class="muted">Reading both saves</span>
        {:else if result}
          <span><b>{counts.changed}</b> changed</span>
          <span><b>{counts.added}</b> new</span>
          <span><b>{counts.removed}</b> removed</span>
          {#if narrowing}
            <span class="narrow">Narrowed to <b>{matches.length}</b> of {rows.length}</span>
          {/if}
          {#if noise}
            <button class="link" onclick={() => (showNoise = !showNoise)}>
              {showNoise ? "Hide" : "Show"} {noise} engine variable{noise === 1 ? "" : "s"} {showNoise ? "" : "hidden as noise"}
            </button>
          {/if}
        {/if}
      </div>

      <div class="table" role="grid" aria-label="Variables that moved">
        <div class="tr head" role="row">
          <span role="columnheader">Name</span><span role="columnheader">Before</span><span role="columnheader">After</span>
          <span role="columnheader">Change</span><span role="columnheader">Guess</span>
        </div>
        <div class="rows">
          {#if loading}
            {#each [0, 1, 2, 3, 4, 5] as k (k)}<div class="tr skel" aria-hidden="true"><span></span><span></span><span></span><span></span><span></span></div>{/each}
          {:else if failure}
            <p class="msg error">{failure}</p>
          {:else if beforePath && beforePath === afterPath}
            <p class="msg">Pick two different saves.</p>
          {:else if result && !visible.length}
            <p class="msg">Nothing moved between these saves{noise ? " except engine noise" : ""}.</p>
          {/if}
          {#each visible.slice(0, SHOWN) as r (r.path)}
            {@const l = LENS[r.lens]}
            <div
              class="tr"
              role="row"
              tabindex="0"
              aria-selected={selected === r.path}
              class:on={selected === r.path}
              onclick={() => (selected = selected === r.path ? null : r.path)}
              onkeydown={(e) => e.key === "Enter" && (selected = r.path)}
              title={r.path}
            >
              <span class="mono name" role="gridcell">{r.label ?? r.name}{#if parent(r.path)}<span class="in">in {parent(r.path)}</span>{/if}</span>
              <span class="mono val" role="gridcell">{r.before === null ? "" : grouped(r.before)}</span>
              <span class="mono val" role="gridcell">{r.after === null ? "" : grouped(r.after)}</span>
              <span role="gridcell"><span class="chip-change">{change(r)}</span></span>
              <span role="gridcell"><span class="pill" style:color={l.color} style:background={l.wash}>{l.label}</span></span>
            </div>
          {/each}
          {#if visible.length > SHOWN}
            <p class="msg">{visible.length - SHOWN} more. Use value search to narrow them down.</p>
          {/if}
        </div>
      </div>
    </div>

    <aside>
      <section>
        <div class="eyebrow">Value search</div>
        <p class="hint">Know what the number was before and after? Type both and Emend lists every variable that matches.</p>
        <div class="vals">
          <label><span class="hint">Value before</span><input class="field" bind:value={valueBefore} placeholder="12400" /></label>
          <label><span class="hint">Value after</span><input class="field" bind:value={valueAfter} placeholder="12650" /></label>
        </div>
        {#if valueBefore.trim() || valueAfter.trim()}
          <div class="found">
            {#each matches.slice(0, 8) as r (r.path)}
              <div class="hit" class:on={selected === r.path}>
                <button class="hit-main" onclick={() => (selected = r.path)}>
                  <span class="mono">{r.label ?? r.name}</span>
                  <span class="hint">{note(r)}</span>
                </button>
                <button class="btn small" onclick={() => nameIt(r)} title="Add a rule for this variable in the game's profile">Name it</button>
              </div>
            {:else}
              <p class="hint">No variable moved like that. Check the values, or compare saves taken closer together.</p>
            {/each}
            {#if matches.length > 8}<p class="hint">{matches.length - 8} more match.</p>{/if}
          </div>
        {/if}
      </section>

      <Fold title="How Dowse works">
        <ol>
          <li>Save the game as it is now.</li>
          <li>Do one thing in the game, such as buying an item.</li>
          <li>Save again in another slot.</li>
          <li>Compare the two slots here. Only what moved is shown.</li>
        </ol>
      </Fold>
    </aside>
  </div>
{/if}

<style>
  .steps { margin: 0; padding: 0; list-style: none; display: flex; gap: 18px; font-size: 12.5px; color: var(--muted); }
  .steps li { display: flex; align-items: center; gap: 8px; }
  .steps .n { width: 20px; height: 20px; display: grid; place-items: center; border-radius: 50%; border: 1px solid var(--line-strong); font-size: 11px; font-weight: 600; }
  .steps .now { color: var(--text); font-weight: 600; }
  .steps .now .n { background: var(--bone); border-color: var(--bone); color: var(--on-bone); }
  .steps .done .n { background: var(--raised); color: var(--progress); border-color: var(--line-strong); }
  .narrow b { color: var(--text); font-family: var(--mono); font-weight: 500; }
  .skel span { height: 12px; border-radius: 6px; background: var(--raised); opacity: 0.6; animation: pulse 1.2s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.25; } }

  .empty { margin: auto; text-align: center; }
  .empty p { margin: 0 0 6px; }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 320px; }
  .main { min-width: 0; min-height: 0; display: flex; flex-direction: column; padding: 16px 22px; gap: 12px; }
  aside { min-height: 0; overflow: auto; border-left: 1px solid var(--line); padding: 16px; display: flex; flex-direction: column; gap: 14px; }

  .pick { display: flex; align-items: flex-end; gap: 10px; }
  .pick label { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .pick .game { flex: 0.8; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .swap { flex: none; width: 36px; height: 36px; border-radius: 6px; border: 1px solid var(--line-strong); background: none; color: var(--muted); font-size: 16px; }
  .swap:hover { color: var(--text); background: var(--raised); }

  .stats { display: flex; align-items: center; gap: 16px; min-height: 20px; font-size: 13px; color: var(--muted); }
  .stats b { color: var(--text); font-family: var(--mono); font-weight: 500; }
  .link { margin-left: auto; border: 0; background: none; padding: 0; font-size: 12.5px; color: var(--muted); text-decoration: underline; text-underline-offset: 3px; }
  .link:hover { color: var(--text); }

  .table { flex: 1; min-height: 0; display: flex; flex-direction: column; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); overflow: hidden; }
  .rows { flex: 1; min-height: 0; overflow: auto; }
  .tr { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr) minmax(0, 1fr) 110px 110px; gap: 12px; align-items: center; padding: 0 14px; height: 36px; border-bottom: 1px solid var(--line-soft); font-size: 13px; cursor: default; }
  .tr.head { height: 34px; flex: none; font-size: 12px; font-weight: 600; color: var(--muted); background: var(--card); }
  .rows .tr:hover { background: var(--card); }
  .rows .tr.on { background: var(--raised); }
  .name, .val { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .val { color: var(--text-soft); }
  .in { margin-left: 8px; color: var(--faint); font-size: 11.5px; }
  .msg { margin: 0; padding: 16px 14px; font-size: 13px; color: var(--muted); }
  .msg.error { color: #ffd0d0; }

  section { display: flex; flex-direction: column; gap: 10px; padding: 16px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); }
  .hint { margin: 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .vals { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .vals label { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .vals .field { width: 100%; height: 34px; }
  .found { display: flex; flex-direction: column; gap: 6px; }
  .hit { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 10px; border-radius: 5px; border: 1px solid var(--line); background: var(--panel); }
  .hit:hover { border-color: var(--line-strong); }
  .hit.on { border-color: var(--bone); }
  .hit-main { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 2px; padding: 2px 0; border: 0; background: none; text-align: left; }
  .hit-main .mono { font-size: 12.5px; max-width: 100%; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  aside ol { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 6px; font-size: 13px; color: var(--text-soft); }
</style>
