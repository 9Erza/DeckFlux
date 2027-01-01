// Whole pages of ready-made keys, as data. Titles are `page.<id>` in the locales.
import { PRESETS, presetAction } from "./presets.js";
import { STARTERS } from "./starters.js";

const action = (id, params) => ({ id, version: 1, ...(params && { params }) });
const stat = (source, gauge = "number", warn, alarm) => ({
  action: action("monitor", { source, gauge, ...(warn && { warn }), ...(alarm && { alarm }) }),
});
const set = (name) => PRESETS[name].map((preset) => ({
  title: `preset.${preset[0]}`,
  icon: `lucide:${preset[1]}`,
  action: presetAction(preset, false),
}));
const media = (command, icon) => ({
  title: `command.media.${command}`,
  icon: `lucide:${icon}`,
  action: action("media", { command }),
});

/** Keys in the order they matter; a smaller deck gets the first ones. */
export const PAGES = {
  monitor: [
    stat("cpu", "graph", 80, 95),
    stat("ram", "ring", 80, 92),
    stat("gpu", "graph"),
    stat("gpu_temp", "ring", 75, 85),
    stat("vram"),
    stat("download", "graph"),
    stat("upload", "graph"),
    stat("disk", "ring", 80, 92),
    { action: action("clock", { seconds: false, date: false }) },
    stat("uptime"),
    stat("cpu_temp", "ring", 75, 88),
    stat("gpu_fan"),
    stat("gpu_power", "bar"),
    stat("ram_used"),
    stat("disk_free"),
  ],
  media: [
    { action: action("now_playing") },
    media("previous", "skip-back"),
    media("play_pause", "play"),
    media("next", "skip-forward"),
    media("volume_down", "volume-down"),
    media("volume_up", "volume-up"),
    media("mute", "mute"),
    { title: "preset.microphone", icon: "lucide:mic-off", action: action("microphone", { command: "toggle" }) },
  ],
  editing: set("editing"),
  browser: set("browser"),
  windows: set("windows"),
  ai: STARTERS.ai.keys,
  discord: STARTERS.discord.keys,
  streaming: STARTERS.streaming.keys,
};

/**
 * The controls of a new page: a key that leads home first, then the page's own,
 * as many as fit. `title` turns a locale key into text.
 */
export function pageControls(id, keys, title, mac = false) {
  const controls = {};
  const home = { title: "action.back", icon: "lucide:undo", action: action("back") };
  [home, ...PAGES[id]].slice(0, keys).forEach((entry, i) => {
    const binding = structuredClone(entry);
    if (binding.title) binding.label = title(binding.title);
    delete binding.title;
    const combo = binding.action.params?.keys;
    if (mac && combo) binding.action.params.keys = combo.map((k) => (k === "ctrl" ? "meta" : k));
    controls[`key:${i}`] = binding;
  });
  return controls;
}
