<script lang="ts">
  import { tick } from "svelte";
  import { api, errorText, type Variable } from "../lib/api";
  import { delta, grouped, KIND_LABEL, LENS } from "../lib/format";
  import { app } from "../lib/store.svelte";

  type SortKey = "name" | "kind" | "text" | "path";
  let { rows, smart, readOnly }: { rows: Variable[]; smart: boolean; readOnly: boolean } = $props();

  const ROW = 30;
  let scrollTop = $state(0);
  let height = $state(400);
  let viewport = $state<HTMLDivElement>();
  let editing = $state<string | null>(null);
  let draft = $state("");
  let draftError = $state<string | null>(null);
  let sortKey = $state<SortKey | null>(null);
  let sortDir = $state(1);

  const cols = $derived(smart ? "minmax(130px,1.3fr) minmax(90px,1fr) 100px 140px minmax(0,1.5fr)" : "210px 80px 230px minmax(0,1fr)");

  const sorted = $derived.by(() => {
    if (smart || !sortKey) return rows;
    const k = sortKey;
    const num = (v: Variable) => (v.kind === "Int" || v.kind === "Float" ? Number(v.text) : NaN);
    return rows.slice().sort((a, b) => {
      if (k === "text") {
        const na = num(a), nb = num(b);
        if (!isNaN(na) && !isNaN(nb)) return (na - nb) * sortDir;
      }
      return String(a[k]).localeCompare(String(b[k]), undefined, { numeric: true }) * sortDir;
    });
  });

  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 8));
  const end = $derived(Math.min(sorted.length, Math.ceil((scrollTop + height) / ROW) + 8));
  const visible = $derived(sorted.slice(start, end));

  function sortBy(k: SortKey) {
    if (sortKey === k) sortDir = -sortDir;
    else {
      sortKey = k;
      sortDir = 1;
    }
  }

  function displayName(v: Variable) {
    return v.label ? `${v.label}` : v.name;
  }

  function current(v: Variable) {
    return app.stagedFor(v.path)?.to ?? v.text;
  }

  function select(v: Variable) {
    app.selected = v.path;
  }

  async function startEdit(v: Variable) {
    if (!v.editable || readOnly) return;
    select(v);
    if (v.kind === "Bool") {
      app.stage(v, current(v) === "true" ? "false" : "true");
      return;
    }
    editing = v.path;
    draft = current(v);
    draftError = null;
    await tick();
    const input = viewport?.querySelector<HTMLInputElement>("input.field");
    input?.focus();
    input?.select();
  }

  async function commit(v: Variable) {
    if (editing !== v.path) return;
    try {
      const normalized = await api.checkValue(app.doc!.session, v.path, draft);
      app.stage(v, normalized);
      editing = null;
      focusRow(v.path);
    } catch (e) {
      draftError = errorText(e);
    }
  }

  function cancel(v: Variable) {
    editing = null;
    focusRow(v.path);
  }

  async function focusRow(path: string) {
    await tick();
    viewport?.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"]`)?.focus();
  }

  function moveTo(i: number) {
    const v = sorted[Math.max(0, Math.min(sorted.length - 1, i))];
    if (!v || !viewport) return;
    select(v);
    const top = sorted.indexOf(v) * ROW;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + ROW > viewport.scrollTop + height) viewport.scrollTop = top + ROW - height;
    focusRow(v.path);
  }

  function rowKey(e: KeyboardEvent, v: Variable, i: number) {
    if (editing) return;
    const page = Math.floor(height / ROW);
    const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page };
    if (e.key in moves) {
      e.preventDefault();
      moveTo(i + moves[e.key]);
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      moveTo(e.key === "Home" ? 0 : sorted.length - 1);
    } else if (e.key === "Enter" || e.key === "F2" || (e.key === " " && v.kind === "Bool")) {
      e.preventDefault();
      startEdit(v);
    } else if ((e.key === "Delete" || e.key === "Backspace") && app.stagedFor(v.path)) {
      e.preventDefault();
      app.unstage(v.path);
    }
  }

  // Keep the selected row in view when filters change.
  $effect(() => {
    void rows;
    if (viewport && scrollTop > sorted.length * ROW) viewport.scrollTop = 0;
  });
</script>

