<script lang="ts">
  import { untrack } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Recap } from "./api";
  import { when } from "./format";
  import { app } from "./store.svelte";

  let { path, onclose }: { path: string; onclose: () => void } = $props();

  // Picking another file replaces the one the dialog opened with.
  let current = $state(untrack(() => path));
  let recap = $state<Recap | null>(null);
  let failed = $state("");

  async function load(file: string) {
    recap = null;
    failed = "";
    try {
      const found = await api.recap(file);
      if (file === current) recap = found;
    } catch (e) {
      if (file === current) failed = errorText(e);
    }
  }

  $effect(() => {
    const file = current;
    untrack(() => load(file));
  });

  async function pickSave() {
    const file = await openDialog({ title: "Pick a save file" });
    if (typeof file === "string") current = file;
  }

  async function pickGame() {
    const dir = await openDialog({ directory: true, title: "Where is this game installed?" });
    if (typeof dir !== "string" || !recap) return;
    try {
      await api.setGameDir(recap.save_dir, dir);
      await load(current);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function edit() {
    if (await app.open(current)) onclose();
  }

  const readable = (name: string) => (name.endsWith(".rpy") ? name : name.replaceAll("_", " "));

  function played(seconds: number) {
    const minutes = Math.round(seconds / 60);
    const hours = Math.floor(minutes / 60);
    return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
  }

  /** What to tell the player about the game they have now. */
  function compared(r: Recap) {
    if (r.same_build !== null) {
      return r.same_build
        ? "Made with the game as it is installed now."
        : "Made with a different version than the one installed now.";
    }
    if (r.installed_version && r.game_version) {
      return r.installed_version === r.game_version
        ? "That is the version you have installed."
        : `You have version ${r.installed_version} installed now.`;
    }
    if (r.installed_version) return `You have version ${r.installed_version} installed now.`;
    return r.game_version ? "" : "This kind of save does not record a version number.";
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="recap-h">
    <header>
      <div class="title">
        <span id="recap-h" class="h">Where you left off</span>
        {#if recap}<span class="muted">{recap.game}, {recap.slot}</span>{/if}
      </div>
      <button class="btn small" onclick={onclose}>Close</button>
    </header>

    <div class="body">
      {#if failed}
        <p class="bad">This save could not be read: {failed}</p>
      {:else if !recap}
        <p class="muted" role="status">Reading the save and the game</p>
      {:else}
        <div class="top">
          {#if recap.thumbnail}<img src={recap.thumbnail} alt="The screen when you saved" />{/if}
          <div class="facts">
            <div>
              <span class="version">{recap.game_version ? `Version ${recap.game_version}` : "No version recorded"}</span>
              <p class="compared">{compared(recap)}</p>
            </div>
            <dl>
              {#if recap.saved}<dt>Saved</dt><dd>{when(recap.saved)}</dd>{/if}
              {#if recap.playtime}<dt>Played</dt><dd>{played(recap.playtime)}</dd>{/if}
              {#if recap.place}<dt>Stopped in</dt><dd>{readable(recap.place)}</dd>{/if}
              {#if recap.name}<dt>Save name</dt><dd>{recap.name}</dd>{/if}
              <dt>Engine</dt><dd>{recap.engine}</dd>
            </dl>
          </div>
        </div>

        {#if recap.lines.length}
          <section>
            <h3>The last things you read</h3>
            <div class="script">
              {#each recap.lines as line, i (i)}
                <p>{#if line.who}<b>{line.who}</b>{/if}{line.what}</p>
              {/each}
            </div>
          </section>
        {/if}

        {#if recap.since}
          <section>
            <h3>Since this save</h3>
            {#if recap.since.lines}
              <p class="soft">
                At least {recap.since.lines.toLocaleString("en-US")} lines of dialogue in the installed game were added or
                rewritten after you saved.
              </p>
              <ul class="places">
                {#each recap.since.places as [place, lines] (place)}
                  <li><span>{readable(place)}</span><span class="muted">{lines.toLocaleString("en-US")}</span></li>
                {/each}
              </ul>
            {:else}
              <p class="soft">The installed game has no dialogue newer than this save.</p>
            {/if}
          </section>
        {/if}

        {#if recap.wants_game_dir}
          <p class="muted small">Choose the game folder to see the version you have now and what was added since.</p>
        {/if}
      {/if}
    </div>

    <footer>
      <button class="btn small" onclick={pickSave}>Another save file</button>
      {#if recap?.wants_game_dir}<button class="btn small" onclick={pickGame}>Choose game folder</button>{/if}
      <span class="grow"></span>
      {#if recap}<button class="btn small primary" disabled={app.busy} onclick={edit}>Open in editor</button>{/if}
    </footer>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(10, 12, 24, 0.6); display: grid; place-items: center; z-index: 40; }
  .dialog { width: min(720px, 92vw); max-height: 86vh; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 10px; }
  header, footer { flex: none; display: flex; align-items: center; gap: 10px; padding: 14px 20px; }
  header { justify-content: space-between; border-bottom: 1px solid var(--line); }
  footer { border-top: 1px solid var(--line); }
  .title { min-width: 0; display: flex; flex-direction: column; }
  .title .muted { font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .h { font-family: var(--display); font-weight: 600; font-size: 18px; }
  .body { overflow-y: auto; display: flex; flex-direction: column; gap: 18px; padding: 18px 20px; }
  .body p { margin: 0; }
  .top { display: flex; gap: 20px; align-items: flex-start; }
  img { width: 320px; max-width: 48%; border-radius: 8px; border: 1px solid var(--line-strong); }
  .facts { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 12px; }
  .version { font-family: var(--display); font-size: 24px; font-weight: 600; color: var(--butter); overflow-wrap: anywhere; }
  .body .compared { font-size: 13px; color: var(--text-soft); }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 4px 14px; margin: 0; font-size: 13px; }
  dt { color: var(--muted); }
  dd { margin: 0; overflow-wrap: anywhere; }
  h3 { margin: 0 0 8px; font-size: 13px; }
  .script { display: flex; flex-direction: column; gap: 8px; padding: 14px 16px; background: var(--well); border-radius: 8px; font-size: 13.5px; }
  .script b { margin-right: 8px; color: var(--route); }
  .soft { font-size: 13px; color: var(--text-soft); }
  .places { list-style: none; margin: 8px 0 0; padding: 0; font-size: 13px; }
  .places li { display: flex; justify-content: space-between; gap: 12px; padding: 5px 0; border-bottom: 1px solid var(--line-soft); }
  .small { font-size: 12px; }
  .bad { color: var(--unsure); }
  .grow { flex: 1; }
</style>
