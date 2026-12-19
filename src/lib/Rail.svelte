<script lang="ts">
  import { app, type Screen } from "./store.svelte";

  // Paths on a 24 by 24 grid, drawn as 1.7 px outlines.
  const ICONS: Partial<Record<Screen, string>> = {
    library:
      "M5.6 4h3.3A1.6 1.6 0 0 1 10.5 5.6v3.3a1.6 1.6 0 0 1-1.6 1.6H5.6A1.6 1.6 0 0 1 4 8.9V5.6A1.6 1.6 0 0 1 5.6 4zM15.1 4h3.3A1.6 1.6 0 0 1 20 5.6v3.3a1.6 1.6 0 0 1-1.6 1.6h-3.3a1.6 1.6 0 0 1-1.6-1.6V5.6A1.6 1.6 0 0 1 15.1 4zM5.6 13.5h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3A1.6 1.6 0 0 1 8.9 20H5.6A1.6 1.6 0 0 1 4 18.4v-3.3a1.6 1.6 0 0 1 1.6-1.6zM15.1 13.5h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6h-3.3a1.6 1.6 0 0 1-1.6-1.6v-3.3a1.6 1.6 0 0 1 1.6-1.6z",
    editor: "M4 20l1-4.2L16.3 4.5a2.1 2.1 0 0 1 3 3L8 18.8zM14.5 6.4l3 3",
    dowse: "M10.5 16.5a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM15 15l5 5",
    fix: "M20 7.5a4.5 4.5 0 0 1-6 4.2L7 18.7a2 2 0 1 1-2.8-2.8l7-7A4.5 4.5 0 0 1 16.5 3.5l-2.7 2.7 2.3 2.3z",
    trace: "M6 20.2a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4zM18 8.2a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4zM8.2 18H14a3.5 3.5 0 0 0 0-7h-4a3.5 3.5 0 0 1 0-7h5.8",
    mods: "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5",
    profile: "M12 12.1a3.6 3.6 0 1 0 0-7.2 3.6 3.6 0 0 0 0 7.2zM5 20c.4-3.6 3.2-5.5 7-5.5s6.6 1.9 7 5.5",
    settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM9 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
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
    <i>
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <path d={ICONS[id]} fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round" />
      </svg>
    </i>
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
  nav { width: 88px; flex: none; display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 12px 0; background: var(--well); border-right: 1px solid var(--line); overflow-y: auto; }
  button { width: 76px; flex: none; display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 6px 0; border: 0; background: none; color: var(--muted); font-size: 11.5px; font-weight: 500; }
  i { display: grid; place-items: center; width: 46px; height: 30px; border-radius: 15px; }
  button:hover { color: var(--text); }
  button:hover i { background: var(--raised); }
  button.on { color: var(--bone); font-weight: 600; }
  button.on i { background: var(--bone); color: var(--on-bone); }
  .end { margin-top: auto; }
</style>
