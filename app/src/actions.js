// The built-in actions; ids and parameters mirror crates/core/src/action.rs.
import { t } from "./i18n.svelte.js";

export const ACTIONS = {
  hotkey: { icon: "keyboard", params: () => ({ keys: [] }) },
  text: { icon: "type", params: () => ({ text: "" }) },
  media: { icon: "play", params: () => ({ command: "play_pause" }) },
  system: { icon: "monitor", params: () => ({ command: "screenshot" }) },
  mouse: { icon: "mouse", params: () => ({ command: "scroll_down" }) },
  weather: { icon: "cloud-sun", params: () => ({ city: "" }) },
  now_playing: { icon: "music", params: () => ({ source: "", swipe_track: false }) },
  status: { icon: "activity", params: () => ({ url: "" }) },
  value: { icon: "braces", params: () => ({ url: "", path: "", unit: "", every: 60 }) },
  command: { icon: "terminal", params: () => ({ program: "", args: [], every: 10 }) },
  clock: { icon: "clock", params: () => ({ seconds: false, date: false }) },
  timer: { icon: "timer", params: () => ({ minutes: 5, rest: 0 }) },
  monitor: { icon: "cpu", params: () => ({ source: "cpu", gauge: "number" }) },
  counter: { icon: "plus", params: () => ({}) },
  page: { icon: "layers", params: () => ({ step: 1 }) },
  sound: { icon: "music", params: () => ({ path: "", device: "" }) },
  home_assistant: { icon: "house", params: () => ({ service: "light.toggle", entity: "" }) },
  plugin: { icon: "power", params: () => ({ plugin: "", action: "", values: {} }) },
  obs: { icon: "video", params: () => ({ command: "scene", name: "", speak: false }) },
  discord: { icon: "headphones", params: () => ({ command: "mute", speak: true, slot: 0 }) },
  brightness: { icon: "sun", params: () => ({ step: 10 }) },
  microphone: { icon: "mic", params: () => ({ command: "toggle" }) },
  app_volume: { icon: "volume-up", params: () => ({ program: "", command: "up" }) },
  audio_output: { icon: "headphones", params: () => ({ devices: [] }) },
  audio_input: { icon: "mic", params: () => ({ devices: [] }) },
  close_program: { icon: "power", params: () => ({ program: "" }) },
  webhook: { icon: "webhook", params: () => ({ url: "", body: "" }) },
  toggle: {
    icon: "repeat",
    params: () => ({ first: newAction("media"), second: newAction("media") }),
  },
  run: { icon: "app-window", params: () => ({ program: "", args: [], switch: true }) },
  open: { icon: "globe", params: () => ({ target: "" }) },
  open_folder: { icon: "folder", params: () => ({ folder: "" }) },
  back: { icon: "undo", params: () => undefined },
  switch_profile: { icon: "layers", params: () => ({ profile: "" }) },
  sequence: { icon: "list-ordered", params: () => ({ steps: [], delay_ms: 100 }) },
  dial: {
    icon: "circle-dot",
    params: () => ({ modes: [newDialMode("volume")], press: null }),
  },
  agent: { icon: "bot", params: () => ({ tool: "claude", mascot: "", view: "", pool: "", count: "", still: false }) },
  // Only offered inside a sequence.
  wait: { icon: "moon", params: () => ({ ms: 500 }), stepOnly: true },
};

/** The functions a dial mode can have, in the order the editor offers them. */
export const DIAL_GROUPS = {
  sound: ["volume", "app_volume", "active_volume", "mixer", "mic_gain"],
  media: ["seek", "track"],
  streaming: ["obs_volume", "obs_scene", "discord_mic", "discord_output", "discord_member_volume"],
  deck: ["timer", "brightness", "monitor_brightness", "zoom", "scroll", "history", "shortcuts"],
};

/** How much one turn moves when the mode leaves `step` empty. */
export const DIAL_STEPS = {
  volume: 2, app_volume: 5, active_volume: 5, mixer: 5, mic_gain: 5,
  seek: 5, obs_volume: 5, discord_mic: 5, discord_output: 5, discord_member_volume: 5,
  timer: 1, scroll: 3, history: 1, brightness: 5, monitor_brightness: 5, shortcuts: 1,
};

export function newDialMode(fn = "volume") {
  const mode = { function: fn, step: 0, accel: true };
  if (fn === "app_volume") mode.program = "";
  if (fn === "seek" || fn === "track") mode.source = "";
  if (fn === "obs_volume") mode.input = "";
  if (fn === "discord_member_volume") mode.slot = 0;
  if (fn === "shortcuts") { mode.left = ["ctrl", "z"]; mode.right = ["ctrl", "y"]; }
  return mode;
}

/** Splits a typed shortcut such as `ctrl+shift+z` into key names. */
export function parseShortcut(text) {
  return text.split("+").map((k) => k.trim().toLowerCase()).filter(Boolean);
}

export function shortcutText(keys) {
  return (keys ?? []).join("+");
}

