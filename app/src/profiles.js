// Bringing profiles in from a file another person may have made.

/** Actions that only move around the deck or show something. */
const HARMLESS = new Set([
  "back", "open_folder", "switch_profile", "page", "brightness", "wait",
  "clock", "timer", "monitor", "counter", "now_playing",
]);

/** Every action in a binding's action, sequences and toggles opened up. */
function* steps(action) {
  if (!action) return;
  const p = action.params ?? {};
  if (action.id === "sequence") for (const step of p.steps ?? []) yield* steps(step);
  else if (action.id === "toggle") yield* [...steps(p.first), ...steps(p.second)];
  else yield action;
}

/** What importing would let the deck do, one line for each different thing. */
export function effects(profiles) {
  const found = new Set();
  for (const profile of Object.values(profiles))
    for (const controls of Object.values(profile.folders))
      for (const binding of Object.values(controls))
        for (const root of [binding.action, binding.long_action, binding.double_action])
          for (const { id, params } of steps(root))
            if (!HARMLESS.has(id))
              found.add(`${id}: ${Object.values(params ?? {}).flatMap((v) => (v && typeof v === "object" ? Object.values(v) : v)).filter((v) => typeof v !== "boolean").join(" ")}`);
  return [...found].sort();
}

/**
 * Adds copies of `incoming` under new ids, with references between them kept.
 * They do not follow programs until the user says so.
 */
export function addProfiles(config, incoming, newId = () => crypto.randomUUID()) {
  const ids = Object.fromEntries(Object.keys(incoming).map((id) => [id, newId()]));
  const relink = (action) => {
    if (action?.id === "switch_profile" && action.params) action.params.profile = ids[action.params.profile] ?? "";
    if (action?.id === "sequence") action.params?.steps?.forEach(relink);
    if (action?.id === "toggle") [action.params?.first, action.params?.second].forEach(relink);
  };
  const names = new Set(Object.values(config.profiles).map((p) => p.name));
  for (const [id, source] of Object.entries(incoming)) {
    const profile = structuredClone(source);
    delete profile.apps;
    let name = profile.name;
    for (let i = 2; names.has(name); i++) name = `${profile.name} (${i})`;
    names.add((profile.name = name));
    for (const controls of Object.values(profile.folders))
      for (const binding of Object.values(controls)) {
        relink(binding.action);
        relink(binding.long_action);
        relink(binding.double_action);
      }
    config.profiles[ids[id]] = profile;
  }
  return Object.values(ids);
}
