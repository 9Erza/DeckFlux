// The built-in actions; ids and parameters mirror crates/core/src/action.rs.
export const ACTIONS = {
  hotkey: { title: "Hotkey", icon: "keyboard", params: () => ({ keys: [] }) },
  text: { title: "Type text", icon: "type", params: () => ({ text: "" }) },
  media: { title: "Media", icon: "play", params: () => ({ command: "play_pause" }) },
  system: { title: "System", icon: "monitor", params: () => ({ command: "screenshot" }) },
  mouse: { title: "Mouse", icon: "mouse", params: () => ({ command: "scroll_down" }) },
  brightness: { title: "Deck light", icon: "sun", params: () => ({ step: 10 }) },
  microphone: { title: "Microphone", icon: "mic", params: () => ({ command: "toggle" }) },
  app_volume: { title: "App volume", icon: "volume-up", params: () => ({ program: "", command: "up" }) },
  audio_output: { title: "Switch speakers", icon: "headphones", params: () => ({ devices: [] }) },
  close_program: { title: "Close program", icon: "power", params: () => ({ program: "" }) },
  webhook: { title: "Webhook", icon: "webhook", params: () => ({ url: "", body: "" }) },
  toggle: {
    title: "A / B toggle",
    icon: "repeat",
    params: () => ({ first: newAction("media"), second: newAction("media") }),
  },
  run: { title: "Program", icon: "app-window", params: () => ({ program: "", args: [] }) },
  open: { title: "Website or file", icon: "globe", params: () => ({ target: "" }) },
  open_folder: { title: "Folder", icon: "folder", params: () => ({ folder: "" }) },
  back: { title: "Back", icon: "undo", params: () => undefined },
  switch_profile: { title: "Profile", icon: "layers", params: () => ({ profile: "" }) },
  sequence: { title: "Sequence", icon: "list-ordered", params: () => ({ steps: [], delay_ms: 100 }) },
  // Only offered inside a sequence.
  wait: { title: "Wait", icon: "moon", params: () => ({ ms: 500 }), stepOnly: true },
};

export const MEDIA = {
  play_pause: { title: "Play / pause", icon: "play" },
  previous: { title: "Previous track", icon: "skip-back" },
  next: { title: "Next track", icon: "skip-forward" },
  volume_down: { title: "Volume down", icon: "volume-down" },
  volume_up: { title: "Volume up", icon: "volume-up" },
  mute: { title: "Mute", icon: "mute" },
};

/** The `command` choices of the actions that have one. */
export const COMMANDS = {
  microphone: {
    toggle: { title: "Mute / unmute", icon: "mic-off" },
    mute: { title: "Mute", icon: "mic-off" },
    unmute: { title: "Unmute", icon: "mic" },
  },
  app_volume: {
    up: { title: "Louder", icon: "volume-up" },
    down: { title: "Quieter", icon: "volume-down" },
    mute: { title: "Mute / unmute", icon: "mute" },
  },
  mouse: {
    left_click: { title: "Left click", icon: "mouse" },
    right_click: { title: "Right click", icon: "mouse" },
    middle_click: { title: "Middle click", icon: "mouse" },
    double_click: { title: "Double click", icon: "mouse" },
    scroll_up: { title: "Scroll up", icon: "mouse" },
    scroll_down: { title: "Scroll down", icon: "mouse" },
    scroll_left: { title: "Scroll left", icon: "mouse" },
    scroll_right: { title: "Scroll right", icon: "mouse" },
  },
  system: {
    screenshot: { title: "Screenshot", icon: "camera" },
    lock: { title: "Lock screen", icon: "lock" },
    show_desktop: { title: "Show desktop", icon: "monitor" },
    task_manager: { title: "Task manager", icon: "list-ordered" },
    calculator: { title: "Calculator", icon: "calculator" },
    file_manager: { title: "File manager", icon: "folder" },
  },
};

export function newAction(id) {
  return { id, version: 1, params: ACTIONS[id].params() };
}

/** The icon a key gets when the user has not chosen one. */
export function defaultIcon(action) {
  if (!action) return undefined;
  const commands = action.id === "media" ? MEDIA : COMMANDS[action.id];
  const name = commands?.[action.params?.command]?.icon ?? ACTIONS[action.id]?.icon;
  return name && `lucide:${name}`;
}

/** A few words saying what the action does, or "" without an action. */
export function summary(action, profiles = {}) {
  if (!action) return "";
  const p = action.params ?? {};
  const fallback = ACTIONS[action.id]?.title ?? action.id;
  switch (action.id) {
    case "hotkey":
      return p.keys?.join(" + ") || fallback;
    case "text":
      return p.text || fallback;
    case "media":
      return MEDIA[p.command]?.title ?? fallback;
    case "microphone":
      return `Mic: ${COMMANDS.microphone[p.command]?.title ?? ""}`;
    case "app_volume":
      return `${p.program?.replace(/\.exe$/i, "") || fallback}: ${COMMANDS.app_volume[p.command]?.title}`;
    case "audio_output":
      return p.devices?.join(" / ") || fallback;
    case "close_program":
      return p.program ? `Close ${p.program.replace(/\.exe$/i, "")}` : fallback;
    case "mouse":
    case "system":
      return COMMANDS[action.id][p.command]?.title ?? fallback;
    case "brightness":
      return p.step < 0 ? "Dimmer" : "Brighter";
    case "run":
      return p.program?.split(/[\\/]/).pop() || fallback;
    case "open":
      return p.target?.replace(/^https?:\/\/(www\.)?/, "").split("/")[0] || fallback;
    case "open_folder":
      return p.folder || fallback;
    case "switch_profile":
      return profiles[p.profile]?.name ?? fallback;
    case "wait":
      return `Wait ${p.ms} ms`;
    case "sequence":
      return `${p.steps?.length ?? 0} steps`;
    default:
      return fallback;
  }
}

/** A readable name for a control id such as `knob-left:0`. */
export function controlName(control) {
  if (control === "swipe-left") return "Swipe left";
  if (control === "swipe-right") return "Swipe right";
  const [kind, index] = control.split(":");
  const n = Number(index) + 1;
  return {
    key: `Key ${n}`,
    "strip-tap": `Touch strip ${n}`,
    "knob-left": `Knob ${n}, turn left`,
    "knob-press": `Knob ${n}, press`,
    "knob-right": `Knob ${n}, turn right`,
  }[kind];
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