export const MEDIA = {
  play_pause: { icon: "play" },
  previous: { icon: "skip-back" },
  next: { icon: "skip-forward" },
  volume_down: { icon: "volume-down" },
  volume_up: { icon: "volume-up" },
  mute: { icon: "mute" },
};

/** The `command` choices of the actions that have one. */
export const COMMANDS = {
  obs: {
    scene: { icon: "video" },
    record: { icon: "video" },
    stream: { icon: "video" },
    mute: { icon: "mic" },
    virtual_camera: { icon: "camera" },
    save_replay: { icon: "replay" },
    replay: { icon: "repeat" },
    level: { icon: "volume-up" },
    pause_recording: { icon: "video" },
    studio_transition: { icon: "repeat" },
    source: { icon: "layers" },
  },
  discord: {
    mute: { icon: "mic" },
    deafen: { icon: "headphones" },
    status: { icon: "activity" },
    member: { icon: "users" },
  },
  microphone: {
    toggle: { icon: "mic" },
    mute: { icon: "mic-off" },
    unmute: { icon: "mic" },
  },
  app_volume: {
    up: { icon: "volume-up" },
    down: { icon: "volume-down" },
    mute: { icon: "mute" },
  },
  mouse: {
    left_click: { icon: "mouse" },
    right_click: { icon: "mouse" },
    middle_click: { icon: "mouse" },
    double_click: { icon: "mouse" },
    scroll_up: { icon: "mouse" },
    scroll_down: { icon: "mouse" },
    scroll_left: { icon: "mouse" },
    scroll_right: { icon: "mouse" },
  },
  system: {
    screenshot: { icon: "camera" },
    lock: { icon: "lock" },
    show_desktop: { icon: "monitor" },
    task_manager: { icon: "list-ordered" },
    calculator: { icon: "calculator" },
    file_manager: { icon: "folder" },
    sleep: { icon: "moon" },
  },
};

export function newAction(id) {
  return { id, version: 1, params: ACTIONS[id].params() };
}

/** The type of a drag that carries an action from the list to a control. */
export const ASSIGN = "application/x-deckflux";

/** Stands for whichever program is in front; mirrors crates/core. */
export const ACTIVE_PROGRAM = "@active";
export const PLAYING_PROGRAM = "@playing";

/** "spotify.exe" as people know it: "Spotify". */
export const programTitle = (program) =>
  program.replace(/\.exe$/i, "").replace(/^./, (c) => c.toUpperCase());

/** A live tile shows a changing value, which the deck writes over the image. */
export const isTile = (action) => TILES.includes(action?.id);

/** What a screen that cannot be pressed can show. */
export const SIDE_ACTIONS = [
  "clock", "monitor", "weather", "now_playing", "status", "value", "command", "agent", "discord", "obs",
];

export const TILES = [
  "clock", "timer", "monitor", "counter", "weather", "now_playing", "status", "value", "command",
  "agent",
];

export const STATS = [
  "cpu", "ram", "ram_used", "gpu", "gpu_temp", "gpu_power", "gpu_fan", "vram", "cpu_temp",
  "disk", "disk_free", "download", "upload", "battery", "uptime",
];

/** An example of that value, for the editor. */
export function sample(action) {
  if (action.id === "clock" && action.params.date) return "31.12";
  if (action.id === "clock") return action.params.seconds ? "12:34:56" : "12:34";
  if (action.id === "timer") return `${action.params.minutes}:${String(action.params.seconds ?? 0).padStart(2, "0")}`;
  if (action.id === "counter") return "0";
  if (action.id === "weather") return "21°C";
  if (action.id === "now_playing") return "♪";
  if (action.id === "agent") return "…";
  if (action.id === "status") return "24 ms";
  if (action.id === "value" || action.id === "command") return "…";
  const unit = { gpu_temp: "54°C", cpu_temp: "48°C", ram_used: "11.2 GB", vram: "3.1 GB",
    disk_free: "212 GB", download: "2.4 MB/s", upload: "310 kB/s", gpu_fan: "900 rpm",
    uptime: "3d 4h" };
  return unit[action.params?.source] ?? "42%";
}

/**
 * How a screen looks by default while the action is on, or undefined for an
 * action that has no such state. Mirrors `is_on` in crates/platform.
 */
export function onLook(action) {
  const { command } = action?.params ?? {};
  if (action?.id === "toggle") return { color: "#15803d" };
  // A countdown that is over.
  if (action?.id === "timer" && action.params?.minutes > 0) return { color: "#b91c1c" };
  if (action?.id === "microphone") return { color: "#b91c1c", icon: "lucide:mic-off" };
  if (action?.id === "obs") {
    if (command === "mute") return { color: "#b91c1c", icon: "lucide:mic-off" };
    if (["record", "stream", "replay"].includes(command)) return { color: "#b91c1c" };
    if (["virtual_camera", "studio_transition", "scene", "source"].includes(command)) {
      return { color: "#15803d" };
    }
    if (command === "pause_recording") return { color: "#a16207" };
    return undefined;
  }
  if (action?.id === "discord") {
    if (command === "mute" || command === "member") return { color: "#b91c1c", icon: "lucide:mic-off" };
    if (command === "deafen") return { color: "#b91c1c" };
    if (command === "status") return { color: "#15803d" };
    return undefined;
  }
  const mute = (action?.id === "media" || action?.id === "app_volume") && command?.includes("mute");
  return mute ? { color: "#b91c1c" } : undefined;
}

