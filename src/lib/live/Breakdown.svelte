<script lang="ts">
  import {
    appIcon,
    breakdown,
    siteIcon,
    type BreakdownBy,
    type BreakdownGroup,
    type BreakdownRow,
    type BreakdownView,
  } from "$lib/api";
  import { bytes, clock, count, hostLines, localPlace, rate } from "$lib/format";
  import { drawer, openHost } from "$lib/host/drawer.svelte";
  import Flag from "./Flag.svelte";
  import Tile from "./Tile.svelte";

  let {
    by,
    onsort,
    onclose,
  }: {
    /** The clicked KPI: it sets the sort. */
    by: BreakdownBy;
    onsort: (by: BreakdownBy) => void;
    onclose: () => void;
  } = $props();

  const LABELS: Record<BreakdownBy, string> = {
    down: "download",
    up: "upload",
    todayDown: "today ↓",
    todayUp: "today ↑",
    packets: "packets / min",
    hosts: "talking now",
  };

  let group = $state<BreakdownGroup>("apps");
  let live = $state(false);
  let view = $state<BreakdownView | null>(null);
  let expanded = $state<string[]>([]);

  async function refresh() {
    try {
      view = await breakdown(by, group);
    } catch (e) {
      console.error("breakdown:", e);
    }
  }

  // A snapshot when opened or re-sorted; every second only while live.
  $effect(() => {
    void by;
    void group;
    void refresh();
  });
  $effect(() => {
    if (!live) {
      return;
    }
    const timer = setInterval(refresh, 1000);
    return () => clearInterval(timer);
  });

  const today = $derived(by === "todayDown" || by === "todayUp");
  const stamp = $derived(
    live ? "updating every second" : view && view.at ? `${today ? "today so far ·" : "snapshot"} ${clock(view.at)}` : "",
  );

  function toggle(key: string) {
    expanded = expanded.includes(key) ? expanded.filter((k) => k !== key) : [...expanded, key];
  }

  function spark(values: number[]): string {
    const max = Math.max(1, ...values);
    return values.map((v, i) => `${((i / (values.length - 1)) * 64).toFixed(1)},${(15 - (v / max) * 13).toFixed(1)}`).join(" ");
  }

  const packets = (r: BreakdownRow) => (r.packets === null ? "n/a" : `${count(r.packets)}/s`);
</script>

