<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Backup, type Game, type Health, type SaveEntry } from "../lib/api";
  import { ago, bytes, initial, when } from "../lib/format";
  import { app } from "../lib/store.svelte";

  let { dragging = false }: { dragging?: boolean } = $props();

  let chosen = $state<string | null>(null);
  let health = $state<Record<string, Health | "loading">>({});
  let restoreOpen = $state(false);
  let restorePoints = $state<Backup[]>([]);

  let naming = $state<SaveEntry | null>(null);
  let name = $state("");
  let note = $state("");
  let nameInput = $state<HTMLInputElement>();

  const labels = $derived(app.library?.labels ?? {});
  const games = $derived(app.library?.games ?? []);
  const game = $derived<Game | undefined>(games.find((g) => g.save_dir === chosen) ?? games[0]);

  $effect(() => {
    for (const s of game?.saves ?? []) {
      if (health[s.path]) continue;
      health[s.path] = "loading";
      api.saveHealth(s.path).then(
        (h) => (health[s.path] = h),
        (e) => (health[s.path] = { status: "unsupported", detail: errorText(e), engine: null, thumbnail: null }),
      );
    }
  });

  async function addFolder() {
    const dir = await openDialog({ directory: true, title: "Add a game or save folder" });
    if (typeof dir !== "string") return;
    try {
      app.library = await api.addFolder(dir);
      const added = app.library.games.find((g) => g.save_dir.startsWith(dir));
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
      health = {};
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

<div class="sub">
  <div class="title">
    <span class="h">Library</span>
    <span class="mono muted">games and saves found on this computer</span>
  </div>
  <div class="actions">
    <button class="btn" onclick={addFolder}>Add folder</button>
    <button class="btn primary" onclick={openFile}>Open a save file</button>
  </div>
</div>

<div class="body">
  <div class="drop" class:hot={dragging}>
    <div class="grow">
      <div class="drop-h">Drop a save file or a game folder here</div>
      <div class="drop-p">Everything is read on this computer. Emend has no network access.</div>
    </div>
    <div class="engines">
      <span>Ren'Py</span><span>RPG Maker MV/MZ</span><span>JSON</span>
    </div>
  </div>

  <div class="cols">
    <section class="games" aria-label="Games">
      <div class="eyebrow">Games found {games.length}</div>
      {#each games as g (g.save_dir)}
        <button class="game" class:on={g === game} onclick={() => (chosen = g.save_dir)}>
          <span class="tile">{initial(g.name)}</span>
          <span class="meta">
            <span class="name">{g.name}</span>
            <span class="muted small">{g.engine} / {g.saves.length} {g.saves.length === 1 ? "save" : "saves"} / {ago(g.last_played)}</span>
          </span>
        </button>
      {:else}
        <div class="empty">
          <p>No games yet.</p>
          <p class="muted">Ren'Py saves in %APPDATA%\RenPy show up here by themselves. For other games, add the game folder or drop it on this window.</p>
        </div>
      {/each}
      {#if app.library?.folders.length}
        <div class="folders">
          <div class="eyebrow">Added folders</div>
          {#each app.library.folders as f (f)}
            <div class="folder">
              <span class="mono" title={f}>{f}</span>
              <button aria-label="Remove {f} from the library" onclick={async () => (app.library = await api.removeFolder(f))}>Remove</button>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <section class="saves" aria-label="Saves">
      <div class="saves-h">
        <div class="eyebrow">Saves</div>
        {#if game}<span class="mono muted path" title={game.save_dir}>{game.save_dir}</span>{/if}
      </div>
      <div class="table" role="table">
        <div class="row head" role="row">
          <span></span><span role="columnheader">SLOT</span><span role="columnheader">SAVED</span><span role="columnheader">SIZE</span><span role="columnheader">HEALTH</span><span></span>
        </div>
        <div class="rows">
          {#each game?.saves ?? [] as s (s.path)}
            {@const h = health[s.path]}
            {@const p = pill(h)}
            {@const label = labels[s.path]}
            <div class="row" role="row">
              <span class="thumb">
                {#if h && h !== "loading" && h.thumbnail}<img src={h.thumbnail} alt="" />{/if}
              </span>
              <span class="slot">
                <span title={s.file_name}>{s.slot}</span>
                {#if label}
                  <span class="label" title={label.note}>{label.name || label.note}</span>
                {/if}
              </span>
              <span class="soft">{when(s.modified)}</span>
              <span class="mono muted small">{bytes(s.size)}</span>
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
            <div class="none muted">{games.length ? "This game has no saves yet." : "Open a save file or add a folder to begin."}</div>
          {/each}
        </div>
      </div>
      <div class="foot">
        <span>
          {app.library?.backup_count ?? 0} restore points, {bytes(app.library?.backup_bytes ?? 0)}.
          {keep ? `The newest ${keep} per save are kept.` : "All are kept."}
        </span>
        <button class="link" onclick={showRestore}>Restore a backup</button>
      </div>
    </section>
  </div>
</div>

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
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 14px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .title { display: flex; flex-direction: column; line-height: 1.25; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; }
  .actions { margin-left: auto; display: flex; gap: 10px; }
  .body { flex: 1; min-height: 0; padding: 20px 22px; display: flex; flex-direction: column; gap: 18px; }
  .drop { display: flex; align-items: center; gap: 20px; height: 92px; flex: none; padding: 0 24px; border: 1.5px dashed var(--line-strong); border-radius: 16px; background: var(--panel); transition: border-color 0.15s, background 0.15s; }
  .drop.hot { border-color: var(--bone); background: var(--raised); }
  .grow { flex: 1; min-width: 0; }
  .drop-h { font-weight: 700; font-size: 17px; }
  .drop-p { margin-top: 4px; font-size: 13px; color: var(--muted); }
  .engines { display: flex; gap: 6px; }
  .engines span { padding: 3px 10px; border-radius: 7px; background: var(--raised); font-size: 12px; color: var(--text-soft); }
  .cols { flex: 1; min-height: 0; display: flex; gap: 22px; }
  .games { width: 360px; flex: none; display: flex; flex-direction: column; gap: 10px; overflow-y: auto; padding-right: 4px; }
  .game { display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 12px; border: 1px solid var(--line); background: var(--card); text-align: left; }
  .game:hover { border-color: var(--line-strong); }
  .game.on { border-color: var(--bone); background: var(--raised); }
  .tile { width: 40px; height: 40px; flex: none; border-radius: 10px; background: linear-gradient(135deg, #343c5e, #232943); border: 1px solid #3c4568; display: grid; place-items: center; font-weight: 700; font-size: 18px; color: var(--text-soft); }
  .meta { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .name { font-weight: 600; font-size: 14.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small { font-size: 12px; }
  .empty { padding: 14px; border: 1px solid var(--line); border-radius: 12px; background: var(--card); font-size: 13px; }
  .empty p { margin: 0 0 6px; }
  .folders { margin-top: 8px; display: flex; flex-direction: column; gap: 6px; }
  .folder { display: flex; align-items: center; gap: 8px; font-size: 11.5px; }
  .folder .mono { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--muted); }
  .folder button, .link { border: 0; background: none; color: var(--muted); font-size: 12.5px; padding: 2px 4px; border-radius: 6px; }
  .folder button:hover, .link:hover { color: var(--text); text-decoration: underline; }
  .saves { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .saves-h { display: flex; align-items: baseline; gap: 12px; margin-bottom: 10px; min-width: 0; }
  .path { font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .table { flex: 1; min-height: 0; display: flex; flex-direction: column; background: var(--card); border: 1px solid var(--line); border-radius: 14px; overflow: hidden; }
  .rows { flex: 1; min-height: 0; overflow-y: auto; }
  .row { display: grid; grid-template-columns: 78px minmax(0, 1fr) 124px 68px 96px 148px; align-items: center; height: 56px; padding: 0 18px; border-bottom: 1px solid var(--line-soft); }
  .row.head { height: 32px; flex: none; background: var(--panel); border-bottom-color: var(--line); font-size: 11px; font-weight: 600; letter-spacing: 0.07em; color: var(--muted); }
  .thumb { width: 64px; height: 36px; border-radius: 6px; background: linear-gradient(135deg, #343c5e, #232943); border: 1px solid var(--line-strong); overflow: hidden; }
  .thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .slot { min-width: 0; padding-right: 12px; display: flex; flex-direction: column; gap: 1px; font-weight: 600; font-size: 14px; }
  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 400; font-size: 12px; color: var(--butter); }
  .soft { font-size: 13px; color: var(--text-soft); }
  .right { display: flex; justify-content: flex-end; gap: 8px; }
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
  .none { padding: 24px 18px; font-size: 13px; }
  .foot { margin-top: 12px; display: flex; justify-content: space-between; align-items: center; font-size: 12.5px; color: var(--muted); }
  .scrim { position: fixed; inset: 0; background: rgba(10, 12, 24, 0.6); display: grid; place-items: center; z-index: 40; }
  .dialog { width: 620px; max-height: 70vh; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 16px; padding: 18px 20px; gap: 14px; }
  .dialog-h { display: flex; justify-content: space-between; align-items: center; }
  .points { overflow-y: auto; display: flex; flex-direction: column; gap: 8px; }
  .keep { display: flex; align-items: center; gap: 12px; padding-top: 12px; border-top: 1px solid var(--line); font-size: 13px; }
  .keep .small { margin-left: auto; }
  .point { display: flex; align-items: center; gap: 12px; padding: 10px 14px; border-radius: 12px; background: var(--card); border: 1px solid var(--line); }
</style>
