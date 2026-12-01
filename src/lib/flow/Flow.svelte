<script lang="ts">
  import { onMount } from "svelte";
  import {
    flowView,
    onLive,
    RANGES,
    type FlowDir,
    type FlowGroup,
    type FlowPick,
    type FlowView,
    type Range,
    type ServiceState,
  } from "$lib/api";
  import { bytes } from "$lib/format";
  import { focus, followScope } from "$lib/host/drawer.svelte";
  import FlowInspector from "./FlowInspector.svelte";
  import Sankey from "./Sankey.svelte";

  let { service }: { service: ServiceState } = $props();

  let range = $state<Range>("1h");
  let group = $state<FlowGroup>("services");
  let dir = $state<FlowDir>("both");
  let pick = $state<FlowPick | null>(null);
  let view = $state<FlowView | null>(null);
  let error = $state<string | null>(null);

  const npcap = $derived(service.state === "connected" && service.capture.npcap);

  $effect(() => {
    if (focus.flow) {
      group = "services";
      range = focus.flow.range;
      pick = { kind: "target", target: focus.flow.target };
      focus.flow = null;
    }
  });

  $effect(() => {
    followScope({ kind: "range", range });
  });

  async function load() {
    try {
      view = await flowView(range, group, dir, pick);
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  $effect(() => {
    void range;
    void group;
    void dir;
    void pick;
    void load();
  });

  onMount(() => {
    const stopLive = onLive(() => {
      if (range === "5m") {
        void load();
      }
    });
    const slow = setInterval(() => {
      if (range !== "5m") {
        void load();
      }
    }, 60_000);
    return () => {
      void stopLive.then((stop) => stop());
      clearInterval(slow);
    };
  });

  const groups: [FlowGroup, string][] = [
    ["services", "Services"],
    ["networks", "Networks"],
    ["countries", "Countries"],
  ];
  const dirs: [FlowDir, string][] = [
    ["both", "↓+↑"],
    ["down", "↓"],
    ["up", "↑"],
  ];

  const groupNoun = $derived(
    group === "services" ? "services" : group === "networks" ? "networks" : "countries",
  );
</script>

<div class="flow">
  <div class="bar">
    <div class="stat"><b class="in">{bytes(view?.totalDown ?? 0)}</b> <span class="mute">↓</span></div>
    <div class="stat"><b class="out">{bytes(view?.totalUp ?? 0)}</b> <span class="mute">↑</span></div>
    <span class="meta">{view?.appCount ?? 0} apps → {view?.targetCount ?? 0} {groupNoun}</span>
    {#if error}<span class="err">{error}</span>{/if}
    <span class="spacer"></span>
    <div class="seg">
      {#each groups as [g, label] (g)}
        <button class:on={group === g} onclick={() => ((group = g), (pick = null))}>{label}</button>
      {/each}
    </div>
    <div class="seg">
      {#each dirs as [d, label] (d)}
        <button class:on={dir === d} onclick={() => (dir = d)}>{label}</button>
      {/each}
    </div>
    <div class="seg">
      {#each Object.keys(RANGES) as Range[] as r (r)}
        <button class:on={range === r} onclick={() => (range = r)}>{r}</button>
      {/each}
    </div>
  </div>

  {#if view && view.edges.length > 0}
    <div class="body">
      <Sankey {view} onpick={(p) => (pick = p)} />
      <FlowInspector detail={view.selected} {group} {range} packets={npcap} />
    </div>
  {:else if view}
    <div class="empty">
      <div>
        <h3>No flows in {RANGES[range].span}.</h3>
        <p class="mute">
          {#if range === "5m"}
            Switch to <b>1h</b>, <b>24h</b> or <b>30d</b> to trace earlier traffic.
          {:else}
            Nothing recorded in this range yet.
          {/if}
        </p>
        {#if range === "5m"}
          <button class="btn" onclick={() => (range = "1h")}>Show last hour</button>
        {/if}
      </div>
    </div>
  {:else}
    <p class="empty mute">Loading flows…</p>
  {/if}
</div>

<style>
  .flow {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--win);
    flex: none;
  }
  .stat {
    display: flex;
    align-items: baseline;
    gap: 5px;
    white-space: nowrap;
  }
  .stat b {
    font: 600 13px var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .meta {
    font: 11px var(--mono);
    color: var(--mute);
    white-space: nowrap;
  }
  .err {
    color: var(--bad);
    font-size: 11px;
  }
  .spacer {
    flex: 1;
  }
  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 5px;
    overflow: hidden;
    flex: none;
  }
  .seg button {
    font: 11px var(--mono);
    padding: 3px 8px;
    color: var(--mute);
    background: none;
    border: 0;
    cursor: default;
  }
  .seg button.on {
    background: var(--raise);
    color: var(--ink);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 340px;
  }
  @media (max-width: 980px) {
    .body {
      grid-template-columns: 1fr 270px;
    }
  }
  .empty {
    flex: 1;
    display: grid;
    place-items: center;
    text-align: center;
    padding: 24px;
    margin: 0;
  }
  .empty h3 {
    margin: 0 0 4px;
    font-size: 15px;
  }
  .empty p {
    margin: 0 0 12px;
  }
  .btn {
    font: 12px var(--ui);
    padding: 5px 12px;
    border-radius: 5px;
    background: none;
    color: var(--ink);
    border: 1px solid var(--line);
  }
  .btn:hover {
    background: var(--raise);
  }
</style>
