<script lang="ts">
  import { onMount } from "svelte";
  import {
    appIcon,
    hideTray,
    onService,
    onTray,
    openMain,
    paint,
    resizeTray,
    serviceState,
    siteIcon,
    trayView,
    type ServiceState,
    type TrayView,
  } from "$lib/api";
  import { bytes, localPlace, rate } from "$lib/format";
  import { followSettings, settings } from "$lib/settings.svelte";
  import Flag from "$lib/live/Flag.svelte";
  import Tile from "$lib/live/Tile.svelte";

  const W = 378;
  const H = 68;
  const MID = H * 0.72;
  const D_EXT = MID - 14;
  const U_EXT = H - MID - 6;

  let service = $state<ServiceState>({ state: "connecting" });
  let view = $state<TrayView | null>(null);
  let expanded = $state<string | null>(null);
  let root = $state<HTMLElement | null>(null);

  const offline = $derived(service.state === "offline");
  const etwOnly = $derived(service.state === "connected" && !service.capture.npcap);
  const dotLevel = $derived(offline ? "bad" : service.state === "connecting" || etwOnly ? "warn" : "ok");
  const maxApp = $derived(
    view && view.apps.length > 0 ? Math.max(1, ...view.apps.map((a) => a.down + a.up)) : 1,
  );

  const g = $derived(view?.graph);
  const n = $derived(g?.down.length ?? 0);
  const x = (i: number) => (n < 2 ? 0 : (i / (n - 1)) * W);
  const yDown = (v: number) => MID - (v / Math.max(g?.downMax ?? 1, 1)) * D_EXT;
  const yUp = (v: number) => MID + (v / Math.max(g?.upMax ?? 1, 1)) * U_EXT;

  function band(vals: number[], base: number[], y: (v: number) => number) {
    const top = vals.map((v, i) => base[i] + v);
    const fwd = top.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`);
    const back = base.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).reverse();
    return { points: `${fwd.join(" ")} ${back.join(" ")}`, top };
  }

  const stacks = $derived.by(() => {
    if (!g || n === 0) return [];
    let down = new Array<number>(n).fill(0);
    let up = new Array<number>(n).fill(0);
    return g.bands.map((b) => {
      const d = band(b.down, down, yDown);
      const u = band(b.up, up, yUp);
      down = d.top;
      up = u.top;
      return { fill: paint(b.color), down: d.points, up: u.points };
    });
  });

  const line = (vals: number[], y: (v: number) => number) =>
    vals.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(" ");
  const twoDown = $derived(g ? line(g.down, yDown) : "");
  const twoUp = $derived(g ? line(g.up, yUp) : "");

  function toggleExpand(path: string) {
    expanded = expanded === path ? null : path;
  }

  $effect(() => {
    if (!root) return;
    const obs = new ResizeObserver((entries) => {
      const h = entries[0]?.borderBoxSize[0]?.blockSize ?? root?.offsetHeight ?? 0;
      if (h > 0) {
        void resizeTray(h);
      }
    });
    obs.observe(root);
    return () => obs.disconnect();
  });

  onMount(() => {
    const stopSettings = followSettings();
    const stops = [
      onService((s) => (service = s)),
      onTray((v) => (view = v)),
    ];
    void serviceState().then((s) => (service = s));
    void trayView().then((v) => (view = v));
    return () => {
      stopSettings();
      stops.forEach((p) => void p.then((stop) => stop()));
    };
  });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && void hideTray()} />

<div class="fly" bind:this={root}>
  <header class="head">
    <div class="brand">
      <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 1.5 14 4.5v7L8 14.5 2 11.5v-7z" fill="none" stroke="var(--kraft)" stroke-width="1.4" stroke-linejoin="round" />
        <path d="M2 4.5 8 7.5l6-3M8 7.5v7" fill="none" stroke="var(--kraft)" stroke-width="1.4" stroke-linejoin="round" />
        <path d="M5 3l6 3" stroke="var(--ink)" stroke-width="1.2" />
      </svg>
      parcel
      <i class="dot {dotLevel}"></i>
    </div>
    <div class="rates num">
      {#if offline}
        <span class="mute">service stopped</span>
      {:else if service.state === "connecting"}
        <span class="mute">connecting…</span>
      {:else}
        <span class="in">↓ {rate(view?.downRate ?? 0)}</span>
        <span class="out">↑ {rate(view?.upRate ?? 0)}</span>
      {/if}
    </div>
  </header>

  {#if etwOnly}
    <div class="banner">
      <span>ETW only · no packet counts</span>
      <button class="bbtn" onclick={() => openMain({ openNpcap: true })}>Get Npcap</button>
    </div>
  {/if}

  {#if offline}
    <div class="center">
      <b>Capture service isn't running</b>
      <p class="mute">Open Parcel to start recording again.</p>
      <button class="btn" onclick={() => openMain()}>Open Parcel</button>
    </div>
  {:else}
    <svg class="graph" width={W} height={H} role="img" aria-label="Last 60 seconds traffic">
      {#if settings.graph === "apps"}
        {#each stacks as s, k (k)}
          <polygon points={s.down} fill={s.fill} fill-opacity="0.82" />
          <polygon points={s.up} fill={s.fill} fill-opacity="0.42" />
        {/each}
      {:else if g && n > 1}
        <polygon points="0,{MID} {twoDown} {W},{MID}" class="fill-in" />
        <polyline points={twoDown} class="stroke-in" />
        <polygon points="0,{MID} {twoUp} {W},{MID}" class="fill-out" />
        <polyline points={twoUp} class="stroke-out" />
      {/if}
      <line x1="0" x2={W} y1={MID} y2={MID} class="axis" />
      <text x="6" y="11" class="lbl">▲ {rate(g?.downMax ?? 0)} · 60s</text>
    </svg>

    {#if view && view.apps.length > 0}
      <div class="apps">
        {#each view.apps as a (a.path)}
          {@const open = expanded === a.path}
          <button class="row" class:on={open} onclick={() => toggleExpand(a.path)}>
            <Tile label={a.name} color={a.color} icon={appIcon(a.path)} ring large />
            <span class="ell name">{a.name}</span>
            <span class="num in val">{bytes(a.down)}</span>
            <span class="bar">
              <b style:width="{(a.down / maxApp) * 100}%" style:background="var(--in)"></b>
              <b style:width="{(a.up / maxApp) * 100}%" style:background="var(--out)"></b>
            </span>
          </button>
          {#if open}
            <div class="peek">
              {#each a.hosts as h (h.host)}
                {@const place = localPlace(h)}
                <div class="peekrow">
                  <Tile label={h.service ?? "?"} color={h.color} icon={siteIcon(h.service)} />
                  <span class="ell">
                    {h.service ?? h.host}
                    {#if h.service && h.service !== h.host}
                      <span class="mute num"> {h.host}</span>
                    {/if}
                  </span>
                  {#if place}
                    <Flag title={place} />
                  {:else if h.country}
                    <Flag code={h.country} />
                  {:else}
                    <span></span>
                  {/if}
                  <span class="num in">{bytes(h.down)}</span>
                </div>
              {:else}
                <div class="mute">No remote hosts in the last 60 s.</div>
              {/each}
              <div class="peekfoot">
                <span class="mute">active hosts</span>
                <button class="link" onclick={() => openMain({ tab: "Live", appPath: a.path })}>Open in Live ↗</button>
              </div>
            </div>
          {/if}
        {/each}
      </div>
    {:else}
      <div class="center quiet">
        <b>All quiet.</b>
        <p class="mute">Just a few keep-alives in the last minute.</p>
      </div>
    {/if}
  {/if}

  <footer class="foot">
    <span>
      today <span class="in">↓ {bytes(view?.todayDown ?? 0)}</span> · <span class="out">↑ {bytes(view?.todayUp ?? 0)}</span>
    </span>
    <button class="link strong" onclick={() => openMain()}>Open Parcel ↗</button>
  </footer>
</div>

<style>
  :global(html, body) {
    height: auto;
    overflow: hidden;
  }
  .fly {
    width: 380px;
    background: var(--win);
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 10px 12px 7px;
    border-bottom: 1px solid var(--line);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: 600;
    letter-spacing: 0.3px;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
  }
  .dot.warn {
    background: var(--warn);
  }
  .dot.bad {
    background: var(--bad);
  }
  .rates {
    font-size: 12px;
    display: flex;
    gap: 10px;
  }
  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 12px;
    background: color-mix(in srgb, var(--warn) 14%, var(--win));
    border-bottom: 1px solid color-mix(in srgb, var(--warn) 35%, var(--win));
    font-size: 11px;
  }
  .bbtn,
  .btn {
    font: 600 11px var(--ui);
    padding: 3px 9px;
    border-radius: 5px;
    background: var(--kraft);
    border: 0;
    color: #1a1206;
    white-space: nowrap;
  }
  .btn {
    padding: 5px 12px;
    font-size: 12px;
    margin-top: 8px;
  }
  svg.graph {
    display: block;
    border-bottom: 1px solid var(--line);
  }
  .axis {
    stroke: var(--dim);
  }
  .lbl {
    fill: var(--mute);
    font: 9.5px var(--mono);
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
  .row {
    width: 100%;
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) auto;
    gap: 3px 9px;
    align-items: center;
    padding: 6px 12px;
    border: 0;
    border-bottom: 1px solid var(--rowline);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .row:hover,
  .row.on {
    background: var(--raise);
  }
  .row.on {
    box-shadow: inset 2px 0 0 var(--kraft);
  }
  .row > :global(.tile) {
    grid-row: 1 / 3;
  }
  .name {
    font-weight: 600;
  }
  .val {
    font-size: 11.5px;
  }
  .bar {
    grid-column: 2 / 4;
    height: 3px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
    display: flex;
  }
  .bar b {
    display: block;
    height: 100%;
  }
  .peek {
    background: color-mix(in srgb, var(--panel) 75%, var(--win));
    border-bottom: 1px solid var(--line);
    padding: 6px 12px 7px 43px;
  }
  .peekrow {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) auto auto;
    gap: 6px;
    align-items: center;
    padding: 3px 0;
    font-size: 11px;
  }
  .peekfoot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-top: 4px;
    padding-top: 4px;
    border-top: 1px solid var(--rowline);
    font-size: 11px;
  }
  .center {
    text-align: center;
    padding: 24px 16px;
  }
  .center.quiet {
    padding: 20px 14px;
  }
  .center p {
    margin: 3px 0 0;
    font-size: 11.5px;
  }
  .foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 8px 12px;
    border-top: 1px solid var(--line);
    font: 11px var(--mono);
    color: var(--mute);
    background: var(--panel);
  }
  .link {
    background: none;
    border: 0;
    padding: 0;
    color: var(--kraft);
    font: 11px var(--ui);
    cursor: pointer;
  }
  .link.strong {
    font: 600 11px var(--mono);
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
