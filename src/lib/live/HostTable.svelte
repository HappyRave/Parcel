<script lang="ts">
  import { RANGES, siteIcon, type HostRow, type Range } from "$lib/api";
  import { bytes, count, hostLines, hostNetwork, localPlace } from "$lib/format";
  import { drawer } from "$lib/host/drawer.svelte";
  import Flag from "./Flag.svelte";
  import Tile from "./Tile.svelte";

  let {
    hosts,
    app,
    packets,
    range,
    onpick,
  }: { hosts: HostRow[]; app: string; packets: boolean; range: Range; onpick: (host: string) => void } = $props();

  /** A 64 × 16 sparkline: the last 60 seconds, or the whole range. */
  function spark(values: number[]): string {
    const max = Math.max(1, ...values);
    return values
      .map((v, i) => `${((i / (values.length - 1)) * 64).toFixed(1)},${(15 - (v / max) * 13).toFixed(1)}`)
      .join(" ");
  }
</script>

<div class="hosttable">
  <div class="listhead">
    <span>{app ? `${app} is talking to` : "hosts"}</span><span class="spacer"></span><span>sorted by ↓</span>
  </div>
  <div class="hrow head">
    <span></span><span>service · host</span><span>location</span><span>network</span>
    <span class="r">packets</span><span class="r">↓</span><span class="r">↑</span><span>{RANGES[range].spark}</span>
  </div>
  <div class="rows">
    {#each hosts as h (h.host)}
      {@const network = hostNetwork(h)}
      {@const place = localPlace(h)}
      {@const lines = hostLines(h)}
      <div
        class="hrow pick"
        data-host
        {@attach (row) => {
          if (drawer.host === h.host) {
            row.scrollIntoView({ block: "nearest" });
          }
        }}
        class:sel={drawer.host === h.host}
        role="button"
        tabindex="0"
        onclick={() => onpick(h.host)}
        onkeydown={(e) => e.key === "Enter" && onpick(h.host)}
      >
        <Tile label={h.device ?? h.service ?? "?"} color={h.color} icon={siteIcon(h.service)} />
        <div class="svc ell" title={lines.tip}>
          <b class="ell">{lines.title}</b>
          {#if lines.detail}<span class="ell">{lines.detail}</span>{/if}
        </div>
        <div class="loc">
          {#if place}
            <Flag title={place} />
            <span class="ell">{place}</span>
          {:else}
            {#if h.country}<Flag code={h.country} />{/if}
            <span class="ell">{h.city ?? ""}</span>
          {/if}
        </div>
        <div class="ell mute" title={network}>{network}</div>
        <div class="num r">{packets ? count(h.packets) : "n/a"}</div>
        <div class="num r in">{bytes(h.down)}</div>
        <div class="num r out">{bytes(h.up)}</div>
        <svg width="64" height="16" aria-hidden="true">
          <polyline points={spark(h.spark)} fill="none" stroke="var(--in)" stroke-width="1.2" />
        </svg>
      </div>
    {:else}
      <p class="empty mute">Nothing in {RANGES[range].span}.</p>
    {/each}
  </div>
</div>

<style>
  .hosttable {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  .spacer {
    flex: 1;
  }
  .rows {
    overflow-y: auto;
    min-height: 0;
  }
  .hrow {
    display: grid;
    grid-template-columns: 22px minmax(0, 1.7fr) 150px minmax(0, 1fr) 80px 76px 70px 70px;
    gap: 10px;
    align-items: center;
    padding: 6px 14px;
    border-bottom: 1px solid var(--rowline);
  }
  .pick {
    cursor: pointer;
  }
  .pick:hover {
    background: color-mix(in srgb, var(--raise) 50%, transparent);
  }
  .pick.sel {
    background: var(--raise);
    box-shadow: inset 2px 0 0 var(--kraft);
  }
  .hrow.head {
    font-size: 11px;
    color: var(--mute);
    text-transform: lowercase;
    padding: 8px 14px;
  }
  .svc {
    display: flex;
    flex-direction: column;
  }
  .svc b {
    font-weight: 600;
  }
  .svc span {
    color: var(--mute);
    font: 11px var(--mono);
  }
  .loc {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .r {
    text-align: right;
  }
  .empty {
    padding: 12px 14px;
    margin: 0;
  }
</style>
