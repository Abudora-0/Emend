<script lang="ts">
  import { api, errorText, type Backup, type Layer } from "../lib/api";
  import { bytes, KIND_LABEL, LENS, when } from "../lib/format";
  import { app } from "../lib/store.svelte";

  let tab = $state<"changes" | "inspect" | "history">("changes");
  let history = $state<Backup[]>([]);

  const doc = $derived(app.doc!);
  const sel = $derived(doc.variables.find((v) => v.path === app.selected));
  const included = $derived(app.staged.length);

  const LAYER: Record<Layer, string> = {
    Profile: "you",
    GameNames: "game names",
    NameTokens: "name",
    ValueShape: "value",
    Grouping: "group",
  };

  $effect(() => {
    if (app.selected) tab = "inspect";
  });

  $effect(() => {
    if (tab !== "history") return;
    const path = doc.path;
    api.backups().then((all) => (history = all.filter((b) => b.source === path)), () => (history = []));
  });

  function review() {
    if (included && !doc.read_only) app.screen = "review";
  }

  async function restore(b: Backup) {
    const n = app.staged.length;
    const lost = n ? ` The ${n} staged change${n === 1 ? "" : "s"} will be dropped.` : "";
    const text = `The save from ${when(b.created)} replaces ${doc.file_name}. The current file is backed up first, so this can be undone.${lost}`;
    if (!(await app.ask("Restore this save?", text, "Restore"))) return;
    try {
      await api.restoreBackup(b.path);
      app.staged = [];
      await app.open(doc.path);
      app.notify("ok", `Restored ${doc.file_name}.`);
      app.refreshLibrary();
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function discard() {
    const n = app.staged.length;
    if (n && (await app.ask("Discard all changes?", `${n} staged change${n === 1 ? "" : "s"} will be dropped. The save is not touched.`, "Discard", true))) {
      app.staged = [];
    }
  }
</script>

<aside aria-label="Changes and details">
  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === "changes"} class:on={tab === "changes"} onclick={() => (tab = "changes")}>Changes {app.staged.length}</button>
    <button role="tab" aria-selected={tab === "inspect"} class:on={tab === "inspect"} onclick={() => (tab = "inspect")}>Inspect</button>
    <button role="tab" aria-selected={tab === "history"} class:on={tab === "history"} onclick={() => (tab = "history")}>History</button>
  </div>

  <div class="pane" role="tabpanel">
    {#if tab === "changes"}
      {#if doc.read_only}
        <div class="note warn">Opened read-only. {doc.read_only}</div>
      {/if}
      {#if app.staged.length === 0}
        <p class="muted hint">No changes yet. Click a value to edit it, or press Enter on a row. Booleans toggle with a click or Space.</p>
      {:else}
        <ol class="timeline">
          {#each app.staged as s (s.path)}
            {@const l = LENS[s.variable.lens]}
            <li>
              <span class="pin" aria-hidden="true"></span>
              <div class="t-head">
                <span class="mono t-name">{s.variable.label ?? s.variable.name}</span>
                <button class="link" aria-label="Undo the change to {s.variable.name}" onclick={() => app.unstage(s.path)}>Undo</button>
              </div>
              <div class="diff mono">
                <span class="old"><s>{s.from}</s></span><span class="to">to</span><span class="new">{s.to}</span>
              </div>
              <div class="t-note">{l.label}{s.variable.lens !== "Unsorted" ? `, ${s.variable.confidence}% sure` : ""}</div>
            </li>
          {/each}
        </ol>
      {/if}
    {:else if tab === "inspect"}
      {#if sel}
        <div class="inspect">
          <div class="mono i-name">{sel.label ?? sel.name}</div>
          <dl>
            <dt>Path</dt><dd class="mono">{sel.path}</dd>
            <dt>Type</dt><dd class="mono">{KIND_LABEL[sel.kind]}{sel.meta ? ` / ${sel.meta}` : ""}</dd>
            <dt>Value</dt><dd class="mono">{sel.text}</dd>
            {#if sel.origin}<dt>Origin</dt><dd class="mono">{sel.origin.file} bytes {sel.origin.start} to {sel.origin.end}</dd>{/if}
            <dt>Lens</dt>
            <dd>
              <span class="pill" style:color={LENS[sel.lens].color} style:background={LENS[sel.lens].wash}>{LENS[sel.lens].label}</span>
              <span class="mono muted">{sel.confidence}%</span>
              {#if sel.lens === "Unsorted" && sel.leaning !== "Unsorted"}<span class="muted small">leans {LENS[sel.leaning].label}</span>{/if}
            </dd>
            {#if sel.group}<dt>Group</dt><dd class="mono">{sel.group}</dd>{/if}
          </dl>
          <div class="eyebrow">Why</div>
          <ul class="reasons">
            {#each sel.reasons as r, i (i)}
              <li><span class="layer">{LAYER[r.layer]}</span><span>{r.text}</span><span class="r-lens" style:color={LENS[r.lens].color}>{LENS[r.lens].label}</span></li>
            {/each}
          </ul>
          <p class="muted small">A guess only decides where a variable is shown. It never changes the save.</p>
        </div>
      {:else}
        <p class="muted hint">Select a row to see its path, encoding and the reasons behind its lens.</p>
      {/if}
    {:else}
      <div class="eyebrow">Restore points for this save</div>
      {#each history as b (b.path)}
        <div class="hist">
          <span>{when(b.created)}</span>
          <span class="mono muted">{bytes(b.size)}</span>
          <button class="btn small" disabled={!!doc.read_only} onclick={() => restore(b)}>Restore</button>
        </div>
      {:else}
        <p class="muted hint">None yet. A backup is made before every write.</p>
      {/each}
      {#if app.writes.length}
        <div class="eyebrow gap">Written this session</div>
        {#each app.writes as w (w.at)}
          <div class="hist"><span>{new Date(w.at).toLocaleTimeString()}</span><span class="muted">{w.changed} changed</span></div>
        {/each}
      {/if}
    {/if}
  </div>

  <div class="foot">
    <div class="plan">
      <div><span>Backup</span><span class="mono ok">{doc.file_name}, {bytes(doc.size)}</span></div>
      <div><span>Read back after write</span><span class="mono ok">on</span></div>
      <div><span>Game running</span><span class="mono" class:ok={!doc.running} class:bad={!!doc.running}>{doc.running ?? "not found"}</span></div>
    </div>
    <button class="btn primary write" disabled={!included || !!doc.read_only} onclick={review}>
      Review and write <span class="kbd">Ctrl Enter</span>
    </button>
    <button class="btn" disabled={!app.staged.length} onclick={discard}>Discard all</button>
  </div>
</aside>

<style>
  aside { width: 320px; flex: none; display: flex; flex-direction: column; border-left: 1px solid var(--line); background: var(--panel); }
  .tabs { display: flex; height: 44px; flex: none; border-bottom: 1px solid var(--line); }
  .tabs button { flex: 1; border: 0; background: none; font-size: 13px; font-weight: 600; color: var(--muted); }
  .tabs button:hover { color: var(--text); }
  .tabs button.on { color: var(--text); box-shadow: inset 0 -2px 0 var(--bone); }
  .pane { flex: 1; min-height: 0; overflow-y: auto; padding: 18px 20px 8px; }
  .hint { font-size: 12.5px; line-height: 1.55; margin: 0; }
  .note { padding: 10px 12px; border-radius: 10px; font-size: 12px; line-height: 1.5; margin-bottom: 14px; }
  .note.warn { background: var(--butter-wash); color: var(--butter); }
  .timeline { list-style: none; margin: 0; padding: 0; position: relative; }
  .timeline::before { content: ""; position: absolute; left: 5px; top: 8px; bottom: 24px; width: 2px; background: var(--line-strong); }
  .timeline li { position: relative; padding: 0 0 16px 28px; }
  .pin { position: absolute; left: 0; top: 3px; width: 12px; height: 12px; border-radius: 50%; background: var(--butter); box-shadow: 0 0 0 4px var(--panel); }
  .t-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; }
  .t-name { font-size: 13px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link { border: 0; background: none; color: var(--muted); font-size: 11.5px; padding: 1px 4px; border-radius: 5px; }
  .link:hover { color: var(--text); text-decoration: underline; }
  .diff { margin-top: 6px; display: flex; align-items: center; gap: 8px; font-size: 13px; min-width: 0; }
  .diff .old { padding: 2px 8px; border-radius: 6px; background: var(--raised); color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 40%; }
  .diff .to { color: var(--faint); }
  .diff .new { padding: 2px 8px; border-radius: 6px; background: var(--butter-wash); color: var(--butter); font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .t-note { margin-top: 5px; font-size: 11.5px; color: var(--muted); }
  .i-name { font-size: 15px; font-weight: 500; margin-bottom: 10px; word-break: break-all; }
  dl { display: grid; grid-template-columns: 64px 1fr; gap: 6px 10px; margin: 0 0 16px; font-size: 12px; }
  dt { color: var(--muted); }
  dd { margin: 0; word-break: break-all; display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .reasons { list-style: none; padding: 0; margin: 8px 0 12px; display: flex; flex-direction: column; gap: 6px; font-size: 12px; }
  .reasons li { display: flex; gap: 8px; align-items: baseline; }
  .layer { font-family: var(--mono); font-size: 10.5px; padding: 1px 6px; border-radius: 5px; border: 1px solid var(--line-strong); color: var(--muted); white-space: nowrap; }
  .r-lens { margin-left: auto; font-size: 11px; white-space: nowrap; }
  .small { font-size: 11.5px; }
  .gap { margin-top: 16px; }
  .hist { display: flex; align-items: center; gap: 10px; font-size: 12.5px; padding: 6px 0; border-bottom: 1px solid var(--line-soft); }
  .hist > span:first-child { flex: 1; }
  .hist .btn { height: 26px; padding: 0 10px; }
  .foot { flex: none; padding: 0 20px 18px; display: flex; flex-direction: column; gap: 12px; }
  .plan { padding: 12px 14px; border-radius: 12px; background: var(--plan); border: 1px solid var(--line); font-size: 12px; line-height: 1.7; color: var(--text-soft); }
  .plan div { display: flex; justify-content: space-between; gap: 10px; }
  .plan .mono { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ok { color: var(--progress); }
  .bad { color: var(--unsure); }
  .write { height: 50px; border-radius: 13px; font-size: 15px; font-weight: 700; }
</style>
