<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Kind, type Lens, type SaveEntry, type Variable } from "../lib/api";
  import { initial, LENS, LENS_ORDER, type LensFilter } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import LensCards from "./LensCards.svelte";
  import SidePanel from "./SidePanel.svelte";
  import VarTable from "./VarTable.svelte";

  type TypeFilter = "all" | "int" | "bool" | "str" | "other" | "changed";

  let typeFilter = $state<TypeFilter>("all");
  let lensFilter = $state<LensFilter>("All");
  let showNoise = $state(false);
  let siblings = $state<SaveEntry[]>([]);

  const doc = $derived(app.doc);
  const labels = $derived(app.library?.labels ?? {});
  const vars = $derived(doc?.variables ?? []);
  const smart = $derived(app.mode === "smart");

  const kindGroup = (k: Kind): Exclude<TypeFilter, "all" | "changed"> =>
    k === "Int" ? "int" : k === "Bool" ? "bool" : k === "Str" ? "str" : "other";

  const counts = $derived.by(() => {
    const c = { int: 0, bool: 0, str: 0, other: 0 };
    for (const v of vars) c[kindGroup(v.kind)]++;
    return c;
  });

  const lensCounts = $derived.by(() => {
    const c = Object.fromEntries(LENS_ORDER.map((l) => [l, 0])) as Record<Lens, number>;
    for (const v of vars) c[v.lens]++;
    return c;
  });

  function matches(v: Variable, q: string) {
    return v.path.toLowerCase().includes(q) || (v.label?.toLowerCase().includes(q) ?? false) || v.text.toLowerCase().includes(q);
  }

  const rows = $derived.by(() => {
    const q = app.search.trim().toLowerCase();
    let list = q ? vars.filter((v) => matches(v, q)) : vars;
    if (smart) {
      if (lensFilter !== "All") list = list.filter((v) => v.lens === lensFilter);
      else if (!showNoise) list = list.filter((v) => v.lens !== "Noise");
      const order = (l: Lens) => LENS_ORDER.indexOf(l);
      return list.slice().sort((a, b) => order(a.lens) - order(b.lens) || b.confidence - a.confidence);
    }
    if (typeFilter === "changed") return list.filter((v) => app.stagedFor(v.path));
    if (typeFilter !== "all") return list.filter((v) => kindGroup(v.kind) === typeFilter);
    return list;
  });

  const chips = $derived<[TypeFilter, string, number][]>([
    ["all", "All", vars.length],
    ["int", "Integers", counts.int],
    ["bool", "Booleans", counts.bool],
    ["str", "Strings", counts.str],
    ["other", "Other", counts.other],
    ["changed", "Changed", app.staged.length],
  ]);

  const pct = (n: number) => (vars.length ? (n / vars.length) * 100 : 0);

  $effect(() => {
    const session = doc?.session;
    if (!session) return;
    api.siblingSaves(session).then((s) => (siblings = s), () => (siblings = []));
  });

  onMount(() => {
    const timer = setInterval(async () => {
      if (!app.doc) return;
      const running = await api.gameRunning(app.doc.session).catch(() => null);
      if (app.doc && app.doc.running !== running) app.doc.running = running;
    }, 5000);
    return () => clearInterval(timer);
  });

  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey && e.key === "Enter" && app.staged.length && !doc?.read_only) {
      e.preventDefault();
      app.screen = "review";
    }
  }

  const MAX_CHIPS = 7;

  /** The newest saves, always including the one that is open. */
  const slotChips = $derived.by(() => {
    const first = siblings.slice(0, MAX_CHIPS);
    const current = siblings.find((s) => s.path === doc?.path);
    if (current && !first.includes(current)) first[first.length - 1] = current;
    return first;
  });

  /** A short chip label: "3", "2-3", "A1", "Q2", "P", or the custom name. */
  function siblingLabel(s: SaveEntry) {
    const slot = s.slot.replace(/ \([^)]*\)$/, "");
    let m: RegExpMatchArray | null;
    if ((m = slot.match(/^Slot (\d+)$/))) return m[1];
    if ((m = slot.match(/^Page (\d+), slot (\d+)$/))) return `${m[1]}-${m[2]}`;
    if ((m = slot.match(/^(Auto|Quick|Reload) (\d+)$/))) return `${m[1][0]}${m[2]}`;
    if (slot === "Persistent data") return "P";
    if (slot === "Autosave") return "A";
    return slot;
  }
