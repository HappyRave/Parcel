<script lang="ts">
  import {
    appIcon,
    hostDetail,
    paint,
    RANGES,
    selectApp,
    setRange,
    siteIcon,
    type HostView,
    type Range,
  } from "$lib/api";
  import { bytes, clock, count, dayLabel, daySpan, hostLines } from "$lib/format";
  import Tile from "$lib/live/Tile.svelte";
  import { makeProjector, dotMatrixPath } from "$lib/map/world";
  import HostGraph from "./HostGraph.svelte";
  import { closeHost, drawer, focus } from "./drawer.svelte";

  /** R10 D1 (decided 2026-12-01): a host in detail, beside the view it was opened from. */
  let { tab, packets, ontab }: { tab: string; packets: boolean; ontab: (tab: string) => void } = $props();

  const W = 372;

  const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 });

  let view = $state<HostView | null>(null);
  let error = $state<string | null>(null);
  let copied = $state(false);

  $effect(() => {
    const host = drawer.host;
    const scope = $state.snapshot(drawer.scope);
    if (host === null) {
      view = null;
      return;
    }
    let live = true;
    const load = async () => {
      try {
        const next = await hostDetail(host, scope);
        if (live) {
          view = next;
          error = null;
        }
      } catch (e) {
        if (live) {
          error = String(e);
        }
      }
    };
    void load();
    const timer = setInterval(load, 1000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  });

  const lines = $derived(view ? hostLines({ ...view, addrs: view.device || view.maker ? view.addrs : [] }) : null);
  const lan = $derived(view !== null && view.service === "Local network");
  const bareIp = $derived(view !== null && !lan && /^[\d.]+$|:/.test(view.host));
  const scopeLabel = $derived(
    drawer.scope.kind === "range" ? RANGES[drawer.scope.range].last : daySpan(drawer.scope.from, drawer.scope.to),
  );
  const viewRange = $derived<Range>(drawer.scope.kind === "range" ? drawer.scope.range : "30d");
  const dayOf = (ms: number) => Math.floor((ms / 1000 - new Date(ms).getTimezoneOffset() * 60) / 86_400);
  const lastSeen = $derived.by(() => {
    if (!view?.lastSeen) {
      return "never";
    }
    if (view.active) {
      return "now";
    }
    return dayOf(view.lastSeen) === view.today ? clock(view.lastSeen).slice(0, 5) : dayLabel(dayOf(view.lastSeen));
  });
  const ports = $derived(view?.ports.slice(0, 3).map((p) => `${p.port} ${p.proto}`).join(" · ") ?? "");
  const appMax = $derived(Math.max(1, ...(view?.apps.map((a) => a.down + a.up) ?? [])));

  const dayBars = $derived.by(() => {
    if (!view) {
      return [];
    }
    const H = 40;
    const mid = H * 0.7;
    const bw = W / view.days.length;
    const dm = Math.max(1, ...view.days.map((d) => d.down));
    const um = Math.max(1, ...view.days.map((d) => d.up));
    return view.days.map((d, i) => ({
      x: i * bw + 1,
      w: Math.max(1, bw - 2),
      dh: (d.down / dm) * (mid - 2),
      uh: (d.up / um) * (H - mid - 2),
      mid,
      today: d.day === view!.today,
      tip: `${dayLabel(d.day)} · ↓ ${bytes(d.down)} · ↑ ${bytes(d.up)}`,
    }));
  });

  // The "where" section takes the drawer's leftover height; the address list fills it.
  let mapW = $state(0);
  let whereH = $state(0);
  const mapH = $derived(Math.round(mapW * 0.75));
  const lat = $derived(view?.lat ?? null);
  const lon = $derived(view?.lon ?? null);
  /** Address lines that fit under the location's two lines and the two labels. */
  const addrsShown = $derived(Math.max(1, Math.floor(whereH / 17) - 5));

  /** A region around the pin, 100° of longitude at 4:3, kept inside the map's latitudes. */
  const map = $derived.by(() => {
    if (lat === null || lon === null || mapW < 20) {
      return null;
    }
    const spanLon = 100;
    const spanLat = spanLon * 0.75;
    const lat0 = Math.max(-56, Math.min(76 - spanLat, lat - spanLat / 2));
    const bounds = { lon0: lon - spanLon / 2, lon1: lon + spanLon / 2, lat0, lat1: lat0 + spanLat };
    const proj = makeProjector(mapW, mapH, "active", bounds, 1, 0, 0);
    const [x, y] = proj.project(lon, lat);
    return { dots: dotMatrixPath(mapW, mapH, proj, 4), x, y };
  });

  /** Live over the same range, its busiest app picked so the host is in the table; the drawer stays. */
  async function showInLive() {
    if (!view) {
      return;
    }
    await Promise.all([setRange(viewRange), selectApp(view.apps[0]?.path ?? null)]);
    ontab("Live");
  }

  function showOnMap() {
    if (!view) {
      return;
    }
    focus.map = { place: view.country ?? (lan ? "__local__" : "__unlocated__"), range: viewRange };
    jump("Map");
  }

  function showInFlow() {
    if (!view) {
      return;
    }
    focus.flow = { target: view.service ?? view.host, range: viewRange };
    jump("Flow");
  }

  function showHistory() {
    if (!view) {
      return;
    }
    focus.historyHost = view.host;
    jump("History");
  }

  /** The target view needs its right side (Map's rail, Flow's inspector): the drawer closes. */
  function jump(to: string) {
    closeHost();
    ontab(to);
  }

  async function copy() {
    if (!view) {
      return;
    }
    await navigator.clipboard.writeText(view.host);
    copied = true;
    setTimeout(() => (copied = false), 1200);
  }
</script>

<svelte:window
  onkeydown={(e) => e.key === "Escape" && drawer.host !== null && closeHost()}
  onpointerdown={(e) => {
    // A click anywhere but the drawer or a host row (which switches it) closes it.
    if (drawer.host !== null && !(e.target as Element).closest?.("[data-drawer], [data-host]")) {
      closeHost();
    }
  }}
/>

{#if drawer.host !== null}
  <aside class="drawer" data-drawer aria-label="Host detail">
    {#if view && lines}
      <div class="head">
        <Tile label={view.device ?? view.service ?? "?"} color={view.color} icon={siteIcon(view.service)} large />
        <div class="names" title={view.host}>
          <b>{lines.title}</b>
          <div class="hn">
            {lines.detail ?? view.host}{#if bareIp}<span class="note"> · no DNS or SNI name seen</span>{/if}
          </div>
        </div>
        <div class="x">
          <button title="Close (Esc)" onclick={closeHost}>✕</button>
        </div>
      </div>

      <div class="facts">
        <div class="line">
          {#if lan}
            <span>Local network</span>
            {#if view.maker}<span>{view.maker}</span>{/if}
            {#if /^[0-9a-f]{2}(:[0-9a-f]{2}){5}$/.test(view.host)}<span>MAC <b>{view.host}</b></span>{/if}
          {:else}
            {#if view.country}
              <span class="place"><span class="stamp">{view.country}</span><b>{view.city ?? ""}</b></span>
            {/if}
            {#if view.asn}<span class="ell">AS{view.asn} {view.network ?? ""}</span>{/if}
          {/if}
        </div>
        <div class="line">
          {#if view.firstDay !== null}<span>first seen <b>{dayLabel(view.firstDay)}</b></span>{/if}
          <span>last <b>{lastSeen}</b></span>
          {#if ports}<span class="ell">ports <b>{ports}</b></span>{/if}
        </div>
      </div>

      <div class="tot">
        <div>
          <div class="k">
            {scopeLabel}{packets && drawer.scope.kind === "range" ? ` · ${view.packets < 100_000 ? count(view.packets) : compact.format(view.packets)} pk` : ""}
          </div>
          <div class="v"><span class="in">{bytes(view.down)}</span> <small class="out">{bytes(view.up)}</small></div>
        </div>
        <div>
          <div class="k">today</div>
          <div class="v"><span class="in">{bytes(view.todayDown)}</span> <small class="out">{bytes(view.todayUp)}</small></div>
        </div>
        <div>
          <div class="k">all time</div>
          <div class="v"><span class="in">{bytes(view.allDown)}</span> <small class="out">{bytes(view.allUp)}</small></div>
        </div>
      </div>

      <div class="body">
        <section class="sec graph">
          <h5><span>traffic · {scopeLabel}</span><span class="sp"></span><span>by app</span></h5>
          <HostGraph
            graph={view.graph}
            width={W}
            quiet={view.down + view.up === 0 ? `quiet for ${scopeLabel.replace("last ", "")}` : null}
          />
        </section>

        <section class="sec">
          <h5>
            <span>{view.apps.length === 1 ? "app" : `${view.apps.length} apps`} talking to it</span>
            <span class="sp"></span><span>↓ &nbsp; ↑</span>
          </h5>
          <div class="apps">
            {#each view.apps as a (a.path)}
              <div class="app">
                <Tile label={a.name} color={a.color} icon={appIcon(a.path)} ring />
                <span class="ell">{a.name} <small class="exe">{a.exe}</small></span>
                <span class="num in r">{bytes(a.down)}</span>
                <span class="num out r">{bytes(a.up)}</span>
                <div class="bar"><b style:width="{((a.down + a.up) / appMax) * 100}%" style:background={paint(a.color)}></b></div>
              </div>
            {:else}
              <p class="mute">Nothing in {scopeLabel}.</p>
            {/each}
          </div>
        </section>

        <section class="sec">
          <h5><span>last 30 days</span><span class="sp"></span><span>today <i class="sw"></i></span></h5>
          <svg width={W} height="40" role="img" aria-label="The last 30 days">
            {#each dayBars as b, i (i)}
              <g>
                <title>{b.tip}</title>
                <rect x={b.x} y={b.mid - b.dh} width={b.w} height={b.dh} rx="1" class:today={b.today} class="dn" />
                <rect x={b.x} y={b.mid + 1} width={b.w} height={b.uh} rx="1" class="upb" />
              </g>
            {/each}
          </svg>
        </section>

        <section class="sec where">
          <h5><span>{lan ? "device" : "where"}</span></h5>
          <div class="wgrid" bind:clientHeight={whereH}>
            {#if lat !== null && lon !== null}
              <div class="mini" bind:clientWidth={mapW} style:height="{mapH}px">
                {#if map}
                  <svg width={mapW} height={mapH} role="img" aria-label="Location">
                    <path d={map.dots} class="dots" />
                    <circle cx={map.x} cy={map.y} r="11" class="halo" />
                    <circle cx={map.x} cy={map.y} r="4" class="pin" />
                  </svg>
                {/if}
              </div>
            {:else if lan}
              <div class="addr">
                <div class="k">name</div>
                <div class="ell">{view.device ?? "unnamed"}</div>
                {#if view.port}<div class="k">port</div><div class="ell">{view.port}</div>{/if}
              </div>
            {:else}
              <div class="addr mute">no location</div>
            {/if}
            <div class="addr">
              {#if view.country || view.city}
                <div class="k">location</div>
                <div class="loc ell" title={[view.city, view.countryName].filter(Boolean).join(", ")}>
                  {view.city ?? view.countryName}
                </div>
                <div class="ell">{view.city ? (view.countryName ?? "") : ""}</div>
              {/if}
              <div class="k">{view.addrs.length > 1 ? "seen at" : "address"}</div>
              {#each view.addrs.slice(0, addrsShown) as a (a)}
                <div class="ell" title={a}>{a}</div>
              {/each}
              {#if view.addrCount > addrsShown}<div class="mute">+ {view.addrCount - addrsShown} more</div>{/if}
            </div>
          </div>
        </section>
      </div>

      <div class="act">
        {#if tab === "Map" || tab === "Flow"}<button onclick={showInLive}>Show in Live</button>{/if}
        {#if tab !== "Map"}<button onclick={showOnMap}>Show on Map</button>{/if}
        {#if tab !== "Flow"}<button onclick={showInFlow}>Show in Flow</button>{/if}
        {#if tab !== "History"}<button onclick={showHistory}>History</button>{/if}
        <button onclick={copy}>{copied ? "Copied" : "Copy name"}</button>
      </div>
    {:else if error}
      <p class="err">{error}</p>
    {:else}
      <p class="mute empty">Loading…</p>
    {/if}
  </aside>
{/if}

<style>
  .drawer {
    position: absolute;
    top: 34px;
    right: 0;
    bottom: 24px;
    width: 400px;
    z-index: 5;
    background: var(--panel);
    border-left: 1px solid var(--line);
    box-shadow: -24px 0 48px #0008;
    display: flex;
    flex-direction: column;
    animation: slide 0.14s ease-out;
  }
  :global(:root[data-theme="light"]) .drawer {
    box-shadow: -18px 0 40px #0002;
  }
  @keyframes slide {
    from {
      transform: translateX(24px);
      opacity: 0;
    }
  }
  .head {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) auto;
    gap: 10px;
    padding: 14px 10px 8px 14px;
    align-items: start;
  }
  /* Every section keeps one height whatever the host, so switching hosts doesn't shift the drawer. */
  .names {
    min-width: 0;
  }
  .names b,
  .hn {
    display: block;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .names b {
    font-size: 15px;
    height: 20px;
  }
  .hn {
    font: 12px var(--mono);
    color: var(--mute);
    height: 16px;
  }
  .note {
    font: 11px var(--ui);
  }
  .x {
    display: flex;
    gap: 2px;
  }
  .x button {
    width: 24px;
    height: 24px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--mute);
    cursor: pointer;
  }
  .x button:hover {
    background: var(--raise);
    color: var(--ink);
  }
  .facts {
    padding: 0 14px 10px;
    font-size: 12px;
    color: var(--mute);
    border-bottom: 1px solid var(--line);
  }
  .line {
    display: flex;
    gap: 12px;
    align-items: center;
    height: 20px;
    white-space: nowrap;
    overflow: hidden;
  }
  .line > * {
    flex: none;
  }
  .line > .ell {
    flex: 0 1 auto;
  }
  .facts b {
    color: var(--ink);
    font-weight: 600;
  }
  .place {
    display: inline-flex;
    gap: 6px;
    align-items: center;
  }
  .stamp {
    font: 700 10px var(--mono);
    letter-spacing: 0.5px;
    padding: 0 4px;
    color: var(--kraft);
    border: 1.5px dotted var(--kraft);
    border-radius: 2px;
    line-height: 13px;
  }
  .tot {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  .tot > div {
    padding: 7px 14px;
    border-right: 1px solid var(--line);
    min-width: 0;
  }
  .tot > div:last-child {
    border-right: 0;
  }
  .k {
    font-size: 11px;
    color: var(--mute);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .v {
    font: 600 13px var(--mono);
    font-variant-numeric: tabular-nums;
    display: flex;
    flex-wrap: wrap;
    column-gap: 6px;
    align-items: baseline;
  }
  .v > * {
    white-space: nowrap;
  }
  .v small {
    font-weight: 400;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
  }
  .sec.where {
    flex: 1 0 140px;
    display: flex;
    flex-direction: column;
  }
  .sec {
    flex: none;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line);
  }
  .sec.graph {
    padding-bottom: 4px;
  }
  h5 {
    margin: 0 0 6px;
    font: 11px var(--ui);
    color: var(--mute);
    text-transform: lowercase;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .sp {
    flex: 1;
  }
  .sw {
    display: inline-block;
    width: 8px;
    height: 8px;
    background: var(--kraft);
    vertical-align: -1px;
  }
  .apps {
    height: 93px;
    overflow-y: auto;
  }
  .apps p {
    margin: 0;
  }
  .app {
    height: 31px;
    box-sizing: border-box;
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) 62px 56px;
    gap: 2px 8px;
    align-items: center;
    padding: 3px 0;
    font-size: 12px;
  }
  .exe {
    font: 11px var(--mono);
    color: var(--mute);
  }
  .r {
    text-align: right;
  }
  .bar {
    grid-column: 2 / 5;
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
  }
  .bar b {
    display: block;
    height: 100%;
  }
  svg {
    display: block;
  }
  .dn {
    fill: var(--in);
    fill-opacity: 0.7;
  }
  .dn.today {
    fill: var(--kraft);
    fill-opacity: 1;
  }
  .upb {
    fill: var(--out);
    fill-opacity: 0.55;
  }
  .wgrid {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    display: grid;
    grid-template-columns: 1fr 172px;
    gap: 12px;
    align-items: start;
  }
  .mini {
    border-radius: 5px;
    background: var(--win);
    overflow: hidden;
    min-height: 0;
  }
  .dots {
    stroke: var(--dim);
    stroke-width: 2;
    stroke-linecap: round;
  }
  .halo {
    fill: var(--kraft);
    fill-opacity: 0.18;
  }
  .pin {
    fill: var(--kraft);
    stroke: var(--panel);
    stroke-width: 1.5;
  }
  .addr {
    font: 11px var(--mono);
    line-height: 17px;
    word-break: break-all;
    min-width: 0;
  }
  .addr .k {
    font-family: var(--ui);
    color: var(--mute);
  }
  .loc {
    font: 600 12px var(--ui);
  }
  .act {
    display: flex;
    gap: 6px;
    padding: 10px 14px;
    border-top: 1px solid var(--line);
    flex: none;
  }
  .act button {
    font: 12px var(--ui);
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: none;
    color: var(--ink);
    cursor: pointer;
  }
  .act button:hover {
    background: var(--raise);
  }
  .in {
    color: var(--in);
  }
  .out {
    color: var(--out);
  }
  .mute {
    color: var(--mute);
  }
  .empty,
  .err {
    padding: 12px 14px;
    margin: 0;
  }
  .err {
    color: var(--bad);
  }
  .ell {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
</style>
