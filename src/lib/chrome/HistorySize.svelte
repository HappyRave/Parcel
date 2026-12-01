<script lang="ts">
  import { clearHistory, status, storage, type Storage } from "$lib/api";
  import { bytes, count, dayLabel } from "$lib/format";

  let { connected, onopensettings }: { connected: boolean; onopensettings: () => void } = $props();

  const AGES: [number, string][] = [
    [30, "30 d"],
    [90, "90 d"],
    [365, "1 yr"],
  ];

  let size = $state<number | null>(null);
  let parts = $state<Storage | null>(null);
  let failure = $state<string | null>(null);
  let open = $state(false);
  let age = $state(365);
  let confirming = $state<"older" | "all" | null>(null);
  let busy = $state(false);
  let freed = $state<number | null>(null);
  let wrap = $state<HTMLElement | null>(null);

  const today = () => Math.floor((Date.now() / 1000 - new Date().getTimezoneOffset() * 60) / 86_400);
  const rest = $derived(
    parts ? Math.max(0, parts.bytes - parts.dayBytes - parts.hourBytes - parts.minuteBytes - parts.namesBytes) : 0,
  );
  const rows = $derived(
    parts
      ? [
          { label: "Per day", keep: "kept forever", n: parts.dayBytes, c: "var(--in)", note: `${count(parts.days)} days` },
          { label: "Per hour", keep: "last 30 days", n: parts.hourBytes, c: "var(--kraft)", note: null },
          { label: "Per minute", keep: "last 24 h", n: parts.minuteBytes, c: "var(--out)", note: null },
          {
            label: "Apps & hosts",
            keep: "",
            n: parts.namesBytes,
            c: "var(--mute)",
            note: `${count(parts.apps)} apps · ${count(parts.hosts)} hosts, their addresses and ports`,
          },
          { label: "Free space & log", keep: "", n: rest, c: "var(--line)", note: null },
        ]
      : [],
  );
  const cutoff = $derived(dayLabel(today() - age, true));

  async function loadSize() {
    try {
      size = (await status()).historyBytes;
    } catch (e) {
      console.error("history size:", e);
      size = null;
    }
  }

  async function loadParts() {
    try {
      parts = await storage();
      size = parts.bytes;
      failure = null;
    } catch (e) {
      failure = String(e);
    }
  }

  $effect(() => {
    if (!connected) {
      size = null;
      return;
    }
    void loadSize();
    const timer = setInterval(() => void loadSize(), 30_000);
    return () => clearInterval(timer);
  });

  function toggle() {
    open = !open;
    freed = null;
    confirming = null;
    if (open) {
      void loadParts();
    }
  }

  async function remove(olderThanDays: number | null) {
    const before = parts?.bytes ?? size ?? 0;
    busy = true;
    freed = null;
    try {
      await clearHistory(olderThanDays);
      await loadParts();
      freed = Math.max(0, before - (parts?.bytes ?? before));
    } catch (e) {
      failure = String(e);
    } finally {
      busy = false;
      confirming = null;
    }
  }

  function onWindowKey(e: KeyboardEvent) {
    if (open && e.key === "Escape") {
      e.stopPropagation();
      open = false;
    }
  }

  function onWindowPointer(e: PointerEvent) {
    if (open && wrap && !wrap.contains(e.target as Node)) {
      open = false;
    }
  }
</script>

<svelte:window onkeydown={onWindowKey} onpointerdown={onWindowPointer} />

