<script lang="ts">
  import { onMount } from "svelte";
  import {
    homePresets,
    mapView,
    onLive,
    RANGES,
    siteIcon,
    appIcon,
    status as fetchStatus,
    type HomeLocation,
    type MapHostRow,
    type MapView,
    type Range,
    type ServiceState,
    type Status,
  } from "$lib/api";
  import { bytes, count, rate } from "$lib/format";
  import { change, settings } from "$lib/settings.svelte";
  import Flag from "$lib/live/Flag.svelte";
  import Tile from "$lib/live/Tile.svelte";
  import { drawer, focus, followScope, openHost } from "$lib/host/drawer.svelte";
  import { activeBounds, dotMatrixPath, makeProjector, type Bounds, type MapFraming } from "./world";

  let { service }: { service: ServiceState } = $props();

  let range = $state<Range>("5m");
  let appFilter = $state<string | null>(null);
  let framing = $state<MapFraming>("active");
  let zoom = $state(1);
  let panX = $state(0);
  let panY = $state(0);
  let view = $state<MapView | null>(null);
  let geoStatus = $state<Status | null>(null);
  let selectedPlace = $state<string | null>(null);
  let hoveredCity = $state<string | null>(null);
  let homeOpen = $state(false);
  let homeQuery = $state("");
  let presets = $state<HomeLocation[]>([]);
  let error = $state<string | null>(null);

  let width = $state(0);
  let height = $state(0);
  let dragging = $state<{ x: number; y: number; px: number; py: number } | null>(null);
  let frozenBounds = $state<Bounds | null>(null);

  const connected = $derived(service.state === "connected");
  const npcap = $derived(service.state === "connected" && service.capture.npcap);
  const geoDownloading = $derived(
    connected && geoStatus !== null && geoStatus.geoMonth === null && geoStatus.geoChecking,
  );

  $effect(() => {
    if (focus.map) {
      selectedPlace = focus.map.place;
      range = focus.map.range;
      focus.map = null;
    }
  });

  $effect(() => {
    followScope({ kind: "range", range });
  });

  async function load() {
    try {
      const next = await mapView(range, appFilter);
      view = next;
      error = null;
      if (frozenBounds === null && next.cities.length > 0) {
        frozenBounds = activeBounds([next.home, ...next.cities]);
      }
    } catch (e) {
      error = String(e);
    }
  }

  function setFraming(mode: MapFraming) {
    framing = mode;
    zoom = 1;
    panX = 0;
    panY = 0;
    if (mode === "active" && view) {
      frozenBounds = activeBounds([view.home, ...view.cities]);
    }
  }

  function stepZoom(factor: number) {
    zoom = Math.max(0.75, Math.min(6, zoom * factor));
  }

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    stepZoom(e.deltaY < 0 ? 1.25 : 0.8);
  }

  function startDrag(e: MouseEvent) {
    if (e.button !== 0) {
      return;
    }
    dragging = { x: e.clientX, y: e.clientY, px: panX, py: panY };
  }

  function moveDrag(e: MouseEvent) {
    if (!dragging) {
      return;
    }
    panX = dragging.px + (e.clientX - dragging.x);
    panY = dragging.py + (e.clientY - dragging.y);
  }

  function endDrag() {
    dragging = null;
  }

  $effect(() => {
    void range;
    void appFilter;
    void settings.home;
    frozenBounds = null;
    void load();
  });

  $effect(() => {
    if (!connected) {
      return;
    }
    void fetchStatus().then((s) => (geoStatus = s), () => {});
  });

  onMount(() => {
    void homePresets().then((p) => (presets = p), (e) => console.error("presets:", e));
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

  const bounds = $derived(
    frozenBounds ?? (view ? activeBounds([view.home, ...view.cities]) : activeBounds([])),
  );
  const projector = $derived(
    width > 0 && height > 0 ? makeProjector(width, height, framing, bounds, zoom, panX, panY) : null,
  );
  const graticulePath = $derived(projector ? projector.graticule() : "");
  const landDotsPath = $derived(
    projector && width > 0 && height > 0 ? dotMatrixPath(width, height, projector, 11) : "",
  );

  const maxCountry = $derived(
    view && view.countries.length > 0 ? Math.max(1, ...view.countries.map((c) => c.down + c.up)) : 1,
  );
  const maxCity = $derived(
    view && view.cities.length > 0 ? Math.max(1, ...view.cities.map((c) => c.down + c.up)) : 1,
  );

  interface PlottedCity {
    key: string;
    country: string;
    city: string;
    x: number;
    y: number;
    down: number;
    up: number;
    packets: number;
    hostCount: number;
    distanceKm: number;
    active: boolean;
    arcPath: string | null;
    radius: number;
    stroke: number;
    parcels: number;
    labelX: number | null;
    labelY: number | null;
  }

  const homeXY = $derived(projector && view ? projector.project(view.home.lon, view.home.lat) : null);

  const plotted = $derived.by((): PlottedCity[] => {
    if (!projector || !view || !homeXY) {
      return [];
    }
    const [hx, hy] = homeXY;
    const placed = [{ x1: hx - 22, y1: hy - 12, x2: hx + 28, y2: hy + 22 }];
    return view.cities.map((c) => {
      const [x, y] = projector.project(c.lon, c.lat);
      const dist = Math.hypot(x - hx, y - hy);
      const vol = (c.down + c.up) / maxCity;
      const stroke = 1 + Math.sqrt(vol) * 3.2;
      const radius = 2.6 + Math.sqrt(vol) * 3.6;
      let arcPath: string | null = null;
      if (dist >= 10) {
        const cx = (x + hx) / 2;
        const cy = Math.min(y, hy) - Math.min(96, dist * 0.28);
        arcPath = `M${x.toFixed(1)},${y.toFixed(1)} Q${cx.toFixed(1)},${cy.toFixed(1)} ${hx.toFixed(1)},${hy.toFixed(1)}`;
      }
      const parcels = range === "5m" && c.active ? (c.down > 3e6 ? 3 : c.down > 5e5 ? 2 : 1) : 0;

      let labelX: number | null = null;
      let labelY: number | null = null;
      const lw = c.city.length * 6.2 + 8;
      const cands: [number, number][] = [
        [7, 4],
        [7, -7],
        [-lw - 4, 4],
        [-lw - 4, -7],
        [7, 14],
      ];
      for (const [ox, oy] of cands) {
        const bx1 = x + ox;
        const by1 = y + oy - 10;
        const bx2 = bx1 + lw;
        const by2 = by1 + 13;
        if (bx1 < 6 || bx2 > width - 6 || by1 < 10 || by2 > height - 34) {
          continue;
        }
        if (placed.some((b) => !(bx2 < b.x1 || bx1 > b.x2 || by2 < b.y1 || by1 > b.y2))) {
          continue;
        }
        placed.push({ x1: bx1, y1: by1, x2: bx2, y2: by2 });
        labelX = x + ox;
        labelY = y + oy;
        break;
      }

      return {
        key: `${c.country}:${c.city}`,
        country: c.country,
        city: c.city,
        x,
        y,
        down: c.down,
        up: c.up,
        packets: c.packets,
        hostCount: c.hostCount,
        distanceKm: c.distanceKm,
        active: c.active,
        arcPath,
        radius,
        stroke,
        parcels,
        labelX,
        labelY,
      };
    });
  });

  const detail = $derived.by((): { title: string; hosts: MapHostRow[] } | null => {
    if (!view || !selectedPlace) {
      return null;
    }
    if (selectedPlace === "__local__") {
      return { title: `Local network · ${view.local.hosts.length} hosts`, hosts: view.local.hosts };
    }
    if (selectedPlace === "__unlocated__") {
      return { title: `Unlocated · ${view.unlocated.hosts.length} hosts`, hosts: view.unlocated.hosts };
    }
    const c = view.countries.find((x) => x.code === selectedPlace);
    return c ? { title: `${c.name} · ${c.hosts.length} hosts`, hosts: c.hosts } : null;
  });

  const filteredPresets = $derived.by(() => {
    const q = homeQuery.trim().toLowerCase();
    const list = q
      ? presets.filter((p) => p.label.toLowerCase().includes(q) || p.country.toLowerCase().includes(q))
      : presets;
    return list.slice(0, 8);
  });

  const hovered = $derived(plotted.find((c) => c.key === hoveredCity) ?? null);

  function pickHome(loc: HomeLocation | null) {
    change({ home: loc });
    homeOpen = false;
    homeQuery = "";
    frozenBounds = null;
  }
</script>

<div class="map">
  <div class="bar">
    <div class="stat"><b class="in">{rate(view?.downRate ?? 0)}</b> <span class="mute">↓</span></div>
    <div class="stat"><b class="out">{rate(view?.upRate ?? 0)}</b> <span class="mute">↑</span></div>
    <span class="meta">
      {#if view && view.remoteHosts > 0}
        {view.countryCount} {view.countryCount === 1 ? "country" : "countries"} · {view.remoteHosts} remote {view.remoteHosts === 1 ? "host" : "hosts"}
        {#if view.maxDistanceKm !== null}· max {count(view.maxDistanceKm)} km{/if}
      {:else}
        0 remote hosts
      {/if}
    </span>
    {#if error}<span class="err">{error}</span>{/if}
    <span class="spacer"></span>
    <label class="filter">
      <span class="mute">App:</span>
      <select bind:value={appFilter}>
        <option value={null}>All apps</option>
        {#each view?.apps ?? [] as a (a.path)}
          <option value={a.path}>{a.name}</option>
        {/each}
      </select>
    </label>
    <div class="seg">
      {#each Object.keys(RANGES) as Range[] as r (r)}
        <button class:on={range === r} onclick={() => (range = r)}>{r}</button>
      {/each}
    </div>
  </div>

  {#if geoDownloading && geoStatus}
    <div class="geostrip">
      Downloading DB-IP Lite ({bytes(geoStatus.geoProgress.done)}{geoStatus.geoProgress.total > 0 ? ` of ${bytes(geoStatus.geoProgress.total)}` : ""}).
      Local network traffic works; remote cities fill in when it finishes.
    </div>
  {/if}

  <div class="body">
    <div
      class="stage"
      bind:clientWidth={width}
      bind:clientHeight={height}
    >
      {#if width > 0 && height > 0}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <svg
          {width}
          {height}
          class:dragging={dragging !== null}
          role="img"
          aria-label="World traffic map"
          onwheel={onWheel}
          onmousedown={startDrag}
          onmousemove={moveDrag}
          onmouseup={endDrag}
          onmouseleave={endDrag}
        >
          <path d={graticulePath} class="grat" />
          <path d={landDotsPath} class="dots" />

          {#each plotted as c (c.key)}
            {@const sel = selectedPlace === c.country}
            {#if c.arcPath}
              <path
                id="arc-{c.key}"
                d={c.arcPath}
                class="arc"
                class:sel
                stroke-width={c.stroke.toFixed(1)}
              />
              {#if c.parcels > 0}
                {#each Array.from({ length: c.parcels }, (_, k) => k) as k (k)}
                  <rect width="5" height="4" rx="1" class="parcel">
                    <animateMotion
                      dur="{(2.0 + (c.city.length % 4) * 0.45).toFixed(2)}s"
                      begin="{(k * 0.75).toFixed(2)}s"
                      repeatCount="indefinite"
                      rotate="auto"
                    >
                      <mpath href="#arc-{c.key}" />
                    </animateMotion>
                  </rect>
                {/each}
              {/if}
            {:else if homeXY}
              <circle cx={homeXY[0]} cy={homeXY[1]} r="10" class="local-ring" />
            {/if}
          {/each}

          {#each plotted as c (c.key)}
            {@const sel = selectedPlace === c.country}
            <circle
              cx={c.x}
              cy={c.y}
              r={c.radius}
              class="city"
              class:sel
              role="button"
              tabindex="0"
              aria-label="{c.city}, {c.country}"
              onmouseenter={() => (hoveredCity = c.key)}
              onmouseleave={() => (hoveredCity = null)}
              onclick={(e) => {
                e.stopPropagation();
                selectedPlace = selectedPlace === c.country ? null : c.country;
              }}
              onkeydown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  selectedPlace = selectedPlace === c.country ? null : c.country;
                }
              }}
            />
            {#if c.labelX !== null && c.labelY !== null}
              <text x={c.labelX} y={c.labelY} class="lbl" class:sel>{c.city}</text>
            {/if}
          {/each}

          {#if homeXY}
            <circle cx={homeXY[0]} cy={homeXY[1]} r="8" class="you-halo" />
            <circle cx={homeXY[0]} cy={homeXY[1]} r="4.2" class="you" />
            <text x={homeXY[0] - 9} y={homeXY[1] + 17} class="you-lbl">you</text>
          {/if}
        </svg>
      {/if}

      {#if view && view.cities.length === 0}
        <div class="mapnote">
          {#if geoDownloading}
            Remote IPs appear once DB-IP Lite finishes downloading.
          {:else}
            All quiet in {RANGES[range].span} — switch to <b>1h</b>, <b>24h</b> or <b>30d</b> for past routes.
          {/if}
        </div>
      {/if}

      {#if hovered}
        <div class="tip" style:left="{Math.min(hovered.x + 12, Math.max(12, width - 210))}px" style:top="{Math.max(12, hovered.y - 36)}px">
          <div class="tip-title"><Flag code={hovered.country} /> <b>{hovered.city}</b></div>
          <div class="num tip-sub">
            <span class="in">↓ {bytes(hovered.down)}</span> · <span class="out">↑ {bytes(hovered.up)}</span> · {count(hovered.distanceKm)} km
          </div>
        </div>
      {/if}

      <div class="zoom">
        <button class="zbtn" aria-label="Zoom in" onclick={() => stepZoom(1.35)}>+</button>
        <button class="zbtn" aria-label="Zoom out" onclick={() => stepZoom(0.74)}>−</button>
        <button class="zbtn" class:on={framing === "active"} onclick={() => setFraming("active")}>Active</button>
        <button class="zbtn" class:on={framing === "world"} onclick={() => setFraming("world")}>World</button>
        <button class="zbtn" class:on={framing === "europe"} onclick={() => setFraming("europe")}>Europe</button>
      </div>

      {#if view}
        <button class="homechip" onclick={() => (homeOpen = !homeOpen)}>
          <i></i>Home: {view.home.label} ✎
        </button>
      {/if}

      {#if homeOpen && view}
        <div class="popover" role="dialog" tabindex="-1" aria-label="Your location">
          <div class="ptitle">
            <span>Your location (offline)</span>
            <button class="x" aria-label="Close location picker" onclick={() => (homeOpen = false)}>&#10005;</button>
          </div>
          <input class="pinput" type="text" placeholder="Search city or country…" bind:value={homeQuery} />
          <div class="plist">
            {#each filteredPresets as p (`${p.country}:${p.label}`)}
              <button class="popt" class:on={!view.homeAuto && view.home.label === p.label} onclick={() => pickHome(p)}>
                <span><b>{p.label}</b>, {p.country}</span>
                <span class="mute num">{p.lat.toFixed(1)}°, {p.lon.toFixed(1)}°</span>
              </button>
            {/each}
          </div>
          <div class="pfoot">
            <span class="mute">Never sent anywhere.</span>
            <button class="pauto" onclick={() => pickHome(null)}>Auto (region)</button>
          </div>
        </div>
      {/if}
    </div>

    <aside class="rail">
      {#if detail}
        <div class="listhead">
          <span class="ell">{detail.title}</span>
          <span class="spacer"></span>
          <button class="back" onclick={() => (selectedPlace = null)}>← all countries</button>
        </div>
        <div class="rows">
          {#each detail.hosts as h (`${h.appPath}:${h.host}`)}
            {@const net = h.asn ? `AS${h.asn} ${h.network ?? ""}` : "Local"}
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
              <div class="ell" title={h.host}>
                <b>{h.service ?? h.host}</b>
                {#if h.city}<span class="mute"> · {h.city}</span>{/if}
                {#if h.service && h.service !== h.host}
                  <div class="ell hostline num">{h.host}</div>
                {/if}
              </div>
              <div class="rates">
                <span class="num in">{bytes(h.down)}</span>
                <span class="num out subrate">↑ {bytes(h.up)}</span>
              </div>
              <div class="sub">
                <span class="appcell" title={h.appName}>
                  <Tile label={h.appName} color={h.appColor} icon={appIcon(h.appPath)} ring />
                  <span class="ell">{h.appName}</span>
                </span>
                <span class="ell mute" title={net}>{net}</span>
                <span class="num">{npcap ? `${count(h.packets)} pk` : "n/a"}</span>
              </div>
            </div>
          {:else}
            <p class="empty mute">No hosts in {RANGES[range].span}.</p>
          {/each}
        </div>
      {:else}
        <div class="listhead">
          <span>countries</span>
          <span class="spacer"></span>
          <span>{RANGES[range].last}</span>
        </div>
        <div class="rows">
          {#each view?.countries ?? [] as c (c.code)}
            <button class="crow" onclick={() => (selectedPlace = c.code)}>
              <Flag code={c.code} />
              <span class="ell">
                <b>{c.name}</b>
                {#if c.services.length > 0}<span class="mute svcs"> · {c.services.join(", ")}</span>{/if}
              </span>
              <span class="num in">{bytes(c.down)}</span>
              <span class="bar">
                <b style:width="{(c.down / maxCountry) * 100}%" style:background="var(--in)"></b>
                <b style:width="{(c.up / maxCountry) * 100}%" style:background="var(--out)"></b>
              </span>
            </button>
          {:else}
            <p class="empty mute">No remote countries in {RANGES[range].span}.</p>
          {/each}
        </div>
        {#if view && view.local.hosts.length > 0}
          <button class="localrow" onclick={() => (selectedPlace = "__local__")}>
            <span class="localtag">LAN</span>
            <span class="ell mute">Local network · {view.local.hosts.length} {view.local.hosts.length === 1 ? "host" : "hosts"}</span>
            <span class="num mute">{bytes(view.local.down)}</span>
          </button>
        {/if}
        {#if view && view.unlocated.hosts.length > 0}
          <button class="localrow" onclick={() => (selectedPlace = "__unlocated__")}>
            <span class="localtag">--</span>
            <span class="ell mute">Unlocated · {view.unlocated.hosts.length} {view.unlocated.hosts.length === 1 ? "host" : "hosts"}</span>
            <span class="num mute">{bytes(view.unlocated.down)}</span>
          </button>
        {/if}
      {/if}
    </aside>
  </div>
</div>

<style>
  .map {
    --ocean: #0e1015;
    --dot: #323842;
    --grat: #171b22;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  :global(:root[data-theme="light"]) .map {
    --ocean: #efeae0;
    --dot: #bdb5a4;
    --grat: #e5dfd3;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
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
  .filter {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: 11px var(--mono);
  }
  select {
    font: 11px var(--mono);
    color: var(--ink);
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 3px 8px;
    max-width: 190px;
  }
  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 5px;
    overflow: hidden;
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
  .geostrip {
    padding: 6px 14px;
    font-size: 12px;
    background: color-mix(in srgb, var(--warn) 14%, var(--win));
    border-bottom: 1px solid color-mix(in srgb, var(--warn) 35%, var(--win));
    flex: none;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 320px;
  }
  .stage {
    position: relative;
    background: var(--ocean);
    border-right: 1px solid var(--line);
    overflow: hidden;
    min-width: 0;
    min-height: 0;
  }
  svg {
    display: block;
    cursor: grab;
  }
  svg.dragging {
    cursor: grabbing;
  }
  .grat {
    fill: none;
    stroke: var(--grat);
    stroke-width: 1;
  }
  .dots {
    fill: none;
    stroke: var(--dot);
    stroke-width: 4.3;
    stroke-linecap: round;
  }
  .arc {
    fill: none;
    stroke: var(--in);
    stroke-opacity: 0.38;
  }
  .arc.sel {
    stroke: var(--kraft);
    stroke-opacity: 0.72;
  }
  .parcel {
    fill: var(--kraft);
  }
  .local-ring {
    fill: none;
    stroke: var(--in);
    stroke-opacity: 0.55;
    stroke-width: 1.4;
  }
  .city {
    fill: var(--in);
    stroke: var(--win);
    stroke-width: 1.2;
    cursor: pointer;
  }
  .city.sel {
    fill: var(--kraft);
  }
  .lbl {
    fill: var(--mute);
    font: 10.5px var(--ui);
    paint-order: stroke;
    stroke: var(--ocean);
    stroke-width: 3px;
    stroke-linejoin: round;
    pointer-events: none;
  }
  .lbl.sel {
    fill: var(--ink);
  }
  .you-halo {
    fill: var(--kraft);
    fill-opacity: 0.22;
  }
  .you {
    fill: var(--kraft);
    stroke: var(--win);
    stroke-width: 1.4;
  }
  .you-lbl {
    fill: var(--ink);
    font: 600 10.5px var(--ui);
    paint-order: stroke;
    stroke: var(--ocean);
    stroke-width: 3px;
    pointer-events: none;
  }
  .mapnote {
    position: absolute;
    left: 14px;
    top: 12px;
    background: color-mix(in srgb, var(--panel) 92%, transparent);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 5px 10px;
    font-size: 11px;
    color: var(--mute);
  }
  .tip {
    position: absolute;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 6px 9px;
    font-size: 11px;
    pointer-events: none;
    box-shadow: 0 8px 24px #0006;
  }
  .tip-title {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 2px;
  }
  .tip-sub {
    font-size: 10.5px;
  }
  .zoom {
    position: absolute;
    left: 12px;
    bottom: 12px;
    display: flex;
    gap: 4px;
  }
  .zbtn {
    font: 11px var(--mono);
    background: color-mix(in srgb, var(--panel) 92%, transparent);
    border: 1px solid var(--line);
    color: var(--ink);
    border-radius: 5px;
    padding: 3px 8px;
  }
  .zbtn.on {
    background: var(--raise);
    border-color: var(--kraft);
  }
  .homechip {
    position: absolute;
    right: 12px;
    bottom: 12px;
    font: 11px var(--mono);
    background: color-mix(in srgb, var(--panel) 92%, transparent);
    border: 1px solid var(--line);
    color: var(--ink);
    border-radius: 5px;
    padding: 4px 9px;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .homechip i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--kraft);
  }
  .popover {
    position: absolute;
    right: 12px;
    bottom: 44px;
    width: 260px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 7px;
    padding: 10px 12px;
    box-shadow: 0 12px 32px #0007;
    font-size: 12px;
  }
  .ptitle {
    font-weight: 600;
    margin-bottom: 6px;
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .x {
    color: var(--mute);
    background: none;
    border: 0;
    padding: 0 3px;
  }
  .pinput {
    width: 100%;
    background: var(--win);
    border: 1px solid var(--line);
    color: var(--ink);
    border-radius: 4px;
    padding: 4px 8px;
    font: 12px var(--ui);
    margin-bottom: 6px;
  }
  .plist {
    max-height: 180px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .popt {
    display: flex;
    justify-content: space-between;
    padding: 4px 6px;
    border-radius: 4px;
    font: 11px var(--ui);
    background: none;
    border: 0;
    color: inherit;
    text-align: left;
  }
  .popt.on,
  .popt:hover {
    background: var(--raise);
  }
  .pfoot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-top: 8px;
    padding-top: 6px;
    border-top: 1px solid var(--line);
    font-size: 10.5px;
  }
  .pauto {
    font: 10.5px var(--mono);
    color: var(--kraft);
    background: none;
    border: 0;
    padding: 0;
  }
  .rail {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--win);
    overflow: hidden;
  }
  .rows {
    flex: 1;
    overflow-y: auto;
    min-height: 0;
  }
  .back {
    font: 11px var(--mono);
    color: var(--kraft);
    background: none;
    border: 0;
    padding: 0;
    white-space: nowrap;
  }
  .crow {
    width: 100%;
    display: grid;
    grid-template-columns: 28px 1fr auto;
    gap: 4px 9px;
    padding: 8px 14px;
    border: 0;
    border-bottom: 1px solid var(--rowline);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    align-items: center;
  }
  .crow:hover {
    background: var(--raise);
  }
  .crow .svcs {
    font-size: 11px;
  }
  .crow .bar {
    grid-column: 2 / 4;
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
    display: flex;
    padding: 0;
    border: 0;
  }
  .crow .bar b {
    display: block;
    height: 100%;
  }
  .localrow {
    width: 100%;
    display: grid;
    grid-template-columns: 28px 1fr auto;
    gap: 2px 9px;
    padding: 8px 14px;
    border: 0;
    border-top: 1px solid var(--line);
    background: color-mix(in srgb, var(--panel) 50%, var(--win));
    color: inherit;
    font: 12px var(--ui);
    text-align: left;
    align-items: center;
    flex: none;
  }
  .localrow:hover {
    background: var(--raise);
  }
  .localtag {
    font: 700 9px var(--mono);
    padding: 1px 4px;
    border-radius: 3px;
    border: 1px solid var(--line);
    color: var(--mute);
    text-align: center;
  }
  .drow {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) auto;
    gap: 3px 9px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--rowline);
    align-items: start;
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
  .hostline {
    font-size: 11px;
    color: var(--mute);
  }
  .rates {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    line-height: 1.25;
  }
  .subrate {
    font-size: 10.5px;
  }
  .sub {
    grid-column: 2 / 4;
    display: grid;
    grid-template-columns: minmax(0, 1.1fr) minmax(0, 0.9fr) auto;
    gap: 6px;
    align-items: center;
    font: 11px var(--mono);
    color: var(--mute);
    margin-top: 2px;
  }
  .appcell {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-family: var(--ui);
    color: var(--ink);
  }
  .empty {
    padding: 14px;
    margin: 0;
  }
</style>
