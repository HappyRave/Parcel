<script lang="ts">
  import {
    appIcon,
    paint,
    siteIcon,
    type FlowEdge,
    type FlowGroup,
    type FlowNode,
    type FlowPick,
    type FlowView,
  } from "$lib/api";
  import { bytes } from "$lib/format";
  import Flag from "$lib/live/Flag.svelte";
  import Tile from "$lib/live/Tile.svelte";

  let {
    view,
    onpick,
  }: { view: FlowView; onpick: (pick: FlowPick) => void } = $props();

  let width = $state(0);
  let height = $state(0);
  let hovered = $state<{ edge: FlowEdge; x: number; y: number } | null>(null);

  const labelW = $derived(width < 680 ? 176 : 210);
  const x0 = $derived(labelW + 10);
  const x1 = $derived(Math.max(x0 + 80, width - labelW - 10));
  const midX = $derived((x0 + x1) / 2);

  interface PlacedNode extends FlowNode {
    y: number;
    h: number;
  }

  function layoutColumn(nodes: FlowNode[], totalH: number): PlacedNode[] {
    if (nodes.length === 0 || totalH <= 0) {
      return [];
    }
    const padTop = 34;
    const padBot = 14;
    const gap = totalH < 340 ? 6 : 8;
    const minH = totalH < 340 ? 22 : 26;
    const avail = Math.max(nodes.length * minH, totalH - padTop - padBot - gap * Math.max(0, nodes.length - 1));
    const total = Math.max(1, nodes.reduce((s, n) => s + n.value, 0));
    const extra = Math.max(0, avail - nodes.length * minH);
    let y = padTop;
    return nodes.map((n) => {
      const h = minH + (n.value / total) * extra;
      const placed = { ...n, y, h };
      y += h + gap;
      return placed;
    });
  }

  const leftNodes = $derived(layoutColumn(view.left, height));
  const rightNodes = $derived(layoutColumn(view.right, height));

  interface PlacedRibbon {
    edge: FlowEdge;
    path: string;
    fill: string;
    selected: boolean;
    dimmed: boolean;
    fromName: string;
    toName: string;
  }

  function matchesPick(pick: FlowPick | undefined, from: string, to: string): boolean {
    if (!pick) return false;
    if (pick.kind === "edge") return pick.app === from && pick.target === to;
    if (pick.kind === "app") return pick.app === from;
    return pick.target === to;
  }

  const ribbons = $derived.by((): PlacedRibbon[] => {
    if (width <= 0 || height <= 0) {
      return [];
    }
    const lMap = new Map(leftNodes.map((n) => [n.id, { ...n, off: 0 }]));
    const rMap = new Map(rightNodes.map((n) => [n.id, { ...n, off: 0 }]));
    const pick = view.selected?.pick;
    return view.edges.flatMap((edge) => {
      const a = lMap.get(edge.from);
      const b = rMap.get(edge.to);
      if (!a || !b) return [];
      const ha = Math.max(3, a.h * (edge.value / Math.max(1, a.value)));
      const hb = Math.max(3, b.h * (edge.value / Math.max(1, b.value)));
      const ya = Math.min(a.y + a.off, a.y + a.h - ha);
      const yb = Math.min(b.y + b.off, b.y + b.h - hb);
      a.off += a.h * (edge.value / Math.max(1, a.value));
      b.off += b.h * (edge.value / Math.max(1, b.value));
      const selected = matchesPick(pick, edge.from, edge.to);
      const dimmed = pick !== undefined && !selected;
      const path = `M${x0},${ya.toFixed(1)} C${midX},${ya.toFixed(1)} ${midX},${yb.toFixed(1)} ${x1},${yb.toFixed(1)} L${x1},${(yb + hb).toFixed(1)} C${midX},${(yb + hb).toFixed(1)} ${midX},${(ya + ha).toFixed(1)} ${x0},${(ya + ha).toFixed(1)} Z`;
      return [
        {
          edge,
          path,
          fill: paint(edge.color),
          selected,
          dimmed,
          fromName: a.name,
          toName: b.name,
        },
      ];
    });
  });

  function isLeftSelected(id: string): boolean {
    const p = view.selected?.pick;
    return p ? (p.kind === "app" && p.app === id) || (p.kind === "edge" && p.app === id) : false;
  }

  function isRightSelected(id: string): boolean {
    const p = view.selected?.pick;
    return p ? (p.kind === "target" && p.target === id) || (p.kind === "edge" && p.target === id) : false;
  }

  function moveRibbon(edge: FlowEdge, e: MouseEvent) {
    const rect = (e.currentTarget as SVGElement).ownerSVGElement?.getBoundingClientRect();
    if (!rect) return;
    hovered = { edge, x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  const groupHead: Record<FlowGroup, string> = {
    services: "services",
    networks: "networks",
    countries: "countries",
  };
</script>

<div class="stage" bind:clientWidth={width} bind:clientHeight={height}>
  <div class="colhead" style:left="14px">apps</div>
  <div class="colhead" style:left="{x1 + 10}px">{groupHead[view.group]}</div>

  {#if width > 0 && height > 0}
    <svg {width} {height} role="img" aria-label="Traffic flow from apps to {groupHead[view.group]}">
      {#each ribbons as r (`${r.edge.from}->${r.edge.to}`)}
        <path
          d={r.path}
          fill={r.fill}
          class="ribbon"
          class:sel={r.selected}
          class:dim={r.dimmed}
          role="button"
          tabindex="0"
          aria-label="{r.fromName} to {r.toName}: {bytes(r.edge.value)}"
          onmouseenter={(e) => moveRibbon(r.edge, e)}
          onmousemove={(e) => moveRibbon(r.edge, e)}
          onmouseleave={() => (hovered = null)}
          onclick={() => onpick({ kind: "edge", app: r.edge.from, target: r.edge.to })}
          onkeydown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              onpick({ kind: "edge", app: r.edge.from, target: r.edge.to });
            }
          }}
        />
      {/each}

      {#each leftNodes as n (n.id)}
        <rect x={x0 - 6} y={n.y} width="6" height={n.h} rx="1.5" fill={paint(n.color)} />
      {/each}
      {#each rightNodes as n (n.id)}
        <rect x={x1} y={n.y} width="6" height={n.h} rx="1.5" class="rbar" class:sel={isRightSelected(n.id)} />
      {/each}
    </svg>
  {/if}

  {#each leftNodes as n (n.id)}
    <button
      class="node"
      class:on={isLeftSelected(n.id)}
      style:left="8px"
      style:top="{n.y}px"
      style:width="{labelW - 4}px"
      style:height="{n.h}px"
      onclick={() => onpick({ kind: "app", app: n.id })}
      title={n.name}
    >
      <Tile label={n.isOther ? "?" : n.name} color={n.color} icon={n.iconKey ? appIcon(n.iconKey) : null} ring={!n.isOther} />
      <span class="ell name">{n.name}</span>
      <span class="meta num">{bytes(n.value)}</span>
    </button>
  {/each}

  {#each rightNodes as n (n.id)}
    <button
      class="node right"
      class:on={isRightSelected(n.id)}
      style:left="{x1 + 10}px"
      style:top="{n.y}px"
      style:width="{labelW - 4}px"
      style:height="{n.h}px"
      onclick={() => onpick({ kind: "target", target: n.id })}
      title={n.name}
    >
      <span class="rlabel">
        {#if view.group === "countries" && n.iconKey}
          <Flag code={n.iconKey} />
        {:else if view.group === "countries" && n.id === "Local network"}
          <Flag title="Local network" />
        {:else}
          <Tile label={n.isOther ? "?" : n.name} color={n.color} icon={view.group === "services" && n.iconKey ? siteIcon(n.iconKey) : null} />
        {/if}
        <span class="ell name">{n.name}</span>
      </span>
      <span class="meta num">{bytes(n.value)}</span>
    </button>
  {/each}

  {#if hovered}
    {@const tipFrom = leftNodes.find((n) => n.id === hovered?.edge.from)?.name ?? hovered.edge.from}
    {@const tipTo = rightNodes.find((n) => n.id === hovered?.edge.to)?.name ?? hovered.edge.to}
    <div class="tip" style:left="{Math.min(hovered.x + 12, Math.max(12, width - 220))}px" style:top="{Math.max(24, hovered.y - 44)}px">
      <div class="ell"><b>{tipFrom}</b> <span class="mute">→</span> <b>{tipTo}</b></div>
      <div class="num tip-sub"><span class="in">↓ {bytes(hovered.edge.down)}</span> · <span class="out">↑ {bytes(hovered.edge.up)}</span></div>
    </div>
  {/if}
</div>

<style>
  .stage {
    position: relative;
    overflow: hidden;
    background: var(--win);
    min-width: 0;
    min-height: 0;
  }
  svg {
    display: block;
  }
  .colhead {
    position: absolute;
    top: 10px;
    font: 11px var(--mono);
    color: var(--mute);
    letter-spacing: 0.3px;
    pointer-events: none;
  }
  .ribbon {
    fill-opacity: 0.36;
    cursor: pointer;
    transition: fill-opacity 0.1s;
  }
  .ribbon:hover {
    fill-opacity: 0.56;
  }
  .ribbon.dim {
    fill-opacity: 0.14;
  }
  .ribbon.sel {
    fill-opacity: 0.72;
    stroke: var(--kraft);
    stroke-width: 1.3;
  }
  .rbar {
    fill: var(--dim);
  }
  .rbar.sel {
    fill: var(--kraft);
  }
  .node {
    position: absolute;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 6px;
    border-radius: 4px;
    border: 0;
    background: none;
    color: inherit;
    font: 12px var(--ui);
    text-align: left;
    cursor: pointer;
  }
  .node:hover {
    background: var(--raise);
  }
  .node.on {
    background: color-mix(in srgb, var(--kraft) 14%, transparent);
  }
  .node.on .name {
    font-weight: 600;
  }
  .node.right {
    justify-content: space-between;
  }
  .name {
    flex: 1;
    font-weight: 500;
  }
  .rlabel {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }
  .meta {
    font-size: 11px;
    color: var(--mute);
    flex: none;
  }
  .tip {
    position: absolute;
    max-width: 240px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 6px 9px;
    font-size: 11px;
    pointer-events: none;
    box-shadow: 0 8px 24px #0006;
  }
  .tip-sub {
    font-size: 10.5px;
    margin-top: 2px;
  }
</style>
