<script lang="ts">
  import ScreenHeader from "../lib/ScreenHeader.svelte";
  import EngineLogo from "../lib/EngineLogo.svelte";
  import RescanButton from "../lib/RescanButton.svelte";
  import Loading from "../lib/Loading.svelte";
  import Fold from "../lib/Fold.svelte";
  import { api, errorText, type Effect, type TraceAtom, type TraceChoice, type TraceOut } from "../lib/api";
  import { app } from "../lib/store.svelte";

  let out = $state<TraceOut | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let goal = $state<number | null>(null);

  const doc = $derived(app.doc);
  const renpy = $derived(doc?.info.engine.startsWith("Ren'Py") ?? false);

  $effect(() => {
    const session = doc?.session;
    if (session !== undefined && renpy) {
      goal = null;
      load(session, null, false);
    } else {
      out = null;
    }
  });

  async function load(session: number, pick: number | null, rescan: boolean) {
    loading = true;
    failure = null;
    try {
      const o = await api.trace(session, pick, rescan);
      if (session !== app.doc?.session) return;
      out = o;
      goal = o.goal;
    } catch (e) {
      failure = errorText(e);
    } finally {
      loading = false;
    }
  }

  const goalVars = $derived(new Set((out?.atoms ?? []).map((a) => a.var).filter((v): v is string => !!v)));
  const fixes = $derived((out?.atoms ?? []).filter((a) => (a.state === "short" || a.state === "unset") && a.to !== null));
  const stageable = $derived(fixes.filter((a) => a.path && doc?.variables.some((v) => v.path === a.path && v.editable)));
  const missing = $derived(fixes.filter((a) => !stageable.includes(a)));

  const num = (n: number) => (Number.isInteger(n) ? String(n) : String(Math.round(n * 100) / 100));

  type Chip = { text: string; tone: "gain" | "set" | "lock" | "plain" };

  function chip(e: Effect): Chip {
    const goalVar = goalVars.has(e.var);
    if (e.op === "add") {
      const text = `${e.by >= 0 ? "+" : "-"}${num(Math.abs(e.by))} ${e.var}`;
      return { text, tone: goalVar && e.by > 0 ? "gain" : "plain" };
    }
    if (e.to === true) return { text: `sets ${e.var}`, tone: "set" };
    if (e.to === false) return { text: goalVar ? `locks ${e.var}` : `clears ${e.var}`, tone: goalVar ? "lock" : "plain" };
    return { text: `${e.var} = ${typeof e.to === "number" ? num(e.to) : `"${e.to}"`}`, tone: "plain" };
  }

  function chips(c: TraceChoice): Chip[] {
    const all = c.effects.map(chip);
    if (c.cond) all.push({ text: `needs ${c.cond.length > 26 ? c.cond.slice(0, 25) + "..." : c.cond}`, tone: "plain" });
    return all;
  }

  const shown = (all: Chip[]) => all.slice(0, 4);

  function dot(a: TraceAtom) {
    return a.state === "met" ? "met" : a.state === "unknown" ? "unknown" : "short";
  }

  function haveText(a: TraceAtom) {
    if (a.state === "met") return a.to === null && a.have !== null && /^-?\d/.test(a.have) ? `you have ${a.have}` : "set";
    if (a.state === "unknown") return "cannot check";
    if (a.state === "unset") return "not in this save";
    return a.have !== null && /^-?\d/.test(a.have) ? `you have ${a.have}` : a.have === null || a.have === "false" ? "not set" : `is ${a.have}`;
  }

  const humanize = (l: string) => {
    const t = l.replace(/[_.]/g, " ");
    return t.charAt(0).toUpperCase() + t.slice(1);
  };

  const plan = $derived(
    stageable.map((a) => (a.to === "true" || a.to === "false" ? `${a.var} to ${a.to}` : `${a.var} to ${a.to}`)),
  );

  const planText = $derived.by(() => {
    if (!plan.length) return "";
    const list = plan.length > 1 ? `${plan.slice(0, -1).join(", ")} and ${plan[plan.length - 1]}` : plan[0];
    return `Skips the replay: sets ${list}, then you review and write as usual.`;
  });

  function outlook(g: { var: string; now: number | null; need: number | null; best: number }) {
    const total = (g.now ?? 0) + g.best;
    if (g.need === null) return { total, text: "The best pick at each menu adds up to this." };
    if (total > g.need) return { total, text: `The check needs ${num(g.need)}, so you can lose ${num(total - g.need)} and still pass.` };
    if (total === g.need) return { total, text: `The check needs ${num(g.need)}, so every pick counts.` };
    return { total, text: `The check needs ${num(g.need)} but the choices ahead only reach ${num(total)}. Staging the value skips the gap.` };
  }

  const STEPS = ["Pick a goal", "See what is missing", "Stage it in the Editor"];
  const step = $derived(!out ? 1 : app.staged.length ? 3 : 2);

  const subtitle = $derived([doc?.game.name, out?.game_dir ? "read from the game folder" : null].filter(Boolean).join(" / "));
