<script lang="ts">
  import { onMount } from "svelte";
  import {
    onLive,
    onNavigate,
    onService,
    openDbIp,
    selectApp,
    serviceState,
    setupView,
    type BreakdownBy,
    type LiveView,
    type ServiceState,
  } from "$lib/api";
  import AppStatsBar from "$lib/chrome/AppStatsBar.svelte";
  import Settings from "$lib/chrome/Settings.svelte";
  import Setup from "$lib/setup/Setup.svelte";
  import TitleBar from "$lib/chrome/TitleBar.svelte";
  import UpdateDialog from "$lib/chrome/UpdateDialog.svelte";
  import History from "$lib/history/History.svelte";
  import Flow from "$lib/flow/Flow.svelte";
  import Map from "$lib/map/Map.svelte";
  import AppList from "$lib/live/AppList.svelte";
  import Breakdown from "$lib/live/Breakdown.svelte";
  import HostTable from "$lib/live/HostTable.svelte";
  import Kpis from "$lib/live/Kpis.svelte";
  import LiveGraph from "$lib/live/LiveGraph.svelte";
  import HostDrawer from "$lib/host/HostDrawer.svelte";
  import { drawer, followScope, openHost } from "$lib/host/drawer.svelte";
  import { followSettings } from "$lib/settings.svelte";
  import { checkForUpdates, dismissOffer, skipOffer, updates } from "$lib/updates.svelte";

  const tabs = ["Live", "Map", "Flow", "History"] as const;

  let tab = $state<(typeof tabs)[number]>("Live");
  let service = $state<ServiceState>({ state: "connecting" });
  let live = $state<LiveView | null>(null);
  let settingsOpen = $state(false);
  /** The KPI whose breakdown replaces the apps and hosts panes (R13 K3). */
  let detail = $state<BreakdownBy | null>(null);
  /** The first-run wizard ("all"), or one step opened from a banner; null: the app. */
  let wizard = $state<"all" | "service" | "npcap" | null>(null);

  const selectedName = $derived(live?.apps.find((a) => a.path === live?.selected)?.name ?? "");
  const npcap = $derived(service.state === "connected" && service.capture.npcap);
  const liveRange = $derived(live?.range ?? "5m");

  $effect(() => {
    if (tab === "Live") {
      followScope({ kind: "range", range: liveRange });
    }
  });

  /** Asks until the service has answered or is known to be missing, then opens the wizard if needed. */
  function decideFirstRun() {
    let poll = 0;
    const ask = async () => {
      try {
        const v = await setupView();
        if (v.service.state === "unknown") {
          return;
        }
        clearInterval(poll);
        if (v.wizard) {
          wizard = "all";
        }
      } catch (e) {
        clearInterval(poll);
        console.error("setup:", e);
      }
    };
    poll = window.setInterval(ask, 700);
    void ask();
    return () => clearInterval(poll);
  }

  onMount(() => {
    const stops = [
      onService((s) => (service = s)),
      onLive((v) => (live = v)),
      onNavigate((nav) => {
        if (nav.tab && tabs.includes(nav.tab as (typeof tabs)[number])) {
          tab = nav.tab as (typeof tabs)[number];
        }
        if (nav.openSettings) {
          settingsOpen = true;
        }
        if (nav.openNpcap) {
          wizard = "npcap";
        }
      }),
    ];
    serviceState().then((s) => (service = s));
    const stopSettings = followSettings();
    const stopDeciding = decideFirstRun();
    void checkForUpdates(false);
    return () => {
      stops.forEach((p) => p.then((stop) => stop()));
      stopSettings();
      stopDeciding();
    };
  });
</script>

<svelte:window
  onkeydowncapture={(e) => {
    // Sheets and the host drawer take Esc first (captured here before their own handlers run).
    if (e.key === "Escape" && detail && drawer.host === null && !settingsOpen && !updates.offer) {
      detail = null;
    }
  }}
/>

<div class="app">
  <TitleBar tabs={wizard ? [] : tabs} bind:tab {service} {settingsOpen} onsettings={() => (settingsOpen = !settingsOpen)} />
  {#if settingsOpen}
    <Settings {service} onclose={() => (settingsOpen = false)} />
  {/if}
  {#if updates.offer}
    <UpdateDialog offer={updates.offer} onskip={skipOffer} onlater={dismissOffer} />
  {/if}

  {#if service.state === "offline" && !wizard}
    <div class="banner">
      Not recording: {service.reason}.
      <span class="spacer"></span>
      <button class="bbtn" onclick={() => (wizard = "service")}>Install service</button>
    </div>
  {:else if service.state === "connected" && !npcap && !wizard}
    <div class="banner">
      Running on ETW only. Bytes per app work; packet counts and most hostnames need Npcap.
      <span class="spacer"></span>
      <button class="bbtn" onclick={() => (wizard = "npcap")}>Install Npcap</button>
    </div>
  {/if}

  {#if wizard}
    <Setup only={wizard === "all" ? null : wizard} onclose={() => (wizard = null)} />
  {:else if tab === "Live"}
    {#if live}
      <Kpis kpis={live.kpis} open={detail} onpick={(by) => (detail = detail === by ? null : by)} />
      <LiveGraph graph={live.graph} range={live.range} end={live.end} paused={live.paused} />
      {#if detail}
        <Breakdown by={detail} onsort={(by) => (detail = by)} onclose={() => (detail = null)} />
      {:else}
        <div class="lower">
          <AppList apps={live.apps} selected={live.selected} range={live.range} onpick={(path) => selectApp(path)} />
          <HostTable
            hosts={live.hosts}
            app={selectedName}
            packets={npcap}
            range={live.range}
            onpick={(host) => openHost(host, { kind: "range", range: liveRange })}
          />
        </div>
      {/if}
    {:else}
      <p class="todo">Waiting for the service…</p>
    {/if}
  {:else if tab === "Map"}
    <Map {service} />
  {:else if tab === "Flow"}
    <Flow {service} />
  {:else if tab === "History"}
    <History />
  {:else}
    <p class="todo">{tab} isn't built yet.</p>
  {/if}
  {#if !wizard}
    <HostDrawer {tab} packets={npcap} ontab={(t) => (tab = t as (typeof tabs)[number])} />
  {/if}

  <footer>
    <button class="credit" onclick={() => openDbIp()}>IP Geolocation by DB-IP</button>
    <AppStatsBar connected={service.state === "connected"} onopensettings={() => (settingsOpen = true)} />
  </footer>
</div>

<style>
  .app {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .banner {
    padding: 9px 14px;
    background: color-mix(in srgb, var(--warn) 14%, var(--win));
    border-bottom: 1px solid color-mix(in srgb, var(--warn) 35%, var(--win));
    font-size: 12px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .banner .spacer {
    flex: 1;
  }
  .bbtn {
    font: 600 12px var(--ui);
    padding: 4px 11px;
    border-radius: 5px;
    background: var(--kraft);
    border: 0;
    color: #1a1206;
    white-space: nowrap;
  }
  .lower {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 340px 1fr;
  }
  .todo {
    flex: 1;
    color: var(--dim);
    padding: 16px;
    margin: 0;
  }
  footer {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    height: 24px;
    padding: 0 12px;
    background: var(--title);
    border-top: 1px solid var(--line);
    white-space: nowrap;
    overflow: hidden;
  }
  .credit {
    font: 10px var(--ui);
    color: var(--dim);
    background: none;
    border: 0;
    padding: 0;
    cursor: pointer;
  }
  .credit:hover {
    text-decoration: underline;
  }
</style>
