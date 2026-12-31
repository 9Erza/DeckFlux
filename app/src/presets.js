// Ready-made buttons, as data: [id, icon, action id, params].
// Titles are `preset.<id>` and set names `presetSet.<set>` in the locale files.
const keys = (shortcut) => ["hotkey", { keys: shortcut.split("+") }];

export const PRESETS = {
  editing: [
    ["copy", "copy", ...keys("ctrl+c")],
    ["paste", "clipboard", ...keys("ctrl+v")],
    ["cut", "trash", ...keys("ctrl+x")],
    ["undo", "undo", ...keys("ctrl+z")],
    ["redo", "undo", ...keys("ctrl+y")],
    ["save", "check", ...keys("ctrl+s")],
    ["selectAll", "check", ...keys("ctrl+a")],
    ["find", "search", ...keys("ctrl+f")],
  ],
  browser: [
    ["newTab", "globe", ...keys("ctrl+t")],
    ["closeTab", "ban", ...keys("ctrl+w")],
    ["reopenTab", "undo", ...keys("ctrl+shift+t")],
    ["refresh", "globe", ...keys("f5")],
    ["pageBack", "skip-back", ...keys("alt+left")],
    ["pageForward", "skip-forward", ...keys("alt+right")],
    ["fullScreen", "monitor", ...keys("f11")],
  ],
  windows: [
    ["screenshot", "camera", "system", { command: "screenshot" }],
    ["lock", "lock", "system", { command: "lock" }],
    ["showDesktop", "monitor", "system", { command: "show_desktop" }],
    ["taskManager", "list-ordered", "system", { command: "task_manager" }],
    ["calculator", "calculator", "system", { command: "calculator" }],
    ["fileManager", "folder", "system", { command: "file_manager" }],
    ["switchWindow", "app-window", ...keys("alt+tab")],
    ["clipboardHistory", "clipboard", ...keys("meta+v")],
  ],
  // These only work while the program's window is in front.
  calls: [
    ["teamsMute", "mic-off", ...keys("ctrl+shift+m")],
    ["zoomMute", "mic-off", ...keys("alt+a")],
    ["zoomCamera", "video", ...keys("alt+v")],
    ["discordMute", "mic-off", ...keys("ctrl+shift+m")],
    ["discordDeafen", "headphones", ...keys("ctrl+shift+d")],
  ],
  sound: [
    ["microphone", "mic-off", "microphone", { command: "toggle" }],
    ["muteSound", "mute", "media", { command: "mute" }],
    ["playPause", "play", "media", { command: "play_pause" }],
  ],
};

export function presetAction([, , id, params], mac = navigator.userAgent.includes("Mac")) {
  const copy = structuredClone(params);
  if (mac && copy.keys) copy.keys = copy.keys.map((k) => (k === "ctrl" ? "meta" : k));
  return { id, version: 1, params: copy };
}
