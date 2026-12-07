<script lang="ts">
  import type { Screen } from "../lib/store.svelte";

  let { screen }: { screen: Screen } = $props();

  const info: Partial<Record<Screen, { title: string; release: string; text: string }>> = {
    dowse: {
      title: "Dowse",
      release: "v0.2",
      text: "Compare two saves of the same game, or search for a value you can see on screen, to find which variable is which.",
    },
    fix: {
      title: "Save Fix",
      release: "v0.4",
      text: "Repair a save that a game update broke, and write a fixed copy next to the untouched original.",
    },
    trace: {
      title: "Trace",
      release: "v0.5",
      text: "Read the game's script and show the choices that lead to an ending, then stage the variables it needs.",
    },
    profile: {
      title: "Game profile",
      release: "v0.2",
      text: "Name-pattern rules per game and labels you confirm, so the next save of the same game sorts itself.",
    },
  };
  const m = $derived(info[screen]);
</script>

{#if m}
  <div class="later">
    <span class="tag mono">{m.release}</span>
    <h1>{m.title}</h1>
    <p>{m.text}</p>
    <p class="muted">This module is planned for {m.release}. The Library, Editor and Review screens are ready now.</p>
  </div>
{/if}

<style>
  .later { margin: auto; max-width: 460px; text-align: center; }
  .tag { font-size: 11px; padding: 2px 8px; border-radius: 6px; border: 1px solid var(--line-strong); color: var(--muted); }
  h1 { margin: 14px 0 8px; font-size: 22px; }
  p { margin: 0 0 8px; font-size: 13.5px; line-height: 1.55; color: var(--text-soft); }
  .muted { color: var(--muted); }
</style>
