<script lang="ts">
  import { paint, panLive, RANGES, setRange, type Graph, type Range } from "$lib/api";
  import { clock, dayLabel, rate } from "$lib/format";
  import { change, settings } from "$lib/settings.svelte";
  import { basis, blur, bucket, fraction, stackScale } from "./curve";

  let { graph, range, end, paused }: { graph: Graph; range: Range; end: number; paused: boolean } = $props();

  // R2 / R3 H3: download above the line; upload below on its own, shorter, paler scale.
  const H = 220;
  const MID = H * 0.72;
  const FOOT = 18;
  const D_EXT = MID - 22;
  const U_EXT = H - MID - FOOT;

  const ticks = $derived(RANGES[range].ticks);
  /** A slot's time: the clock, with the day at 30d. */
  const when = (ms: number) => {
    const at = new Date(ms);
    const time = clock(ms);
    if (range !== "30d") {
      return time;
    }
    const day = Math.floor((ms / 1000 - at.getTimezoneOffset() * 60) / 86_400);
    return `${dayLabel(day)} ${time.slice(0, 5)}`;
  };

  const mode = $derived(settings.graph);
  let width = $state(0);
  let hover = $state<number | null>(null);

  const log = $derived(settings.scale === "log");
  const overlap = $derived(settings.layers === "overlap" && mode === "apps");

  // R9 G2 (stacked) / G1 (overlap): blurred, sampled every 2 s, drawn as a B-spline. The
  // smoothing setting is the blur width (3 s ≈ σ 2.5 s); overlap blurs twice as wide.
  const sigma = $derived(((settings.smoothing * 2.5) / 3) * (overlap ? 2 : 1) * (1000 / graph.step));
  const every = $derived(sigma >= 0.5 ? Math.max(1, Math.round(2000 / graph.step)) : 1);
  const shape = (vals: number[]) => bucket(blur(vals, sigma >= 0.5 ? sigma : 0), every);

  const n = $derived(graph.down.length);
  const x = (i: number) => (n < 2 ? 0 : (i / (n - 1)) * width);
  const m = $derived(Math.ceil(n / every));
  const xs = $derived(Array.from({ length: m }, (_, i) => (m < 2 ? 0 : (i / (m - 1)) * width)));
  const rxs = $derived([...xs].reverse());

  const bandsDown = $derived(graph.bands.map((b) => shape(b.down)));
  const bandsUp = $derived(graph.bands.map((b) => shape(b.up)));
  const totals = (series: number[][]) => xs.map((_, i) => series.reduce((s, a) => s + a[i], 0));
  const peak = (vals: number[]) => Math.max(0, ...vals);
  /** The scale tops: the drawn (smoothed) peak, of the stack or of the tallest app on overlap. */
  const downMax = $derived(overlap ? peak(bandsDown.flat()) : peak(totals(bandsDown)));
  const upMax = $derived(overlap ? peak(bandsUp.flat()) : peak(totals(bandsUp)));

  const yDown = (v: number, lg = log) => MID - fraction(v, downMax, lg) * D_EXT;
  const yUp = (v: number, lg = log) => MID + fraction(v, upMax, lg) * U_EXT;

  function stacked(series: number[][], max: number, y: (v: number, lg: boolean) => number) {
    let base = xs.map(() => 0);
    return stackScale(series, max, log).map((vals) => {
      const top = vals.map((v, i) => base[i] + v);
      const path = `${basis(xs, top.map((v) => y(v, false)))} ${basis(rxs, base.map((v) => y(v, false)).reverse(), true)} Z`;
      base = top;
      return path;
    });
  }

  /** Each app's own hill from the axis, biggest drawn first (behind). */
  function hills(series: number[][], y: (v: number) => number) {
    const close = ` L${width.toFixed(1)},${MID} L0,${MID} Z`;
    return series.map((vals) => `${basis(xs, vals.map((v) => y(v)))}${close}`);
  }
  const behindFirst = (series: number[][]) =>
    series.map((_, k) => k).sort((a, b) => series[b].reduce((s, v) => s + v, 0) - series[a].reduce((s, v) => s + v, 0));

  const layers = $derived.by(() => {
    const fill = (k: number) => paint(graph.bands[k].color);
    if (overlap) {
      const down = hills(bandsDown, yDown);
      const up = hills(bandsUp, yUp);
      return {
        down: behindFirst(bandsDown).map((k) => ({ d: down[k], fill: fill(k) })),
        up: behindFirst(bandsUp).map((k) => ({ d: up[k], fill: fill(k) })),
      };
    }
    const down = stacked(bandsDown, downMax, yDown);
    const up = stacked(bandsUp, upMax, yUp);
    return {
      down: down.map((d, k) => ({ d, fill: fill(k) })),
      up: up.map((d, k) => ({ d, fill: fill(k) })),
    };
  });

  const twoDown = $derived(basis(xs, totals(bandsDown).map((v) => yDown(v))));
  const twoUp = $derived(basis(xs, totals(bandsUp).map((v) => yUp(v))));

  // Drag pans (past the newest second it follows live again); a click without a drag pauses.
  let drag = $state<{ x: number; at: number; moved: boolean } | null>(null);
  let target = 0;
  let frame = 0;
  function panTo(at: number) {
    target = Math.round(at);
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      void panLive(target);
    });
  }

  function press(e: PointerEvent) {
    if (e.button !== 0) {
      return;
    }
    (e.currentTarget as SVGElement).setPointerCapture(e.pointerId);
    drag = { x: e.clientX, at: end, moved: false };
  }

  function release() {
    if (drag && !drag.moved && !paused) {
      void panLive(end);
    }
    drag = null;
  }

  function move(e: PointerEvent) {
    if (drag) {
      const dx = e.clientX - drag.x;
      if (!drag.moved && Math.abs(dx) < 4) {
        return;
      }
      drag.moved = true;
      hover = null;
      panTo(drag.at - (dx / width) * n * graph.step);
      return;
    }
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    const i = Math.round(((e.clientX - r.left) / r.width) * (n - 1));
    hover = Math.max(0, Math.min(n - 1, i));
  }

  /** Axis labels: "-5m … now" while live, clock times while paused. */
  const labels = $derived(
    paused ? ticks.map((_, i) => when(graph.start + (i / (ticks.length - 1)) * (n - 1) * graph.step)) : ticks,
  );

  const tipX = $derived(hover === null ? 0 : Math.min(x(hover) + 8, width - 240));
