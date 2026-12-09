<script lang="ts">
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

  function swap() {
    [beforePath, afterPath] = [afterPath, beforePath];
  }

  async function openAfter() {
    const after = saveFor(afterPath);
    if (!after) return;
    const name = rows.find((r) => r.path === selected)?.name;
    if (await app.open(after.path)) app.search = name ?? "";
  }

  const label = (s: SaveEntry) => `${s.slot}, ${when(s.modified)}`;
</script>

<div class="sub">
  <div class="title">
    <span class="h">Dowse</span>
    <span class="mono muted">compare two saves and see what moved</span>
  </div>
  {#if saveFor(afterPath)}
    <button class="btn small open" onclick={openAfter}>
      Open {saveFor(afterPath)?.slot} in Editor{#if selected}, at {rows.find((r) => r.path === selected)?.name}{/if}
    </button>
  {/if}
</div>

{#if !games.length}
  <div class="empty">
    <p class="h">Nothing to compare yet.</p>
    <p class="muted">Dowse needs a game with two or more saves. Add its folder in the Library.</p>
  </div>
{:else}
  <div class="body">
    <div class="main">
      <div class="pick">
        <label class="game">
          <span class="eyebrow">Game</span>
          <select class="select" value={gameDir} onchange={(e) => pickGame(e.currentTarget.value)}>
            {#each games as g (g.save_dir)}<option value={g.save_dir}>{g.name}</option>{/each}
          </select>
        </label>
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

      <div class="stats">
        {#if loading}
          <span class="muted">Reading both saves...</span>
        {:else if result}
          <span><b>{counts.changed}</b> changed</span>
          <span><b>{counts.added}</b> new</span>
          <span><b>{counts.removed}</b> removed</span>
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
          {#if failure}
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
              <button class="hit" class:on={selected === r.path} onclick={() => (selected = r.path)}>
                <span class="mono">{r.label ?? r.name}</span>
                <span class="hint">{note(r)}</span>
              </button>
            {:else}
              <p class="hint">No variable moved like that. Check the values, or compare saves taken closer together.</p>
            {/each}
            {#if matches.length > 8}<p class="hint">{matches.length - 8} more match.</p>{/if}
          </div>
        {/if}
      </section>

      <section>
        <div class="eyebrow">How Dowse works</div>
        <ol>
          <li>Save the game as it is now.</li>
          <li>Do one thing in the game, such as buying an item.</li>
          <li>Save again in another slot.</li>
          <li>Compare the two slots here. Only what moved is shown.</li>
        </ol>
      </section>
    </aside>
  </div>
{/if}

<style>
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 14px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .title { display: flex; flex-direction: column; line-height: 1.25; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; }
  .open { margin-left: auto; }
  .empty { margin: auto; text-align: center; }
  .empty p { margin: 0 0 6px; }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 320px; }
  .main { min-width: 0; min-height: 0; display: flex; flex-direction: column; padding: 16px 22px; gap: 12px; }
  aside { min-height: 0; overflow: auto; border-left: 1px solid var(--line); padding: 16px; display: flex; flex-direction: column; gap: 14px; }

  .pick { display: flex; align-items: flex-end; gap: 10px; }
  .pick label { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .pick .game { flex: 0.8; }
  .select {
    appearance: none; -webkit-appearance: none; width: 100%; height: 36px; padding: 0 32px 0 12px; border-radius: 10px;
    border: 1px solid var(--line-strong); background-color: var(--card); color: var(--text); font-size: 13px;
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='6'%3E%3Cpath d='M1 1l4 4 4-4' fill='none' stroke='%238a93b5' stroke-width='1.6'/%3E%3C/svg%3E");
    background-repeat: no-repeat; background-position: right 12px center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .select:hover { border-color: var(--faint); }
  .select:focus-visible { outline: none; border-color: var(--bone); box-shadow: 0 0 0 1px var(--bone); }
  .select option { background: var(--card); color: var(--text); }
  .swap { flex: none; width: 36px; height: 36px; border-radius: 10px; border: 1px solid var(--line-strong); background: none; color: var(--muted); font-size: 16px; }
  .swap:hover { color: var(--text); background: var(--raised); }

  .stats { display: flex; align-items: center; gap: 16px; min-height: 20px; font-size: 13px; color: var(--muted); }
  .stats b { color: var(--text); font-family: var(--mono); font-weight: 500; }
  .link { margin-left: auto; border: 0; background: none; padding: 0; font-size: 12.5px; color: var(--muted); text-decoration: underline; text-underline-offset: 3px; }
  .link:hover { color: var(--text); }

  .table { flex: 1; min-height: 0; display: flex; flex-direction: column; border: 1px solid var(--line); border-radius: 12px; background: var(--panel); overflow: hidden; }
  .rows { flex: 1; min-height: 0; overflow: auto; }
  .tr { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr) minmax(0, 1fr) 110px 110px; gap: 12px; align-items: center; padding: 0 14px; height: 36px; border-bottom: 1px solid var(--line-soft); font-size: 13px; cursor: default; }
  .tr.head { height: 34px; flex: none; font-size: 11px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); background: var(--card); }
  .rows .tr:hover { background: var(--card); }
  .rows .tr.on { background: var(--raised); }
  .name, .val { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .val { color: var(--text-soft); }
  .in { margin-left: 8px; color: var(--faint); font-size: 11.5px; }
  .msg { margin: 0; padding: 16px 14px; font-size: 13px; color: var(--muted); }
  .msg.error { color: #ffd0d0; }

  section { display: flex; flex-direction: column; gap: 10px; padding: 16px; border-radius: 14px; background: var(--card); border: 1px solid var(--line); }
  .hint { margin: 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .vals { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .vals label { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .vals .field { width: 100%; height: 34px; }
  .found { display: flex; flex-direction: column; gap: 6px; }
  .hit { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; padding: 8px 10px; border-radius: 9px; border: 1px solid var(--line); background: var(--panel); text-align: left; }
  .hit:hover { border-color: var(--line-strong); }
  .hit.on { border-color: var(--bone); }
  .hit .mono { font-size: 12.5px; }
  ol { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 6px; font-size: 13px; color: var(--text-soft); }
</style>