</script>

<svelte:window onkeydown={onKey} />

{#if !doc}
  <div class="empty">
    <p class="h">No save is open.</p>
    <p class="muted">Pick a save in the Library, open a file, or drop one on this window.</p>
    <button class="btn primary" onclick={() => (app.screen = "library")}>Go to the Library</button>
  </div>
{:else}
  <div class="sub">
    <div class="tile">{initial(doc.game.name)}</div>
    <div class="title">
      <span class="h">{doc.game.name}</span>
      <span class="mono muted">
        {doc.info.engine} / {doc.info.container} / {doc.slot}{labels[doc.path]?.name ? `: ${labels[doc.path].name}` : ""}
      </span>
    </div>
    {#if siblings.length > 1}
      <div class="slots" aria-label="Other saves of this game">
        {#each slotChips as s (s.path)}
          <button
            class="slot"
            class:on={s.path === doc.path}
            title="{s.slot} ({s.file_name}){labels[s.path]?.name ? `: ${labels[s.path].name}` : ''}"
            aria-label="Open {s.slot}"
            aria-current={s.path === doc.path ? "true" : undefined}
            onclick={() => s.path !== doc.path && app.open(s.path)}>{siblingLabel(s)}</button>
        {/each}
        {#if siblings.length > slotChips.length}
          <button class="slot more" title="See all {siblings.length} saves in the Library" onclick={() => (app.screen = "library")}
            >+{siblings.length - slotChips.length}</button>
        {/if}
      </div>
    {/if}
    {#if doc.read_only}<span class="pill ro" title={doc.read_only}>Read only</span>{/if}
    <div class="toggle" role="radiogroup" aria-label="View">
      <button role="radio" aria-checked={!smart} class:on={!smart} onclick={() => (app.mode = "classic")}>Classic</button>
      <button role="radio" aria-checked={smart} class:on={smart} onclick={() => (app.mode = "smart")}>Smart</button>
    </div>
  </div>

  <div class="strip" class:smart>
    {#if smart}
      <LensCards {vars} bind:filter={lensFilter} />
    {:else}
      <div class="chips" role="tablist" aria-label="Filter by type">
        {#each chips as [id, label, n] (id)}
          <button role="tab" aria-selected={typeFilter === id} class:on={typeFilter === id} onclick={() => (typeFilter = id)}>
            {label} <span class="mono">{n}</span>
          </button>
        {/each}
      </div>
      <div class="typebar" aria-hidden="true">
        <span style:width="{pct(counts.int)}%" style:background="#5A6385"></span>
        <span style:width="{pct(counts.bool)}%" style:background="#3C4568"></span>
        <span style:width="{pct(counts.str)}%" style:background="#2C3350"></span>
        <span class="rest"></span>
      </div>
      <div class="legend mono">
        <span>integers {counts.int}</span><span>booleans {counts.bool}</span><span>strings {counts.str}</span><span>other {counts.other}</span>
        <span class="right">every variable in the save is listed</span>
      </div>
    {/if}
  </div>

  <div class="work">
    <div class="tablecol">
      <VarTable {rows} {smart} readOnly={!!doc.read_only} />
      <footer>
        <span>{doc.running ? `game is running: ${doc.running}` : "no game process found"}</span>
        {#if smart}
          <span class="minor">
            {#each ["Stats", "Items", "Noise"] as const as l (l)}
              <button class:on={lensFilter === l} onclick={() => (lensFilter = lensFilter === l ? "All" : l)}>
                {LENS[l].label} {lensCounts[l]}
              </button>
            {/each}
            {#if lensFilter === "All"}
              <label class="noise"><input type="checkbox" class="check tiny" bind:checked={showNoise} /> show noise</label>
            {/if}
          </span>
        {/if}
        <span class="right">{vars.length} variables / {app.staged.length} staged</span>
      </footer>
    </div>
    <SidePanel />
  </div>
{/if}

<style>
  .empty { margin: auto; text-align: center; display: flex; flex-direction: column; gap: 6px; align-items: center; }
  .empty p { margin: 0; }
  .empty .btn { margin-top: 12px; }
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 14px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .tile { width: 34px; height: 34px; flex: none; border-radius: 10px; background: linear-gradient(135deg, #343c5e, #232943); border: 1px solid #3c4568; display: grid; place-items: center; font-weight: 700; font-size: 15px; color: var(--text-soft); }
  .title { display: flex; flex-direction: column; line-height: 1.25; min-width: 0; max-width: 300px; flex-shrink: 0; }
  .title span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .slots { display: flex; gap: 4px; margin-left: 8px; min-width: 0; overflow: hidden; }
  .slot { flex: none; min-width: 28px; max-width: 120px; height: 28px; padding: 0 7px; border-radius: 8px; font-family: var(--mono); font-size: 12px; line-height: 26px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--muted); border: 1px solid var(--line); background: none; }
  .slot.more { border-style: dashed; }
  .slot:hover { color: var(--text); border-color: var(--line-strong); }
  .slot.on { color: var(--bone); border-color: var(--bone); background: rgba(236, 232, 220, 0.1); font-weight: 500; }
  .ro { color: var(--butter); background: var(--butter-wash); }
  .toggle { margin-left: auto; display: flex; padding: 3px; border-radius: 11px; background: var(--well); border: 1px solid var(--line); }
  .toggle button { border: 0; border-radius: 8px; padding: 6px 18px; font-weight: 600; font-size: 13px; background: transparent; color: var(--muted); }
  .toggle button:hover:not(.on) { color: var(--text); }
  .toggle button.on { background: var(--bone); color: var(--on-bone); }
  .strip { height: 124px; flex: none; padding: 14px 22px; border-bottom: 1px solid var(--line); display: flex; flex-direction: column; justify-content: space-between; }
  .strip.smart { padding: 12px 22px; }
  .chips { display: flex; gap: 8px; }
  .chips button { padding: 6px 14px; border-radius: 9px; font-size: 12.5px; font-weight: 500; border: 0; background: var(--plan); color: var(--text-soft); }
  .chips button:hover:not(.on) { background: var(--raised); }
  .chips button.on { background: var(--bone); color: var(--on-bone); }
  .chips .mono { font-size: 11px; opacity: 0.7; margin-left: 4px; }
  .typebar { display: flex; height: 10px; border-radius: 3px; overflow: hidden; gap: 2px; }
  .typebar .rest { flex: 1; background: #2a3050; }
  .legend { display: flex; gap: 18px; font-size: 11px; color: var(--muted); }
  .right { margin-left: auto; }
  .work { flex: 1; min-height: 0; display: flex; }
  .tablecol { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  footer { height: 30px; flex: none; display: flex; align-items: center; gap: 18px; padding: 0 22px; border-top: 1px solid var(--line); background: var(--well); font-family: var(--mono); font-size: 11px; color: var(--muted); }
  .minor { display: flex; gap: 6px; align-items: center; }
  .minor button { border: 0; background: none; color: var(--muted); font-family: var(--mono); font-size: 11px; padding: 2px 6px; border-radius: 5px; }
  .minor button:hover { color: var(--text); }
  .minor button.on { background: var(--raised); color: var(--text); }
  .noise { display: flex; gap: 6px; align-items: center; cursor: pointer; margin-left: 6px; }
  .check.tiny { width: 14px; height: 14px; border-radius: 4px; border-width: 1.5px; }
  .check.tiny:checked::after { width: 7px; height: 4px; border-width: 0 0 2px 2px; }
</style>
