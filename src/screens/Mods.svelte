<script lang="ts">
  import ScreenHeader from "../lib/ScreenHeader.svelte";
  import EngineLogo from "../lib/EngineLogo.svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Game, type WebGame } from "../lib/api";
  import { app } from "../lib/store.svelte";
  import Gallery from "../lib/Gallery.svelte";
  import GamePicker from "../lib/GamePicker.svelte";
  import ModFiles from "../lib/ModFiles.svelte";
  import Recollection from "../lib/Recollection.svelte";
  import Walkthrough from "../lib/Walkthrough.svelte";
  import WebWalkthrough from "../lib/WebWalkthrough.svelte";

  type Tool = "walkthrough" | "gallery" | "files";
  const TOOL_NAME: Record<Tool, string> = { walkthrough: "Walkthrough", gallery: "Gallery", files: "Game files" };
  const isRenpy = (g: Game) => g.engine.startsWith("Ren'Py");
  const isWeb = (g: Game) => g.engine === "Web game";
  const toolsFor = (g: Game): Tool[] => {
    if (isRenpy(g)) return ["walkthrough", "gallery", "files"];
    if (isWeb(g)) return ["walkthrough", "files"];
    return /^RPG Maker( M[VZ])?$/.test(g.engine) ? ["gallery", "files"] : ["files"];
  };

  let web = $state<WebGame[]>([]);
  /** A folder of an engine Emend has no walkthrough for. */
  let other = $state<WebGame | null>(null);

  // Web games are listed beside the library's, keyed by their install folder.
  const games = $derived<Game[]>([
    ...(app.library?.games ?? []).filter((g) => g.saves.length),
    ...web.map((w) => ({ name: w.name, engine: "Web game", save_dir: w.dir, game_dir: w.dir, saves: [], last_played: 0 })),
  ]);
  const webGame = $derived(web.find((w) => w.dir === gameDir));

  async function loadWeb() {
    try {
      web = await api.webGames();
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }
  // Again whenever the list changes, as clearing it forgets web games too.
  $effect(() => {
    app.library;
    loadWeb();
  });

  let gameDir = $state<string | null>(null);
  let picked = $state<Tool>("walkthrough");
  /** Bumped when the folder changes, so the open tool reads it again. */
  let version = $state(0);

  const game = $derived<Game | undefined>(games.find((g) => g.save_dir === gameDir));
  // Mod files work on any folder, with or without a game in the library.
  const tools = $derived<Tool[]>(game ? toolsFor(game) : ["files"]);
  const tool = $derived(tools.includes(picked) ? picked : tools[0]);

  $effect(() => {
    if (gameDir && games.some((g) => g.save_dir === gameDir)) return;
    const open = app.doc && games.find((g) => g.saves.some((s) => s.path === app.doc!.path));
    gameDir = (open ?? games[0])?.save_dir ?? null;
  });

  async function locate() {
    if (!gameDir) return false;
    const dir = await openDialog({ directory: true, title: `Pick the folder where ${game?.name ?? "the game"} is installed` });
    if (typeof dir !== "string") return false;
    try {
      await api.setGameDir(gameDir, dir);
      return true;
    } catch (e) {
      app.notify("error", errorText(e));
      return false;
    }
  }

  async function openGame() {
    const dir = await openDialog({ directory: true, title: "Pick the folder where a game is installed" });
    if (typeof dir !== "string") return;
    other = null;
    try {
      const found = await api.webGame(dir);
      if (found?.engine) {
        other = found;
        return;
      }
      if (found) {
        await loadWeb();
        gameDir = found.dir;
        picked = "walkthrough";
        version++;
        return;
      }
      const saveDir = await api.openGame(dir);
      await app.refreshLibrary();
      gameDir = saveDir;
      version++;
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }
</script>

<ScreenHeader flush title="Mods" subtitle={game ? `${game.name}, ${game.engine}` : "No game picked"}>
  {#snippet lead()}<EngineLogo engine={game?.engine} name={game?.name ?? "?"} size={40} />{/snippet}
  {#snippet actions()}
    {#if games.length}
      <div class="pickgame"><GamePicker {games} value={gameDir} pick={(dir) => ((gameDir = dir), (other = null))} /></div>
    {/if}
    <button class="btn small" onclick={openGame}>Open a game folder</button>
  {/snippet}
  {#snippet tabs()}
    <div class="tabs" role="tablist" aria-label="Mod type">
      {#each tools as t (t)}
        <button role="tab" aria-selected={tool === t} class:on={tool === t} onclick={() => (picked = t)}>{TOOL_NAME[t]}</button>
      {/each}
    </div>
  {/snippet}
</ScreenHeader>

<div class="body">
  <div class="column">
    {#if other}
      <div class="card">
        <div class="head"><span class="ftitle">No walkthrough for this engine</span></div>
        <p>
          <b>{other.name}</b> looks like {other.engine}. Emend can add a walkthrough to Ren'Py games and to games built as
          web pages, such as most Electron and NW.js story games.
        </p>
        <p>
          To find what a choice changes here, save before it, choose, save again and compare the two saves in Dowse, if
          Emend can open this game's saves.
        </p>
        <div><button class="btn small" onclick={() => (other = null)}>Close</button></div>
      </div>
    {/if}
    {#key `${game?.save_dir}|${version}`}
      {#if tool === "walkthrough" && webGame}
        <WebWalkthrough game={webGame} changed={loadWeb} />
      {:else if tool === "files" || !game}
        <ModFiles saveDir={game && !isWeb(game) ? game.save_dir : null} gameDir={game?.game_dir ?? null} />
      {:else if tool === "walkthrough"}
        <Walkthrough saveDir={game.save_dir} game={game.name} {locate} />
      {:else if isRenpy(game)}
        <Gallery saveDir={game.save_dir} game={game.name} {locate} />
      {:else}
        <Recollection saveDir={game.save_dir} />
      {/if}
    {/key}
  </div>
</div>

<style>
  .pickgame { width: 240px; flex: none; }
  .tabs { display: flex; gap: 22px; margin-top: 6px; }
  .tabs button { padding: 8px 2px 10px; border: 0; border-bottom: 2px solid transparent; background: none; font-size: 13.5px; font-weight: 600; color: var(--muted); }
  .tabs button:hover { color: var(--text); }
  .tabs button.on { color: var(--text); border-bottom-color: var(--bone); }
  .body { flex: 1; min-height: 0; overflow: auto; padding: 18px 22px; }
  .column { max-width: 760px; margin: 0 auto; display: flex; flex-direction: column; gap: 12px; }

  /* Shared by the tool panels. */
  .column :global(.card) { padding: 16px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 10px; }
  .column :global(p) { margin: 0; font-size: 13px; line-height: 1.55; color: var(--text-soft); }
  .column :global(.head) { display: flex; align-items: center; gap: 10px; }
  .column :global(.ftitle) { font-weight: 700; font-size: 14px; }
  .column :global(.tag) { margin-left: auto; padding: 2px 9px; border-radius: 999px; font-size: 11.5px; font-weight: 600; }
  .column :global(.tag.unsure) { background: var(--well); color: var(--money); }
  .column :global(.act) { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .column :global(.hint) { font-size: 12.5px; color: var(--muted); }
  .column :global(.code) { font-family: var(--mono); font-size: 12px; padding: 1px 5px; border-radius: 5px; background: var(--well); color: var(--text); }
  .column :global(.msg.error) { color: #ffd0d0; }
  .column :global(.link) { border: 0; background: none; padding: 0; font-size: 12.5px; color: var(--muted); text-decoration: underline; text-underline-offset: 3px; }
  .column :global(.link:hover:not(:disabled)) { color: var(--text); }
</style>
