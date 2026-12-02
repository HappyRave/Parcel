<script lang="ts">
  import "flag-icons/css/flag-icons.min.css";

  let { code = null, title = code ?? "" }: { code?: string | null; title?: string } = $props();
</script>

{#if code}
  <span class="fi fi-{code.toLowerCase()} flag" {title} aria-label={title}></span>
{:else}
  <!-- R12 H1: home at night in dark, by day in light. -->
  <svg class="fi flag home" viewBox="0 0 16 12" role="img" aria-label={title}>
    <title>{title}</title>
    <g class="night">
      <rect width="16" height="12" fill="#1d2a4a" />
      <circle cx="2.6" cy="2.5" r=".45" fill="#e9e6df" />
      <circle cx="5.1" cy="1.5" r=".3" fill="#e9e6df" />
      <circle cx="13.6" cy="2.3" r=".4" fill="#e9e6df" />
      <path d="M8 2.1 12.9 6.3h-1.4V10H9.1V7.6H6.9V10H4.5V6.3H3.1Z" fill="#d9dce3" />
      <rect x="9.6" y="7.1" width="1.2" height="1.1" fill="#f2c14e" />
    </g>
    <g class="day">
      <rect width="16" height="12" fill="#7cc4ec" />
      <circle cx="13.4" cy="2.5" r="1.2" fill="#f7c948" />
      <rect x="4.5" y="6.2" width="7" height="3.8" fill="#fff" />
      <path d="M8 2.1 12.9 6.3H3.1Z" fill="#d9553f" />
      <rect x="6.9" y="7.6" width="2.2" height="2.4" fill="#7a5232" />
      <rect x="9.6" y="7.1" width="1.2" height="1.1" fill="#7cc4ec" />
    </g>
  </svg>
{/if}

<style>
  .flag {
    font-size: 11px;
    flex: none;
    border-radius: 2px;
    box-shadow: 0 0 0 1px var(--line);
    vertical-align: -1px;
  }
  .home {
    height: 1em;
    overflow: hidden;
  }
  .day,
  :global(:root[data-theme="light"]) .night {
    display: none;
  }
  :global(:root[data-theme="light"]) .day {
    display: inline;
  }
</style>
