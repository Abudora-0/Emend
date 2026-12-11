<script lang="ts">
  import { app, type Screen } from "./store.svelte";
  import Wordmark from "./Wordmark.svelte";

  let { searchInput = $bindable() }: { searchInput?: HTMLInputElement } = $props();

  const tabs: { id: Screen; label: string; beta?: boolean }[] = [
    { id: "library", label: "Library" },
    { id: "editor", label: "Editor" },
    { id: "dowse", label: "Dowse" },
    { id: "fix", label: "Fix", beta: true },
    { id: "trace", label: "Trace", beta: true },
    { id: "mods", label: "Mods", beta: true },
    { id: "profile", label: "Profile" },
  ];

  const active = $derived(app.screen === "review" ? "editor" : app.screen);

  function go(id: Screen) {
    app.screen = id;
  }

  function onSearch() {
    if (app.doc && app.screen !== "editor") app.screen = "editor";
  }
</script>

<header>
  <button class="home" onclick={() => go("library")} aria-label="Emend library"><Wordmark /></button>
  <div class="rule"></div>
  <nav aria-label="Modules">
    {#each tabs as t (t.id)}
      <button class:on={active === t.id} aria-current={active === t.id ? "page" : undefined} onclick={() => go(t.id)}>
        {t.label}{#if t.beta}<span class="beta">beta</span>{/if}
      </button>
    {/each}
  </nav>
  <label class="cmd">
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
  <span class="offline" title="Emend makes no network connections"><span class="dot"></span>offline</span>
  <button class="gear" class:on={app.screen === "settings"} aria-label="Settings" title="Settings" onclick={() => go("settings")}>
    <svg viewBox="0 0 20 20" width="17" height="17" aria-hidden="true">
      <path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"
        d="M8.6 2.5h2.8l.4 2.1 1.5.9 2-.8 1.4 2.4-1.6 1.4v1.8l1.6 1.4-1.4 2.4-2-.8-1.5.9-.4 2.1H8.6l-.4-2.1-1.5-.9-2 .8-1.4-2.4 1.6-1.4V9.1L3.3 7.7l1.4-2.4 2 .8 1.5-.9z" />
      <circle cx="10" cy="10" r="2.4" fill="none" stroke="currentColor" stroke-width="1.6" />
    </svg>
  </button>
</header>

<style>
  header { height: 60px; flex: none; display: flex; align-items: center; gap: 20px; padding: 0 22px; border-bottom: 1px solid var(--line); background: linear-gradient(180deg, #1c2135, var(--slate)); }
  .home { border: 0; background: none; padding: 4px; display: flex; }
  .rule { width: 1px; height: 28px; background: var(--line); }
  nav { display: flex; gap: 4px; }
  nav button { display: flex; align-items: center; padding: 7px 14px; border-radius: 9px; font-size: 13.5px; font-weight: 600; border: 0; background: none; color: var(--muted); }
  nav button:hover { color: var(--text); }
  nav button.on { background: var(--raised); color: var(--text); }
  .beta { font-family: var(--mono); font-size: 9.5px; margin-left: 6px; padding: 1px 5px; border-radius: 5px; border: 1px solid var(--line-strong); color: var(--muted); font-weight: 400; }
  .cmd { flex: 1; max-width: 340px; margin-left: auto; display: flex; align-items: center; gap: 10px; height: 36px; padding: 0 12px; border: 1px solid var(--line-strong); border-radius: 10px; background: var(--card); }
  .cmd:focus-within { border-color: var(--bone); }
  .cmd input { flex: 1; min-width: 0; border: 0; background: none; outline: none; font-size: 13px; color: var(--text); }
  .cmd input::placeholder { color: var(--muted); }
  .cmd .kbd { background: #2a3050; color: var(--muted); padding: 2px 6px; border-radius: 5px; }
  .offline { display: flex; align-items: center; gap: 7px; font-family: var(--mono); font-size: 11px; color: var(--muted); }
  .gear { margin-left: -6px; width: 34px; height: 34px; display: grid; place-items: center; border-radius: 9px; border: 0; background: none; color: var(--muted); }
  .gear:hover { color: var(--text); }
  .gear.on { background: var(--raised); color: var(--text); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--progress); }

  @media (max-width: 1240px) {
    header { gap: 12px; padding: 0 16px; }
    nav { gap: 2px; }
    nav button { padding: 7px 9px; }
    .beta { margin-left: 4px; padding: 1px 3px; }
    .cmd .kbd { display: none; }
  }
</style>
