<script lang="ts">
  import { onMount } from "svelte";
  import { onUpdateProgress, openReleasePage, type UpdateInfo, updateInstall } from "$lib/api";

  let {
    offer,
    onskip,
    onlater,
  }: {
    offer: UpdateInfo;
    onskip: () => void;
    onlater: () => void;
  } = $props();

  let installing = $state(false);
  let percent = $state<number | null>(null);
  let error = $state<string | null>(null);
  let goButton = $state<HTMLButtonElement | null>(null);

  onMount(() => {
    goButton?.focus();
    const stop = onUpdateProgress((p) => {
      percent = p.total ? Math.min(100, Math.round((p.downloaded / p.total) * 100)) : null;
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  });

  async function install() {
    error = null;
    if (!offer.installed) {
      try {
        await openReleasePage(offer.page);
        onlater();
      } catch (e) {
        error = String(e);
      }
      return;
    }
    installing = true;
    try {
      await updateInstall();
    } catch (e) {
      error = String(e);
      installing = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !installing && onlater()} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && !installing && onlater()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="update-title">
    <div class="head">
      <b id="update-title">Parcel {offer.version} is out</b>
      <button class="x" aria-label="Close update dialog" disabled={installing} onclick={onlater}>&#10005;</button>
    </div>

    <p class="sub">
      You have {offer.current}.{#if !offer.installed} This copy isn't installed: download the new installer from the release page.{/if}
    </p>

    {#if offer.notes}
      <div class="notes">{offer.notes}</div>
    {/if}

    {#if installing}
      <div class="bar" role="progressbar" aria-valuenow={percent ?? undefined} aria-valuemin={0} aria-valuemax={100}>
        <span style:width="{percent ?? 100}%" class:busy={percent === null}></span>
      </div>
    {/if}

    {#if error}
      <p class="err">{error}</p>
    {/if}

    <div class="foot">
      <button class="btn" disabled={installing} onclick={onskip}>Skip this version</button>
      <span class="sp"></span>
      <button class="btn" disabled={installing} onclick={onlater}>Later</button>
      <button class="btn primary" bind:this={goButton} disabled={installing} onclick={install}>
        {#if installing}
          Installing… {percent ?? ""}{percent === null ? "" : "%"}
        {:else if !offer.installed}
          Download
        {:else}
          <svg width="11" height="12" viewBox="0 0 11 12" aria-hidden="true">
            <path d="M5.5 1 10 2.6v3.2c0 2.6-1.9 4.6-4.5 5.2C2.9 10.4 1 8.4 1 5.8V2.6z" fill="#3b82f6" stroke="#1a1206" stroke-width=".6" />
            <path d="M5.5 1v10C2.9 10.4 1 8.4 1 5.8V2.6z" fill="#facc15" />
          </svg>
          Install and restart
        {/if}
      </button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: absolute;
    inset: 34px 0 0 0;
    background: #0009;
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 20;
    padding: 16px;
  }
  :global(:root[data-theme="light"]) .backdrop {
    background: #1d1f2340;
  }
  .dialog {
    width: min(460px, 100%);
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-shadow: 0 16px 40px #0006;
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
  .x:hover:not(:disabled) {
    color: var(--ink);
  }
  p {
    margin: 0;
  }
  .sub {
    color: var(--mute);
  }
  .notes {
    max-height: 220px;
    overflow: auto;
    white-space: pre-wrap;
    padding: 9px 11px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--win);
    font: 12px/1.45 var(--mono);
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--line);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--kraft);
    transition: width 0.2s;
  }
  .bar span.busy {
    opacity: 0.5;
  }
  .err {
    color: var(--bad);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 2px;
  }
  .sp {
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
    align-items: center;
    gap: 6px;
  }
  .btn:hover:not(:disabled) {
    background: var(--raise);
  }
  .btn:disabled {
    color: var(--dim);
    opacity: 0.55;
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
</style>
