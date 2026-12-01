<script lang="ts">
  import { onMount } from "svelte";
  import { history, usage, type AppRate, type HistoryView } from "$lib/api";
  import { bytes, daySpan } from "$lib/format";
  import { focus, followScope, openHost } from "$lib/host/drawer.svelte";
  import Apps from "$lib/live/Apps.svelte";
  import HistoryGraph, { type Span } from "./HistoryGraph.svelte";

  /** R4 Y1 ranges, in local days; null is everything recorded. */
  const ranges = [
    { label: "30 days", days: 30 },
    { label: "12 months", days: 365 },
    { label: "all", days: null },
  ] as const;

  let range = $state(0);
  let view = $state<HistoryView | null>(null);
  let picked = $state<Span | null>(null);
  let apps = $state<AppRate[]>([]);
  let error = $state<string | null>(null);

  const span = $derived<Span | null>(picked ?? (view ? { from: view.from, to: view.today } : null));

  async function loadBars() {
    try {
      view = await history(ranges[range].days, focus.historyHost);
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function loadTables(s: Span) {
    try {
      apps = await usage(s.from, s.to, focus.historyHost);
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  $effect(() => {
    void range;
    void focus.historyHost;
    picked = null;
    loadBars();
  });

  $effect(() => {
    if (span) {
      loadTables(span);
    }
  });

  $effect(() => {
    if (span) {
      followScope({ kind: "days", from: span.from, to: span.to });
    }
  });

  onMount(() => {
    // History grows by the minute.
    // Without a pick the tables follow the new bars through `span`.
    const timer = setInterval(() => {
      loadBars();
      if (picked) {
        loadTables(picked);
      }
    }, 60_000);
    return () => clearInterval(timer);
  });

  const total = $derived(apps.reduce((s, a) => [s[0] + a.down, s[1] + a.up], [0, 0]));
</script>

<div class="history">
  {#if view}
    <HistoryGraph
      {view}
      selected={picked}
      onselect={(s) => (picked = s)}
      ranges={ranges.map((r) => r.label)}
      bind:range
      host={focus.historyHost}
      onclearhost={() => (focus.historyHost = null)}
    />
  {/if}
  <div class="lower">
    <section class="head">
      <h2>{span ? daySpan(span.from, span.to) : ""}</h2>
      <span class="num in">↓ {bytes(total[0])}</span>
      <span class="num out">↑ {bytes(total[1])}</span>
      {#if picked}
        <button class="clear" onclick={() => (picked = null)}>✕ whole range</button>
      {:else}
        <span class="hint">drag the bars to pick days</span>
      {/if}
      {#if error}<span class="err">{error}</span>{/if}
    </section>
    <Apps
      {apps}
      amount={bytes}
      empty="Nothing recorded in this range yet."
      onhost={(host) => span && openHost(host, { kind: "days", from: span.from, to: span.to })}
    />
  </div>
</div>

<style>
  .history {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .lower {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 16px 16px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 14px;
  }
  h2 {
    margin: 0;
    font: 600 12px var(--mono);
    color: var(--kraft);
    letter-spacing: 0.5px;
  }
  .num {
    font-size: 13px;
  }
  .in {
    color: var(--in);
  }
  .out {
    color: var(--out);
  }
  .hint {
    font-size: 11px;
    color: var(--dim);
  }
  .clear {
    font: 11px var(--mono);
    color: var(--mute);
    background: var(--raise);
    border: 0;
    border-radius: 4px;
    padding: 2px 7px;
    cursor: pointer;
  }
  .err {
    color: var(--bad);
  }
</style>
