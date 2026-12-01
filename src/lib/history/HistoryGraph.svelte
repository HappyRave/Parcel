<script lang="ts" module>
  /** A span of local days, both included. */
  export type Span = { from: number; to: number };
</script>

<script lang="ts">
  import { paint, type HistoryView } from "$lib/api";
  import { bytes, dayLabel, daySpan, monthLabel } from "$lib/format";
  import { fraction } from "$lib/live/curve";
  import { change, settings } from "$lib/settings.svelte";

  let {
    view,
    selected,
    onselect,
    ranges,
    range = $bindable(),
    host = null,
    onclearhost,
  }: {
    view: HistoryView;
    selected: Span | null;
    onselect: (span: Span | null) => void;
    ranges: readonly string[];
    range: number;
    /** Only this host's traffic is shown, with a chip to show every host again. */
    host?: string | null;
    onclearhost?: () => void;
  } = $props();

  // R4 Y1, drawn like Live (R3 H3): download above the line, upload below on its own, shorter,
  // paler scale.
  const H = 220;
  const MID = H * 0.72;
  const FOOT = 18;
  const D_EXT = MID - 22;
  const U_EXT = H - MID - FOOT;
  const TICKS = 6;
  /** How close (px) to a brush edge a press grabs that edge. */
  const GRAB = 6;

  const mode = $derived(settings.graph);
  const log = $derived(settings.scale === "log");
  let width = $state(0);
  let hover = $state<number | null>(null);
  /** Bar indices while dragging: the fixed end and the moving one. */
  let drag = $state<{ anchor: number; at: number; moved: boolean; was: Span | null } | null>(null);

  const n = $derived(view.bars.length);
  const bw = $derived(n > 0 ? width / n : 0);
  const gap = $derived(bw > 6 ? 2 : bw > 3 ? 1 : 0);
  const yDown = (v: number) => fraction(v, view.downMax, log) * D_EXT;
  const yUp = (v: number) => fraction(v, view.upMax, log) * U_EXT;

  const last = (i: number) => Math.min(view.bars[i] + view.step - 1, view.today);
  const barOf = (day: number) => Math.max(0, Math.min(n - 1, Math.floor((day - view.bars[0]) / view.step)));
  const spanOf = (a: number, b: number): Span => ({
    from: Math.max(view.bars[Math.min(a, b)], view.from),
    to: last(Math.max(a, b)),
  });

  type Rect = { x: number; y: number; h: number; fill: string; op: number };
  const rects = $derived.by(() => {
    const out: Rect[] = [];
    for (let i = 0; i < n; i++) {
      const x = i * bw + gap / 2;
      if (mode === "two") {
        out.push({ x, y: MID - yDown(view.down[i]), h: yDown(view.down[i]), fill: "var(--in)", op: 0.75 });
        out.push({ x, y: MID, h: yUp(view.up[i]), fill: "var(--out)", op: 0.6 });
        continue;
      }
      // The bar's total is scaled (log or not), then split by each app's share.
      const dTot = view.bands.reduce((s, b) => s + b.down[i], 0);
      const uTot = view.bands.reduce((s, b) => s + b.up[i], 0);
      const dH = yDown(dTot);
      const uH = yUp(uTot);
      let d0 = 0;
      let u0 = 0;
      for (const b of view.bands) {
        const hd = dTot > 0 ? (b.down[i] / dTot) * dH : 0;
        const hu = uTot > 0 ? (b.up[i] / uTot) * uH : 0;
        if (hd > 0) {
          out.push({ x, y: MID - d0 - hd, h: hd, fill: paint(b.color), op: 0.85 });
        }
        if (hu > 0) {
          out.push({ x, y: MID + u0, h: hu, fill: paint(b.color), op: 0.42 });
        }
        d0 += hd;
        u0 += hu;
      }
    }
    return out;
  });

  const ticks = $derived.by(() => {
    const count = Math.min(TICKS, n);
    const label = view.step === 1 ? dayLabel : monthLabel;
    return Array.from({ length: count }, (_, k) => {
      const i = count < 2 ? 0 : Math.round((k / (count - 1)) * (n - 1));
      return { i, text: label(view.bars[i]) };
    });
  });

  const shown = $derived(drag ? spanOf(drag.anchor, drag.at) : selected);
  const brush = $derived(
    shown && n > 0 ? { x0: barOf(shown.from) * bw, x1: (barOf(shown.to) + 1) * bw } : null,
  );

  function barAt(e: PointerEvent) {
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    return { i: Math.max(0, Math.min(n - 1, Math.floor((e.clientX - r.left) / bw))), x: e.clientX - r.left };
  }

  function down(e: PointerEvent) {
    if (n === 0 || e.button !== 0) {
      return;
    }
    (e.currentTarget as SVGElement).setPointerCapture(e.pointerId);
    const { i, x } = barAt(e);
    let anchor = i;
    if (brush && selected && Math.abs(x - brush.x0) <= GRAB) {
      anchor = barOf(selected.to);
    } else if (brush && selected && Math.abs(x - brush.x1) <= GRAB) {
      anchor = barOf(selected.from);
    }
    drag = { anchor, at: i, moved: anchor !== i, was: selected };
    hover = null;
  }

  function move(e: PointerEvent) {
    const { i } = barAt(e);
    if (drag) {
      drag.moved ||= i !== drag.at;
      drag.at = i;
    } else {
      hover = i;
    }
  }

  function up() {
    if (!drag) {
      return;
    }
    const span = spanOf(drag.anchor, drag.at);
    const same = drag.was && drag.was.from === span.from && drag.was.to === span.to;
    // A click on the bar that alone is selected clears the selection.
    onselect(!drag.moved && same ? null : span);
    drag = null;
  }

  const tipX = $derived(hover === null ? 0 : Math.min(hover * bw + bw + 8, width - 240));
