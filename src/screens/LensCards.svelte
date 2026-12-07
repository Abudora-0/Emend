<script lang="ts">
  import type { Lens, Variable } from "../lib/api";
  import { grouped, LENS, type LensFilter } from "../lib/format";
  import { app } from "../lib/store.svelte";

  let { vars, filter = $bindable() }: { vars: Variable[]; filter: LensFilter } = $props();

  const by = (l: Lens) => vars.filter((v) => v.lens === l);
  const val = (v: Variable) => app.stagedFor(v.path)?.to ?? v.text;
  const nonNoise = $derived(vars.filter((v) => v.lens !== "Noise"));

  const money = $derived(by("Money"));
  const mainMoney = $derived(
    money.filter((v) => v.kind === "Int" || v.kind === "Float").sort((a, b) => b.confidence - a.confidence || Number(b.text) - Number(a.text))[0],
  );
  const moneyStaged = $derived(mainMoney ? app.stagedFor(mainMoney.path) : undefined);
  const sparkline = $derived.by(() => {
    if (!moneyStaged) return { points: "0,14 100,14", dot: null as number | null };
    const a = Number(moneyStaged.from), b = Number(moneyStaged.to);
    const hi = Math.max(a, b, 1), lo = Math.min(a, b, 0);
    const y = (n: number) => 23 - ((n - lo) / (hi - lo || 1)) * 20;
    return { points: `0,${y(a)} 50,${y(a)} 100,${y(b)}`, dot: y(b) };
  });

  const hearts = $derived(by("Hearts").filter((v) => v.kind === "Int"));
  const heartGroups = $derived(new Set(hearts.map((v) => v.group ?? v.path)).size);
  const heartBars = $derived(
    hearts.slice(0, 5).map((v) => {
      const s = app.stagedFor(v.path);
      const now = Math.max(0, Math.min(100, Number(val(v))));
      const was = s ? Math.max(0, Math.min(100, Number(s.from))) : now;
      return { now, was, edited: !!s };
    }),
  );

  const flags = $derived(by("RouteFlag").filter((v) => v.kind === "Bool" || v.kind === "Int"));
  const flagsOn = $derived(flags.filter((v) => val(v) === "true" || val(v) === "1").length);

  const progress = $derived(by("Progress"));
  const dayVar = $derived(progress.find((v) => /(^|_)(day|days|chapter|week)/i.test(v.name) && v.kind === "Int"));
  const segments = $derived(dayVar ? Math.max(0, Math.min(10, Number(val(dayVar)))) : Math.min(10, progress.length));

  const unsorted = $derived(by("Unsorted"));

  const stack: Lens[] = ["Money", "Hearts", "RouteFlag", "Progress", "Items", "Unsorted"];
  const pct = (l: Lens) => (nonNoise.length ? (by(l).length / nonNoise.length) * 100 : 0);
</script>

