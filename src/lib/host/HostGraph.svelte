<script lang="ts">
  import { paint, type Graph } from "$lib/api";
  import { rate } from "$lib/format";
  import { basis, blur, bucket, fraction, stackScale } from "$lib/live/curve";
  import { settings } from "$lib/settings.svelte";

  /** A host's traffic by app: Live's G2 stack, mirrored H3 (upload below, shorter). */
  let { graph, width, quiet = null }: { graph: Graph; width: number; quiet?: string | null } = $props();

  const H = 84;
  const MID = H * 0.68;
  const D_EXT = MID - 10;
  const U_EXT = H - MID - 4;

  const log = $derived(settings.scale === "log");
  const sigma = $derived(((settings.smoothing * 2.5) / 3) * (1000 / graph.step));
  const every = $derived(sigma >= 0.5 ? Math.max(1, Math.round(2000 / graph.step)) : 1);
  const shape = (vals: number[]) => bucket(blur(vals, sigma >= 0.5 ? sigma : 0), every);

  const m = $derived(Math.ceil(graph.down.length / every));
  const xs = $derived(Array.from({ length: m }, (_, i) => (m < 2 ? 0 : (i / (m - 1)) * width)));
  const rxs = $derived([...xs].reverse());
  const down = $derived(graph.bands.map((b) => shape(b.down)));
  const up = $derived(graph.bands.map((b) => shape(b.up)));
  const peak = (series: number[][]) => Math.max(0, ...xs.map((_, i) => series.reduce((s, a) => s + a[i], 0)));
  const downMax = $derived(peak(down));
  const upMax = $derived(peak(up));

  function stacked(series: number[][], max: number, y: (v: number) => number) {
    let base = xs.map(() => 0);
    return stackScale(series, max, log).map((vals) => {
      const top = vals.map((v, i) => base[i] + v);
      const d = `${basis(xs, top.map(y))} ${basis(rxs, base.map(y).reverse(), true)} Z`;
      base = top;
      return d;
    });
  }
  const downPaths = $derived(stacked(down, downMax, (v) => MID - fraction(v, downMax, false) * D_EXT));
  const upPaths = $derived(stacked(up, upMax, (v) => MID + fraction(v, upMax, false) * U_EXT));
</script>

<div class="hg">
  <svg {width} height={H} role="img" aria-label="Traffic by app">
    <line x1="0" x2={width} y1={MID - D_EXT} y2={MID - D_EXT} class="grid" />
    {#each downPaths as d, k (k)}
      <path {d} fill={paint(graph.bands[k].color)} fill-opacity="0.85" />
    {/each}
    {#each upPaths as d, k (k)}
      <path {d} fill={paint(graph.bands[k].color)} fill-opacity="0.45" />
    {/each}
    <line x1="0" x2={width} y1={MID} y2={MID} class="axis" />
    {#if !quiet}
      <text x="4" y={MID - D_EXT + 10} class="lbl">▲ {rate(downMax)}{log ? " · log" : ""}</text>
      <text x="4" y={H - 2} class="lbl">▼ {rate(upMax)}</text>
    {/if}
  </svg>
  {#if quiet}<div class="quiet">{quiet}</div>{/if}
</div>

<style>
  .hg {
    position: relative;
  }
  svg {
    display: block;
  }
  .grid {
    stroke: var(--raise);
  }
  .axis {
    stroke: var(--dim);
  }
  .lbl {
    font: 10px var(--mono);
    fill: var(--mute);
  }
  .quiet {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font: 11px var(--mono);
    color: var(--mute);
  }
</style>
