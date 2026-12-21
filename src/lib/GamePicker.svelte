<script lang="ts">
  import { tick } from "svelte";
  import type { Game } from "./api";
  import EngineLogo from "./EngineLogo.svelte";
  import { app } from "./store.svelte";

  let {
    games,
    value,
    pick,
    align = "right",
  }: { games: Game[]; value: string | null; pick: (saveDir: string) => void; align?: "left" | "right" } = $props();

  let open = $state(false);
  let filter = $state("");
  let root = $state<HTMLDivElement>();
  let trigger = $state<HTMLButtonElement>();
  let search = $state<HTMLInputElement>();

  const current = $derived(games.find((g) => g.save_dir === value));
  const shown = $derived(games.filter((g) => g.name.toLowerCase().includes(filter.trim().toLowerCase())));

  async function toggle() {
    open = !open;
    filter = "";
    await tick();
    search?.focus();
  }

  function close() {
    open = false;
    trigger?.focus();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") return close();
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...(root?.querySelectorAll<HTMLElement>(".pick") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = e.key === "ArrowDown" ? at + 1 : at - 1;
    (items[next] ?? (next < 0 ? search : items[at]))?.focus();
  }

  function outside(e: PointerEvent) {
    if (open && !root?.contains(e.target as Node)) open = false;
  }
</script>

<svelte:window onpointerdown={outside} />

<div class="picker" bind:this={root}>
  <button class="trigger" bind:this={trigger} aria-haspopup="true" aria-expanded={open} aria-label="Game" onclick={toggle}>
    <span>{current?.name ?? "Pick a game"}</span>
    <svg viewBox="0 0 10 6" width="10" height="6" aria-hidden="true"><path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" /></svg>
  </button>
  {#if open}
    <div class="menu {align}" role="presentation" onkeydown={onKey}>
      <input class="field" type="search" placeholder="Search games" aria-label="Search games" bind:value={filter} bind:this={search} />
      <ul>
        {#each shown as g (g.save_dir)}
          <li class:on={g.save_dir === value}>
            <button
              class="pick"
              onclick={() => {
                pick(g.save_dir);
                close();
              }}
            >
              <EngineLogo engine={g.engine} name={g.name} size={26} />
              <span>{g.name}</span>
            </button>
            <button class="x" aria-label="Remove {g.name} from the library" title="Remove from library" onclick={() => app.removeGame(g)}>×</button>
          </li>
        {:else}
          <li class="none">No game has that name.</li>
        {/each}
      </ul>
      {#if shown.length}
        <button
          class="clear"
          title="Take these games off the list. No file is deleted."
          onclick={() => {
            const listed = [...shown];
            open = false;
            app.clearGames(listed);
          }}>{filter.trim() ? `Clear the ${shown.length} shown` : "Clear all"}</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .picker { position: relative; width: 100%; }
  .trigger { width: 100%; height: 34px; display: flex; align-items: center; gap: 10px; padding: 0 12px; border-radius: 6px; border: 1px solid var(--line-strong); background: var(--card); color: var(--text); font-size: 13px; text-align: left; }
  .trigger:hover { border-color: var(--faint); }
  .trigger span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .trigger svg { flex: none; color: var(--muted); }
  .menu.left { left: 0; }
  .menu.right { right: 0; }
  .menu { position: absolute; top: calc(100% + 4px); width: 320px; display: flex; flex-direction: column; gap: 6px; padding: 6px; border-radius: 8px; border: 1px solid var(--line-strong); background: var(--panel); box-shadow: 0 14px 34px rgba(0, 0, 0, 0.45); z-index: 30; }
  .field { font-family: var(--sans); font-size: 13px; }
  ul { margin: 0; padding: 0; list-style: none; max-height: 320px; overflow-y: auto; }
  li { display: flex; align-items: center; border-radius: 5px; }
  li:hover, li:focus-within { background: var(--card); }
  li.on { background: var(--raised); }
  .pick { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; padding: 5px 6px; border: 0; border-radius: 5px; background: none; text-align: left; font-size: 13px; }
  .pick span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .x { flex: none; width: 26px; height: 26px; margin-right: 4px; border: 0; border-radius: 4px; background: none; color: var(--faint); font-size: 17px; line-height: 1; }
  .x:hover { color: var(--unsure); background: var(--line); }
  .clear { height: 30px; border: 0; border-top: 1px solid var(--line); border-radius: 0 0 5px 5px; background: none; color: var(--text-soft); font-size: 12.5px; }
  .clear:hover { color: var(--unsure); background: var(--card); }
  .none { padding: 10px; font-size: 13px; color: var(--muted); }
</style>
