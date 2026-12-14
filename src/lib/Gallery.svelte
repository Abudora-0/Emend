<script lang="ts">
  import { api, errorText, type GalleryLock, type GalleryOut, type TraceAtom } from "./api";
  import { app } from "./store.svelte";

  let { saveDir, game, locate }: { saveDir: string; game: string; locate: () => Promise<boolean> } = $props();

  let out = $state<GalleryOut | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    load(saveDir, app.doc?.session ?? null, false);
  });

  async function load(dir: string, session: number | null, rescan: boolean) {
    loading = true;
    failure = null;
    try {
      const o = await api.gallery(dir, session, rescan);
      if (dir === saveDir) out = o;
    } catch (e) {
      failure = errorText(e);
    } finally {
      loading = false;
    }
  }

  const reload = (rescan = false) => load(saveDir, app.doc?.session ?? null, rescan);

  async function pickFolder() {
    if (await locate()) await reload(true);
  }

  async function set(on: boolean) {
    busy = true;
    try {
      await api.gallerySet(saveDir, on);
      const what = out?.custom ? "Scenes gallery" : "Gallery buttons";
      app.notify("ok", on ? `${what} added. It appears from the next time the game starts.` : `${what} removed.`);
      await reload();
    } catch (e) {
      app.notify("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  const count = (n: number, one: string, many: string) => (n ? `${n} ${n === 1 ? one : many}` : "");
  const found = $derived(
    out
      ? [
          count(out.galleries, "gallery object", "gallery objects"),
          count(out.music_rooms, "music room", "music rooms"),
          count(out.replays, "replay button", "replay buttons"),
          count(out.screens.length, "gallery screen", "gallery screens"),
        ].filter(Boolean)
      : [],
  );

  function recordText(r: GalleryOut["records"][number]) {
    if (!r.locked) return `${r.total} in the script. Emend cannot tell which are unlocked.`;
    const open = `${r.total - r.locked.length} of ${r.total} unlocked now.`;
    const more = r.locked.length > 12 ? ` and ${r.locked.length - 12} more` : "";
    return r.locked.length ? `${open} Locked: ${r.locked.slice(0, 12).join(", ")}${more}.` : open;
  }

  const stageable = (lock: GalleryLock) =>
    lock.atoms.filter(
      (a) => (a.state === "short" || a.state === "unset") && a.to !== null && app.doc?.variables.some((v) => v.path === a.path && v.editable),
    );

  const persistentOpen = $derived(!!out?.persistent && app.doc?.path === out.persistent);

  function stateText(a: TraceAtom) {
    if (a.state === "met") return "met";
    if (a.state === "unknown") return "cannot check";
    if (a.state === "unset") return "not set";
    return a.have === null || a.have === "false" ? "not yet" : `is ${a.have}`;
  }
</script>

{#if failure}
  <p class="msg error">{failure}</p>
{:else if !out}
  <p>Reading the game's script. Large games take a few seconds.</p>
{:else if !out.game_dir}
  <div class="card">
    <div class="head"><span class="ftitle">Where is {game} installed?</span></div>
    <p>The gallery buttons go in the game's folder: the one with the game's .exe and a folder called game.</p>
    <div><button class="btn small primary" onclick={pickFolder}>Locate game folder</button></div>
  </div>
{:else}
  <div class="card">
    <div class="head">
      <span class="ftitle">{out.custom ? "A scenes gallery built from the story" : "Unlock and lock buttons in the game's gallery"}</span>
      <span class="tag unsure">Untested</span>
    </div>
    {#if out.custom}
      <p>
        This game has no gallery. Emend adds one script that reads the story as the game starts and groups the pictures it
        shows into numbered scenes, named after who speaks in them. A <b>Scenes</b> button then appears in the game's main
        menu and game menu.
      </p>
      <p class="hint">
        A scene opens once you have seen one of its pictures. <b>Unlock all</b> and <b>Lock unseen</b> work on it like on any
        gallery. Nothing is written to your saves or the game's records, and the script keeps working after a game update.
      </p>
      <p class="hint">Emend found no gallery, music room or replay screen in this game's script.</p>
    {:else}
      <p>
        Adds one script to the game. Its galleries and replay screens get two buttons: <b>Unlock all</b> opens every scene and
        picture, and <b>Lock unseen</b> shows only what you have reached by playing, so you can tell what is left.
      </p>
      <p class="hint">
        Nothing is written to your saves or the game's records, and a scene watched while unlocked still counts as unseen.
        A replay of a scene you have not reached can use names that are not set yet.
      </p>
      <p class="hint">
        {found.length ? `Found ${found.join(", ")}.` : "Found the game's own unlock records."}
      </p>
    {/if}
    {#each out.records as r (r.class)}
      <p class="hint"><span class="code">{r.class}</span> {recordText(r)}</p>
    {/each}
    <div class="act">
      <button class="btn small" class:primary={!out.installed} onclick={() => set(!out!.installed)} disabled={busy}>
        {busy ? "Working..." : out.installed ? "Remove from game" : "Add to game"}
      </button>
      {#if out.installed}<span class="hint">In the game.</span>{/if}
      <button class="link read" onclick={() => reload(true)} disabled={loading}>{loading ? "Reading..." : "Read again"}</button>
    </div>
  </div>

  {#if out.locks.length}
    <div class="eyebrow">Locked by save values</div>
    <div class="card">
      <p>
        The script above does not change these: the game checks its own values. Open a save to compare it, or the persistent
        data for conditions that start with <span class="code">persistent.</span>, then stage what is missing. Locks inside the
        game's own code are not listed.
      </p>
      {#if out.persistent && !persistentOpen}
        <div><button class="btn small" onclick={() => app.open(out!.persistent!)}>Open persistent data</button></div>
      {/if}
      {#each out.locks as lock, i (i)}
        {@const ready = stageable(lock)}
        <div class="lock">
          <div class="cond">
            <span class="mono">{lock.cond}</span>
            <span class="muted from">{lock.screen || "Gallery condition"}</span>
          </div>
          <span class="states">
            {#each lock.atoms as a, j (j)}<span class="state {a.state}" title={a.text}>{stateText(a)}</span>{/each}
          </span>
          {#if ready.length}
            <button class="btn small" onclick={() => app.stageAll(ready)}>Stage</button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .read { margin-left: auto; }
  .lock { display: flex; align-items: center; gap: 12px; padding: 8px 0 0; border-top: 1px solid var(--line); }
  .cond { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .cond .mono { font-size: 12px; overflow-wrap: anywhere; }
  .from { font-size: 11.5px; }
  .states { display: flex; gap: 8px; flex-wrap: wrap; justify-content: flex-end; font-size: 12px; color: var(--muted); }
  .state.met { color: var(--progress); }
  .state.short, .state.unset { color: var(--butter); }
</style>
