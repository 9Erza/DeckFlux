// Ready-made sets of buttons offered on the first start, as data.
import { PRESETS, presetAction } from "./presets.js";

const action = (id, params = {}) => ({ id, version: 1, params });
const preset = (set, name) => {
  const found = PRESETS[set].find(([id]) => id === name);
  return { title: `preset.${name}`, icon: `lucide:${found[1]}`, action: presetAction(found, false) };
};
const obs = (command, title, icon) => ({
  title,
  icon: `lucide:${icon}`,
  action: action("obs", { command, name: "" }),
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
      obs("scene", "command.obs.scene", "layers"),
    ],
  },
};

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
      put(control, { label: title(button.title), icon: button.icon, action: copy });
    }
    for (const [kind, turn] of Object.entries(knob ?? {}))
      if (!controls[`${kind}:0`]) put(`${kind}:0`, { action: structuredClone(turn) });
  }
  return added;
}
