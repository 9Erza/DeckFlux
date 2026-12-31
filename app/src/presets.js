// Ready-made buttons, as data: [title, icon, action id, params].
const keys = (shortcut) => ["hotkey", { keys: shortcut.split("+") }];

export const PRESETS = {
  Editing: [
    ["Copy", "copy", ...keys("ctrl+c")],
    ["Paste", "clipboard", ...keys("ctrl+v")],
    ["Cut", "trash", ...keys("ctrl+x")],
    ["Undo", "undo", ...keys("ctrl+z")],
    ["Redo", "undo", ...keys("ctrl+y")],
    ["Save", "check", ...keys("ctrl+s")],
    ["Select all", "check", ...keys("ctrl+a")],
    ["Find", "search", ...keys("ctrl+f")],
  ],
  Browser: [
    ["New tab", "globe", ...keys("ctrl+t")],
    ["Close tab", "ban", ...keys("ctrl+w")],
    ["Reopen tab", "undo", ...keys("ctrl+shift+t")],
    ["Refresh", "globe", ...keys("f5")],
    ["Page back", "skip-back", ...keys("alt+left")],
    ["Page forward", "skip-forward", ...keys("alt+right")],
    ["Full screen", "monitor", ...keys("f11")],
  ],
  Windows: [
    ["Screenshot", "camera", "system", { command: "screenshot" }],
    ["Lock screen", "lock", "system", { command: "lock" }],
    ["Show desktop", "monitor", "system", { command: "show_desktop" }],
    ["Task manager", "list-ordered", "system", { command: "task_manager" }],
    ["Calculator", "calculator", "system", { command: "calculator" }],
    ["File manager", "folder", "system", { command: "file_manager" }],
    ["Switch window", "app-window", ...keys("alt+tab")],
    ["Clipboard history", "clipboard", ...keys("meta+v")],
  ],
  // These only work while the program's window is in front.
  "Calls (window in front)": [
    ["Teams mute", "mic-off", ...keys("ctrl+shift+m")],
    ["Zoom mute", "mic-off", ...keys("alt+a")],
    ["Zoom camera", "video", ...keys("alt+v")],
    ["Discord mute", "mic-off", ...keys("ctrl+shift+m")],
    ["Discord deafen", "headphones", ...keys("ctrl+shift+d")],
  ],
  Sound: [
    ["Microphone", "mic-off", "microphone", { command: "toggle" }],
    ["Mute sound", "mute", "media", { command: "mute" }],
    ["Play / pause", "play", "media", { command: "play_pause" }],
  ],
};

export function presetAction([, , id, params], mac = navigator.userAgent.includes("Mac")) {
  const copy = structuredClone(params);
  if (mac && copy.keys) copy.keys = copy.keys.map((k) => (k === "ctrl" ? "meta" : k));
  return { id, version: 1, params: copy };
}
