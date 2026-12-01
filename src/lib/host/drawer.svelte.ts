import type { HostScope, Range } from "$lib/api";

/** The host drawer: which host, over what (the view it was opened from decides). */
export const drawer = $state<{ host: string | null; scope: HostScope }>({
  host: null,
  scope: { kind: "range", range: "5m" },
});

export function openHost(host: string, scope: HostScope) {
  drawer.host = host;
  drawer.scope = scope;
}

export function closeHost() {
  drawer.host = null;
}

/** A view's span changed: the open drawer follows it. */
export function followScope(scope: HostScope) {
  if (drawer.host !== null) {
    drawer.scope = scope;
  }
}

/** Where the drawer's actions send a view, taken by that view when it shows. */
export const focus = $state<{
  /** A country code, `__local__` or `__unlocated__`. */
  map: { place: string; range: Range } | null;
  /** A Services target (service name, else the host). */
  flow: { target: string; range: Range } | null;
  /** History's host filter; null shows every host. */
  historyHost: string | null;
}>({ map: null, flow: null, historyHost: null });
