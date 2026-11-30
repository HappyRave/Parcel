<script lang="ts">
  import { ink, paint } from "$lib/api";

  /**
   * The app's or site's icon on a paper plate, ringed in the app's colour (R6 I3). A letter on
   * that colour stands in until the icon loads, or when there is none; a miss is asked again
   * later, since the service may still be fetching it.
   */
  let {
    label,
    color,
    icon = null,
    ring = false,
    large = false,
  }: { label: string; color: number | null; icon?: string | null; ring?: boolean; large?: boolean } = $props();

  const letter = $derived((label.match(/[\p{L}\p{N}]/u)?.[0] ?? "?").toUpperCase());
  let shown = $state<string | null>(null);
  let pixelated = $state(false);

  $effect(() => {
    shown = null;
    if (!icon) {
      return;
    }
    const url = icon;
    const img = new Image();
    let attempt = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () => {
      img.src = attempt ? `${url}?retry=${attempt}` : url;
    };
    img.onload = () => {
      pixelated = img.naturalWidth <= 16;
      shown = img.src;
    };
    img.onerror = () => {
      attempt += 1;
      timer = setTimeout(load, Math.min(15_000 * 2 ** (attempt - 1), 600_000));
    };
    load();
    return () => {
      clearTimeout(timer);
      img.onload = img.onerror = null;
    };
  });
</script>

{#if shown}
  <span class="tile plate" class:large class:ring style:--ring={paint(color)} aria-hidden="true">
    <img src={shown} alt="" class:pixelated />
  </span>
{:else}
  <span class="tile" class:large style:background={paint(color)} style:color={ink(color)} aria-hidden="true">{letter}</span>
{/if}

<style>
  .tile {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    display: inline-grid;
    place-items: center;
    font: 700 10px var(--ui);
    flex: none;
    box-sizing: border-box;
  }
  .large {
    width: 22px;
    height: 22px;
    font-size: 12px;
    border-radius: 5px;
  }
  .plate {
    background: #f4f1ea;
    padding: 2px;
  }
  .plate.large {
    padding: 3px;
  }
  :global(:root[data-theme="light"]) .plate {
    background: #fff;
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .plate.ring,
  :global(:root[data-theme="light"]) .plate.ring {
    box-shadow: 0 0 0 2px var(--ring);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    /* The plate is light in both themes: SVG favicons must draw their light-mode look. */
    color-scheme: light;
  }
  .pixelated {
    image-rendering: pixelated;
  }
</style>
