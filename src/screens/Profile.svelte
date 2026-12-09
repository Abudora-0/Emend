<script lang="ts">
  import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { api, errorText, type Lens, type Profile, type Rule, type Variable } from "../lib/api";
  import { initial, LENS, ruleMatches } from "../lib/format";
  import { app } from "../lib/store.svelte";

  const RULE_LENSES: Lens[] = ["Money", "Hearts", "RouteFlag", "Progress", "Stats", "Items", "Noise"];
  const QUICK: [Lens, string][] = [["Money", "Money"], ["Hearts", "Hearts"], ["RouteFlag", "Flag"], ["Progress", "Progress"], ["Items", "Items"]];
  const ASK = 6;

  const doc = $derived(app.doc);
  const games = $derived((app.library?.games ?? []).filter((g) => g.saves.length));

  let profile = $state<Profile | null>(null);
  let file = $state("");
  let pattern = $state("");
  let lens = $state<Lens>("Hearts");
  let input = $state<HTMLInputElement>();

  $effect(() => {
    const game = doc?.game.name;
    profile = null;
    if (!game) return;
    api.profile(game).then((p) => {
      if (doc?.game.name !== game) return;
      profile = p.profile;
      file = p.file;
    }, (e) => app.notify("error", errorText(e)));
  });

  $effect(() => {
    if (app.profileDraft && profile) {
      pattern = app.profileDraft;
      app.profileDraft = "";
      input?.focus();
    }
  });

  function count(rule: Rule) {
    return doc?.variables.filter((v) => ruleMatches(rule.pattern, v.key, v.path)).length ?? 0;
  }

  /**
   * Unsorted values grouped by the name a rule would use, since one choice
   * sorts them all. Plain values and bigger groups come first.
   */
  const unsorted = $derived.by(() => {
    if (!doc || !profile) return [];
    const skipped = new Set(profile.skipped);
    const groups = new Map<string, Variable[]>();
    for (const v of doc.variables) {
      if (v.lens !== "Unsorted" || !v.editable || skipped.has(v.path)) continue;
      const list = groups.get(v.key);
      if (list) list.push(v);
      else groups.set(v.key, [v]);
    }
    const scalar = (vs: Variable[]) => Number(["Int", "Float", "Bool"].includes(vs[0].kind));
    return [...groups.entries()]
      .map(([key, vars]) => ({ key, vars }))
      .sort((a, b) => scalar(b.vars) - scalar(a.vars) || b.vars.length - a.vars.length);
  });

  function sample(vars: Variable[]) {
    const vals = [...new Set(vars.map((v) => v.text))];
    return vals.slice(0, 3).join(", ") + (vals.length > 3 ? ", ..." : "");
  }

  async function commit(next: Profile) {
    if (!doc) return;
    try {
      const out = await api.saveProfile(next);
      profile = out.profile;
      file = out.file;
      const session = doc.session;
      const vars = await api.reclassify(session);
      if (app.doc?.session === session) app.doc.variables = vars;
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  /** A name with spaces (RPG Maker labels) would split into two patterns. */
  const asPattern = (key: string) => key.trim().replace(/\s+/g, "*");

  function addRule() {
    const p = pattern.trim();
    if (!profile || !p) return;
    const rules = profile.rules.filter((r) => r.pattern !== p);
    commit({ ...profile, rules: [...rules, { pattern: p, lens, on: true }] });
    pattern = "";
  }

  function updateRule(i: number, change: Partial<Rule>) {
    if (!profile) return;
    commit({ ...profile, rules: profile.rules.map((r, j) => (j === i ? { ...r, ...change } : r)) });
  }

  function removeRule(i: number) {
    if (!profile) return;
    commit({ ...profile, rules: profile.rules.filter((_, j) => j !== i) });
  }

  function choose(key: string, vars: Variable[], to: Lens | null) {
    if (!profile) return;
    if (!to) {
      commit({ ...profile, skipped: [...profile.skipped, ...vars.map((v) => v.path)] });
      return;
    }
    const p = asPattern(key);
    commit({ ...profile, rules: [...profile.rules.filter((r) => r.pattern !== p), { pattern: p, lens: to, on: true }] });
  }

  async function exportProfile() {
    if (!profile) return;
    const path = await saveDialog({ title: "Export profile", defaultPath: file, filters: [{ name: "Emend profile", extensions: ["json"] }] });
    if (!path) return;
    try {
      await api.exportProfile(profile.game, path);
      app.notify("ok", `Exported the profile for ${profile.game}.`);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function importProfile() {
    if (!profile || !doc) return;
    const path = await openDialog({ title: "Import a profile", filters: [{ name: "Emend profile", extensions: ["json"] }] });
    if (typeof path !== "string") return;
    const n = profile.rules.length;
    if (n && !(await app.ask("Replace this profile?", `The ${n} rule${n === 1 ? "" : "s"} for ${profile.game} will be replaced by the imported ones.`, "Replace", true))) return;
    try {
      const out = await api.importProfile(profile.game, path);
      profile = out.profile;
      const session = doc.session;
      const vars = await api.reclassify(session);
      if (app.doc?.session === session) app.doc.variables = vars;
      app.notify("ok", `Imported ${out.profile.rules.length} rules.`);
    } catch (e) {
      app.notify("error", errorText(e));
    }
  }

  async function openGame(saves: { path: string }[]) {
    if (saves[0] && (await app.open(saves[0].path))) app.screen = "profile";
  }
</script>

{#if !doc}
  <div class="empty">
    <p class="h">Profiles belong to a game.</p>
    <p class="muted">Open a save and its game's rules show here.</p>
    <div class="picks">
      {#each games.slice(0, 6) as g (g.save_dir)}
        <button class="btn small" onclick={() => openGame(g.saves)}>{g.name}</button>
      {/each}
    </div>
  </div>
{:else}
  <div class="sub">
    <div class="tile">{initial(doc.game.name)}</div>
    <div class="title">
      <span class="h">Profile</span>
      <span class="mono muted">{file}, saved on this computer</span>
    </div>
    <div class="actions">
      <button class="btn small" onclick={importProfile} disabled={!profile}>Import</button>
      <button class="btn small" onclick={exportProfile} disabled={!profile}>Export</button>
    </div>
  </div>

  <div class="body">
    <div class="main">
      <div class="table" role="table" aria-label="Rules for {doc.game.name}">
        <div class="tr head" role="row">
          <span role="columnheader">Name pattern</span><span role="columnheader">Lens</span>
          <span role="columnheader">Matches</span><span role="columnheader">On</span><span></span>
        </div>
        {#each profile?.rules ?? [] as r, i (r.pattern)}
          <div class="tr" role="row" class:off={!r.on}>
            <span class="mono pat" role="cell" title={r.pattern}>{r.pattern}</span>
            <span role="cell">
              <select class="select small" value={r.lens} aria-label="Lens for {r.pattern}" onchange={(e) => updateRule(i, { lens: e.currentTarget.value as Lens })}>
                {#each RULE_LENSES as l (l)}<option value={l}>{l === "Noise" ? "Hidden as noise" : LENS[l].label}</option>{/each}
              </select>
            </span>
            <span class="mono muted" role="cell">{count(r)} variable{count(r) === 1 ? "" : "s"}</span>
            <span role="cell">
              <button class="switch" role="switch" aria-checked={r.on} aria-label="Use rule {r.pattern}" onclick={() => updateRule(i, { on: !r.on })}><span></span></button>
            </span>
            <span role="cell"><button class="x" aria-label="Delete rule {r.pattern}" title="Delete rule" onclick={() => removeRule(i)}>×</button></span>
          </div>
        {:else}
          <p class="msg">{profile ? "No rules yet. Add one below, or sort the unsorted values on the right." : "Loading..."}</p>
        {/each}
        <form class="tr add" onsubmit={(e) => { e.preventDefault(); addRule(); }}>
          <input class="field" bind:this={input} bind:value={pattern} placeholder="new pattern, for example heart_*" aria-label="New name pattern" />
          <select class="select small" bind:value={lens} aria-label="Lens for the new rule">
            {#each RULE_LENSES as l (l)}<option value={l}>{l === "Noise" ? "Hidden as noise" : LENS[l].label}</option>{/each}
          </select>
          <span class="mono muted">{pattern.trim() ? `${count({ pattern, lens, on: true })} match` : ""}</span>
          <button class="btn small primary" type="submit" disabled={!pattern.trim() || !profile}>Add rule</button>
        </form>
      </div>
      <p class="note">
        Rules only change how Smart mode groups variables. Classic always shows everything, and a rule never edits a save.
        Separate several patterns with spaces; <span class="mono">*</span> matches anything.
      </p>
    </div>

    <aside>
      <section>
        <div class="eyebrow">Unsorted, {unsorted.length}</div>
        {#each unsorted.slice(0, ASK) as g (g.key)}
          <div class="ask">
            <div class="row">
              <span class="mono name" title={g.vars.map((v) => v.path).join("\n")}>{g.key}</span>
              {#if g.vars.length > 1}<span class="muted count">{g.vars.length} variables</span>{/if}
              <button class="skip" onclick={() => choose(g.key, g.vars, null)}>Skip</button>
            </div>
            <div class="mono muted val">{sample(g.vars)}</div>
            <div class="choices">
              {#each QUICK as [l, label] (l)}
                <button style:--c={LENS[l].color} onclick={() => choose(g.key, g.vars, l)}>{label}</button>
              {/each}
            </div>
          </div>
        {:else}
          <p class="hint">Nothing left to sort in this save.</p>
        {/each}
        {#if unsorted.length > ASK}
          <p class="hint">{unsorted.length - ASK} more below. Each choice becomes a rule for this game.</p>
        {/if}
      </section>
    </aside>
  </div>
{/if}

<style>
  .empty { margin: auto; text-align: center; max-width: 460px; }
  .empty p { margin: 0 0 6px; }
  .picks { margin-top: 14px; display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .sub { height: 56px; flex: none; display: flex; align-items: center; gap: 14px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .tile { width: 34px; height: 34px; flex: none; border-radius: 9px; display: grid; place-items: center; background: var(--raised); font-weight: 700; }
  .title { display: flex; flex-direction: column; line-height: 1.25; min-width: 0; }
  .h { font-weight: 700; font-size: 16px; }
  .title .mono { font-size: 11px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .actions { margin-left: auto; display: flex; gap: 10px; }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 340px; }
  .main { min-width: 0; min-height: 0; overflow: auto; padding: 16px 22px; display: flex; flex-direction: column; gap: 12px; }
  aside { min-height: 0; overflow: auto; border-left: 1px solid var(--line); padding: 16px; }

  .table { border: 1px solid var(--line); border-radius: 12px; background: var(--panel); overflow: hidden; }
  .tr { display: grid; grid-template-columns: minmax(0, 1.6fr) 170px 120px 50px 30px; gap: 12px; align-items: center; padding: 0 14px; min-height: 44px; border-bottom: 1px solid var(--line-soft); font-size: 13px; }
  .tr.head { min-height: 34px; font-size: 11px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); background: var(--card); }
  .tr.off .pat { color: var(--faint); text-decoration: line-through; }
  .tr.add { grid-template-columns: minmax(0, 1.6fr) 170px 120px 80px; border-bottom: 0; padding: 10px 14px; background: var(--card); }
  .pat { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .msg { margin: 0; padding: 14px; font-size: 13px; color: var(--muted); border-bottom: 1px solid var(--line-soft); }
  .note { margin: 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }

  .switch { width: 34px; height: 20px; padding: 2px; border-radius: 999px; border: 0; background: var(--line-strong); display: flex; }
  .switch span { width: 16px; height: 16px; border-radius: 50%; background: var(--muted); transition: transform 0.12s; }
  .switch[aria-checked="true"] { background: var(--bone); }
  .switch[aria-checked="true"] span { background: var(--on-bone); transform: translateX(14px); }
  .x { width: 26px; height: 26px; border: 0; border-radius: 7px; background: none; color: var(--faint); font-size: 17px; line-height: 1; }
  .x:hover { color: var(--unsure); background: var(--raised); }

  section { display: flex; flex-direction: column; gap: 10px; padding: 16px; border-radius: 14px; background: var(--card); border: 1px solid var(--line); }
  .hint { margin: 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .ask { display: flex; flex-direction: column; gap: 6px; padding: 10px 0; border-top: 1px solid var(--line-soft); }
  .row { display: flex; gap: 10px; align-items: center; min-width: 0; }
  .name { font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .count { flex: none; font-size: 11.5px; }
  .val { font-size: 11.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .skip { margin-left: auto; flex: none; border: 0; background: none; padding: 2px 4px; font-size: 12px; color: var(--muted); text-decoration: underline; text-underline-offset: 3px; }
  .skip:hover { color: var(--text); }
  .choices { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 4px; }
  .choices button { height: 26px; padding: 0; border-radius: 7px; border: 1px solid var(--line-strong); background: none; font-size: 11.5px; color: var(--c, var(--muted)); }
  .choices button:hover { background: var(--raised); border-color: var(--c, var(--faint)); }
</style>
