<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Changes, type ModFiles, type Removal, type Unity } from "./api";
  import { when } from "./format";
  import { app } from "./store.svelte";

  let { saveDir, gameDir }: { saveDir: string | null; gameDir: string | null } = $props();

  const SHOWN = 400;

  let root = $state<string | null>(null);
  let info = $state<ModFiles | null>(null);
  let unity = $state<Unity | null>(null);
  let changes = $state<Changes | null>(null);
  /** The clean copy the shown changes were compared with, or null for the snapshot. */
  let clean = $state<string | null>(null);
  let out = $state<Record<string, boolean>>({});
  let restore = $state<Record<string, boolean>>({});
  let busy = $state("");
  let failure = $state<string | null>(null);

  $effect(() => {
    const known = gameDir;
    const saves = saveDir;
    (async () => {
      const dir = known ?? (saves ? await api.gameFolder(saves).catch(() => null) : null);
      if (dir) use(dir);
    })();
  });

  async function run(what: string, work: () => Promise<void>) {
    busy = what;
    failure = null;
    try {
      await work();
    } catch (e) {
      failure = errorText(e);
    } finally {
      busy = "";
    }
  }

  function use(dir: string) {
    root = dir;
    info = null;
    unity = null;
    changes = null;
    run("Reading the folder.", async () => {
      info = await api.modFiles(dir);
      unity = await api.unity(dir);
    });
  }

  async function pickRoot() {
    const dir = await openDialog({ directory: true, title: "Pick the folder where the game is installed" });
    if (typeof dir === "string") use(dir);
  }

  async function snapshot() {
    if (info?.snapshot) {
      const text = "The old snapshot is replaced. Anything in the game folder now, mods included, counts as part of the game.";
      if (!(await app.ask("Take a new snapshot?", text, "Take snapshot"))) return;
    }
    changes = null;
    await run("Reading every file of the game. A big game can take a few minutes.", async () => {
      info = await api.modSnapshot(root!);
      app.notify("ok", "Snapshot taken. Add the mod, then compare.");
    });
  }

  async function compare(against: string | null) {
    changes = null;
    await run("Comparing the files.", async () => {
      const c = await api.modCompare(root!, against);
      clean = against;
      out = Object.fromEntries(c.added.map((f) => [f, true]));
      restore = {};
      changes = c;
    });
  }

  async function compareCopy() {
    const dir = await openDialog({ directory: true, title: "Pick a clean copy of the same game version" });
    if (typeof dir === "string") await compare(dir);
  }

  const outList = $derived(Object.keys(out).filter((f) => out[f]));
  const restoreList = $derived(Object.keys(restore).filter((f) => restore[f]));
  const replaced = $derived([...(changes?.changed ?? []), ...(changes?.missing ?? [])]);

  const files = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

  async function takeOut() {
    const parts = [
      outList.length ? `${files(outList.length)} move to a folder beside the game.` : "",
      restoreList.length ? `${files(restoreList.length)} come back from the clean copy, and what is there now is kept.` : "",
    ];
    if (!(await app.ask("Change the game folder?", `${parts.join(" ").trim()} You can put everything back.`, "Go ahead"))) return;
    const against = clean;
    let done = false;
    await run("Moving files.", async () => {
      info = await api.modTakeOut(root!, outList, against, restoreList);
      done = true;
    });
    if (done) {
      app.notify("ok", "Done. Start the game to check it.");
      await compare(against);
    } else {
      info = await api.modFiles(root!).catch(() => info);
    }
  }

  async function putBack(r: Removal) {
    if (!(await app.ask("Put these files back?", "The game folder returns to how it was before they were taken out.", "Put back"))) return;
    changes = null;
    await run("Putting files back.", async () => {
      info = await api.modPutBack(root!, r.id);
      app.notify("ok", "Put back.");
    });
  }

  function setAll(list: string[], into: Record<string, boolean>, on: boolean) {
    for (const f of list) into[f] = on;
  }
</script>

