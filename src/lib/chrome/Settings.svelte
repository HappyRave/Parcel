<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import { onMount } from "svelte";
  import {
    clearHistory,
    homePresets,
    openDbIp,
    status as fetchStatus,
    updateGeo,
    type HomeLocation,
    type ServiceState,
    type Settings,
    type Status,
  } from "$lib/api";
  import { bytes } from "$lib/format";
  import { change, settings } from "$lib/settings.svelte";
  import { checkForUpdates, updates } from "$lib/updates.svelte";

  let { service, onclose }: { service: ServiceState; onclose: () => void } = $props();

  // R4 S1: a sheet from the title bar's gear, over the app.
  type Choice<K extends keyof Settings> = { key: K; label: string; options: [Settings[K], string][] };
  const general: [
    Choice<"theme">,
    Choice<"graph">,
    Choice<"layers">,
    Choice<"scale">,
    Choice<"smoothing">,
    Choice<"palette">,
  ] = [
    { key: "theme", label: "Theme", options: [["system", "System"], ["dark", "Dark"], ["light", "Light"]] },
    { key: "graph", label: "Graph", options: [["apps", "By app"], ["two", "2 colours"]] },
    { key: "layers", label: "Graph layers", options: [["stacked", "Stacked"], ["overlap", "Overlap"]] },
    { key: "scale", label: "Graph scale", options: [["linear", "Linear"], ["log", "Log"]] },
    {
      key: "smoothing",
      label: "Live smoothing",
      options: [[0, "Off"], [3, "3 s"], [5, "5 s"], [10, "10 s"]],
    },
    { key: "palette", label: "App colours", options: [["postal", "Postal inks"], ["vivid", "Vivid"]] },
  ];

  let status = $state<Status | null>(null);
  let presets = $state<HomeLocation[]>([]);
  let failure = $state<string | null>(null);
  let version = $state("");
  /** The month when "Update now" was pressed, to say "up to date" if it didn't change. */
  let checkedFrom = $state<string | null | undefined>(undefined);
  let confirming = $state(false);
  let clearing = $state(false);

  const connected = $derived(service.state === "connected");
  const npcap = $derived(service.state === "connected" && service.capture.npcap);

  const month = (m: string | null) =>
    m === null
      ? "not downloaded yet"
      : new Date(`${m}-01T00:00:00`).toLocaleDateString("en-GB", { month: "short", year: "numeric" });

  const geoNote = $derived.by(() => {
    if (!status) {
      return "";
    }
    if (status.geoChecking) {
      return "Checking…";
    }
    const base = `DB-IP Lite · ${month(status.geoMonth)}`;
    return checkedFrom !== undefined && !status.geoError && status.geoMonth === checkedFrom
      ? `${base} · up to date`
      : base;
  });

  async function run(task: () => Promise<Status>) {
    try {
      status = await task();
      failure = null;
    } catch (e) {
      failure = String(e);
    }
  }

  async function update() {
    checkedFrom = status?.geoMonth ?? null;
    await run(updateGeo);
  }

  async function clear() {
    clearing = true;
    await run(clearHistory);
    clearing = false;
    confirming = false;
  }

  $effect(() => {
    if (!status?.geoChecking) {
      return;
    }
    const poll = setInterval(() => run(fetchStatus), 1500);
    return () => clearInterval(poll);
  });

  $effect(() => {
    if (connected) {
      void run(fetchStatus);
    }
  });

  onMount(() => {
    getVersion().then((v) => (version = v), (e) => console.error("version:", e));
    homePresets().then((p) => (presets = p), (e) => console.error("presets:", e));
  });

  function pickHome(e: Event) {
    const label = (e.currentTarget as HTMLSelectElement).value;
    change({ home: label ? presets.find((p) => p.label === label) ?? null : null });
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="sheet" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="panel" role="dialog" aria-label="Settings">
    <div class="head">
      <b>Settings</b>
      <button class="x" aria-label="Close settings" onclick={onclose}>&#10005;</button>
    </div>

    <div class="sethead">GENERAL</div>
    {#each general as c (c.key)}
      <div class="setrow">
        <span>{c.label}</span>
        <div class="seg">
          {#each c.options as [value, label] (value)}
            <button class:on={settings[c.key] === value} onclick={() => change({ [c.key]: value })}>{label}</button>
          {/each}
        </div>
      </div>
    {/each}
    <div class="setrow">
      <span>Map home</span>
      <select class="homeselect" value={settings.home?.label ?? ""} onchange={pickHome}>
        <option value="">Auto (region)</option>
        {#each presets as p (`${p.country}:${p.label}`)}
          <option value={p.label}>{p.label}, {p.country}</option>
        {/each}
      </select>
    </div>

    <div class="sethead">CAPTURE</div>
    <div class="setrow">
      <span>Service</span>
      {#if service.state === "connected"}
        <span class="pill" title={service.service}><i></i>running</span>
      {:else if service.state === "connecting"}
        <span class="pill warn"><i></i>connecting</span>
      {:else}
        <span class="pill bad" title={service.reason}><i></i>offline</span>
      {/if}
    </div>
    <div class="setrow">
      <span>Npcap</span>
      <span class="pill" class:warn={!npcap}><i></i>{npcap ? "capturing" : "not running"}</span>
    </div>

    <div class="sethead">DATA</div>
    <div class="setrow">
      <div>
        Location data
        <div class="note">{connected ? geoNote : "service offline"}</div>
        {#if status?.geoError && !status.geoChecking}
          <div class="note bad">{status.geoError}</div>
        {/if}
      </div>
      <button class="btn" disabled={!connected || !status || status.geoChecking} onclick={update}>
        {status?.geoChecking ? "Updating…" : "Update now"}
      </button>
    </div>
    <div class="setrow" class:alarm={confirming}>
      {#if confirming}
        <div>
          Delete all history?
          <div class="note">Every app and host total, all days. Can't be undone.</div>
        </div>
        <div class="pair">
          <button class="btn danger" disabled={clearing} onclick={clear}>{clearing ? "Deleting…" : "Delete"}</button>
          <button class="btn" disabled={clearing} onclick={() => (confirming = false)}>Cancel</button>
        </div>
      {:else}
        <div>
          History
          <div class="note">{connected && status ? `${bytes(status.historyBytes)} on disk` : "service offline"}</div>
        </div>
        <button class="btn" disabled={!connected || !status} onclick={() => (confirming = true)}>Clear…</button>
      {/if}
    </div>
    {#if failure}
      <div class="note bad failure">{failure}</div>
    {/if}

    <div class="sethead">APP</div>
    <div class="setrow">
      <div>
        Updates
        <div class="note">{updates.result ?? (version ? `Parcel ${version}` : "GitHub Releases")}</div>
      </div>
      <button class="btn" disabled={updates.checking} onclick={() => checkForUpdates(true)}>
        {updates.checking ? "Checking…" : "Check for updates"}
      </button>
    </div>

    <div class="foot">
      Parcel {version} ·
      <button class="credit" onclick={() => openDbIp()}>IP Geolocation by DB-IP</button>
    </div>
  </div>
</div>

<style>
  .sheet {
    position: absolute;
    inset: 34px 0 0 0;
    background: #0009;
    display: flex;
    justify-content: flex-end;
    z-index: 10;
  }
  :global(:root[data-theme="light"]) .sheet {
    background: #1d1f2340;
  }
  .panel {
    width: 330px;
    background: var(--panel);
    border-left: 1px solid var(--line);
    padding: 14px 16px;
    overflow: auto;
    animation: slide 0.14s ease-out;
  }
  @keyframes slide {
    from {
      transform: translateX(24px);
      opacity: 0;
    }
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .head b {
    font-size: 15px;
  }
  .x {
    color: var(--mute);
    background: none;
    border: 0;
    font: 13px var(--ui);
    padding: 2px 4px;
  }
  .x:hover {
    color: var(--ink);
  }
  .sethead {
    font: 11px var(--mono);
    color: var(--kraft);
    margin: 14px 0 2px;
    letter-spacing: 0.5px;
  }
  .setrow {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 8px 0;
    border-bottom: 1px solid var(--line);
    gap: 10px;
  }
  .setrow.alarm {
    box-shadow: inset 2px 0 0 var(--bad);
    padding-left: 8px;
  }
  .note {
    font-size: 11px;
    color: var(--mute);
  }
  .note.bad {
    color: var(--bad);
    overflow-wrap: anywhere;
  }
  .failure {
    margin-top: 6px;
  }
  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 5px;
    overflow: hidden;
    flex: none;
  }
  .seg button {
    font: 11px var(--ui);
    padding: 3px 8px;
    color: var(--mute);
    background: none;
    border: 0;
  }
  .seg button.on {
    background: var(--raise);
    color: var(--ink);
  }
  .homeselect {
    font: 11px var(--ui);
    padding: 3px 8px;
    border-radius: 5px;
    background: var(--win);
    color: var(--ink);
    border: 1px solid var(--line);
    max-width: 160px;
  }
  .pill {
    font: 11px var(--mono);
    color: var(--mute);
    padding: 1px 7px;
    border: 1px solid var(--line);
    border-radius: 10px;
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .pill i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
  }
  .pill.warn i {
    background: var(--warn);
  }
  .pill.bad i {
    background: var(--bad);
  }
  .pair {
    display: flex;
    gap: 6px;
    flex: none;
  }
  .btn {
    font: 12px var(--ui);
    padding: 5px 11px;
    border-radius: 5px;
    background: none;
    color: var(--ink);
    border: 1px solid var(--line);
    white-space: nowrap;
    flex: none;
  }
  .btn:hover:not(:disabled) {
    background: var(--raise);
  }
  .btn:disabled {
    color: var(--dim);
  }
  .btn.danger {
    background: var(--bad);
    border-color: var(--bad);
    color: #1a1206;
    font-weight: 600;
  }
  .foot {
    font-size: 11px;
    color: var(--mute);
    margin-top: 12px;
  }
  .credit {
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    padding: 0;
    cursor: pointer;
  }
  .credit:hover {
    text-decoration: underline;
  }
</style>