</script>

<ScreenHeader title="Trace" subtitle={subtitle || "No save open"} back>
  {#snippet lead()}<EngineLogo engine={doc?.game.engine} name={doc?.game.name ?? "?"} size={40} />{/snippet}
  {#snippet actions()}
    {#if doc && renpy}<RescanButton busy={loading} onclick={() => load(doc.session, goal, true)} />{/if}
  {/snippet}
  {#snippet tabs()}
    {#if out?.goals.length}
      <ol class="steps" aria-label="Steps">
        {#each STEPS as s, i (s)}
          <li class:done={step > i + 1} class:now={step === i + 1}><span class="n">{step > i + 1 ? "\u2713" : i + 1}</span>{s}</li>
        {/each}
      </ol>
    {/if}
  {/snippet}
</ScreenHeader>

{#if !doc || !renpy}
  <div class="empty">
    <p class="h">{doc ? "Trace reads Ren'Py games." : "Open a save to trace it."}</p>
    <p class="muted">
      Trace follows the choices in a game's script toward an ending and shows what your save is missing. Open a Ren'Py save in
      the Editor first.
    </p>
    <button class="btn primary" onclick={() => (app.screen = "library")}>Go to Library</button>
  </div>
{:else if out && !out.game_dir}
  <div class="empty">
    <p class="h">Where is {doc.game.name} installed?</p>
    <p class="muted">
      Trace reads the game's script, so it needs the game's folder. Save Fix asks for it once and Trace uses the same answer.
    </p>
    <button class="btn primary" onclick={() => (app.screen = "fix")}>Set it in Save Fix</button>
  </div>
{:else if failure}
  <div class="empty"><p class="msg error">{failure}</p></div>
{:else if loading && !out}
  <Loading title="Reading the game's script" hint="Large games take a few seconds." />
{:else if out && !out.goals.length}
  <div class="empty">
    <p class="h">No ending checks found.</p>
    <p class="muted">
      Trace looks for conditions like <span class="code">if aff_mika >= 8:</span> that send the story to another label.
      This game's script has none it can read{#if out.custom_menus}, and {out.custom_menus} {out.custom_menus === 1 ? "menu uses" : "menus use"} custom code{/if}.
    </p>
  </div>
{:else if out}
  <div class="body">
    <div class="left">
      <section class="card">
        <div class="eyebrow">Goal</div>
        <select class="select goalpick" value={goal} onchange={(e) => doc && load(doc.session, Number(e.currentTarget.value), false)} aria-label="Goal">
          {#each out.goals as g (g.id)}
            <option value={g.id}>{g.title}{g.ending ? "" : ` (${g.cond.length > 28 ? g.cond.slice(0, 27) + "..." : g.cond})`}</option>
          {/each}
        </select>
        <div class="atoms">
          {#each out.atoms as a, i (i)}
            <div class="atom">
              <span class="dot {dot(a)}"></span>
              <span class="mono expr">{a.text}</span>
              <span class="state {dot(a)}">{haveText(a)}</span>
            </div>
          {/each}
        </div>
      </section>

      <section class="card note">
        {#if out.position}
          Your save is at <span class="mono">{out.position}</span>. Choices from here on are the ones that matter for this goal.
        {:else}
          Emend could not tell where this save is, so the route is shown from the start of the game.
        {/if}
      </section>

      <Fold title="How Trace works">
        <p>Trace reads the game's script, finds the check that decides an ending, and lists the choices that move the numbers it needs.</p>
        <p>It never changes your save. Staging only queues edits for you to review.</p>
      </Fold>
    </div>

    <div class="right">
      {#each out.groups as g (g.label)}
        <section class="card route">
          <div class="rhead"><span class="gtitle">{humanize(g.label)}</span><span class="mono muted gname">{g.label}</span></div>
          {#each g.menus as m, mi (mi)}
            <div class="menu" class:divided={mi > 0}>
              {#each m.choices as c, ci (ci)}
                {@const all = chips(c)}
                <div class="choice" class:best={c.best}>
                  <span class="ctext">{c.text}</span>
                  <span class="chips">
                    {#each shown(all) as ch, k (k)}<span class="chip {ch.tone}">{ch.text}</span>{/each}
                    {#if all.length > 4}<span class="chip plain" title={all.slice(4).map((x) => x.text).join(", ")}>+{all.length - 4}</span>{/if}
                    {#if !all.length}<span class="chip plain">no change</span>{/if}
                  </span>
                  <span class="bestmark">{c.best ? "Best" : ""}</span>
                </div>
              {/each}
            </div>
          {/each}
        </section>
      {:else}
        <section class="card route">
          <p class="hint pad">No menus lead to this check from where the save is. It may depend on code Trace cannot read.</p>
        </section>
      {/each}

      <div class="foot">
        <section class="card">
          <div class="eyebrow">With the best picks</div>
          {#each out.gains as g (g.var)}
            {@const o = outlook(g)}
            <div class="gain"><span class="mono big">{g.var} {num(o.total)}</span></div>
            <p class="hint">{o.text}</p>
          {:else}
            <p class="hint">No menu on this route adds to a number the goal needs.</p>
          {/each}
          <p class="hint faint">An estimate: it adds the best pick of each menu ahead of the save.</p>
        </section>
        <Fold title="How sure this is">
          <ul class="sure">
            <li>Read {out.files} script {out.files === 1 ? "file" : "files"}.</li>
            {#if out.custom_menus}<li>{out.custom_menus} {out.custom_menus === 1 ? "menu uses" : "menus use"} custom code and {out.custom_menus === 1 ? "was" : "were"} skipped.</li>{/if}
            <li>{out.random ? `${out.random} random ${out.random === 1 ? "event" : "events"} on this route, so a pick can still fall either way.` : "No random events found on this route."}</li>
          </ul>
          <div class="shield"><b>Spoiler shield on</b><span>Only choices and numbers are shown, never story text.</span></div>
        </Fold>
      </div>
    </div>
  </div>

  <div class="bar">
    <div class="barinfo">
      {#if stageable.length}
        <b>{stageable.length === 1 ? "1 change" : `${stageable.length} changes`} ready</b>
        <span>{planText}</span>
      {:else if !out.atoms.some((a) => a.state === "short" || a.state === "unset")}
        <b>Nothing to change</b><span>This save already meets every condition Trace can read.</span>
      {:else}
        <b>Nothing to stage</b>
        <span>{missing.length ? `${missing.map((a) => a.var).join(", ")} ${missing.length === 1 ? "is" : "are"} not a value this save holds.` : "Pick another goal."}</span>
      {/if}
    </div>
    <button class="btn primary" onclick={() => app.stageAll(stageable)} disabled={!stageable.length}>
      {stageable.length ? "Stage in Editor" : "Nothing to stage"}
    </button>
  </div>
{/if}

<style>
  .steps { margin: 0; padding: 4px 0 12px; list-style: none; display: flex; gap: 22px; font-size: 12.5px; color: var(--muted); }
  .steps li { display: flex; align-items: center; gap: 8px; }
  .steps .n { width: 20px; height: 20px; display: grid; place-items: center; border-radius: 50%; border: 1px solid var(--line-strong); font-size: 11px; font-weight: 600; }
  .steps .now { color: var(--text); font-weight: 600; }
  .steps .now .n { background: var(--bone); border-color: var(--bone); color: var(--on-bone); }
  .steps .done .n { background: var(--raised); color: var(--progress); }
  .bar { flex: none; display: flex; align-items: center; gap: 20px; padding: 12px 28px; border-top: 1px solid var(--line); background: var(--panel); }
  .barinfo { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; font-size: 12.5px; color: var(--muted); }
  .barinfo b { color: var(--text); font-size: 13.5px; }
  .bar .btn { height: 40px; padding: 0 22px; }
  .empty { margin: auto; max-width: 480px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 8px; }
  .empty p { margin: 0; line-height: 1.5; }
  .empty .btn { margin-top: 8px; }
  .msg.error { color: #ffd0d0; }

  .body { flex: 1; min-height: 0; display: flex; gap: 20px; padding: 20px 22px; }
  .left { width: 320px; flex: none; display: flex; flex-direction: column; gap: 14px; min-height: 0; overflow: auto; }
  .right { flex: 1; min-width: 0; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 12px; padding-right: 4px; }
  .card { padding: 16px 18px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 8px; }
  .card.note { padding: 14px 18px; font-size: 13px; line-height: 1.5; color: var(--text-soft); display: block; }
  .goalpick { width: 100%; }
  .atoms { display: flex; flex-direction: column; }
  .atom { display: flex; align-items: center; gap: 10px; padding: 10px 0; border-bottom: 1px solid var(--line); }
  .atom:last-child { border-bottom: 0; }
  .dot { width: 10px; height: 10px; flex: none; border-radius: 50%; }
  .dot.met { background: var(--progress); }
  .dot.short { background: var(--butter); }
  .dot.unknown { background: var(--faint); }
  .expr { flex: 1; min-width: 0; font-size: 12.5px; overflow-wrap: anywhere; }
  .state { font-size: 12px; white-space: nowrap; }
  .state.met { color: var(--progress); }
  .state.short { color: var(--butter); }
  .state.unknown { color: var(--muted); }
  .hint { margin: 0; font-size: 12px; line-height: 1.5; color: var(--muted); }
  .hint.pad { padding: 4px 6px; }
  .hint.faint { color: var(--faint); }

  .route { padding: 12px 8px 8px; gap: 2px; }
  .rhead { display: flex; align-items: baseline; gap: 10px; padding: 0 14px 8px; }
  .rhead .mono { font-size: 11px; }
  .gtitle { font-weight: 600; font-size: 14.5px; }
  .gname { margin-left: auto; font-size: 11px; }
  .menu.divided { margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--line-soft); }
  .choice { display: flex; align-items: center; gap: 12px; padding: 8px 14px; border-radius: 5px; }
  .choice.best { background: var(--raised); box-shadow: inset 3px 0 0 var(--bone); }
  .ctext { flex: 1; min-width: 0; font-size: 13.5px; }
  .chips { display: flex; gap: 6px; flex-wrap: wrap; justify-content: flex-end; max-width: 62%; }
  .chip { padding: 2px 10px; border-radius: 999px; font-size: 12px; font-weight: 500; white-space: nowrap; }
  .chip.gain { color: var(--butter); background: var(--butter-wash); }
  .chip.set { color: var(--route); background: #243650; }
  .chip.lock { color: var(--unsure); background: #44303f; }
  .chip.plain { color: var(--text-soft); background: var(--well); }
  .bestmark { width: 34px; text-align: right; color: var(--bone); font-weight: 700; font-size: 12px; }

  .foot { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .gain .big { font-size: 20px; }
  .sure { margin: 0; padding-left: 18px; font-size: 12.5px; line-height: 1.7; color: var(--text-soft); }
  .shield { margin-top: 4px; padding: 10px 12px; border-radius: 6px; background: var(--well); display: flex; flex-direction: column; gap: 2px; font-size: 12px; color: var(--muted); }
  .shield b { color: var(--progress); font-weight: 600; }
  .code { font-family: var(--mono); font-size: 12px; padding: 1px 5px; border-radius: 5px; background: var(--well); color: var(--text); }
</style>
