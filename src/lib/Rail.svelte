<script lang="ts">
  import { app, type Screen } from "./store.svelte";

  // Paths on a 24 by 24 grid, drawn as 1.7 px outlines.
  const ICONS: Partial<Record<Screen, string>> = {
    library:
      "M5.6 4h3.3A1.6 1.6 0 0 1 10.5 5.6v3.3a1.6 1.6 0 0 1-1.6 1.6H5.6A1.6 1.6 0 0 1 4 8.9V5.6A1.6 1.6 0 0 1 5.6 4zM15.1 4h3.3A1.6 1.6 0 0 1 20 5.6v3.3a1.6 1.6 0 0 1-1.6 1.6h-3.3a1.6 1.6 0 0 1-1.6-1.6V5.6A1.6 1.6 0 0 1 15.1 4zM5.6 13.5h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3A1.6 1.6 0 0 1 8.9 20H5.6A1.6 1.6 0 0 1 4 18.4v-3.3a1.6 1.6 0 0 1 1.6-1.6zM15.1 13.5h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6h-3.3a1.6 1.6 0 0 1-1.6-1.6v-3.3a1.6 1.6 0 0 1 1.6-1.6z",
    editor: "M4 20l1-4.2L16.3 4.5a2.1 2.1 0 0 1 3 3L8 18.8zM14.5 6.4l3 3",
    dowse: "M10.5 16.5a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM15 15l5 5",
    // A save disk with a check on it: a save, repaired.
    fix: "M5 4h11l4 4v11a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM8 4v4h7V4M8.5 14l2.5 2.5 4.5-4.5",
    // One path forking into two.
    trace: "M12 21v-6M12 15c0-4-6-4-6-10M12 15c0-4 6-4 6-10M3 8l3-4 3 4M15 8l3-4 3 4",
    // A puzzle piece.
    mods: "M10 6V5a2 2 0 1 1 4 0v1h4a1 1 0 0 1 1 1v4h-1a2 2 0 1 0 0 4h1v4a1 1 0 0 1-1 1h-4v-1a2 2 0 1 0-4 0v1H6a1 1 0 0 1-1-1v-4h1a2 2 0 1 0 0-4H5V7a1 1 0 0 1 1-1z",
    // A name tag, as a profile is a game's naming rules.
    profile: "M4 5a1 1 0 0 1 1-1h6.6a1 1 0 0 1 .7.3l7.4 7.4a1 1 0 0 1 0 1.4l-6.6 6.6a1 1 0 0 1-1.4 0l-7.4-7.4a1 1 0 0 1-.3-.7zM8.6 8.6h.01",
    settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM9 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
  };

  const PAGES: [Screen, string][] = [
    ["library", "Library"],
    ["editor", "Editor"],
    ["dowse", "Dowse"],
    ["fix", "Save Fix"],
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
