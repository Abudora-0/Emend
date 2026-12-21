<script lang="ts">
  import { onMount } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type About, type ViewMode } from "../lib/api";
  import { bytes } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import Wordmark from "../lib/Wordmark.svelte";
  import EngineLogo from "../lib/EngineLogo.svelte";
  import ScreenHeader from "../lib/ScreenHeader.svelte";
  import Loading from "../lib/Loading.svelte";
  import RescanButton from "../lib/RescanButton.svelte";
  import AiSettings from "../lib/AiSettings.svelte";

  let about = $state<About | null>(null);
  let showAll = $state(false);
  let active = $state("editor");
  let scroller = $state<HTMLElement>();

  const SECTIONS: [string, string][] = [
    ["editor", "Editor"],
    ["safety", "Safety"],
    ["folders", "Save folders"],
    ["signing", "Ren'Py signing"],
    ["ai", "Ask AI"],
    ["keys", "Shortcuts"],
    ["about", "About"],
  ];
  const SHOWN = 3;

  function jump(id: string) {
    active = id;
    scroller?.querySelector(`#s-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  const rescan = () => app.refreshLibrary();

  const KEEP_CHOICES = [3, 10, 25, 0];
  const lib = $derived(app.library);

  const SHORTCUTS: [string, string][] = [
    ["Ctrl K", "Find a variable"],
    ["Up Down", "Move between variables"],
    ["Enter", "Edit the selected value (or F2)"],
    ["Space", "Flip a true or false value"],
    ["Delete", "Drop the staged change"],
    ["Ctrl Enter", "Review, then write"],
    ["Esc", "Cancel an edit or go back"],
  ];

  onMount(() => {
    api.about().then((a) => (about = a), (e) => app.notify("error", errorText(e)));
  });

  async function setMode(mode: ViewMode) {
    try {
      app.library = await api.setStartMode(mode);
      app.mode = mode;
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function addFolder() {
    const dir = await openDialog({ directory: true, title: "Add a game or save folder" });
    if (typeof dir !== "string") return;
    try {
      app.library = await api.addFolder(dir);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function removeFolder(f: string) {
    try {
      app.library = await api.removeFolder(f);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function restore(saveDirs: string[]) {
    try {
      app.library = await api.setRemoved(saveDirs, false);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  function reveal(path: string) {
    api.reveal(path).catch((e) => app.notify("error", errorText(e)));
  }
</script>

<ScreenHeader title="Settings" subtitle="Changes save as you make them." />

<div class="body">
  <nav aria-label="Settings sections">
    {#each SECTIONS as [id, label] (id)}
      <button class:on={active === id} onclick={() => jump(id)}>{label}</button>
    {/each}
  </nav>

  <div class="scroll" bind:this={scroller}>
    <div class="col">
      <section id="s-editor">
        <h2>Editor</h2>
        <div class="row">
          <div class="grow">
            <div class="label" id="mode-l">Open saves in</div>
            <div class="hint">Smart groups values by meaning. Classic lists every variable.</div>
          </div>
          <div class="seg" role="radiogroup" aria-labelledby="mode-l">
            {#each [["classic", "Classic"], ["smart", "Smart"]] as [id, label] (id)}
              <button role="radio" aria-checked={lib?.start_mode === id} class:on={lib?.start_mode === id} onclick={() => setMode(id as ViewMode)}>{label}</button>
            {/each}
          </div>
        </div>
      </section>

      <section id="s-safety">
        <h2>Safety</h2>
        <div class="row">
          <div class="grow">
            <div class="label" id="keep-l">Restore points to keep per save</div>
            <div class="hint">One is made before every write. {lib?.backup_count ?? 0} kept now, {bytes(lib?.backup_bytes ?? 0)}.</div>
          </div>
          <div class="seg" role="radiogroup" aria-labelledby="keep-l">
            {#each KEEP_CHOICES as n (n)}
              <button role="radio" aria-checked={lib?.backup_keep === n} class:on={lib?.backup_keep === n} onclick={() => app.setBackupKeep(n)}>{n || "All"}</button>
            {/each}
          </div>
        </div>
        {#if about}
          <div class="row">
            <div class="grow">
              <div class="label">Stored in</div>
              <div class="path mono">{about.backups_dir}</div>
            </div>
            <button class="btn small" onclick={() => reveal(about!.backups_dir)}>Show</button>
          </div>
        {/if}
      </section>

      <section id="s-folders">
        <div class="titlerow">
          <h2>Save folders <span class="count">{lib?.folders.length ?? 0}</span></h2>
          <RescanButton busy={app.scanning} onclick={rescan} />
          <button class="btn small" onclick={addFolder}>Add folder</button>
          {#if lib?.folders.length}
            <button class="btn small ghost" onclick={() => app.clearFolders()}>Clear all</button>
          {/if}
        </div>
        <p class="hint">Emend finds Ren'Py and RPG Maker saves on its own. Add a folder when a game keeps them somewhere else.</p>
        {#if lib?.folders.length}
          <div class="list">
            {#each showAll ? lib.folders : lib.folders.slice(0, SHOWN) as f (f)}
              <div class="item">
                <span class="path mono grow">{f}</span>
                <button class="btn small ghost" aria-label="Remove {f}" onclick={() => removeFolder(f)}>Remove</button>
              </div>
            {/each}
            {#if lib.folders.length > SHOWN}
              <button class="more" onclick={() => (showAll = !showAll)}>{showAll ? "Show fewer" : `Show ${lib.folders.length - SHOWN} more`}</button>
            {/if}
          </div>
        {/if}
        {#if lib?.removed.length}
          <div class="titlerow">
            <h3>Removed from the library</h3>
            <button class="btn small" onclick={() => restore(lib.removed.map((g) => g.save_dir))}>Restore all</button>
          </div>
          <p class="hint">Their saves are still on disk. Restore one to see it again.</p>
          <div class="list">
            {#each lib.removed as g (g.save_dir)}
              <div class="item">
                <EngineLogo engine={g.engine} name={g.name} size={30} />
                <div class="grow">
                  <div class="label">{g.name}</div>
                  <div class="path mono">{g.save_dir}</div>
                </div>
                <button class="btn small" aria-label="Restore {g.name}" onclick={() => restore([g.save_dir])}>Restore</button>
              </div>
            {/each}
          </div>
        {/if}
      </section>

      <section id="s-signing">
        <h2>Ren'Py signing</h2>
        {#if !about}
          <Loading title="Looking for your Ren'Py key" />
        {:else if about.renpy_can_sign}
          <p class="hint"><span class="dot ok"></span>Found your Ren'Py key. Edited saves are signed again, so games keep trusting them.</p>
          <div class="path mono">{about.renpy_keys}</div>
        {:else if about.renpy_keys}
          <p class="hint"><span class="dot warn"></span>Found a Ren'Py key file, but it holds no signing key. Edited saves will ask to be trusted.</p>
          <div class="path mono">{about.renpy_keys}</div>
        {:else}
          <p class="hint"><span class="dot warn"></span>No Ren'Py key on this computer yet. A game makes one the first time it saves. Until then, edited saves will ask to be trusted.</p>
        {/if}
      </section>

      <section id="s-ai">
        <h2>Ask AI</h2>
        <AiSettings />
      </section>

      <section id="s-keys">
        <h2>Shortcuts</h2>
        <dl>
          {#each SHORTCUTS as [k, what] (k)}
            <dt><span class="kbd">{k}</span></dt>
            <dd>{what}</dd>
          {/each}
        </dl>
      </section>

      <section id="s-about">
        <h2>About</h2>
        <div class="row">
          <div class="grow">
            <Wordmark size={20} />
            <div class="hint">Save editor{#if about}<span class="mono ver">v{about.version}</span>{/if}. MIT license.</div>
          </div>
        </div>
        <ul>
          <li><span class="dot ok"></span>No telemetry and no account. Nothing goes online unless you turn on Ask AI and press Send.</li>
          <li><span class="dot ok"></span>Every write is backed up first and read back after.</li>
          <li><span class="dot ok"></span>Code inside a save is never run.</li>
        </ul>
        {#if about}
          <div class="row">
            <div class="grow">
              <div class="label">Settings file</div>
              <div class="path mono">{about.config_path}</div>
            </div>
            <button class="btn small" onclick={() => reveal(about!.config_path)}>Show</button>
          </div>
        {/if}
      </section>
    </div>
  </div>
</div>

<style>
  .body { flex: 1; min-height: 0; display: flex; }
  nav { width: 200px; flex: none; padding: 20px 12px 20px 28px; display: flex; flex-direction: column; gap: 2px; }
  nav button { text-align: left; padding: 8px 12px; border: 0; border-radius: 8px; background: none; font-size: 13.5px; color: var(--muted); }
  nav button:hover { color: var(--text); background: var(--panel); }
  nav button.on { color: var(--text); font-weight: 600; background: var(--raised); }
  .scroll { flex: 1; min-width: 0; overflow: auto; padding: 8px 40px 48px 24px; }
  .col { max-width: 760px; }
  section { padding: 24px 0 8px; display: flex; flex-direction: column; gap: 4px; scroll-margin-top: 8px; }
  h2 { margin: 0 0 4px; font-size: 15px; font-weight: 600; }
  h3 { margin: 14px 0 0; font-size: 13.5px; font-weight: 600; }
  .count { margin-left: 6px; font-size: 13px; font-weight: 500; color: var(--muted); }
  .titlerow { display: flex; align-items: center; gap: 10px; }
  .titlerow h2 { flex: 1; margin: 0; }
  .row { display: flex; align-items: center; gap: 24px; padding: 16px 0; border-bottom: 1px solid var(--line-soft); }
  .grow { flex: 1; min-width: 0; }
  .label { font-size: 14px; font-weight: 600; }
  .hint { margin: 3px 0 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .ver { margin-left: 10px; font-size: 11.5px; }
  .path { font-size: 12px; color: var(--text-soft); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .list { margin-top: 10px; border: 1px solid var(--line); border-radius: 12px; background: var(--card); overflow: hidden; }
  .item { display: flex; align-items: center; gap: 12px; padding: 10px 14px; border-bottom: 1px solid var(--line-soft); }
  .more { width: 100%; height: 38px; border: 0; background: none; font-size: 12.5px; color: var(--muted); }
  .more:hover { color: var(--text); background: var(--raised); }
  .dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; margin-right: 8px; vertical-align: 1px; }
  .dot.ok { background: var(--progress); }
  .dot.warn { background: var(--money); }
  ul { margin: 6px 0 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 6px; font-size: 13px; color: var(--text-soft); }
  dl { margin: 0; display: grid; grid-template-columns: 110px 1fr; gap: 10px 14px; align-items: center; font-size: 13px; padding: 8px 0; }
  dt { justify-self: start; }
  dd { margin: 0; color: var(--text-soft); }
  .kbd { background: var(--raised); color: var(--text-soft); }
</style>
