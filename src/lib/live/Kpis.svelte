<script lang="ts">
  import type { BreakdownBy, Kpis } from "$lib/api";
  import { count, parts } from "$lib/format";

  let {
    kpis,
    open,
    onpick,
  }: {
    kpis: Kpis;
    /** The KPI whose breakdown is showing. */
    open: BreakdownBy | null;
    onpick: (by: BreakdownBy) => void;
  } = $props();

  const cells = $derived.by(() => {
    const [d, du] = parts(kpis.down);
    const [u, uu] = parts(kpis.up);
    const [td, tdu] = parts(kpis.todayDown);
    const [tu, tuu] = parts(kpis.todayUp);
    return [
      { by: "down", k: "download", v: d, unit: `${du}/s`, cls: "in" },
      { by: "up", k: "upload", v: u, unit: `${uu}/s`, cls: "out" },
      { by: "todayDown", k: "today ↓", v: td, unit: tdu, cls: "" },
      { by: "todayUp", k: "today ↑", v: tu, unit: tuu, cls: "" },
      {
        by: "packets",
        k: "packets / min",
        v: kpis.packetsPerMin === null ? "n/a" : count(kpis.packetsPerMin),
        unit: "",
        cls: "",
      },
      {
        by: "hosts",
        k: "talking now",
        v: String(kpis.appsNow),
        unit: `apps · ${kpis.hostsNow} hosts`,
        cls: "",
      },
    ] satisfies { by: BreakdownBy; k: string; v: string; unit: string; cls: string }[];
  });
</script>

<div class="kpis">
  {#each cells as c (c.k)}
    <button class="kpi" class:sel={open === c.by} onclick={() => onpick(c.by)} title="What's behind {c.k}">
      <div class="k">{c.k}</div>
      <div class="v num {c.cls}">{c.v} <small>{c.unit}</small></div>
      <span class="chev">{open === c.by ? "▴" : "▾"}</span>
    </button>
  {/each}
</div>

<style>
  .kpis {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  .kpi {
    position: relative;
    padding: 10px 16px;
    border: 0;
    border-right: 1px solid var(--line);
    min-width: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .kpi:hover {
    background: color-mix(in srgb, var(--raise) 55%, transparent);
  }
  .kpi.sel {
    background: var(--raise);
    box-shadow: inset 0 -2px 0 var(--kraft);
  }
  .kpi:last-child {
    border-right: 0;
  }
  .chev {
    position: absolute;
    top: 9px;
    right: 10px;
    font: 10px var(--mono);
    color: var(--dim);
    opacity: 0;
  }
  .kpi:hover .chev,
  .kpi.sel .chev {
    opacity: 1;
  }
  .kpi.sel .chev {
    color: var(--kraft);
  }
  .k {
    font-size: 11px;
    color: var(--mute);
    text-transform: lowercase;
  }
  .v {
    font-size: 20px;
    font-weight: 600;
    white-space: nowrap;
  }
  .v small {
    font-size: 12px;
    color: var(--mute);
    font-weight: 400;
  }
</style>