{#snippet rows(list: string[], picked: Record<string, boolean>, can: boolean)}
  <div class="files">
    {#each list.slice(0, SHOWN) as f (f)}
      <label class="file">
        {#if can}<input type="checkbox" class="check" bind:checked={picked[f]} />{/if}
        <span>{f}</span>
      </label>
    {/each}
  </div>
  {#if list.length > SHOWN}<p class="hint">And {list.length - SHOWN} more, not shown. Select all includes them.</p>{/if}
{/snippet}

<div class="card">
  <div class="head">
    <span class="ftitle">Mod files</span>
    <span class="tag unsure">Untested</span>
  </div>
  <p>
    Take a snapshot before you add a mod. Afterwards Emend shows what was added or changed, and can move it out again. With no
    snapshot, compare with a clean copy of the game. Saves, caches and logs are left out.
  </p>
  <div class="act">
    {#if root}<span class="code path">{root}</span>{/if}
    <button class="btn small" disabled={!!busy} onclick={pickRoot}>{root ? "Another folder" : "Pick the game folder"}</button>
  </div>
  {#if root && info}
    <div class="act">
      <button class="btn small" class:primary={!info.snapshot} disabled={!!busy} onclick={snapshot}>
        {info.snapshot ? "Retake snapshot" : "Take snapshot"}
      </button>
      {#if info.snapshot}
        <button class="btn small primary" disabled={!!busy} onclick={() => compare(null)}>Compare with snapshot</button>
      {/if}
      <button class="btn small" disabled={!!busy} onclick={compareCopy}>Compare with a clean copy</button>
      {#if info.snapshot}<span class="hint">Snapshot from {when(info.snapshot)}</span>{/if}
    </div>
  {/if}
  {#if busy}<p role="status">{busy}</p>{/if}
  {#if failure}<p class="msg error">{failure}</p>{/if}
</div>

{#if unity}
  <div class="card">
    <div class="head">
      <span class="ftitle">Unity game ({unity.backend})</span>
      <span class="tag unsure">Untested</span>
    </div>
    {#each unity.loaders as l (l.name)}
      <p>
        <strong>{l.name}</strong> is installed.
        {l.plugins.length ? `Plugins: ${l.plugins.join(", ")}` : "No plugins found in its folders."}
      </p>
    {:else}
      <p>
        No mod loader Emend knows was found (BepInEx, MelonLoader, IPA, Unity Mod Manager).
        {unity.proxies.length ? `The game folder does hold ${unity.proxies.join(", ")}, which a loader may use.` : ""}
      </p>
    {/each}
    <p class="hint">
      Not supported for Unity: adding or configuring mods and loaders, changing game assets or code, walkthroughs and gallery
      unlocks. The snapshot and compare tools here work on its files, and saves open in the Editor only when they are in a format
      Emend reads.
    </p>
  </div>
{/if}

{#if changes}
  {#if !changes.added.length && !replaced.length}
    <div class="card"><p>Nothing differs from {clean ? "the clean copy" : "the snapshot"}.</p></div>
  {:else}
    {#if changes.added.length}
      <div class="card">
        <div class="head">
          <span class="ftitle">Added ({changes.added.length})</span>
          <button class="link end" onclick={() => setAll(changes!.added, out, true)}>Select all</button>
          <button class="link" onclick={() => setAll(changes!.added, out, false)}>None</button>
        </div>
        {@render rows(changes.added, out, true)}
      </div>
    {/if}
    {#if replaced.length}
      <div class="card">
        <div class="head">
          <span class="ftitle">Changed or missing ({replaced.length})</span>
          {#if clean}
            <button class="link end" onclick={() => setAll(replaced, restore, true)}>Select all</button>
            <button class="link" onclick={() => setAll(replaced, restore, false)}>None</button>
          {/if}
        </div>
        <p>
          {clean
            ? "Selected files come back as they are in the clean copy. Check that copy is the same version of the game."
            : "These can only be restored from a clean copy of the game. Compare with one to restore them."}
        </p>
        {@render rows(replaced, restore, !!clean)}
      </div>
    {/if}
    <div class="act">
      <button class="btn primary" disabled={!!busy || (!outList.length && !restoreList.length)} onclick={takeOut}>
        {[outList.length && `Move ${files(outList.length)} out`, restoreList.length && `restore ${restoreList.length}`]
          .filter(Boolean)
          .join(" and ") || "Nothing selected"}
      </button>
    </div>
  {/if}
{/if}

{#if info?.removals.length}
  <div class="eyebrow">Taken out before</div>
  <div class="card">
    {#each info.removals as r (r.id)}
      <div class="removal">
        <span>{when(r.taken)}</span>
        <span class="hint">
          {files(r.moved.length)} moved out{r.placed.length ? `, ${r.placed.length} restored from a clean copy` : ""}
        </span>
        <button class="btn small" disabled={!!busy} onclick={() => putBack(r)}>Put back</button>
      </div>
    {/each}
    <p class="hint">Kept in {info.holding}</p>
  </div>
{/if}

{#if info?.removals.length}
  <p class="hint">
    A removed mod can leave values behind in your saves. Open a save and run <button class="link" onclick={() => (app.screen = "fix")}
      >Save Fix</button
    > to see them.
  </p>
{/if}

<style>
  .path { overflow-wrap: anywhere; }
  .end { margin-left: auto; }
  .files { max-height: 240px; overflow-y: auto; display: flex; flex-direction: column; gap: 6px; }
  .file { display: flex; align-items: center; gap: 10px; font-family: var(--mono); font-size: 12px; color: var(--text-soft); overflow-wrap: anywhere; }
  .file .check { width: 16px; height: 16px; border-radius: 5px; }
  .removal { display: flex; align-items: center; gap: 12px; font-size: 13px; }
  .removal button { margin-left: auto; }
</style>
