<script lang="ts">
  import { app, type Screen } from "./store.svelte";

  // Paths on a 20 by 20 grid, drawn as outlines.
  const ICONS: Partial<Record<Screen, string>> = {
    library: "M3.5 3.5h5v5h-5zM11.5 3.5h5v5h-5zM3.5 11.5h5v5h-5zM11.5 11.5h5v5h-5z",
    editor: "M12.8 3.6l3.6 3.6-8.9 8.9H3.9v-3.6zM11 5.4l3.6 3.6",
    dowse: "M4 7h11M12.5 4l3 3-3 3M16 13H5M7.5 10l-3 3 3 3",
    fix: "M12.6 3.2a4 4 0 0 0-4.1 5.6L3.4 13.9a1.9 1.9 0 0 0 2.7 2.7l5.1-5.1a4 4 0 0 0 5.6-4.1l-2.4 2.4-2.7-.6-.6-2.7z",
    trace: "M5 6.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6zM15 17.1a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6zM5 6.5v5.8a3 3 0 0 0 3 3h5.2M9.5 4.7H12a3 3 0 0 1 3 3v5.8",
    mods: "M8 4.5a2 2 0 0 1 4 0V6h3.5v3.5H14a2 2 0 0 0 0 4h1.5V17H4.5v-3.5H6a2 2 0 0 0 0-4H4.5V6H8z",
    profile: "M3.5 6h7M14 6h2.5M3.5 14H6M9.5 14h7M12.2 4.2v3.6M7.8 12.2v3.6",
    settings:
      "M8.6 2.5h2.8l.4 2.1 1.5.9 2-.8 1.4 2.4-1.6 1.4v1.8l1.6 1.4-1.4 2.4-2-.8-1.5.9-.4 2.1H8.6l-.4-2.1-1.5-.9-2 .8-1.4-2.4 1.6-1.4V9.1L3.3 7.7l1.4-2.4 2 .8 1.5-.9zM10 12.4a2.4 2.4 0 1 0 0-4.8 2.4 2.4 0 0 0 0 4.8z",
  };

  const PAGES: [Screen, string][] = [
    ["library", "Library"],
    ["editor", "Editor"],
    ["dowse", "Dowse"],
    ["fix", "Fix"],
    ["trace", "Trace"],
    ["mods", "Mods"],
    ["profile", "Profile"],
  ];

  const active = $derived(app.screen === "review" ? "editor" : app.screen);
</script>

{#snippet item(id: Screen, label: string)}
  <button class:on={active === id} aria-current={active === id ? "page" : undefined} onclick={() => (app.screen = id)}>
    <svg viewBox="0 0 20 20" width="19" height="19" aria-hidden="true">
      <path d={ICONS[id]} fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" stroke-linecap="round" />
    </svg>
    <span>{label}</span>
  </button>
{/snippet}

<nav aria-label="Modules">
  {#each PAGES as [id, label] (id)}
    {@render item(id, label)}
  {/each}
  <div class="end">{@render item("settings", "Settings")}</div>
</nav>

<style>
  nav { width: 76px; flex: none; display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 10px 0; background: var(--well); border-right: 1px solid var(--line); overflow-y: auto; }
  button { position: relative; width: 64px; flex: none; display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 8px 0 7px; border: 0; border-radius: 6px; background: none; color: var(--muted); font-size: 11.5px; }
  button:hover { color: var(--text); background: var(--panel); }
  button.on { color: var(--text); background: var(--raised); }
  button.on::before { content: ""; position: absolute; left: 0; top: 16px; bottom: 16px; width: 3px; border-radius: 2px; background: var(--bone); }
  .end { margin-top: auto; }
</style>