/** The icon a key gets when the user has not chosen one. */
export function defaultIcon(action) {
  if (!action) return undefined;
  const commands = action.id === "media" ? MEDIA : COMMANDS[action.id];
  const name = commands?.[action.params?.command]?.icon ?? ACTIONS[action.id]?.icon;
  return name && `lucide:${name}`;
}

const known = (table, key) => table && key in table;

/** The name of an action or of one of its commands, in the current language. */
export function actionTitle(id) {
  return known(ACTIONS, id) ? t(`action.${id}`) : id;
}

export function commandTitle(action, command) {
  return t(`command.${action}.${command}`);
}

/** A few words saying what the action does, or "" without an action. */
export function summary(action, profiles = {}) {
  if (!action) return "";
  const p = action.params ?? {};
  const fallback = actionTitle(action.id);
  const program = p.program?.replace(/\.exe$/i, "");
  switch (action.id) {
    case "hotkey":
      return p.keys?.join(" + ") || fallback;
    case "text":
      return p.text || fallback;
    case "media":
      return commandTitle("media", p.command);
    case "mouse":
    case "system":
      return commandTitle(action.id, p.command);
    case "sound":
      return p.path ? p.path.split(/[\\/]/).pop() : t("summary.stopSounds");
    case "home_assistant":
      return p.entity || p.service || fallback;
    case "plugin":
      return p.action || fallback;
    case "obs":
      return p.name ? `OBS: ${p.name}` : `OBS: ${commandTitle("obs", p.command)}`;
    case "discord":
      return `Discord: ${commandTitle("discord", p.command)}`;
    case "microphone":
      return t("summary.mic", { command: commandTitle("microphone", p.command) });
    case "app_volume":
      return `${p.program === ACTIVE_PROGRAM ? t("summary.active") : p.program === PLAYING_PROGRAM ? t("summary.playing") : program || fallback}: ${commandTitle("app_volume", p.command)}`;
    case "audio_output":
    case "audio_input":
      return p.devices?.join(" / ") || fallback;
    case "close_program":
      return program ? t("summary.close", { program }) : fallback;
    case "timer":
      return p.minutes ? t("summary.minutes", { n: p.minutes }) : t("summary.stopwatch");
    case "monitor":
      return commandTitle("monitor", p.source);
    case "weather":
      return p.city || fallback;
    case "status":
    case "value":
      return p.url?.replace(/^https?:\/\/(www\.)?/, "").split("/")[0] || fallback;
    case "command":
      return p.program?.split(/[\\/]/).pop() || fallback;
    case "page":
      return t(p.step < 0 ? "fields.previousPage" : "fields.nextPage");
    case "brightness":
      return t(p.step < 0 ? "fields.dimmer" : "fields.brighter");
    case "run":
      return p.program?.split(/[\\/]/).pop() || fallback;
    case "open":
      return p.target?.replace(/^https?:\/\/(www\.)?/, "").split("/")[0] || fallback;
    case "open_folder":
      return p.folder || fallback;
    case "switch_profile":
      return profiles[p.profile]?.name ?? fallback;
    case "wait":
      return t("summary.wait", { ms: p.ms });
    case "sequence":
      return t("summary.steps", { n: p.steps?.length ?? 0 });
    case "dial":
      return (p.modes ?? []).map((m) => t(`dial.${m.function}`)).join(" → ") || fallback;
    case "agent": {
      const key = `agent.tool.${p.tool}`;
      const name = t(key);
      return name === key ? fallback : name;
    }
    default:
      return fallback;
  }
}

/** A readable name for a control id such as `knob-left:0`. */
export function controlName(control) {
  const [kind, index] = control.split(":");
  return t(`control.${kind}`, { n: Number(index) + 1 });
}

const NAMED = {
  " ": "space", Enter: "enter", Escape: "esc", Tab: "tab", Backspace: "backspace",
  Delete: "delete", Home: "home", End: "end", PageUp: "pageup", PageDown: "pagedown",
  ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
};

/** Turns a keydown event into key names, or null while only modifiers are held. */
export function hotkeyFrom(event) {
  // event.code keeps letters and digits independent of Shift and the layout's symbols.
  const plain = /^(?:Key([A-Z])|Digit(\d))$/.exec(event.code);
  const key =
    NAMED[event.key] ??
    (/^F([1-9]|1[0-2])$/.test(event.key) ? event.key.toLowerCase() : null) ??
    (plain ? (plain[1] ?? plain[2]).toLowerCase() : null) ??
    (event.key.length === 1 ? event.key.toLowerCase() : null);
  if (!key) return null;
  const modifiers = [
    event.ctrlKey && "ctrl",
    event.altKey && "alt",
    event.shiftKey && "shift",
    event.metaKey && "meta",
  ].filter(Boolean);
  return [...modifiers, key];
}
