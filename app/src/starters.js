// Ready-made sets of buttons offered on the first start, as data.
import { PRESETS, presetAction } from "./presets.js";

const action = (id, params = {}) => ({ id, version: 1, params });
const preset = (set, name) => {
  const found = PRESETS[set].find(([id]) => id === name);
  return { title: `preset.${name}`, icon: `lucide:${found[1]}`, action: presetAction(found, false) };
};
// Only commands that work without naming a scene or an input first.
const obs = (command, title, icon) => ({
  ...(title && { title, icon: `lucide:${icon}` }),
  action: action("obs", { command, name: "" }),
});

// A Discord tile draws itself, so it takes no label or icon either.
const discord = (command) => ({ action: action("discord", { command, speak: true, slot: 0 }) });
// An AI tile draws its own mascot and name, so it takes no label or icon.
export const agentKey = (tool) => ({ action: action("agent", { tool }) });
/** The key a new profile starts with; the user may remove it. */
export const supportKey = () => ({
  icon: "lucide:cup",
  color: "#ffdd00",
  action: action("open", { target: "https://buymeacoffee.com/9erza" }),
});

/** Each set has keys, placed on the free ones, and may claim the first knob. */
export const STARTERS = {
  media: {
    keys: [
      preset("sound", "playPause"),
      { title: "command.media.previous", icon: "lucide:skip-back", action: action("media", { command: "previous" }) },
      { title: "command.media.next", icon: "lucide:skip-forward", action: action("media", { command: "next" }) },
    ],
    knob: {
      "knob-left": action("media", { command: "volume_down" }),
      "knob-press": action("media", { command: "mute" }),
      "knob-right": action("media", { command: "volume_up" }),
    },
  },
  work: {
    keys: [
      preset("editing", "copy"),
      preset("editing", "paste"),
      preset("windows", "screenshot"),
      preset("windows", "lock"),
    ],
  },
  calls: { keys: [preset("sound", "microphone"), preset("calls", "discordMute")] },
  streaming: {
    keys: [
      obs("record", "command.obs.record", "video"),
      obs("stream", "command.obs.stream", "video"),
      obs("replay", "preset.replayBuffer", "repeat"),
      // Draws its tape and its name by itself.
      obs("save_replay"),
    ],
  },
  ai: { keys: ["claude", "codex", "antigravity", "opencode"].map(agentKey) },
  discord: { keys: [discord("mute"), discord("deafen"), discord("status"), discord("member")] },
};

const tile = (id, params) => ({ action: action(id, params) });
const stat = (source) => tile("monitor", { source, gauge: "ring", warn: 80, alarm: 95 });
// The bar would cover the tile above the knob, so it shows only while the volume moves.
const barOnChange = { level: "change" };
const playing = (command) => ({ ...tile("app_volume", { program: "@playing", command, step: 1 }), style: barOnChange });
const media = (command) => tile("media", { command });

/**
 * What the screens beside the keys and the knobs start with. Both kinds of deck are filled at
 * once, as each ignores the other's controls, and one plugged in later is then ready.
 */
function hardware(chosen) {
  const has = (set) => chosen.includes(set);
  const set = {
    "strip-tap:0": tile("clock", { seconds: false, date: true }),
    "strip-tap:1": has("media") ? tile("now_playing", { source: "", swipe_track: false }) : stat("cpu"),
    "strip-tap:2": has("discord") ? discord("member") : stat("ram"),
    "strip-tap:3": has("ai") ? agentKey("claude") : stat("gpu"),
    "side:0": tile("clock", { seconds: false, date: true }),
    "side:1": stat("cpu"),
    "side:2": has("media") ? tile("now_playing", { source: "" }) : has("discord") ? discord("member") : stat("ram"),
    "knob-left:3": tile("brightness", { step: -10 }),
    "knob-right:3": tile("brightness", { step: 10 }),
  };
  if (has("media")) {
    Object.assign(set, {
      "knob-left:1": playing("down"),
      "knob-press:1": playing("mute"),
      "knob-right:1": playing("up"),
      "knob-left:2": media("previous"),
      "knob-press:2": media("play_pause"),
      "knob-right:2": media("next"),
    });
  }
  return set;
}

/**
 * Puts the chosen sets on free controls of `controls` without moving anything.
 * `title` turns a locale key into text. Returns the controls that were filled.
 */
export function applyStarters(controls, chosen, keys, title, mac = false) {
  const added = [];
  const put = (control, binding) => {
    controls[control] = binding;
    added.push(control);
  };
  const free = Array.from({ length: keys }, (_, i) => `key:${i}`).filter((k) => !controls[k]);
  for (const id of chosen) {
    const { keys: buttons, knob } = STARTERS[id];
    for (const button of buttons) {
      const control = free.shift();
      if (!control) break;
      const copy = structuredClone(button.action);
      if (mac && copy.params.keys)
        copy.params.keys = copy.params.keys.map((k) => (k === "ctrl" ? "meta" : k));
      const look = button.title ? { label: title(button.title), icon: button.icon } : {};
      put(control, { ...look, action: copy });
    }
    for (const [kind, turn] of Object.entries(knob ?? {}))
      if (!controls[`${kind}:0`]) put(`${kind}:0`, { action: structuredClone(turn), style: { ...barOnChange } });
  }
  if (chosen.length)
    for (const [control, binding] of Object.entries(hardware(chosen)))
      if (!controls[control]) put(control, structuredClone(binding));
  return added;
}