{#snippet cols(r: BreakdownRow, host: boolean)}
  <span class="num r in" class:hi={by === "down"}>{rate(r.down)}</span>
  <span class="num r out" class:hi={by === "up"}>{rate(r.up)}</span>
  <span class="num r" class:hi={by === "packets"}>{packets(r)}</span>
  <span class="num r mute">{r.avgPacket === null ? "" : bytes(r.avgPacket)}</span>
  <span class="num r" class:hi={by === "hosts"}>{host && group === "apps" ? "" : r.count}</span>
  <span class="num r" class:hi={by === "todayDown"}>{bytes(r.todayDown)}</span>
  <span class="num r" class:hi={by === "todayUp"}>{bytes(r.todayUp)}</span>
  <svg width="64" height="16" aria-hidden="true">
    <polyline points={spark(r.spark)} fill="none" stroke={by === "up" ? "var(--out)" : "var(--in)"} stroke-width="1.1" />
  </svg>
{/snippet}

{#snippet hostRow(h: BreakdownRow, sub: boolean)}
  {@const lines = hostLines({ ...h, host: h.key })}
  {@const place = localPlace(h)}
  <div
    class="row pick"
    class:sub
    class:sel={drawer.host === h.key}
    role="button"
    tabindex="0"
    onclick={() => openHost(h.key, { kind: "range", range: "5m" })}
    onkeydown={(e) => e.key === "Enter" && openHost(h.key, { kind: "range", range: "5m" })}
  >
    <Tile label={h.device ?? h.service ?? "?"} color={h.color} icon={siteIcon(h.service)} />
    <span class="nm" title={lines.tip}>
      <span class="ell">
        {#if place}<Flag title={place} />{:else if h.country}<Flag code={h.country} />{/if}
        <b>{lines.title}</b>
        {#if h.newCount > 0}<i class="hint new">new</i>{/if}
        {#if h.smallPackets}<i class="hint hot">many small packets</i>{/if}
      </span>
      {#if lines.detail}<small class="ell">{lines.detail}</small>{/if}
    </span>
    {@render cols(h, true)}
  </div>
{/snippet}

<section class="bk">
  <div class="bkhead">
    <button class="chip" onclick={onclose} title="Back to apps and hosts (Esc)">breakdown · {LABELS[by]} ✕</button>
    <span class="stamp num">{stamp}</span>
    <span class="spacer"></span>
    <button class="btn" onclick={refresh} title="Take a new snapshot">⟳ refresh</button>
    <button class="btn live" class:on={live} onclick={() => (live = !live)} title="Update every second"><i></i>live</button>
    <span class="seg">
      <button class:on={group === "apps"} onclick={() => (group = "apps")}>apps</button>
      <button class:on={group === "hosts"} onclick={() => (group = "hosts")}>hosts</button>
    </span>
  </div>
  <div class="row head">
    <span></span>
    <span>{group === "apps" ? "app" : "host"}</span>
    {#each [["down", "↓ now"], ["up", "↑ now"], ["packets", "packets"], [null, "avg pk"], ["hosts", group === "apps" ? "hosts" : "apps"], ["todayDown", "today ↓"], ["todayUp", "today ↑"]] as const as [key, label] (label)}
      {#if key}
        <button class="r sort" class:on={by === key} onclick={() => onsort(key)}>{label}{by === key ? " ▾" : ""}</button>
      {:else}
        <span class="r">{label}</span>
      {/if}
    {/each}
    <span>60 s</span>
  </div>
  <div class="rows">
    {#each view?.rows ?? [] as r (r.key)}
      {#if group === "hosts"}
        {@render hostRow(r, false)}
      {:else}
        {@const open = expanded.includes(r.key)}
        <div
          class="row pick"
          role="button"
          tabindex="0"
          onclick={() => toggle(r.key)}
          onkeydown={(e) => e.key === "Enter" && toggle(r.key)}
        >
          <Tile label={r.name} color={r.color} icon={appIcon(r.key)} ring={r.color !== null} />
          <span class="nm" title={r.key}>
            <span class="ell">
              <span class="caret" class:open></span>
              <b>{r.name}</b>
              {#if by === "hosts" && r.newCount > 0}<i class="hint new">+{r.newCount} new host{r.newCount > 1 ? "s" : ""}</i>{/if}
              {#if r.smallPackets}<i class="hint hot">many small packets</i>{/if}
            </span>
            {#if r.exe}<small class="ell">{r.exe}</small>{/if}
          </span>
          {@render cols(r, false)}
        </div>
        {#if open}
          {#each r.children as h (h.key)}
            {@render hostRow(h, true)}
          {/each}
        {/if}
      {/if}
    {:else}
      <p class="empty mute">{view ? "No traffic in the last minute." : ""}</p>
    {/each}
  </div>
</section>

<style>
  .bk {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bkhead {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 14px;
    border-bottom: 1px solid var(--line);
    font-size: 11px;
    color: var(--mute);
    flex: none;
  }
  .spacer {
    flex: 1;
  }
  button {
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    padding: 0;
    cursor: pointer;
  }
  .chip {
    font: 11px var(--mono);
    color: var(--kraft);
    border: 1px solid color-mix(in srgb, var(--kraft) 45%, transparent);
    border-radius: 10px;
    padding: 1px 8px;
  }
  .stamp {
    font-size: 11px;
  }
  .btn {
    font: 11px var(--mono);
    color: var(--ink);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 2px 9px;
    display: inline-flex;
    gap: 5px;
    align-items: center;
  }
  .btn:hover {
    background: var(--raise);
  }
  .live i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--dim);
  }
  .live.on {
    color: #5fd068;
    border-color: color-mix(in srgb, #5fd068 40%, transparent);
  }
  :global(:root[data-theme="light"]) .live.on {
    color: #2f7a2a;
  }
  .live.on i {
    background: #5fd068;
    box-shadow: 0 0 0 3px color-mix(in srgb, #5fd068 25%, transparent);
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--line);
    border-radius: 5px;
    overflow: hidden;
    font: 11px var(--mono);
  }
  .seg button {
    padding: 2px 9px;
    color: var(--mute);
  }
  .seg button.on {
    background: var(--raise);
    color: var(--ink);
  }
  .row {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) 92px 86px 86px 70px 64px 82px 82px 64px;
    gap: 8px;
    align-items: center;
    padding: 6px 14px;
    border-bottom: 1px solid var(--rowline);
    font-size: 12.5px;
  }
  .row.head {
    font-size: 11px;
    color: var(--mute);
    text-transform: lowercase;
    padding: 7px 14px;
    border-bottom-color: var(--line);
    flex: none;
  }
  .sort.on {
    color: var(--kraft);
  }
  .sort:hover {
    color: var(--ink);
  }
  .r {
    text-align: right;
  }
  .rows {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .pick {
    cursor: pointer;
  }
  .pick:hover {
    background: color-mix(in srgb, var(--raise) 50%, transparent);
  }
  .row.sel {
    background: var(--raise);
    box-shadow: inset 2px 0 0 var(--kraft);
  }
  .sub {
    padding-left: 38px;
    background: color-mix(in srgb, var(--raise) 30%, transparent);
  }
  .nm {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .nm > .ell {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .nm b {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .nm small {
    font: 10.5px var(--mono);
    color: var(--mute);
  }
  .caret {
    display: inline-block;
    width: 8px;
    height: 8px;
    flex: none;
    border-right: 1.5px solid var(--dim);
    border-bottom: 1.5px solid var(--dim);
    transform: translateY(-1px) rotate(-45deg) scale(0.7);
    transition: transform 0.12s;
  }
  .caret.open {
    transform: translateY(-2px) rotate(45deg) scale(0.7);
  }
  .hi {
    font-weight: 700;
  }
  .hint {
    font: normal 10px var(--mono);
    padding: 0 5px;
    border-radius: 3px;
    border: 1px solid;
    white-space: nowrap;
    flex: none;
  }
  .hot {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 40%, transparent);
  }
  .new {
    color: #9fb7ff;
    border-color: color-mix(in srgb, #9fb7ff 40%, transparent);
  }
  :global(:root[data-theme="light"]) .new {
    color: #3557b0;
  }
  :global(:root[data-theme="light"]) .hot {
    color: #9a6b00;
  }
  .empty {
    padding: 14px;
    margin: 0;
  }
</style>