<span class="wrap" bind:this={wrap}>
  <button
    type="button"
    class="drum"
    class:on={open}
    aria-haspopup="dialog"
    aria-expanded={open}
    title="Recorded history on disk"
    disabled={!connected}
    onclick={toggle}
  >
    <svg width="11" height="11" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5">
      <ellipse cx="8" cy="3.5" rx="5.5" ry="2" />
      <path d="M2.5 3.5v9c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2v-9" />
      <path d="M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2" />
    </svg>
    <span class="v">{size === null ? "—" : bytes(size)}</span>
  </button>

  {#if open}
    <div class="pop" role="dialog" aria-label="Recorded history">
      <h4>
        History
        <span class="sub">{parts?.firstDay != null ? `since ${dayLabel(parts.firstDay, true)}` : parts ? "empty" : "…"}</span>
        <span class="tot">{parts ? bytes(parts.bytes) : ""}</span>
      </h4>

      {#if parts}
        <div class="bar" aria-hidden="true">
          {#each rows as r (r.label)}
            {#if r.n > 0}<i style:flex-grow={r.n} style:background={r.c}></i>{/if}
          {/each}
        </div>
        <div class="rows">
          {#each rows as r (r.label)}
            <span class="lab"><i style:background={r.c}></i>{r.label}{#if r.keep}<span class="keep">{r.keep}</span>{/if}</span>
            <b>{bytes(r.n)}</b>
            {#if r.note}<span class="n">{r.note}</span>{/if}
          {/each}
        </div>
      {/if}

      {#if failure}<p class="err" role="alert">{failure}</p>{/if}

      {#if confirming}
        <div class="confirm">
          <span>
            {confirming === "all" ? "Delete all history?" : `Delete everything before ${cutoff}?`}
            <span class="hint">Can't be undone.</span>
          </span>
          <button type="button" class="danger" disabled={busy} onclick={() => remove(confirming === "all" ? null : age)}>
            {busy ? "Deleting…" : "Delete"}
          </button>
          <button type="button" disabled={busy} onclick={() => (confirming = null)}>Cancel</button>
        </div>
      {:else}
        <div class="act">
          <span class="grow">Delete older than</span>
          <span class="seg">
            {#each AGES as [n, label] (n)}
              <button type="button" class:on={age === n} onclick={() => (age = n)}>{label}</button>
            {/each}
          </span>
          <button type="button" disabled={!parts?.firstDay || busy} onclick={() => (confirming = "older")}>Delete…</button>
        </div>
        <div class="act">
          {#if freed !== null}
            <span class="hint grow ok">✓ Freed {bytes(freed)}</span>
          {:else}
            <span class="hint grow">Apps and hosts left with no rows go too.</span>
          {/if}
          <button type="button" class="danger" disabled={!parts || parts.bytes === 0 || busy} onclick={() => (confirming = "all")}>
            Clear all…
          </button>
        </div>
      {/if}

      <div class="foot">
        Not touched: location data and site icons.
        <button type="button" class="link" onclick={() => { open = false; onopensettings(); }}>More in Settings</button>
      </div>
    </div>
  {/if}
</span>

<style>
  .wrap {
    position: relative;
    display: inline-flex;
  }
  .drum {
    all: unset;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 6px;
    margin: 0 -6px;
    border-radius: 4px;
    color: var(--mute);
    cursor: pointer;
  }
  .drum:disabled {
    cursor: default;
  }
  .drum:not(:disabled):hover,
  .drum.on {
    background: var(--raise);
  }
  .drum:focus-visible {
    outline: 2px solid var(--in);
  }
  .drum svg {
    display: block;
    flex: none;
  }
  .v {
    font: 11px var(--mono);
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }
  .drum:disabled .v {
    color: var(--dim);
  }
  .pop {
    position: fixed;
    right: 8px;
    bottom: 30px;
    z-index: 50;
    width: 310px;
    display: grid;
    gap: 9px;
    padding: 10px 12px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 8px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.3);
    color: var(--ink);
    font: 12px var(--ui);
    white-space: normal;
  }
  h4 {
    margin: 0;
    font: 600 12px var(--ui);
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .sub {
    flex: 1;
    font: 11px var(--mono);
    font-weight: 400;
    color: var(--mute);
  }
  .tot {
    font: 600 11.5px var(--mono);
  }
  .bar {
    display: flex;
    gap: 1px;
    height: 6px;
    border-radius: 3px;
    overflow: hidden;
    background: var(--line);
  }
  .bar i {
    flex-basis: 0;
    min-width: 2px;
  }
  .rows {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 3px 10px;
    align-items: baseline;
  }
  .lab {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .lab i {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 2px;
    align-self: center;
  }
  .keep {
    color: var(--mute);
    font-size: 11px;
  }
  .rows b {
    font: 600 11px var(--mono);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .rows .n {
    grid-column: 1 / -1;
    margin: -3px 0 0 13px;
    color: var(--mute);
    font-size: 11px;
  }
  .act,
  .confirm {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .confirm {
    padding: 7px 8px;
    margin: 0 -4px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--bad) 12%, var(--panel));
  }
  .confirm > span {
    flex: 1;
  }
  .grow {
    flex: 1;
  }
  .hint {
    color: var(--mute);
    font-size: 11px;
  }
  .hint.ok {
    color: var(--ok);
  }
  .err {
    margin: 0;
    color: var(--bad);
    font-size: 11px;
  }
  .foot {
    border-top: 1px solid var(--line);
    padding-top: 7px;
    color: var(--mute);
    font-size: 11px;
  }
  .pop button {
    font: 600 11.5px var(--ui);
    color: var(--ink);
    background: var(--raise);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 3px 10px;
    cursor: pointer;
  }
  .pop button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .pop button.danger {
    color: var(--bad);
  }
  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 5px;
    overflow: hidden;
  }
  .pop .seg button {
    font: 11px var(--ui);
    padding: 2px 7px;
    color: var(--mute);
    background: none;
    border: 0;
    border-radius: 0;
  }
  .pop .seg button.on {
    background: var(--raise);
    color: var(--ink);
  }
  .pop button.link {
    all: unset;
    color: var(--in);
    cursor: pointer;
  }
  .pop button.link:hover {
    text-decoration: underline;
  }
</style>
