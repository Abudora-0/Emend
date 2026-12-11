<script lang="ts">
  import { api, errorText, type RoomNeed, type RoomsOut } from "./api";
  import { app } from "./store.svelte";

  let { saveDir }: { saveDir: string } = $props();

  let out = $state<RoomsOut | null>(null);
  let failure = $state<string | null>(null);

  $effect(() => {
    load(saveDir, app.doc?.session ?? null);
  });

  async function load(dir: string, session: number | null) {
    failure = null;
    try {
      const o = await api.recollection(dir, session);
      if (dir === saveDir) out = o;
    } catch (e) {
      failure = errorText(e);
    }
  }

  const missing = (needs: RoomNeed[]) => needs.filter((n) => n.state === "short" && n.path);
  const all = $derived(missing((out?.entries ?? []).flatMap((e) => e.needs)));
  /** Whether a save of this game is open to compare with. */
  const compared = $derived((out?.entries ?? []).some((e) => e.needs.some((n) => n.state !== "unknown")));

  // One value often gates several scenes, so it is staged once, at the highest it needs.
  function stage(needs: RoomNeed[]) {
    const best = new Map<string, RoomNeed>();
    for (const n of needs) {
      const have = best.get(n.path!);
      if (!have || (n.to !== "true" && Number(n.to) > Number(have.to))) best.set(n.path!, n);
    }
    app.stageAll([...best.values()]);
  }

  function text(n: RoomNeed) {
    const want = n.to === "true" ? "on" : `${n.to} or more`;
    if (n.state === "unknown") return want;
    if (n.state === "met") return "met";
    return n.have === null || n.have === "false" ? `needs ${want}` : `${n.have}, needs ${want}`;
  }
</script>

{#if failure}
  <p class="msg error">{failure}</p>
{:else if !out}
  <p>Reading the game's data.</p>
{:else if !out.readable}
  <div class="card">
    <div class="head"><span class="ftitle">The game's data could not be read</span></div>
    <p>Emend looks for a data folder beside the saves folder. Some games pack or encrypt it, and those cannot be read.</p>
  </div>
{:else}
  <div class="card">
    <div class="head">
      <span class="ftitle">Recollection room</span>
      <span class="tag unsure">Untested</span>
    </div>
    {#if out.maps.length}
      <p>
        Found in the map{out.maps.length === 1 ? "" : "s"} <span class="code">{out.maps.join(", ")}</span>. Below is what the
        scenes there wait for. Stage what is missing, then review and write the save as usual. A scene can also check things
        Emend does not read, such as items.
      </p>
      <div class="act">
        {#if all.length}
          <button class="btn small primary" onclick={() => stage(all)}>Stage all</button>
        {:else if compared}
          <span class="hint">This save already meets everything listed.</span>
        {:else}
          <span class="hint">Open a save of this game to compare it and stage values.</span>
          <button class="btn small" onclick={() => (app.screen = "library")}>Go to Library</button>
        {/if}
      </div>
    {:else}
      <p>Emend found no map in this game whose name suggests a recollection room, gallery or replay.</p>
    {/if}
  </div>

  {#if out.entries.length}
    <div class="eyebrow">Scenes</div>
    <div class="card">
      {#each out.entries as e, i (i)}
        {@const ready = missing(e.needs)}
        <div class="scene">
          <div class="what">
            <span>{e.event}</span>
            <span class="muted map">{e.map}</span>
          </div>
          <span class="needs">
            {#each e.needs as n, j (j)}<span class="need {n.state}">{n.name}: {text(n)}</span>{/each}
          </span>
          {#if ready.length}<button class="btn small" onclick={() => stage(ready)}>Stage</button>{/if}
        </div>
      {/each}
    </div>
  {:else if out.maps.length}
    <p class="muted">No scene there waits for a switch or variable.</p>
  {/if}
{/if}

<style>
  .scene { display: flex; align-items: center; gap: 12px; padding: 8px 0 0; border-top: 1px solid var(--line); }
  .scene:first-child { border-top: 0; padding-top: 0; }
  .what { width: 200px; flex: none; display: flex; flex-direction: column; gap: 2px; overflow-wrap: anywhere; font-size: 13px; }
  .map { font-size: 11.5px; }
  .needs { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; gap: 4px 14px; font-size: 12px; color: var(--muted); }
  .need.met { color: var(--progress); }
  .need.short { color: var(--butter); }
</style>
