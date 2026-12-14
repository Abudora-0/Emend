<script lang="ts">
  import { api, errorText, type Walkthrough, type WalkName } from "./api";
  import { app } from "./store.svelte";

  let { saveDir, game, locate }: { saveDir: string; game: string; locate: () => Promise<boolean> } = $props();

  let out = $state<Walkthrough | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let busy = $state(false);
  let filter = $state("");

  $effect(() => {
    out = null;
    filter = "";
    load(saveDir, game, false);
  });

  async function load(dir: string, name: string, rescan: boolean) {
    loading = true;
    failure = null;
    try {
      const o = await api.walkthrough(dir, name, rescan);
      if (dir === saveDir) out = o;
    } catch (e) {
      failure = errorText(e);
    } finally {
      loading = false;
    }
  }

  async function pickFolder() {
    if (await locate()) await load(saveDir, game, true);
  }

  async function set(on: boolean) {
    busy = true;
    try {
      await api.walkthroughSet(saveDir, game, on);
      app.notify("ok", on ? "Walkthrough added. It shows from the next time the game starts." : "Walkthrough removed.");
      await load(saveDir, game, false);
    } catch (e) {
      app.notify("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  async function rename(n: WalkName, name: string | null) {
    if (name === n.name) return;
    try {
      await api.walkthroughName(saveDir, game, n.var, name === n.auto ? null : name);
      await load(saveDir, game, false);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const all = out?.names ?? [];
    return q ? all.filter((n) => n.var.toLowerCase().includes(q) || n.name.toLowerCase().includes(q)) : all;
  });
</script>

{#if failure}
  <p class="msg error">{failure}</p>
{:else if !out}
  <p class="muted">Reading the game's script. Large games take a few seconds.</p>
{:else if !out.game_dir}
  <div class="card">
    <div class="head"><span class="ftitle">Where is {game} installed?</span></div>
    <p>The walkthrough goes in the game's folder: the one with the game's .exe and a folder called game.</p>
    <div><button class="btn small primary" onclick={pickFolder}>Locate game folder</button></div>
  </div>
{:else}
  <div class="card">
    <div class="head">
      <span class="ftitle">Walkthrough hints</span>
      <span class="tag unsure">Untested</span>
    </div>
    <p>
      Adds one script to the game. Each choice is coloured: green when it helps, red when something drops or a route or
      scene is missed, yellow when it changes nothing that matters. A note beside it says what changes, such as
      <span class="code">Mika affection +1</span>, and whose scene it leads to. Choices that run custom code may get no note.
    </p>
    <p>
      With <b>See all</b> on, picking a choice first plays the other answers, goes back, then plays yours, so one
      playthrough shows them all. It works where the answers come back to the same story, not where they split into
      separate routes.
    </p>
    <p>
      In the game, a Walkthrough button opens a menu to change values, open every route and rename your character. Notes and
      colours can each be switched off there.
    </p>
    <p>
      The game reads its own script as you play, so an update needs no new copy. Removing it takes the one file out again,
      and saves made with it still load.
    </p>
    <div class="act">
      <button class="btn small" class:primary={!out.installed} onclick={() => set(!out!.installed)} disabled={busy}>
        {busy ? "Working..." : out.installed ? "Remove from game" : "Add to game"}
      </button>
      <span class="hint">
        {out.installed ? "In the game." : `${out.choices} ${out.choices === 1 ? "choice changes" : "choices change"} something in this version.`}
      </span>
      <button class="link read" onclick={() => load(saveDir, game, true)} disabled={loading}>{loading ? "Reading..." : "Read again"}</button>
    </div>
  </div>

  {#if out.names.length}
    <div class="eyebrow">Names in the notes</div>
    <div class="card names">
      <div class="top">
        <p>Change a name once and Emend remembers it for this game. Leave one empty to keep it out of the notes.</p>
        {#if out.names.length > 12}
          <input class="field find" bind:value={filter} placeholder="Find" aria-label="Find a name" />
        {/if}
      </div>
      {#each shown as n (n.var)}
        <div class="row">
          <span class="mono var" title={n.var}>{n.var}</span>
          <input class="field" value={n.name} placeholder="hidden" aria-label={`Name for ${n.var}`} onchange={(e) => rename(n, e.currentTarget.value)} />
          <span class="uses muted">{n.uses} {n.uses === 1 ? "choice" : "choices"}</span>
          <span class="reset">{#if n.name !== n.auto}<button class="link" onclick={() => rename(n, null)}>Reset</button>{/if}</span>
        </div>
      {:else}
        <p>No name matches that.</p>
      {/each}
    </div>
  {:else}
    <p class="muted">Emend found no choices that change a value it can read, so the notes would stay empty.</p>
  {/if}
{/if}

<style>
  .read { margin-left: auto; }
  .names { gap: 6px; }
  .top { display: flex; align-items: center; gap: 12px; margin-bottom: 4px; }
  .top p { flex: 1; }
  .find { width: 160px; flex: none; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr) 80px 40px; align-items: center; gap: 12px; }
  .var { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .uses { font-size: 12px; text-align: right; }
</style>
