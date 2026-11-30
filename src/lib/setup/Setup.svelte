<script lang="ts">
  import { onMount } from "svelte";
  import {
    finishSetup,
    installNpcap,
    installService,
    setupView,
    updateGeo,
    type SetupView,
    type Step,
    type StepKey,
  } from "$lib/api";
  import { bytes } from "$lib/format";
  import Rail from "./Rail.svelte";

  // R7 W1: one screen per step, a step already in place passed over. Opened by the banners,
  // `only` shows that one step and closes when it's done or put off.
  let { only = null, onclose }: { only?: "service" | "npcap" | null; onclose: () => void } = $props();

  const ORDER: StepKey[] = ["service", "npcap", "geo"];

  let view = $state<SetupView | null>(null);
  let failure = $state<string | null>(null);
  /** Steps the user installed here; a step that's ready without them was already in place (READY). */
  let acted = $state<StepKey[]>([]);
  /** Steps put off ("Later") or left to finish in the background ("Continue"). */
  let passed = $state<StepKey[]>([]);

  const current = $derived.by((): StepKey | "ready" | null => {
    if (!view) {
      return null;
    }
    if (only) {
      return only;
    }
    return ORDER.find((k) => view![k].state !== "ready" && !passed.includes(k)) ?? "ready";
  });

  const marks = $derived(
    Object.fromEntries(
      ORDER.map((k) => {
        const state = view?.[k].state;
        const mark =
          state === "ready"
            ? acted.includes(k)
              ? "done"
              : "ready"
            : passed.includes(k) && state === "needed"
              ? "later"
              : "todo";
        return [k, mark];
      }),
    ) as Record<StepKey, "todo" | "done" | "ready" | "later">,
  );

  const step = (k: StepKey): Step => view?.[k] ?? { state: "unknown" };
  const pct = (s: Step) => (s.state === "busy" && s.total > 0 ? Math.min(100, (s.done / s.total) * 100) : 0);
  const month = (m: string) => new Date(`${m}-01T00:00:00`).toLocaleDateString("en-GB", { month: "short", year: "numeric" }).toUpperCase();

  async function refresh() {
    try {
      view = await setupView();
      failure = null;
    } catch (e) {
      failure = String(e);
    }
  }

  async function act(k: StepKey, task: () => Promise<unknown>) {
    acted = [...acted, k];
    try {
      await task();
      await refresh();
    } catch (e) {
      failure = String(e);
    }
  }

  function later(k: StepKey) {
    if (only) {
      onclose();
    } else {
      passed = [...passed, k];
    }
  }

  async function finish() {
    try {
      await finishSetup();
      onclose();
    } catch (e) {
      failure = String(e);
    }
  }

  $effect(() => {
    if (only && view?.[only].state === "ready") {
      onclose();
    }
  });

  onMount(() => {
    void refresh();
    const poll = setInterval(refresh, 500);
    return () => clearInterval(poll);
  });
</script>

