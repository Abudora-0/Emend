<script lang="ts">
  import type { Snippet } from "svelte";
  import { app, type Screen } from "./store.svelte";

  let {
    title,
    subtitle = "",
    back = false,
    lead,
    actions,
    tabs,
    flush = false,
  }: { title: string; subtitle?: string; back?: boolean; lead?: Snippet; actions?: Snippet; tabs?: Snippet; flush?: boolean } = $props();

  const NAMES: Record<Screen, string> = {
    library: "Library", editor: "Editor", review: "Editor", dowse: "Dowse", fix: "Fix",
    trace: "Trace", mods: "Mods", profile: "Profile", settings: "Settings",
  };
  const target = $derived(app.previous && app.previous !== app.screen ? app.previous : "library");
</script>

<header class="head" class:tabbed={flush}>
  {#if back}
    <button class="back" onclick={() => app.back()}>
      <svg viewBox="0 0 20 20" width="14" height="14" aria-hidden="true"><path d="M12 4l-6 6 6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
      Back to {NAMES[target]}
    </button>
  {/if}
  <div class="row">
    {@render lead?.()}
    <div class="titles">
      <h1>{title}</h1>
      {#if subtitle}<p>{subtitle}</p>{/if}
    </div>
    <div class="actions">{@render actions?.()}</div>
  </div>
  {@render tabs?.()}
</header>

<style>
  .head { flex: none; display: flex; flex-direction: column; gap: 8px; padding: 16px 28px 16px; border-bottom: 1px solid var(--line); }
  .head.tabbed { padding-bottom: 0; }
  .back { align-self: flex-start; display: inline-flex; align-items: center; gap: 4px; margin-left: -8px; padding: 3px 8px; border: 0; border-radius: 6px; background: none; font-size: 12.5px; color: var(--muted); }
  .back:hover { color: var(--text); background: var(--raised); }
  .row { display: flex; align-items: center; gap: 14px; min-height: 44px; }
  .titles { flex: 1; min-width: 0; }
  h1 { margin: 0; font-family: var(--display); font-size: 22px; font-weight: 600; line-height: 1.25; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  p { margin: 2px 0 0; font-size: 13px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .actions { display: flex; align-items: center; gap: 10px; flex: none; }
</style>
