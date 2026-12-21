<script lang="ts">
  import Cross from "./lib/Cross.svelte";
  import Spinner from "./lib/Spinner.svelte";
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { api, errorText } from "./lib/api";
  import { app } from "./lib/store.svelte";
  import TopBar from "./lib/TopBar.svelte";
  import Rail from "./lib/Rail.svelte";
  import Library from "./screens/Library.svelte";
  import Editor from "./screens/Editor.svelte";
  import Review from "./screens/Review.svelte";
  import Ask from "./lib/Ask.svelte";
  import Settings from "./screens/Settings.svelte";
  import Dowse from "./screens/Dowse.svelte";
  import Profile from "./screens/Profile.svelte";
  import Fix from "./screens/Fix.svelte";
  import Trace from "./screens/Trace.svelte";
  import Mods from "./screens/Mods.svelte";

  let searchInput = $state<HTMLInputElement>();
  let dragging = $state(false);

  async function dropped(paths: string[]) {
    const [first] = paths;
    if (!first) return;
    // A path without an extension or with a trailing separator is treated as a folder.
    const name = first.split(/[\\/]/).pop() ?? "";
    const looksLikeFile = /\.[a-z0-9]+$/i.test(name) || name === "persistent";
    if (looksLikeFile) {
      await app.open(first);
    } else {
      try {
        app.library = await api.addFolder(first);
        app.screen = "library";
        app.notify("ok", `Added ${name} to the library.`);
      } catch (e) {
        app.notify("error", errorText(e));
      }
    }
  }

  onMount(() => {
    app.refreshLibrary().then(() => {
      if (app.library) app.mode = app.library.start_mode;
    });
    api.launchPath().then((p) => {
      if (p) app.open(p);
    });
    const unlisten = [
      listen<string>("open-path", (e) => app.open(e.payload)),
      getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === "over" || e.payload.type === "enter") dragging = true;
        else if (e.payload.type === "drop") {
          dragging = false;
          dropped(e.payload.paths);
        } else dragging = false;
      }),
    ];
    return () => unlisten.forEach((u) => u.then((f) => f()));
  });

  const BACKABLE = ["dowse", "trace", "profile"];

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.defaultPrevented && !app.question && BACKABLE.includes(app.screen)) {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag !== "INPUT" && tag !== "SELECT" && tag !== "TEXTAREA") app.back();
    }
    if (e.ctrlKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      searchInput?.focus();
      searchInput?.select();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="shell">
  <TopBar bind:searchInput />
  <div class="window">
  <Rail />
  <main>
    {#if app.screen === "library"}
      <Library />
    {:else if app.screen === "editor"}
      <Editor />
    {:else if app.screen === "review"}
      <Review />
    {:else if app.screen === "dowse"}
      <Dowse />
    {:else if app.screen === "profile"}
      <Profile />
    {:else if app.screen === "fix"}
      <Fix />
    {:else if app.screen === "trace"}
      <Trace />
    {:else if app.screen === "mods"}
      <Mods />
    {:else if app.screen === "settings"}
      <Settings />
    {/if}
  </main>
  </div>
  {#if dragging}
    <div class="drop" aria-hidden="true"><span>Drop a save file or a game folder</span></div>
  {/if}
  {#if app.busy}
    <div class="toast" role="status"><Spinner size={14} /><span>Opening the save</span></div>
  {:else if app.toast}
    <div class="toast {app.toast.kind}" role="status">
      <span>{app.toast.text}</span>
      <button class="btn icon" aria-label="Dismiss message" onclick={() => (app.toast = null)}><Cross /></button>
    </div>
  {/if}
  <Ask />
</div>

<style>
  .shell { height: 100%; display: flex; flex-direction: column; overflow: hidden; }
  .window { flex: 1; min-height: 0; display: flex; }
  main { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .drop { position: fixed; inset: 10px; display: grid; place-items: center; border: 2px dashed var(--bone); border-radius: 12px; background: rgba(17, 20, 42, 0.88); font-family: var(--display); font-size: 20px; font-weight: 600; z-index: 60; pointer-events: none; }
  .toast { position: fixed; left: 50%; bottom: 46px; transform: translateX(-50%); max-width: 720px; display: flex; gap: 14px; align-items: center; padding: 10px 12px 10px 16px; border-radius: 8px; background: var(--raised); border: 1px solid var(--line-strong); box-shadow: 0 10px 30px rgba(0, 0, 0, 0.35); font-size: 13px; z-index: 50; }
  .toast.ok { border-color: #2f5a4a; }
  .toast.error { border-color: #6a3a45; color: #ffd0d0; }
</style>
