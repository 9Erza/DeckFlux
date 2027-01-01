// Bringing profiles in from a file another person may have made.

/** Actions that only move around the deck or show something. */
const HARMLESS = new Set([
  "back", "open_folder", "switch_profile", "page", "brightness", "wait",
  "clock", "monitor", "counter", "now_playing",
]);

const DIAL_HARMLESS = new Set(["brightness", "timer"]);

function flatValues(value) {
  if (value === null || value === undefined || typeof value === "boolean") return [];
  if (Array.isArray(value)) return value.flatMap(flatValues);
  if (typeof value === "object") return Object.values(value).flatMap(flatValues);
  return [String(value)];
}

/** Every action in a binding's action, sequences, toggles and dial presses opened up. */
function* steps(action) {
  if (!action || typeof action !== "object") return;
  const p = action.params && typeof action.params === "object" ? action.params : {};
  if (action.id === "sequence" && Array.isArray(p.steps)) {
    for (const step of p.steps) yield* steps(step);
  } else if (action.id === "toggle") yield* [...steps(p.first), ...steps(p.second)];
  else if (action.id === "dial") {
    const modes = (Array.isArray(p.modes) ? p.modes : []).filter(
      (m) => m && typeof m === "object" && !DIAL_HARMLESS.has(m.function),
    );
    if (modes.length) yield { id: "dial", params: { modes } };
    if (p.press) yield* steps(p.press);
  } else yield action;
}

function isHarmless(id, params) {
  if (HARMLESS.has(id)) return true;
  if (id === "timer") return !params?.sound;
  return false;
}

/** What importing would let the deck do, one line for each different thing. */
export function effects(profiles) {
  const found = new Set();
  for (const profile of Object.values(profiles ?? {}))
    for (const controls of Object.values(profile?.folders ?? {}))
      for (const binding of Object.values(controls ?? {}))
        for (const root of [binding?.action, binding?.long_action, binding?.double_action])
          for (const { id, params } of steps(root))
            if (!isHarmless(id, params))
              found.add(`${id}: ${flatValues(params ?? {}).join(" ")}`);
  return [...found].sort();
}

/** Walks every nested action (`sequence`, `toggle`, `dial.press`) and transforms it. */
export function mapAction(action, fn) {
  if (!action || typeof action !== "object") return action;
  const p = action.params && typeof action.params === "object" ? action.params : null;
  if (action.id === "sequence" && Array.isArray(p?.steps)) {
    p.steps = p.steps.map((s) => mapAction(s, fn)).filter(Boolean);
  } else if (action.id === "toggle" && p) {
    // Both branches are required. A deleted destination must not disable the other one.
    for (const side of ["first", "second"])
      if (p[side]) p[side] = mapAction(p[side], fn) ?? { id: "sequence", version: 1, params: { steps: [] } };
  } else if (action.id === "dial" && p?.press) {
    p.press = mapAction(p.press, fn) ?? null;
  }
  return fn(action);
}

/** Updates or removes every `open_folder` reference to `from` inside `profile`. */
export function updateFolderRefs(profile, from, to) {
  const visit = (action) =>
    mapAction(action, (a) => {
      if (a.id !== "open_folder" || a.params?.folder !== from) return a;
      if (to === null) return undefined;
      a.params.folder = to;
      return a;
    });
  for (const bindings of Object.values(profile?.folders ?? {})) {
    for (const [control, b] of Object.entries(bindings)) {
      for (const slot of ["action", "long_action", "double_action"]) {
        if (!b[slot]) continue;
        const next = visit(b[slot]);
        if (next) b[slot] = next;
        else delete b[slot];
      }
      const used = ["label", "icon", "color", "style", "action", "long_action", "double_action"]
        .some((k) => b[k]);
      if (!used) delete bindings[control];
    }
  }
}

/**
 * Adds copies of `incoming` under new ids, with references between them kept.
 * They do not follow programs until the user says so.
 */
export function addProfiles(config, incoming, newId = () => crypto.randomUUID()) {
  if (!incoming || typeof incoming !== "object") return [];
  const ids = Object.fromEntries(
    Object.keys(incoming)
      .filter((id) => incoming[id] && typeof incoming[id] === "object" && !Array.isArray(incoming[id]))
      .map((id) => [id, newId()]),
  );
  const relink = (action) =>
    mapAction(action, (a) => {
      if (a.id === "switch_profile" && a.params) a.params.profile = Object.hasOwn(ids, a.params.profile) ? ids[a.params.profile] : "";
      return a;
    });
  const names = new Set(Object.values(config.profiles).map((p) => p.name));
  const added = [];
  for (const [id, source] of Object.entries(incoming)) {
    if (!Object.hasOwn(ids, id)) continue;
    const key = ids[id];
    const profile = structuredClone(source);
    delete profile.apps;
    if (!profile.folders || typeof profile.folders !== "object" || Array.isArray(profile.folders)) {
      profile.folders = { root: {} };
    }
    for (const folder of Object.keys(profile.folders)) {
      const controls = profile.folders[folder];
      if (!controls || typeof controls !== "object" || Array.isArray(controls)) {
        profile.folders[folder] = {};
      }
    }
    profile.folders.root ??= {};
    const base = typeof profile.name === "string" && profile.name.trim() ? profile.name : id;
    let name = base;
    for (let i = 2; names.has(name); i++) name = `${base} (${i})`;
    names.add((profile.name = name));
    for (const controls of Object.values(profile.folders))
      for (const binding of Object.values(controls)) {
        if (!binding || typeof binding !== "object") continue;
        if (binding.action) relink(binding.action);
        if (binding.long_action) relink(binding.long_action);
        if (binding.double_action) relink(binding.double_action);
      }
    config.profiles[key] = profile;
    added.push(key);
  }
  return added;
}
