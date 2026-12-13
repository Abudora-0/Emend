<script lang="ts">
  import { onMount } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type About, type ViewMode } from "../lib/api";
  import { bytes } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import Wordmark from "../lib/Wordmark.svelte";
  import EngineLogo from "../lib/EngineLogo.svelte";

  let about = $state<About | null>(null);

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

  async function restore(saveDir: string) {
    try {
      app.library = await api.setRemoved(saveDir, false);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  function reveal(path: string) {
    api.reveal(path).catch((e) => app.notify("error", errorText(e)));
  }
</script>

<div class="sub">
  <div class="title">
    <span class="h">Settings</span>
    <span class="mono muted">saved on this computer, in config.json</span>
  </div>
</div>

<div class="body">
  <div class="col">
    <section>
      <div class="eyebrow">Editor</div>
      <div class="row">
        <div class="grow">
          <div class="label" id="mode-l">Open saves in</div>
          <div class="hint">Classic lists every variable. Smart groups them by what they seem to mean.</div>
        </div>
        <div class="seg" role="radiogroup" aria-labelledby="mode-l">
          {#each [["classic", "Classic"], ["smart", "Smart"]] as [id, label] (id)}
            <button role="radio" aria-checked={lib?.start_mode === id} class:on={lib?.start_mode === id} onclick={() => setMode(id as ViewMode)}>{label}</button>
          {/each}
        </div>
      </div>
    </section>

    <section>
      <div class="eyebrow">Restore points</div>
      <div class="row">
        <div class="grow">
          <div class="label" id="keep-l">Keep per save</div>
          <div class="hint">
            One is made before every write. {lib?.backup_count ?? 0} kept now, {bytes(lib?.backup_bytes ?? 0)}.
          </div>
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

    <section>
      <div class="eyebrow">Save folders</div>
      <p class="hint">Emend finds Ren'Py and RPG Maker saves on its own. Add a folder when a game keeps them somewhere else.</p>
      {#each lib?.folders ?? [] as f (f)}
        <div class="row">
          <div class="path mono grow">{f}</div>
          <button class="btn small" aria-label="Remove {f}" onclick={() => removeFolder(f)}>Remove</button>
        </div>
      {/each}
      <div><button class="btn small" onclick={addFolder}>Add folder</button></div>
    </section>

    {#if lib?.removed.length}
      <section>
        <div class="eyebrow">Removed from the library</div>
        <p class="hint">Their saves are still on disk. Restore one to see it again.</p>
        {#each lib.removed as g (g.save_dir)}
          <div class="row">
            <EngineLogo engine={g.engine} name={g.name} size={30} />
            <div class="grow">
              <div class="label">{g.name}</div>
              <div class="path mono">{g.save_dir}</div>
            </div>
            <button class="btn small" aria-label="Restore {g.name}" onclick={() => restore(g.save_dir)}>Restore</button>
          </div>
        {/each}
      </section>
    {/if}

    <section>
      <div class="eyebrow">Ren'Py signing</div>
      {#if !about}
        <p class="hint">Checking...</p>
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
  </div>

  <div class="col">
    <section class="about">
      <Wordmark size={22} />
      <p class="tag">Offline save editor{#if about}<span class="mono muted ver">v{about.version}</span>{/if}</p>
      <ul>
        <li><span class="dot ok"></span>No network connections, no telemetry, no account.</li>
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
      <p class="hint">MIT license.</p>
    </section>

    <section>
      <div class="eyebrow">Keyboard</div>
      <dl>
        {#each SHORTCUTS as [k, what] (k)}
          <dt><span class="kbd">{k}</span></dt>
          <dd>{what}</dd>
        {/each}
      </dl>
    </section>
  </div>
</div>

<style>
  .body { flex: 1; min-height: 0; overflow: auto; padding: 20px 22px; display: grid; grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr); gap: 18px; align-items: start; }
  .col { display: flex; flex-direction: column; gap: 18px; min-width: 0; }
  section { display: flex; flex-direction: column; gap: 12px; padding: 18px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); }
  .row { display: flex; align-items: center; gap: 14px; }
  .grow { flex: 1; min-width: 0; }
  .label { font-size: 13.5px; font-weight: 600; }
  .hint { margin: 2px 0 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .path { font-size: 11.5px; color: var(--text-soft); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; margin-right: 8px; vertical-align: 1px; }
  .dot.ok { background: var(--progress); }
  .dot.warn { background: var(--money); }
  .about .tag { margin: 0; font-size: 13px; color: var(--text-soft); }
  .about .ver { margin-left: 10px; font-size: 11.5px; }
  .about ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 6px; font-size: 13px; color: var(--text-soft); }
  dl { margin: 0; display: grid; grid-template-columns: auto 1fr; gap: 8px 14px; align-items: center; font-size: 13px; }
  dt { justify-self: start; }
  dd { margin: 0; color: var(--text-soft); }
  .kbd { background: var(--raised); color: var(--text-soft); }
</style>
