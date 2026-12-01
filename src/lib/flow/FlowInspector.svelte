<script lang="ts">
  import { appIcon, RANGES, siteIcon, type FlowDetail, type FlowGroup, type Range } from "$lib/api";
  import { bytes, count } from "$lib/format";
  import Tile from "$lib/live/Tile.svelte";
  import { drawer, openHost } from "$lib/host/drawer.svelte";

  let {
    detail,
    group,
    range,
    packets,
  }: { detail: FlowDetail | null; group: FlowGroup; range: Range; packets: boolean } = $props();
</script>

<aside class="detail">
  {#if detail}
    <div class="dhead">
      <div class="dtitle">
        {#if detail.leftIcon}
          <Tile label={detail.leftLabel} color={detail.leftColor} icon={appIcon(detail.leftIcon)} ring />
        {/if}
        <span class="ell">{detail.leftLabel}</span>
        <span class="mute">→</span>
        {#if group === "countries" && detail.rightIcon}
          <span class="stamp">{detail.rightIcon}</span>
        {:else if group === "services" && detail.rightIcon}
          <Tile label={detail.rightLabel} color={detail.rightColor} icon={siteIcon(detail.rightIcon)} />
        {/if}
        <span class="ell">{detail.rightLabel}</span>
      </div>
      <div class="dsub num">
        <span class="in">↓ {bytes(detail.down)}</span> ·
        <span class="out">↑ {bytes(detail.up)}</span> ·
        <span>{packets ? `${count(detail.packets)} pk` : "n/a"}</span> ·
        <span>{RANGES[range].last}</span>
      </div>
    </div>
    <div class="rows">
      {#each detail.hosts as h (`${h.appName}:${h.host}`)}
        <div
          class="drow pick"
          data-host
          class:sel={drawer.host === h.host}
          role="button"
          tabindex="0"
          onclick={() => openHost(h.host, { kind: "range", range })}
          onkeydown={(e) => e.key === "Enter" && openHost(h.host, { kind: "range", range })}
        >
          <Tile label={h.service ?? "?"} color={h.color} icon={siteIcon(h.service)} />
          <div class="ell host" title={h.host}>{h.host}</div>
          <span class="num in">{bytes(h.down)}</span>
          <div class="sub">
            <span class="loc">
              {#if h.country}<span class="stamp">{h.country}</span>{/if}
              <span class="ell">{h.city ?? "Local"}{#if h.network} · {h.network}{/if}</span>
            </span>
            <span class="num pk">{packets ? `${count(h.packets)} pk` : "n/a"}</span>
          </div>
        </div>
      {:else}
        <p class="empty mute">No hosts in this selection.</p>
      {/each}
    </div>
  {:else}
    <div class="empty mute">Select a ribbon or node to inspect its hosts.</div>
  {/if}
</aside>

<style>
  .detail {
    border-left: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--win);
  }
  .dhead {
    padding: 12px 14px 10px;
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  .dtitle {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 14px;
    font-weight: 600;
    min-width: 0;
  }
  .dsub {
    font-size: 11px;
    color: var(--mute);
    margin-top: 4px;
  }
  .rows {
    flex: 1;
    overflow-y: auto;
    min-height: 0;
  }
  .drow {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) auto;
    gap: 2px 9px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--rowline);
    align-items: center;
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
  .host {
    font-weight: 600;
    font-size: 12px;
  }
  .sub {
    grid-column: 2 / 4;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    font: 11px var(--mono);
    color: var(--mute);
    margin-top: 2px;
  }
  .sub > span:first-child {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  .pk {
    white-space: nowrap;
    flex: none;
  }
  .empty {
    padding: 14px;
    margin: 0;
  }
</style>
