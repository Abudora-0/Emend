<script lang="ts">
  import { onMount } from "svelte";
  import { save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText } from "../lib/api";
  import { bytes, initial, KIND_LABEL, LENS } from "../lib/format";
  import { app } from "../lib/store.svelte";

  let mode = $state<"overwrite" | "copy">("overwrite");
  let copyPath = $state<string | null>(null);
  let writing = $state(false);
  let failure = $state<string | null>(null);

  const doc = $derived(app.doc!);
  const included = $derived(app.staged.filter((s) => s.included));
  const untouched = $derived(doc.variables.length - included.length);

  onMount(async () => {
    const running = await api.gameRunning(doc.session).catch(() => null);
    if (app.doc) app.doc.running = running;
  });

  function why(path: string) {
    const v = app.staged.find((s) => s.path === path)?.variable;
    if (!v) return "";
    const kind = { Int: "Whole number", Float: "Number", Bool: "Boolean flag", Str: "Text" }[v.kind as string] ?? "Value";
    const reason = v.reasons.find((r) => r.lens === v.leaning)?.text;
    return reason && v.lens !== "Unsorted" ? `${kind}. ${reason[0].toUpperCase()}${reason.slice(1)}.` : `${kind}. Type stays the same.`;
  }

  async function chooseCopy() {
    const base = doc.path.replace(/(\.[^.\\/]+)?$/, (ext) => `-emend${ext}`);
    const p = await saveDialog({ title: "Save the edited copy as", defaultPath: base });
    if (p) {
      copyPath = p;
      mode = "copy";
    }
  }

  async function write() {
    if (writing || !included.length) return;
    if (mode === "copy" && !copyPath) {
      await chooseCopy();
      if (!copyPath) return;
    }
    if (
      doc.running &&
      !(await app.ask("The game looks like it is running", `${doc.running} is open. Many games rewrite their save on exit, which would undo this write.`, "Write anyway", true))
    ) {
      return;
    }
    writing = true;
    failure = null;
    try {
      const edits = included.map((s) => ({ path: s.path, text: s.to }));
      const { report, reopened } = await api.writeSave(doc.session, edits, mode === "copy" ? copyPath : null);
      const left = app.staged.filter((s) => !s.included);
      app.doc = reopened;
      app.staged = left
        .map((s) => ({ ...s, variable: reopened.variables.find((v) => v.path === s.path) ?? s.variable }))
        .filter((s) => reopened.variables.some((v) => v.path === s.path));
      app.writes.push({ at: Date.now(), changed: report.changed.length, backup: report.backup, target: report.target });
      app.screen = "editor";
      app.notify(
        "ok",
        `Wrote ${report.changed.length} change${report.changed.length === 1 ? "" : "s"} and read them back.` +
          (report.backup ? " A backup was kept." : ""),
      );
      app.refreshLibrary();
    } catch (e) {
      failure = errorText(e);
    } finally {
      writing = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey && e.key === "Enter") {
      e.preventDefault();
      write();
    } else if (e.key === "Escape" && !writing) {
      app.screen = "editor";
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="sub">
  <div class="tile">{initial(doc.game.name)}</div>
  <div class="title">
    <span class="h">Review changes</span>
    <span class="mono muted">{doc.game.name} / {doc.slot}</span>
  </div>
  <span class="pill count">{included.length} of {app.staged.length} included</span>
</div>

<div class="body">
  <div class="list">
    {#each app.staged as s (s.path)}
      {@const l = LENS[s.variable.lens]}
      <div class="card" class:off={!s.included}>
        <input type="checkbox" class="check" bind:checked={s.included} aria-label="Include {s.variable.name}" />
        <div class="grow">
          <div class="head">
            <span class="mono name">{s.variable.label ?? s.variable.name}</span>
            <span class="pill" style:color={l.color} style:background={l.wash}>{l.label}</span>
            <span class="mono muted path">{s.path} / {KIND_LABEL[s.variable.kind]}</span>
          </div>
          <div class="diff mono">
            <div class="minus">- {s.variable.name} = <s>{s.from}</s></div>
            <div class="plus">+ {s.variable.name} = {s.to}</div>
          </div>
          <div class="why">{why(s.path)}</div>
        </div>
      </div>
    {:else}
      <p class="muted">Nothing is staged. Go back to the editor to make a change.</p>
    {/each}
    {#if app.staged.length}
      <div class="muted small">{untouched} other variables are untouched.</div>
    {/if}
    {#each doc.info.notes as n (n)}
      <div class="note">{n}</div>
    {/each}
  </div>

  <div class="side">
    <div class="checks">
      <div class="eyebrow">Before writing</div>
      <div class="item">
        <span class="dot ok"></span>
        <div><div class="t">Backup first</div><div class="d">{mode === "copy" ? "Writing a new file, so the original stays as it is." : `${doc.file_name}, ${bytes(doc.size)}, kept in the restore list.`}</div></div>
      </div>
      {#if doc.info.signature === "renewed"}
        <div class="item">
          <span class="dot ok"></span>
          <div><div class="t">Signed again</div><div class="d">Emend signs the save with your Ren'Py key, so the game loads it without asking.</div></div>
        </div>
      {:else if doc.info.signature !== "none"}
        <div class="item">
          <span class="dot bad"></span>
          <div>
            <div class="t">The game will ask to trust it</div>
            <div class="d">
              {doc.info.signature === "kept"
                ? "This save is signed by a key your Ren'Py does not trust, such as another player's. The old signature is kept, so the game asks before loading it, as it would for the original."
                : "This save is signed, but your Ren'Py key file was not found. The game will ask before loading it."}
            </div>
          </div>
        </div>
      {/if}
      <div class="item">
        <span class="dot" class:ok={!doc.running} class:bad={!!doc.running}></span>
        <div>
          <div class="t">{doc.running ? "Game may be running" : "Game is closed"}</div>
          <div class="d">{doc.running ? `${doc.running} is running. Close the game first, or it may overwrite this save on exit.` : `No process for ${doc.game.name} was found.`}</div>
        </div>
      </div>
      <div class="item">
        <span class="dot ok"></span>
        <div><div class="t">Safe replace</div><div class="d">Written to a temporary file, then swapped in. A power cut cannot leave half a save.</div></div>
      </div>
      <div class="item">
        <span class="dot info"></span>
        <div><div class="t">Read back and compare</div><div class="d">After writing, Emend reads the file again and checks it holds exactly these {included.length} changes. If not, the original is put back.</div></div>
      </div>
    </div>

    <div class="targets" role="radiogroup" aria-label="Where to write">
      <button class="target" role="radio" aria-checked={mode === "overwrite"} class:on={mode === "overwrite"} onclick={() => (mode = "overwrite")}>
        <span class="radio"><span></span></span>
        <span><span class="t">Overwrite {doc.slot}</span><span class="d">A backup is kept. You can undo the write.</span></span>
      </button>
      <button class="target" role="radio" aria-checked={mode === "copy"} class:on={mode === "copy"} onclick={chooseCopy}>
        <span class="radio"><span></span></span>
        <span>
          <span class="t">Save as a new file</span>
          <span class="d">{copyPath ? copyPath.split(/[\\/]/).pop() : `${doc.slot} stays exactly as it is.`}</span>
        </span>
      </button>
    </div>

    {#if failure}<div class="fail" role="alert">{failure}</div>{/if}

    <div class="go">
      <button class="btn primary big" disabled={!included.length || writing} onclick={write}>
        {writing ? "Writing" : `Write ${included.length} change${included.length === 1 ? "" : "s"}`} <span class="kbd">Ctrl Enter</span>
      </button>
      <button class="btn" onclick={() => (app.screen = "editor")}>Back to editor</button>
    </div>
  </div>
</div>

<style>
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 12px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .tile { width: 34px; height: 34px; flex: none; border-radius: 10px; background: linear-gradient(135deg, #343c5e, #232943); border: 1px solid #3c4568; display: grid; place-items: center; font-weight: 700; font-size: 15px; color: var(--text-soft); }
  .title { display: flex; flex-direction: column; line-height: 1.25; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; }
  .count { margin-left: auto; color: var(--butter); background: var(--butter-wash); }
  .body { flex: 1; min-height: 0; padding: 20px 22px; display: flex; gap: 22px; }
  .list { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 14px; overflow-y: auto; padding-right: 4px; }
  .card { display: flex; gap: 16px; align-items: flex-start; padding: 16px 20px; background: var(--card); border: 1px solid var(--line); border-radius: 14px; }
  .card .check { margin-top: 2px; }
  .card.off { opacity: 0.55; }
  .grow { flex: 1; min-width: 0; }
  .head { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .name { font-size: 14px; font-weight: 500; }
  .path { font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .diff { margin-top: 10px; border-radius: 10px; background: var(--well); padding: 10px 14px; font-size: 13px; line-height: 1.7; overflow-wrap: anywhere; }
  .minus { color: var(--muted); }
  .plus { color: var(--butter); }
  .why { margin-top: 8px; font-size: 12.5px; color: var(--muted); }
  .small { font-size: 12.5px; }
  .note { padding: 10px 14px; border-radius: 12px; background: var(--butter-wash); color: var(--butter); font-size: 12.5px; line-height: 1.5; }
  .side { width: 400px; flex: none; display: flex; flex-direction: column; gap: 14px; }
  .checks { padding: 18px 20px; display: flex; flex-direction: column; gap: 14px; background: var(--card); border: 1px solid var(--line); border-radius: 14px; }
  .item { display: flex; gap: 12px; align-items: flex-start; }
  .dot { margin-top: 4px; width: 10px; height: 10px; flex: none; border-radius: 50%; }
  .dot.ok { background: var(--progress); }
  .dot.bad { background: var(--unsure); }
  .dot.info { background: var(--route); }
  .t { display: block; font-weight: 600; font-size: 13.5px; }
  .d { display: block; margin-top: 2px; font-size: 12.5px; line-height: 1.45; color: var(--muted); }
  .targets { display: flex; flex-direction: column; gap: 8px; }
  .target { display: flex; gap: 12px; align-items: flex-start; padding: 12px 14px; border-radius: 12px; border: 1px solid var(--line-strong); background: transparent; text-align: left; color: var(--text); }
  .target:hover:not(.on) { background: var(--card); }
  .target.on { border-color: var(--bone); background: var(--raised); }
  .radio { margin-top: 2px; width: 16px; height: 16px; flex: none; border-radius: 50%; border: 2px solid var(--muted); display: grid; place-items: center; }
  .radio span { width: 6px; height: 6px; border-radius: 50%; }
  .target.on .radio { border-color: var(--bone); }
  .target.on .radio span { background: var(--bone); }
  .fail { padding: 10px 14px; border-radius: 12px; background: #2a1d2a; border: 1px solid #44303f; color: #ffd0d0; font-size: 12.5px; line-height: 1.5; }
  .go { margin-top: auto; display: flex; flex-direction: column; gap: 10px; }
  .big { height: 50px; font-size: 15px; }
</style>
