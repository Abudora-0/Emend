<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Game } from "../lib/api";
  import { initial } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import Gallery from "../lib/Gallery.svelte";
  import ModFiles from "../lib/ModFiles.svelte";
  import Recollection from "../lib/Recollection.svelte";
  import Walkthrough from "../lib/Walkthrough.svelte";

  type Tool = "walkthrough" | "gallery" | "files";
  const TOOL_NAME: Record<Tool, string> = { walkthrough: "Walkthrough", gallery: "Gallery", files: "Files" };
  const isRenpy = (g: Game) => g.engine.startsWith("Ren'Py");
  const toolsFor = (g: Game): Tool[] => {
    if (isRenpy(g)) return ["walkthrough", "gallery", "files"];
    return /^RPG Maker( M[VZ])?$/.test(g.engine) ? ["gallery", "files"] : ["files"];
  };

  const games = $derived((app.library?.games ?? []).filter((g) => g.saves.length));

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
    const dir = await openDialog({ directory: true, title: "Pick the folder where a Ren'Py game is installed" });
    if (typeof dir !== "string") return;
    try {
      const saveDir = await api.openGame(dir);
      await app.refreshLibrary();
      gameDir = saveDir;
      version++;
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }
</script>

<div class="sub">
  <div class="tile">{initial(game?.name ?? "?")}</div>
  <div class="title">
    <span class="h">Mods</span>
    <span class="mono muted">{game ? `${game.name} / ${game.engine}` : "No game"}</span>
  </div>
  {#if tools.length > 1}
    <div class="seg tools" role="group" aria-label="Tool">
      {#each tools as t (t)}
        <button class:on={tool === t} aria-pressed={tool === t} onclick={() => (picked = t)}>{TOOL_NAME[t]}</button>
      {/each}
    </div>
  {/if}
  {#if games.length}
    <select class="select pickgame" value={gameDir} onchange={(e) => (gameDir = e.currentTarget.value)} aria-label="Game">
      {#each games as g (g.save_dir)}<option value={g.save_dir}>{g.name}</option>{/each}
    </select>
  {/if}
  <button class="btn small opengame" onclick={openGame}>Open a game folder</button>
</div>

<div class="body">
  <div class="column">
    {#key `${game?.save_dir}|${version}`}
      {#if tool === "files" || !game}
        <ModFiles saveDir={game?.save_dir ?? null} gameDir={game?.game_dir ?? null} />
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
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 14px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .tile { width: 34px; height: 34px; flex: none; border-radius: 9px; display: grid; place-items: center; background: var(--raised); font-weight: 700; }
  .title { display: flex; flex-direction: column; line-height: 1.25; min-width: 0; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pickgame { margin-left: auto; width: 220px; flex: none; }
  .opengame { flex: none; }
  .tools { flex: none; margin-left: 6px; }
  .body { flex: 1; min-height: 0; overflow: auto; padding: 18px 22px; }
  .column { max-width: 760px; margin: 0 auto; display: flex; flex-direction: column; gap: 12px; }

  /* Shared by the tool panels. */
  .column :global(.card) { padding: 16px; border-radius: 14px; background: var(--card); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 10px; }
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