</script>

<div class="graphwrap" bind:clientWidth={width}>
  <div class="legend">
    {#if mode === "apps"}
      {#each graph.bands as b (b.name)}
        <span><i style:background={paint(b.color)}></i>{b.name}</span>
      {/each}
    {:else}
      <span class="in">▲ download</span><span class="out">▼ upload</span>
    {/if}
  </div>
  <div class="bar">
    <button class:on={mode === "apps"} onclick={() => change({ graph: "apps" })}>by app</button>
    <button class:on={mode === "two"} onclick={() => change({ graph: "two" })}>2 colours</button>
    <span class="gap"></span>
    <button class:on={!log} onclick={() => change({ scale: "linear" })}>lin</button>
    <button class:on={log} onclick={() => change({ scale: "log" })}>log</button>
    <span class="gap"></span>
    {#each Object.keys(RANGES) as Range[] as r (r)}
      <button class:on={range === r} onclick={() => setRange(r)}>{r}</button>
    {/each}
  </div>
  {#if width > 0}
    <svg
      {width}
      height={H}
      role="img"
      aria-label="Traffic over {RANGES[range].span}"
      class:dragging={drag?.moved}
      onpointerdown={press}
      onpointermove={move}
      onpointerup={release}
      onpointercancel={() => (drag = null)}
      onpointerleave={() => (hover = null)}
    >
      {#each [0.5, 1] as f (f)}
        <line x1="0" x2={width} y1={MID - f * D_EXT} y2={MID - f * D_EXT} class="grid" />
      {/each}
      {#if mode === "apps"}
        {#each layers.down as l, k (k)}
          <path d={l.d} fill={l.fill} fill-opacity={overlap ? 0.72 : 0.85} />
        {/each}
        {#each layers.up as l, k (k)}
          <path d={l.d} fill={l.fill} fill-opacity={overlap ? 0.4 : 0.45} />
        {/each}
      {:else}
        <path d="{twoDown} L{width},{MID} L0,{MID} Z" class="fill-in" />
        <path d={twoDown} class="stroke-in" />
        <path d="{twoUp} L{width},{MID} L0,{MID} Z" class="fill-out" />
        <path d={twoUp} class="stroke-out" />
      {/if}
      <line x1="0" x2={width} y1={MID} y2={MID} class="axis" />
      <text x="6" y={MID - D_EXT + 10} class="lbl">▲ {rate(downMax)}{log ? " · log" : ""}</text>
      <text x="6" y={MID + U_EXT - 2} class="lbl">▼ {rate(upMax)}</text>
      {#each labels as t, i (i)}
        <text x={(i / (labels.length - 1)) * (width - 40) + 6} y={H - 5} class="tick">{t}</text>
      {/each}
      {#if hover !== null}
        <line x1={x(hover)} x2={x(hover)} y1="24" y2={H - FOOT} class="cursor" />
      {/if}
    </svg>
    {#if paused}
      <button class="resync" style:height="{H - FOOT}px" onclick={() => panLive(null)} title="Back to live">
        <span>live</span><b>▸</b>
      </button>
    {/if}
  {/if}
  {#if hover !== null}
    <div class="tip" style:left="{tipX}px">
      <div class="when num">
        {when(graph.start + hover * graph.step)} · ↓ {rate(graph.down[hover])} · ↑ {rate(graph.up[hover])}
      </div>
      {#if mode === "apps"}
        {#each graph.bands as b (b.name)}
          <div class="row">
            <i style:background={paint(b.color)}></i>
            <span class="ell">{b.name}</span>
            <span class="num in">{rate(b.down[hover])}</span>
            <span class="num out">{rate(b.up[hover])}</span>
          </div>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .graphwrap {
    position: relative;
    padding-top: 28px;
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  svg {
    display: block;
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  svg.dragging {
    cursor: grabbing;
  }
  .resync {
    position: absolute;
    top: 28px;
    right: 0;
    width: 46px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    border: 0;
    border-left: 1px dashed var(--kraft);
    background: linear-gradient(to right, transparent, var(--panel) 70%);
    color: var(--kraft);
    font: 10px var(--mono);
    cursor: pointer;
  }
  .resync b {
    font-size: 16px;
    line-height: 1;
    transition: transform 0.15s;
  }
  .resync:hover b {
    transform: translateX(3px);
  }
  .legend {
    position: absolute;
    top: 8px;
    left: 14px;
    display: flex;
    gap: 14px;
    font: 11px var(--mono);
    color: var(--mute);
  }
  .legend span {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .legend i,
  .row i {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    display: inline-block;
    flex: none;
  }
  .bar {
    position: absolute;
    top: 8px;
    right: 12px;
    display: flex;
    gap: 2px;
  }
  .bar button {
    font: 11px var(--mono);
    padding: 2px 7px;
    color: var(--mute);
    background: none;
    border: 0;
    border-radius: 4px;
  }
  .bar button.on {
    background: var(--raise);
    color: var(--ink);
  }
  .bar button:disabled {
    color: var(--dim);
  }
  .bar .gap {
    width: 10px;
  }
  .grid {
    stroke: var(--raise);
  }
  .axis {
    stroke: var(--dim);
  }
  .lbl,
  .tick {
    font: 10px var(--mono);
  }
  .lbl {
    fill: var(--mute);
  }
  .tick {
    fill: var(--dim);
  }
  .cursor {
    stroke: var(--kraft);
    stroke-dasharray: 2 3;
  }
  .fill-in {
    fill: var(--in);
    fill-opacity: 0.35;
  }
  .fill-out {
    fill: var(--out);
    fill-opacity: 0.3;
  }
  .stroke-in,
  .stroke-out {
    fill: none;
    stroke-width: 1.3;
  }
  .stroke-in {
    stroke: var(--in);
  }
  .stroke-out {
    stroke: var(--out);
  }
  .tip {
    position: absolute;
    top: 52px;
    width: 232px;
    padding: 7px 10px;
    border-radius: 5px;
    background: var(--panel);
    border: 1px solid var(--line);
    pointer-events: none;
    font-size: 11px;
  }
  .when {
    color: var(--mute);
    font-size: 10px;
    margin-bottom: 3px;
    white-space: nowrap;
  }
  .row {
    display: grid;
    grid-template-columns: 8px minmax(0, 1fr) auto auto;
    gap: 6px;
    align-items: center;
  }
  .row .num {
    font-size: 10px;
  }
</style>
