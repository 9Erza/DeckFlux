// The built-in actions; ids and parameters mirror crates/core/src/action.rs.
export const ACTIONS = {
  hotkey: { title: "Hotkey", params: () => ({ keys: [] }) },
  text: { title: "Type text", params: () => ({ text: "" }) },
  run: { title: "Run program", params: () => ({ program: "", args: [] }) },
  open: { title: "Open URL or file", params: () => ({ target: "" }) },
  media: { title: "Media", params: () => ({ command: "play_pause" }) },
  switch_profile: { title: "Switch profile", params: () => ({ profile: "" }) },
  open_folder: { title: "Open folder", params: () => ({ folder: "" }) },
  back: { title: "Back", params: () => undefined },
  sequence: { title: "Sequence", params: () => ({ steps: [], delay_ms: 100 }) },
};

export const MEDIA = {
  play_pause: "Play / pause",
  next: "Next track",
  previous: "Previous track",
  volume_up: "Volume up",
  volume_down: "Volume down",
  mute: "Mute",
};

export function newAction(id) {
  return { id, version: 1, params: ACTIONS[id].params() };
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
