import { getSettings, onSettings, setSettings, type Settings, type Theme } from "$lib/api";

/** The theme drawn for a setting, given whether Windows is in light mode. */
export const resolveTheme = (theme: Theme, systemLight: boolean): "dark" | "light" =>
  theme === "system" ? (systemLight ? "light" : "dark") : theme;

/** The settings as last saved; read anywhere, change through `change`. */
export const settings = $state<Settings>({
  theme: "system",
  graph: "apps",
  scale: "linear",
  layers: "stacked",
  smoothing: 3,
  palette: "postal",
  home: null,
  skippedUpdate: null,
});

const lightQuery = () => window.matchMedia("(prefers-color-scheme: light)");

function apply() {
  const root = document.documentElement;
  root.dataset.theme = resolveTheme(settings.theme, lightQuery().matches);
  root.dataset.palette = settings.palette;
}

function take(s: Settings) {
  Object.assign(settings, s);
  apply();
}

/** Loads the settings and keeps the page's theme and palette in step; returns a stop. */
export function followSettings(): () => void {
  apply();
  getSettings().then(take, (e) => console.error("settings:", e));
  const query = lightQuery();
  query.addEventListener("change", apply);
  const stop = onSettings(take);
  return () => {
    query.removeEventListener("change", apply);
    void stop.then((s) => s());
  };
}

/** Applies at once, then saves; a failed save is logged and the saved settings come back. */
export function change(patch: Partial<Settings>) {
  const before = { ...settings };
  take({ ...settings, ...patch });
  setSettings({ ...settings }).catch((e) => {
    console.error("saving settings:", e);
    take(before);
  });
}
