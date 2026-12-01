<script lang="ts">
  import { onMount } from "svelte";
  import { HISTORY, cpuLevel, ramBreakdown, ramTotal, statsFeed, tracePoints } from "$lib/appStats.svelte";
  import { bytes } from "$lib/format";
  import HistorySize from "./HistorySize.svelte";

  let { connected, onopensettings }: { connected: boolean; onopensettings: () => void } = $props();

  const TRACE_W = 40;
  const TRACE_H = 12;
  const uid = $props.id();
  const gradId = `cpu-${uid}`;

  const cpu = $derived(statsFeed.latest?.cpu ?? 0);
  const ram = $derived(statsFeed.latest ? ramTotal(statsFeed.latest) : 0);
  const ramSplit = $derived(statsFeed.latest ? ramBreakdown(statsFeed.latest) : "");
  const points = $derived(tracePoints(statsFeed.history, TRACE_W, TRACE_H));
  const firstX = $derived(TRACE_W - (statsFeed.history.length - 1) * (TRACE_W / (HISTORY - 1)));

  onMount(() => statsFeed.subscribe());
</script>

<div class="stats" data-testid="app-stats">
  {#if statsFeed.latest}
    <span class="stat" title="Parcel's CPU over the last 40 s, as a share of the whole machine">
      <span class="k">CPU</span>
      <svg class="trace" width={TRACE_W} height={TRACE_H} viewBox="0 0 {TRACE_W} {TRACE_H}" aria-hidden="true">
        <defs>
          <linearGradient id={gradId} gradientUnits="userSpaceOnUse" x1="0" y1={TRACE_H} x2="0" y2="0">
            <stop offset="0" stop-color="var(--in)" />
            <stop offset=".5" stop-color="var(--in)" />
            <stop offset=".5" stop-color="var(--out)" />
            <stop offset=".86" stop-color="var(--out)" />
            <stop offset=".86" stop-color="var(--bad)" />
          </linearGradient>
        </defs>
        <path d="M0,{TRACE_H - 0.5}H{TRACE_W}" stroke="var(--line)" />
        {#if statsFeed.history.length > 1}
          <polygon points="{firstX},{TRACE_H} {points} {TRACE_W},{TRACE_H}" fill="url(#{gradId})" opacity=".2" />
          <polyline points={points} fill="none" stroke="url(#{gradId})" stroke-width="1.3" stroke-linejoin="round" />
        {/if}
      </svg>
      <span class="v {cpuLevel(cpu)}">{Math.round(cpu)}%</span>
    </span>
    <span class="stat" title={ramSplit}><span class="k">RAM</span><span class="v">{bytes(ram)}</span></span>
  {:else if statsFeed.error}
    <span class="bad" role="alert" title={statsFeed.error}>CPU / RAM unavailable</span>
  {/if}
  <HistorySize {connected} {onopensettings} />
</div>

<style>
  .stats {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
  }
  .stat {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .k {
    font: 600 10px var(--mono);
    letter-spacing: 0.04em;
    color: var(--mute);
  }
  .v {
    font: 11px var(--mono);
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }
  .v.hot {
    color: var(--out);
  }
  .v.burn {
    color: var(--bad);
  }
  .trace {
    display: block;
    flex: none;
  }
  .bad {
    font: 10.5px var(--ui);
    color: var(--bad);
  }
</style>