<div class="cards" role="tablist" aria-label="Lenses">
  <button class="card" class:on={filter === "All"} role="tab" aria-selected={filter === "All"} onclick={() => (filter = "All")}>
    <div class="top"><span>All</span><span class="n">{app.doc?.slot ?? ""}</span></div>
    <div class="big">{nonNoise.length}</div>
    <div class="stack">
      {#each stack as l (l)}<span style:width="{pct(l)}%" style:background={LENS[l].color}></span>{/each}
      <span class="rest"></span>
    </div>
  </button>

  <button class="card" class:on={filter === "Money"} role="tab" aria-selected={filter === "Money"} onclick={() => (filter = "Money")}>
    <div class="top"><span>Money</span><span class="n">{money.length}</span></div>
    <div class="big" style:color="var(--money)">{mainMoney ? grouped(val(mainMoney)) : "none"}</div>
    <svg width="100%" height="24" viewBox="0 0 100 26" preserveAspectRatio="none" aria-hidden="true">
      <polyline points={sparkline.points} fill="none" stroke="#5A6385" stroke-width="2" stroke-linejoin="round" vector-effect="non-scaling-stroke" />
      {#if sparkline.dot !== null}<circle cx="97" cy={sparkline.dot} r="3" fill="var(--butter)" />{/if}
    </svg>
  </button>

  <button class="card" class:on={filter === "Hearts"} role="tab" aria-selected={filter === "Hearts"} onclick={() => (filter = "Hearts")}>
    <div class="top"><span>Hearts</span><span class="n">{by("Hearts").length}</span></div>
    <div class="big" style:color="var(--hearts)">{heartGroups} {heartGroups === 1 ? "char" : "chars"}</div>
    <svg width="100%" height="24" viewBox="0 0 100 26" preserveAspectRatio="none" aria-hidden="true">
      {#each heartBars as b, i (i)}
        {@const lo = Math.min(b.now, b.was)}
        <rect x={i * 20 + 1} y={26 - (lo / 100) * 26} width="16" height={(lo / 100) * 26} fill="var(--hearts)" />
        {#if b.edited && b.now > b.was}
          <rect x={i * 20 + 1} y={26 - (b.now / 100) * 26} width="16" height={((b.now - b.was) / 100) * 26} fill="var(--butter)" />
        {/if}
      {/each}
    </svg>
  </button>

  <button class="card" class:on={filter === "RouteFlag"} role="tab" aria-selected={filter === "RouteFlag"} onclick={() => (filter = "RouteFlag")}>
    <div class="top"><span>Route flags</span><span class="n">{flags.length}</span></div>
    <div class="big" style:color="var(--route)">{flagsOn} on</div>
    <svg width="100%" height="24" viewBox="0 0 100 26" aria-hidden="true">
      {#each flags.slice(0, 16) as f, i (f.path)}
        {@const x = 4 + (i % 8) * 12.5}
        {@const y = i < 8 ? 6 : 19}
        {@const on = val(f) === "true" || val(f) === "1"}
        {#if app.stagedFor(f.path)}
          <circle cx={x} cy={y} r="3.5" fill="var(--butter)" />
        {:else if on}
          <circle cx={x} cy={y} r="3.5" fill="var(--route)" />
        {:else}
          <circle cx={x} cy={y} r="3" fill="none" stroke="#5A6385" stroke-width="1.6" />
        {/if}
      {/each}
    </svg>
  </button>

  <button class="card" class:on={filter === "Progress"} role="tab" aria-selected={filter === "Progress"} onclick={() => (filter = "Progress")}>
    <div class="top"><span>Progress</span><span class="n">{progress.length}</span></div>
    <div class="big" style:color="var(--progress)">
      {dayVar ? `${dayVar.name.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase())} ${val(dayVar)}` : `${progress.length} vars`}
    </div>
    <div class="segs" aria-hidden="true">
      {#each Array(10) as _, i (i)}<span class:fill={i < segments}></span>{/each}
    </div>
  </button>

  <button class="card" class:on={filter === "Unsorted"} role="tab" aria-selected={filter === "Unsorted"} onclick={() => (filter = "Unsorted")}>
    <div class="top"><span>Unsorted</span><span class="n">{unsorted.length}</span></div>
    <div class="big" style:color="var(--unsure)">{unsorted.length} ?</div>
    <div class="hatch" aria-hidden="true"></div>
  </button>
</div>

<style>
  .cards { display: flex; height: 100%; gap: 10px; }
  .card { flex: 1; min-width: 0; padding: 10px 14px; display: flex; flex-direction: column; justify-content: space-between; text-align: left; background: var(--card); border: 1px solid var(--line); border-radius: 12px; color: var(--text); }
  .card:hover { border-color: var(--line-strong); }
  .card.on { background: var(--raised); border-color: var(--bone); }
  .top { display: flex; justify-content: space-between; font-size: 12px; font-weight: 600; }
  .n { font-family: var(--mono); font-weight: 400; color: var(--muted); }
  .big { font-family: var(--mono); font-size: 22px; font-weight: 500; line-height: 1; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .stack { display: flex; height: 8px; border-radius: 2px; overflow: hidden; gap: 1px; }
  .stack .rest { flex: 1; background: var(--line-strong); }
  .segs { display: flex; gap: 3px; height: 8px; }
  .segs span { flex: 1; background: var(--line-strong); }
  .segs span.fill { background: var(--progress); }
  .hatch { height: 8px; border-radius: 2px; background: repeating-linear-gradient(135deg, var(--unsure) 0 3px, transparent 3px 7px); opacity: 0.7; }
  svg { display: block; }
</style>