<div class="grid" role="grid" aria-rowcount={sorted.length} aria-readonly={readOnly}>
  <div class="row head" role="row" style:grid-template-columns={cols}>
    {#if smart}
      {#each ["Name", "Value", "Lens", "Confidence", "Why"] as h (h)}<span role="columnheader">{h}</span>{/each}
    {:else}
      {#each [["name", "Name"], ["kind", "Type"], ["text", "Value"], ["path", "Path"]] as [k, h] (k)}
        <button
          role="columnheader"
          aria-sort={sortKey === k ? (sortDir > 0 ? "ascending" : "descending") : "none"}
          onclick={() => sortBy(k as SortKey)}
          >{h}{#if sortKey === k}<span class="arrow">{sortDir > 0 ? "▲" : "▼"}</span>{/if}</button>
      {/each}
    {/if}
  </div>
  <div class="viewport" bind:this={viewport} bind:clientHeight={height} onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}>
    <div style:height="{sorted.length * ROW}px" style:position="relative">
      {#each visible as v, j (v.path)}
        {@const i = start + j}
        {@const s = app.stagedFor(v.path)}
        {@const lens = LENS[v.lens]}
        <div
          class="row"
          class:edited={!!s}
          class:sel={app.selected === v.path}
          role="row"
          tabindex={app.selected === v.path || (!app.selected && i === 0) ? 0 : -1}
          aria-rowindex={i + 1}
          aria-selected={app.selected === v.path}
          data-path={v.path}
          style:top="{i * ROW}px"
          style:grid-template-columns={cols}
          onclick={() => select(v)}
          onkeydown={(e) => rowKey(e, v, i)}
        >
          <div class="cell name" role="gridcell" title={v.label ? `${v.label} (${v.path})` : v.path}>
            {#if smart}<span class="dot" style:background={lens.color}></span>{/if}
            <span class="clip">{displayName(v)}</span>
          </div>
          {#if !smart}<div class="cell muted" role="gridcell">{KIND_LABEL[v.kind]}</div>{/if}
          <div class="cell value" role="gridcell">
            {#if editing === v.path}
              <input
                class="field"
                bind:value={draft}
                aria-label="New value for {v.name}"
                aria-invalid={draftError ? "true" : "false"}
                title={draftError ?? ""}
                onkeydown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter") commit(v);
                  if (e.key === "Escape") cancel(v);
                }}
                onblur={() => editing === v.path && !draftError && commit(v)}
              />
            {:else}
              <button
                class="val"
                class:locked={!v.editable || readOnly}
                class:hl={!!s}
                tabindex="-1"
                title={v.editable && !readOnly ? (v.kind === "Bool" ? "Click to toggle" : "Click to edit") : "Not editable"}
                onclick={() => startEdit(v)}
              ><span class="clip">{v.kind === "Str" && v.editable ? `"${current(v)}"` : grouped(current(v))}</span></button>
              {#if s}<span class="chip-change">{delta(v.kind, s.from, s.to)}</span>{/if}
            {/if}
          </div>
          {#if smart}
            <div class="cell" role="gridcell"><span class="pill" style:color={lens.color} style:background={lens.wash}>{lens.label}</span></div>
            <div class="cell" role="gridcell">
              <span class="meter" aria-hidden="true"><span style:width="{v.confidence}%"></span></span>
              <span class="muted">{v.confidence}%</span>
            </div>
            <div class="cell why" role="gridcell"><span class="clip">{v.reasons.find((r) => r.lens === v.leaning)?.text ?? ""}</span></div>
          {:else}
            <div class="cell muted" role="gridcell"><span class="clip">{v.path}</span></div>
          {/if}
        </div>
      {/each}
    </div>
    {#if sorted.length === 0}
      <div class="nothing muted">No variables match.</div>
    {/if}
  </div>
</div>
{#if editing && draftError}
  <div class="error" role="alert">{draftError}. Press Escape to cancel.</div>
{/if}

<style>
  .grid { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .row { display: grid; align-items: center; height: 30px; padding: 0 22px; border-bottom: 1px solid var(--line-soft); font-family: var(--mono); font-size: 12.5px; }
  .viewport .row { position: absolute; left: 0; right: 0; cursor: default; }
  .viewport .row:hover { background: rgba(38, 45, 72, 0.5); }
  .row.sel { background: var(--raised); }
  .viewport .row.sel:hover { background: var(--raised); }
  .row.edited { box-shadow: inset 3px 0 0 var(--butter); background: var(--butter-wash); }
  .row:focus-visible { outline: 2px solid var(--bone); outline-offset: -2px; border-radius: 0; }
  .head { flex: none; background: var(--panel); border-bottom-color: var(--line); font-family: var(--sans); font-size: 12px; font-weight: 600; color: var(--muted); }
  .head button { all: unset; cursor: pointer; display: inline-flex; gap: 6px; align-items: center; justify-self: start; border-radius: 4px; }
  .head button:hover { color: var(--text); }
  .head button:focus-visible { outline: 2px solid var(--bone); outline-offset: 2px; }
  .arrow { font-size: 8px; }
  .viewport { flex: 1; min-height: 0; overflow-y: auto; position: relative; }
  .cell { display: flex; align-items: center; gap: 8px; min-width: 0; padding-right: 12px; }
  .name { font-weight: 500; }
  .clip { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dot { width: 8px; height: 8px; border-radius: 2px; flex: none; }
  .val { all: unset; min-width: 0; display: flex; cursor: text; border-radius: 4px; padding: 1px 3px; margin-left: -3px; }
  .val:hover:not(.locked) { background: var(--line); }
  .val.locked { color: var(--muted); cursor: default; }
  .val.hl { color: var(--butter); font-weight: 500; }
  .value .field { width: 100%; height: 24px; }
  .meter { width: 80px; height: 8px; border-radius: 2px; background: var(--line); overflow: hidden; flex: none;
    -webkit-mask-image: repeating-linear-gradient(90deg, #000 0 14px, transparent 14px 16px);
    mask-image: repeating-linear-gradient(90deg, #000 0 14px, transparent 14px 16px); }
  .meter span { display: block; height: 8px; background: var(--text-soft); }
  .why { font-family: var(--sans); font-size: 12px; color: var(--muted); }
  .nothing { padding: 24px 22px; font-size: 13px; }
  .error { flex: none; padding: 6px 22px; font-size: 12px; color: var(--unsure); background: #2a1d2a; border-top: 1px solid #44303f; }
</style>
