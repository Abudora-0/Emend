<script lang="ts">
  import { api, errorText, type WebGame } from "./api";
  import { app } from "./store.svelte";

  let { game, changed }: { game: WebGame; changed: () => Promise<void> } = $props();

  let busy = $state(false);

  async function run(change: () => Promise<void>, done: string) {
    busy = true;
    try {
      await change();
      app.notify("ok", done);
      await changed();
    } catch (e) {
      app.notify("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  const set = (on: boolean) =>
    run(() => api.webWalkthroughSet(game.dir, on), on ? "Walkthrough added. It shows from the next time the game starts." : "Walkthrough removed.");
  const forget = () => run(() => api.webForget(game.dir), `${game.name} is off the list. Its folder was left as it is.`);
</script>

<div class="card">
  <div class="head">
    <span class="ftitle">Walkthrough hints</span>
    <span class="tag unsure">Experimental</span>
  </div>
  <p>
    {#if game.notes}
      Each choice is coloured: green when it helps, red when it costs you something or misses a route, yellow when it
      changes nothing that matters. A note beside it says what changes, such as <span class="code">Mika trust +2</span>,
      or which scene it goes to.
    {:else}
      Emend does not know how this game writes its choices, so the notes cannot say what will happen. The mod remembers
      what each choice changed and shows it the next time you see it. That needs the game to keep its values where a
      script can read them: a Redux store or ordinary global variables.
    {/if}
  </p>
  {#if game.notes}
    <p>
      In games with a rewind of their own, <b>See all</b> first plays the other answers, rewinds, then plays yours. It
      works where the answers come back to the same story.
    </p>
  {/if}
  <p>
    In the game, a Walkthrough button at the top left opens a menu to switch notes and colours off and to change story
    values.
  </p>
  <p>
    Adds one script beside the game's page and one line in the page that loads it. Removing the walkthrough takes both
    out again. A game update may undo it, so add it again afterwards.
  </p>
  <div class="act">
    <button class="btn small" class:primary={!game.installed} onclick={() => set(!game.installed)} disabled={busy}>
      {busy ? "Working..." : game.installed ? "Remove from game" : "Add to game"}
    </button>
    {#if game.installed}
      <span class="hint">In the game.</span>
    {:else}
      <button class="btn small forget" onclick={forget} disabled={busy}>Remove from this list</button>
    {/if}
  </div>
</div>

<style>
  .forget { margin-left: auto; }
</style>
