<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import Wordmark from "./Wordmark.svelte";

  let { searchInput = $bindable() }: { searchInput?: HTMLInputElement } = $props();

  onMount(() => {
    api.aiSettings().then(
      (s) => {
        app.ai = s;
      },
      () => {},
    );
  });

  function onSearch() {
    if (app.doc && app.screen !== "editor") app.screen = "editor";
  }
</script>

<header>
  <button class="home" onclick={() => (app.screen = "library")} aria-label="Emend library"><Wordmark size={15} /></button>
  <label class="cmd">
    <svg viewBox="0 0 20 20" width="14" height="14" aria-hidden="true">
      <path d="M8.5 14a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11zM12.6 12.6 17 17" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
    </svg>
    <input
      bind:this={searchInput}
      bind:value={app.search}
      oninput={onSearch}
      aria-label="Find a variable"
      placeholder={app.doc ? "Find a variable" : "Open a save to search it"}
      disabled={!app.doc}
    />
    <span class="kbd">Ctrl K</span>
  </label>
  {#if app.ai?.enabled}
    <span class="offline" title="Emend goes online only when you press Send in Ask AI"><span class="dot ai"></span>Ask AI on</span>
  {:else}
    <span class="offline" title="Emend makes no network connections"><span class="dot"></span>Offline</span>
  {/if}
</header>

<style>
  header { height: 50px; flex: none; display: grid; grid-template-columns: 1fr minmax(0, 460px) 1fr; align-items: center; gap: 16px; padding: 0 16px; border-bottom: 1px solid var(--line); background: var(--well); }
  .home { justify-self: start; border: 0; background: none; padding: 4px; display: flex; }
  .cmd { display: flex; align-items: center; gap: 9px; height: 32px; padding: 0 10px; border: 1px solid var(--line-strong); border-radius: 6px; background: var(--card); color: var(--muted); }
  .cmd:focus-within { border-color: var(--bone); }
  .cmd input { flex: 1; min-width: 0; border: 0; background: none; outline: none; font-size: 13px; color: var(--text); }
  .cmd input::placeholder { color: var(--muted); }
  .cmd .kbd { background: var(--raised); color: var(--muted); padding: 1px 6px; border-radius: 4px; }
  .offline { justify-self: end; display: flex; align-items: center; gap: 7px; font-size: 12px; color: var(--muted); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--progress); }
  .dot.ai { background: var(--route); }
</style>
