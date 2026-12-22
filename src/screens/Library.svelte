<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Backup, type Game, type Health, type SaveEntry } from "../lib/api";
  import { ago, bytes, since, when } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import EngineLogo from "../lib/EngineLogo.svelte";
  import RecapDialog from "../lib/Recap.svelte";
  import RescanButton from "../lib/RescanButton.svelte";
  import Loading from "../lib/Loading.svelte";

  let chosen = $state<string | null>(null);
  let restoreOpen = $state(false);
  let restorePoints = $state<Backup[]>([]);

  let recapOf = $state<string | null>(null);

  let naming = $state<SaveEntry | null>(null);
  let name = $state("");
  let note = $state("");
  let nameInput = $state<HTMLInputElement>();

  const labels = $derived(app.library?.labels ?? {});
  const games = $derived(app.library?.games ?? []);
  const game = $derived<Game | undefined>(games.find((g) => g.save_dir === chosen) ?? games[0]);

  let filter = $state("");
  const shown = $derived(games.filter((g) => g.name.toLowerCase().includes(filter.trim().toLowerCase())));
  const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

  // A save the game has written over since is checked again.
  const stamp = (s: SaveEntry) => `${s.path}|${s.modified}|${s.size}`;

  $effect(() => {
    for (const s of game?.saves ?? []) {
      const key = stamp(s);
      if (app.health[key]) continue;
      app.health[key] = "loading";
      api.saveHealth(s.path).then(
        (h) => {
          app.health[key] = h;
        },
        (e) => {
          app.health[key] = { status: "unsupported", detail: errorText(e), engine: null, thumbnail: null, version: null };
        },
      );
    }
  });

  async function addFolder() {
    const dir = await openDialog({ directory: true, title: "Add a game or save folder" });
    if (typeof dir !== "string") return;
    try {
      app.library = await api.addFolder(dir);
      const added = app.library.games.find((g) => g.folders.some((f) => f.startsWith(dir)));
      if (added) chosen = added.save_dir;
      else app.notify("error", "No saves were found in that folder.");
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function openFile() {
    const file = await openDialog({
      title: "Open a save file",
      filters: [
        { name: "Save files", extensions: ["save", "rpgsave", "rmmzsave", "nson", "sav", "savefile", "json", "bak"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof file === "string") app.open(file);
  }

  /** The save the player made last, which is where they left off. */
  const newest = $derived(
    game?.saves.filter((s) => s.file_name !== "persistent").sort((a, b) => b.modified - a.modified)[0],
  );

  async function recapFile() {
    const file = await openDialog({ title: "Pick a save file" });
    if (typeof file === "string") recapOf = file;
  }

  async function showRestore() {
    restorePoints = await api.backups().catch(() => []);
    restoreOpen = true;
  }

  const KEEP_CHOICES = [3, 10, 25, 0];
  const keep = $derived(app.library?.backup_keep ?? 10);

  async function setKeep(limit: number) {
    if (await app.setBackupKeep(limit)) restorePoints = await api.backups().catch(() => []);
  }

  async function restore(b: Backup) {
    const name = b.source.split(/[\\/]/).pop();
    const text = `This restore point replaces ${name}. The current file is backed up first, so this can be undone.`;
    if (!(await app.ask("Restore this save?", text, "Restore"))) return;
    try {
      await api.restoreBackup(b.path);
      app.notify("ok", `Restored ${name}.`);
      restoreOpen = false;
      app.health = {};
      await app.refreshLibrary();
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  function startNaming(s: SaveEntry) {
    naming = s;
    name = labels[s.path]?.name ?? "";
    note = labels[s.path]?.note ?? "";
  }

  $effect(() => nameInput?.focus());

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") naming = null;
  }

  async function saveLabel(newName: string, newNote: string) {
    if (!naming) return;
    try {
      app.library = await api.setLabel(naming.path, newName, newNote);
      naming = null;
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  function pill(h: Health | "loading" | undefined) {
    if (!h || h === "loading") return { text: "Checking", cls: "wait" };
    if (h.status === "healthy") return { text: "Healthy", cls: "ok" };
    if (h.status === "readonly") return { text: "Read only", cls: "warn" };
    return { text: "Unsupported", cls: "bad" };
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="panes">
  <section class="games" aria-label="Games">
    <div class="games-h">
      <span class="h">Library</span>
      <span class="count">{plural(games.length, "game")}, scanned {since(app.scannedAt)}</span>
    </div>
    <div class="scanrow">
      <RescanButton busy={app.scanning} onclick={() => app.refreshLibrary()} />
      {#if shown.length}
        <button class="btn tiny danger clear" title="Take these games off the list. No file is deleted." onclick={() => app.clearGames([...shown])}>
          {filter.trim() ? `Clear ${shown.length} shown` : "Clear all"}
        </button>
      {/if}
    </div>
    <input class="field find" type="search" placeholder="Search games" aria-label="Search games" bind:value={filter} />
    <div class="list">
      {#each shown as g (g.save_dir)}
        <button class="game" class:on={g === game} aria-current={g === game ? "true" : undefined} onclick={() => (chosen = g.save_dir)}>
          <EngineLogo engine={g.engine} name={g.name} size={34} />
          <span class="meta">
            <span class="name">{g.name}</span>
            <span class="under">{plural(g.saves.length, "save")}, {ago(g.last_played)}</span>
          </span>
        </button>
      {:else}
        {#if !app.library}
          <Loading title="Looking for games" hint="Reading your save folders." />
        {:else}
          <p class="none">{games.length ? "No game has that name." : "No games yet."}</p>
        {/if}
      {/each}
    </div>
    <div class="commands">
      <button class="btn wide" title="Pick any save file to see its game version and where it stopped" onclick={recapFile}>Where was I?</button>
      <button class="btn" onclick={addFolder}>Add folder</button>
      <button class="btn" onclick={openFile}>Open a file</button>
    </div>
  </section>

  <section class="detail" aria-label="Saves">
    {#if game}
      <div class="game-h">
        <EngineLogo engine={game.engine} name={game.name} size={52} />
        <div class="title">
          <span class="big" title={game.name}>{game.name}</span>
          <span class="about">
            {game.engine}, {plural(game.saves.length, "save")}, {ago(game.last_played)}{game.folders.length > 1 ? `, saves kept in ${game.folders.length} folders` : ""}
          </span>
          <span class="path" title={game.folders.join("\n")}>{game.save_dir}</span>
        </div>
        {#if newest}
          <button class="btn small primary" title="The game version, scene and last lines of your newest save" onclick={() => (recapOf = newest.path)}>Where was I?</button>
        {/if}
        <button class="btn small" title="Take this game out of the list. No file is deleted." onclick={() => app.removeGame(game)}>Remove from library</button>
      </div>
      <div class="table" role="table">
        <div class="row head" role="row">
          <span></span><span role="columnheader">Save</span><span role="columnheader">Saved</span><span role="columnheader">Size</span><span role="columnheader">Health</span><span></span>
        </div>
        <div class="rows">
          {#each game.saves as s (s.path)}
            {@const h = app.health[stamp(s)]}
            {@const p = pill(h)}
            {@const label = labels[s.path]}
            <div class="row" role="row">
              <button class="thumb" title="Where was I in this save?" aria-label="Where was I in {s.slot}" disabled={p.cls === "bad" || s.file_name === "persistent"} onclick={() => (recapOf = s.path)}>
                {#if h && h !== "loading" && h.thumbnail}
                  <img src={h.thumbnail} alt="" />
                {:else}
                  <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
                    <path d="M6 3h8l5 5v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM14 3v5h5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" />
                  </svg>
                {/if}
              </button>
              <span class="slot">
                <span title={s.file_name}>{s.slot}</span>
                {#if label}
                  <span class="label" title={label.note}>{label.name || label.note}</span>
                {/if}
              </span>
              <span class="soft">
                {when(s.modified)}
                {#if h && h !== "loading" && h.version}<span class="ver" title="Game version">v {h.version}</span>{/if}
              </span>
              <span class="soft">{bytes(s.size)}</span>
              <span><span class="pill {p.cls}" title={h && h !== "loading" ? (h.detail ?? "") : ""}>{p.text}</span></span>
              <span class="right">
                <button class="btn small" onclick={() => startNaming(s)}>{label ? "Rename" : "Name"}</button>
                <button
                  class="btn small"
                  class:primary={p.cls === "ok"}
                  disabled={p.cls === "bad" || app.busy}
                  onclick={() => app.open(s.path)}>Open</button>
              </span>
            </div>
          {:else}
            <div class="none">This game has no saves yet.</div>
          {/each}
        </div>
      </div>
    {:else}
      <div class="welcome">
        <p class="big">No games yet</p>
        <p>Ren'Py saves in %APPDATA%\RenPy show up here by themselves. For other games, add the game folder, or drop it on this window.</p>
        {#if app.library?.removed.length}
          <p>You took {plural(app.library.removed.length, "game")} off the list. Settings brings them back.</p>
        {/if}
        <div class="right">
          <button class="btn primary" onclick={addFolder}>Add folder</button>
          <button class="btn" onclick={openFile}>Open a save file</button>
        </div>
      </div>
    {/if}
    <div class="foot">
      <span>
        {app.library?.backup_count ? `${plural(app.library.backup_count, "restore point")}, ${bytes(app.library.backup_bytes)}.` : "No restore points yet."}
        {keep ? `The newest ${keep} per save are kept.` : "All are kept."}
      </span>
      <button class="btn tiny" onclick={showRestore}>Restore a backup</button>
    </div>
  </section>
</div>

{#if recapOf}
  <RecapDialog path={recapOf} onclose={() => (recapOf = null)} />
{/if}

{#if naming}
  {@const old = labels[naming.path]}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && (naming = null)}>
    <div class="dialog narrow" role="dialog" aria-modal="true" aria-labelledby="name-h">
      <div class="dialog-h">
        <span id="name-h" class="h">Name {naming.slot}</span>
        <span class="tag">Untested</span>
      </div>
      <p class="muted small">Emend keeps this on your computer. The save file is not changed.</p>
      {#if old && old.modified !== naming.modified}
        <p class="small warn">This slot has been saved again since you named it.</p>
      {/if}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          saveLabel(name, note);
        }}
      >
        <label class="field-l">Name
          <input class="field" bind:this={nameInput} bind:value={name} maxlength="60" placeholder="Before the exam" />
        </label>
        <label class="field-l">Note
          <textarea class="field" bind:value={note} maxlength="500" rows="4"></textarea>
        </label>
        <div class="buttons">
          {#if old}<button type="button" class="btn small" onclick={() => saveLabel("", "")}>Remove name</button>{/if}
          <span class="grow"></span>
          <button type="button" class="btn small" onclick={() => (naming = null)}>Cancel</button>
          <button type="submit" class="btn small primary">Keep</button>
        </div>
      </form>
    </div>
  </div>
{/if}

{#if restoreOpen}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && (restoreOpen = false)}>
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="restore-h">
      <div class="dialog-h">
        <span id="restore-h" class="h">Restore points</span>
        <button class="btn small" onclick={() => (restoreOpen = false)}>Close</button>
      </div>
      <div class="points">
        {#each restorePoints as b (b.path)}
          <div class="point">
            <div class="grow">
              <div class="name">{b.game} / {b.source.split(/[\\/]/).pop()}</div>
              <div class="mono muted small">{when(b.created)}, {bytes(b.size)}</div>
            </div>
            <button class="btn small" onclick={() => restore(b)}>Restore</button>
          </div>
        {:else}
          <p class="muted">No restore points yet. One is made before every write.</p>
        {/each}
      </div>
      <div class="keep">
        <span id="keep-l">Keep per save</span>
        <div class="seg" role="radiogroup" aria-labelledby="keep-l">
          {#each KEEP_CHOICES as n (n)}
            <button role="radio" aria-checked={keep === n} class:on={keep === n} onclick={() => setKeep(n)}>{n || "All"}</button>
          {/each}
        </div>
        <span class="muted small">Older ones are deleted after each write.</span>
      </div>
    </div>
  </div>
{/if}

<style>
  .panes { flex: 1; min-height: 0; display: flex; }
  .games { width: 288px; flex: none; display: flex; flex-direction: column; min-height: 0; background: var(--panel); border-right: 1px solid var(--line); }
  .games-h { display: flex; align-items: baseline; justify-content: space-between; padding: 16px 16px 10px; }
  .count { font-size: 12px; color: var(--muted); }
  .scanrow { display: flex; align-items: center; gap: 10px; padding: 0 16px 10px; }
  .clear { margin-left: auto; }
  .find { margin: 0 12px 8px; height: 32px; font-family: var(--sans); font-size: 13px; }
  .list { flex: 1; min-height: 0; overflow-y: auto; padding: 0 8px 8px; display: flex; flex-direction: column; gap: 2px; }
  .game { position: relative; flex: none; display: flex; align-items: center; gap: 12px; padding: 8px 10px; border-radius: 6px; border: 0; background: none; text-align: left; }
  .game:hover { background: var(--card); }
  .game.on { background: var(--raised); }
  .game.on::before { content: ""; position: absolute; left: 0; top: 14px; bottom: 14px; width: 3px; border-radius: 2px; background: var(--bone); }
  .meta { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name { font-weight: 600; font-size: 13.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .under { font-size: 12px; color: var(--muted); white-space: nowrap; }
  .commands { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; padding: 12px; border-top: 1px solid var(--line); }
  .commands .btn { height: 32px; padding: 0 8px; }
  .commands .wide { grid-column: 1 / -1; }
  .detail { flex: 1; min-width: 0; display: flex; flex-direction: column; padding: 20px 24px 12px; gap: 16px; }
  .game-h { display: flex; align-items: center; gap: 16px; min-width: 0; }
  .game-h .title { flex: 1; }
  .big { font-family: var(--display); font-size: 22px; font-weight: 600; }
  .about { font-size: 13px; color: var(--text-soft); }
  .path { font-size: 12px; color: var(--muted); }
  .welcome { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; text-align: center; }
  .welcome p { margin: 0; max-width: 420px; color: var(--text-soft); }
  .welcome .big { color: var(--text); }
  .welcome .right { margin-top: 8px; }
  .table { flex: 1; min-height: 0; display: flex; flex-direction: column; background: var(--card); border: 1px solid var(--line); border-radius: 8px; overflow: hidden; }
  .rows { flex: 1; min-height: 0; overflow-y: auto; }
  .row { display: grid; grid-template-columns: 76px minmax(0, 1fr) 128px 64px 92px 140px; align-items: center; height: 54px; padding: 0 14px; border-bottom: 1px solid var(--line-soft); }
  .row.head { height: 34px; flex: none; background: var(--panel); border-bottom-color: var(--line); font-size: 12px; font-weight: 600; color: var(--muted); }
  .thumb { width: 64px; height: 36px; padding: 0; display: grid; place-items: center; border-radius: 4px; background: var(--raised); border: 1px solid var(--line-strong); color: var(--faint); overflow: hidden; }
  .thumb:hover:not(:disabled) { border-color: var(--bone); }
  .ver { display: block; font-size: 11.5px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .slot { min-width: 0; padding-right: 12px; display: flex; flex-direction: column; font-weight: 600; font-size: 13.5px; }
  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 400; font-size: 12px; color: var(--butter); }
  .soft { font-size: 12.5px; color: var(--text-soft); }
  .right { display: flex; justify-content: flex-end; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .h { font-family: var(--display); font-weight: 600; font-size: 18px; }
  .small { font-size: 12px; }
  .narrow { width: 440px; }
  .narrow p { margin: 0; }
  .narrow form { display: flex; flex-direction: column; gap: 14px; }
  .tag { padding: 2px 9px; border-radius: 999px; font-size: 11.5px; font-weight: 600; background: var(--well); color: var(--money); }
  .warn { color: var(--butter); }
  .field-l { display: flex; flex-direction: column; gap: 6px; font-size: 12.5px; color: var(--text-soft); }
  .field-l .field { font-family: var(--sans); font-size: 13px; }
  textarea.field { height: auto; padding: 8px 10px; resize: vertical; }
  .buttons { display: flex; gap: 8px; }
  .pill.ok { color: var(--progress); background: #243e48; }
  .pill.warn { color: var(--butter); background: var(--butter-wash); }
  .pill.bad { color: var(--unsure); background: #44303f; }
  .pill.wait { color: var(--muted); background: var(--raised); }
  .none { padding: 18px 10px; margin: 0; font-size: 13px; color: var(--muted); }
  .foot { margin-top: auto; flex: none; display: flex; justify-content: space-between; align-items: center; font-size: 12px; color: var(--muted); }
  .scrim { position: fixed; inset: 0; background: rgba(10, 12, 24, 0.6); display: grid; place-items: center; z-index: 40; }
  .dialog { width: 620px; max-height: 70vh; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 10px; padding: 18px 20px; gap: 14px; }
  .dialog-h { display: flex; justify-content: space-between; align-items: center; }
  .points { overflow-y: auto; display: flex; flex-direction: column; gap: 8px; }
  .keep { display: flex; align-items: center; gap: 12px; padding-top: 12px; border-top: 1px solid var(--line); font-size: 13px; }
  .keep .small { margin-left: auto; }
  .point { display: flex; align-items: center; gap: 12px; padding: 10px 14px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); }
</style>