{#snippet shield()}
  <svg width="11" height="12" viewBox="0 0 11 12" aria-hidden="true">
    <path d="M5.5 1 10 2.6v3.2c0 2.6-1.9 4.6-4.5 5.2C2.9 10.4 1 8.4 1 5.8V2.6z" fill="#3b82f6" stroke="#1a1206" stroke-width=".6" />
    <path d="M5.5 1v10C2.9 10.4 1 8.4 1 5.8V2.6z" fill="#facc15" />
  </svg>
{/snippet}

{#snippet waiting(text: string)}
  <p class="wait"><span class="spin"></span>{text}</p>
{/snippet}

{#snippet error(s: Step)}
  {#if s.state === "needed" && s.error}
    <p class="err">{s.error}</p>
  {/if}
{/snippet}

<div class="setup">
  {#if current}
    <Rail {marks} {current} />
  {/if}
  <section class="main">
    {#if current === "service"}
      {@const s = step("service")}
      <h2>Capture service</h2>
      <p>Parcel records in a small Windows service, so history keeps going with this window closed.</p>
      <p>Installing it needs administrator rights, once.</p>
      {@render error(s)}
      {#if s.state === "busy"}
        {@render waiting(s.phase === "permission" ? "Waiting for Windows' permission…" : "Starting the service…")}
      {:else if s.state === "unknown"}
        {@render waiting("Looking for the service…")}
      {/if}
      <div class="acts">
        <button class="btn primary" disabled={s.state !== "needed"} onclick={() => act("service", installService)}>
          {@render shield()}{s.state === "needed" && s.error ? "Try again" : "Install service"}
        </button>
        <span class="note">Windows asks for permission</span>
      </div>
    {:else if current === "npcap"}
      {@const s = step("npcap")}
      <h2>Npcap</h2>
      {#if s.state === "busy" && s.phase === "installer"}
        <p>Finish the Npcap installer in its own window. Its default options are right for Parcel.</p>
        {@render waiting("Waiting for Npcap…")}
      {:else if s.state === "busy" && s.phase === "starting"}
        <p>Npcap is in.</p>
        {@render waiting("Switching the capture over to Npcap…")}
      {:else}
        <p>Adds exact packet counts and the names of most hosts. Without it, Parcel uses Windows' own events: bytes per app still work.</p>
        <p>Parcel downloads the official installer from npcap.com and opens it. Npcap is free on up to 5 PCs.</p>
        {@render error(s)}
        {#if s.state === "busy"}
          <div class="prog"><b style:width="{pct(s)}%"></b></div>
          <span class="note num">Npcap installer · {s.total ? `${Math.round(pct(s))}%` : bytes(s.done)}</span>
        {:else if s.state === "unknown"}
          {@render waiting("Checking…")}
        {/if}
      {/if}
      <div class="acts">
        {#if s.state === "needed"}
          <button class="btn primary" onclick={() => act("npcap", installNpcap)}>{s.error ? "Try again" : "Install Npcap"}</button>
        {/if}
        <button class="btn" onclick={() => later("npcap")}>Later</button>
      </div>
    {:else if current === "geo"}
      {@const s = step("geo")}
      <h2>Location data</h2>
      <p>Countries, cities and networks come from DB-IP Lite. The service downloads it and updates it each month.</p>
      {#if s.state === "busy"}
        <div class="prog"><b style:width="{pct(s)}%"></b></div>
        <span class="note num">DB-IP Lite · {s.total ? `${bytes(s.done)} of ${bytes(s.total)}` : bytes(s.done)}</span>
        <p class="after">It keeps downloading in the background. Hosts get their country once it's in.</p>
      {:else if s.state === "needed"}
        <p class="err">Couldn't download it: {s.error ?? "unknown error"}.</p>
        <p>Parcel tries again every day; until then, hosts show without a country.</p>
      {:else if s.state === "unknown"}
        {@render waiting("Checking…")}
      {/if}
      <div class="acts">
        {#if s.state === "needed"}
          <button class="btn" onclick={() => act("geo", updateGeo)}>Try again</button>
        {/if}
        <div class="spacer"></div>
        <button class="btn primary" onclick={() => later("geo")}>Continue</button>
      </div>
    {:else if current === "ready" && view}
      <h2>Parcel is ready</h2>
      <p>It's recording, even with this window closed.</p>
      <div class="rows">
        <div class="row"><span>Capture service</span><span class="stamp">{marks.service === "ready" ? "READY" : "INSTALLED"}</span></div>
        <div class="row">
          <span>Npcap</span>
          {#if view.npcap.state === "ready"}
            <span class="stamp">{marks.npcap === "ready" ? "READY" : "INSTALLED"}</span>
          {:else}
            <span class="stamp grey">LATER</span>
          {/if}
        </div>
        <div class="row">
          <span>Location data</span>
          {#if view.geoMonth}
            <span class="stamp">{month(view.geoMonth)}</span>
          {:else if view.geo.state === "busy"}
            <span class="stamp grey">DOWNLOADING</span>
          {:else}
            <span class="stamp grey">LATER</span>
          {/if}
        </div>
      </div>
      <div class="acts">
        <div class="spacer"></div>
        <button class="btn primary" onclick={finish}>Open Parcel</button>
      </div>
    {:else}
      {@render waiting("Looking for the service…")}
    {/if}
    {#if failure}
      <p class="err">{failure}</p>
    {/if}
  </section>
</div>

<style>
  .setup {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .main {
    flex: 1;
    max-width: 520px;
    padding: 28px 32px;
    display: flex;
    flex-direction: column;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 20px;
  }
  p {
    margin: 0 0 10px;
    color: var(--mute);
  }
  .after {
    margin-top: 10px;
  }
  .err {
    color: var(--bad);
  }
  .wait {
    color: var(--ink);
  }
  .spin {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid var(--line);
    border-top-color: var(--kraft);
    display: inline-block;
    vertical-align: -2px;
    margin-right: 8px;
    animation: turn 0.8s linear infinite;
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  .prog {
    height: 6px;
    border-radius: 3px;
    background: var(--line);
    overflow: hidden;
    margin: 6px 0;
  }
  .prog b {
    display: block;
    height: 100%;
    background: var(--kraft);
    transition: width 0.4s;
  }
  .note {
    font-size: 11px;
    color: var(--dim);
  }
  .num {
    font-family: var(--mono);
  }
  .acts {
    margin-top: 28px;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .spacer {
    flex: 1;
  }
  .btn {
    font: 12px var(--ui);
    padding: 6px 12px;
    border-radius: 5px;
    background: none;
    color: var(--ink);
    border: 1px solid var(--line);
    white-space: nowrap;
    display: inline-flex;
    gap: 6px;
    align-items: center;
  }
  .btn:hover:not(:disabled) {
    background: var(--raise);
  }
  .btn.primary {
    background: var(--kraft);
    border-color: var(--kraft);
    color: #1a1206;
    font-weight: 600;
  }
  .btn.primary:hover:not(:disabled) {
    background: color-mix(in srgb, var(--kraft) 85%, #fff);
  }
  .btn:disabled {
    opacity: 0.45;
  }
  .rows {
    margin-top: 6px;
  }
  .row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 8px 0;
    border-bottom: 1px solid var(--line);
  }
  .stamp {
    font: 700 10px var(--mono);
    letter-spacing: 0.5px;
    padding: 1px 4px;
    color: var(--kraft);
    border: 1.5px dotted var(--kraft);
    border-radius: 2px;
  }
  .stamp.grey {
    color: var(--mute);
    border-color: var(--mute);
  }
</style>
