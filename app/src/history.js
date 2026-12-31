// Undo for the editor: earlier versions of the profiles.

/** Changes closer together than this are one step, as a move saves twice. */
const ONE_STEP = 500;
const KEPT = 30;

export function createHistory(now = Date.now) {
  const past = [];
  let last = -Infinity;
  return {
    /** Call with the configuration before and after a change of the user's. */
    record(before, after) {
      if (JSON.stringify(before.profiles) === JSON.stringify(after.profiles)) return;
      if (now() - last >= ONE_STEP) past.push(before.profiles);
      if (past.length > KEPT) past.shift();
      last = now();
    },
    /** `current` with the profiles as they were, or undefined with nothing to undo. */
    undo(current) {
      const profiles = past.pop();
      if (!profiles) return undefined;
      last = -Infinity;
      const active = current.active_profile in profiles ? current.active_profile : Object.keys(profiles)[0];
      return { ...current, profiles, active_profile: active };
    },
    get size() {
      return past.length;
    },
  };
}
