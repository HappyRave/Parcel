<script lang="ts">
  import type { StepKey } from "$lib/api";

  type Mark = "todo" | "done" | "ready" | "later";
  let { marks, current }: { marks: Record<StepKey, Mark>; current: StepKey | "ready" } = $props();

  const STEPS: [StepKey | "ready", string][] = [
    ["service", "Service"],
    ["npcap", "Npcap"],
    ["geo", "Location"],
    ["ready", "Ready"],
  ];
</script>

<nav class="rail" aria-label="Setup steps">
  {#each STEPS as [key, label], i (key)}
    {@const mark = key === "ready" ? "todo" : marks[key]}
    <div class="step {mark}" class:on={key === current} aria-current={key === current ? "step" : undefined}>
      <span class="n">{mark === "done" || mark === "ready" ? "✓" : key === "ready" ? "★" : i + 1}</span>
      <span>{label}</span>
      {#if mark === "ready"}
        <span class="stamp">READY</span>
      {:else if mark === "later"}
        <span class="stamp grey">LATER</span>
      {/if}
    </div>
  {/each}
  <div class="spacer"></div>
  <span class="foot">first run</span>
</nav>

<style>
  .rail {
    width: 150px;
    flex: none;
    border-right: 1px solid var(--line);
    background: var(--panel);
    padding: 14px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .step {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 7px 8px;
    border-radius: 5px;
    color: var(--mute);
  }
  .step.on {
    background: var(--raise);
    color: var(--ink);
    box-shadow: inset 2px 0 0 var(--kraft);
  }
  .step.ready:not(.on) {
    color: var(--dim);
  }
  .n {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--line);
    display: grid;
    place-items: center;
    font: 11px var(--mono);
    flex: none;
  }
  .step.done .n,
  .step.ready .n {
    background: var(--ok);
    border-color: var(--ok);
    color: #0c0d10;
  }
  .stamp {
    margin-left: auto;
    font: 700 9px var(--mono);
    letter-spacing: 0.5px;
    padding: 0 3px;
    line-height: 13px;
    color: var(--kraft);
    border: 1.5px dotted var(--kraft);
    border-radius: 2px;
  }
  .stamp.grey {
    color: var(--mute);
    border-color: var(--mute);
  }
  .spacer {
    flex: 1;
  }
  .foot {
    font-size: 11px;
    color: var(--dim);
    padding: 0 8px;
  }
</style>