</script>

<div class="graphwrap" bind:clientWidth={width}>
  <div class="legend">
    {#if mode === "apps"}
      {#each view.bands as b (b.name)}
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
    {#if host}
      <span class="chip" title="Only {host}'s traffic">
        {host}<button aria-label="Show every host" onclick={() => onclearhost?.()}>✕</button>
      </span>
      <span class="gap"></span>
    {/if}
    {#each ranges as r, k (r)}
      <button class:on={k === range} onclick={() => (range = k)}>{r}</button>
    {/each}
  </div>
  {#if width > 0}
    <svg
      {width}
      height={H}
      role="img"
      aria-label="Traffic per {view.step === 1 ? 'day' : 'week'}; drag to pick a range"
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={() => (drag = null)}
      onpointerleave={() => (hover = null)}
    >
      {#each [0.5, 1] as f (f)}
        <line x1="0" x2={width} y1={MID - f * D_EXT} y2={MID - f * D_EXT} class="grid" />
      {/each}
      {#if hover !== null}
        <rect x={hover * bw} y="4" width={bw} height={H - FOOT - 4} class="hover" />
      {/if}
      {#each rects as r, k (k)}
        <rect x={r.x} y={r.y} width={Math.max(bw - gap, 0.5)} height={r.h} fill={r.fill} fill-opacity={r.op} />
      {/each}
      <line x1="0" x2={width} y1={MID} y2={MID} class="axis" />
      <text x="6" y={MID - D_EXT + 10} class="lbl">▲ {bytes(view.downMax)}{log ? " · log" : ""}</text>
      <text x="6" y={MID + U_EXT - 2} class="lbl">▼ {bytes(view.upMax)}</text>
      {#each ticks as t (t.i)}
        <text
          x={Math.min(Math.max(t.i * bw + bw / 2, 4), width - 4)}
          y={H - 5}
          class="tick"
          text-anchor={t.i === 0 ? "start" : t.i === n - 1 ? "end" : "middle"}>{t.text}</text
        >
      {/each}
      {#if brush}
        <rect x={brush.x0} y="2" width={brush.x1 - brush.x0} height={H - FOOT - 2} rx="3" class="brush" />
        <rect x={brush.x0 - 3} y={MID - 9} width="6" height="18" rx="2" class="grip" />
        <rect x={brush.x1 - 3} y={MID - 9} width="6" height="18" rx="2" class="grip" />
      {/if}
    </svg>
  {/if}
  {#if hover !== null && !drag}
    <div class="tip" style:left="{tipX}px">
      <div class="when num">
        {daySpan(spanOf(hover, hover).from, last(hover))} · ↓ {bytes(view.down[hover])} · ↑ {bytes(view.up[hover])}
      </div>
      {#if mode === "apps"}
        {#each view.bands as b (b.name)}
          <div class="row">
            <i style:background={paint(b.color)}></i>
            <span class="ell">{b.name}</span>
            <span class="num in">{bytes(b.down[hover])}</span>
            <span class="num out">{bytes(b.up[hover])}</span>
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
    cursor: crosshair;
    touch-action: none;
    user-select: none;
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
    cursor: pointer;
  }
  .bar button.on {
    background: var(--raise);
    color: var(--ink);
  }
  .bar .gap {
    width: 10px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 2px;
    font: 11px var(--mono);
    color: var(--ink);
    border: 1px solid var(--kraft);
    border-radius: 10px;
    padding: 0 2px 0 8px;
    max-width: 260px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .bar .chip button {
    padding: 1px 5px;
    color: var(--mute);
  }
  .grid {
    stroke: var(--raise);
  }
  .axis {
    stroke: var(--dim);
  }
  .hover {
    fill: var(--raise);
  }
  .lbl,
  .tick {
    font: 10px var(--mono);
  }
  .lbl {
    fill: var(--mute);
    stroke: var(--win);
    stroke-width: 3px;
    paint-order: stroke;
  }
  .tick {
    fill: var(--dim);
  }
  .brush {
    fill: none;
    stroke: var(--kraft);
    stroke-width: 1.5;
  }
  .grip {
    fill: var(--kraft);
    cursor: ew-resize;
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
