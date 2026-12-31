// Undo for the editor: earlier versions of the profiles.

/** Changes closer together than this are one step, as a move saves twice. */
const ONE_STEP = 500;
const KEPT = 30;

export function createHistory(now = Date.now) {
  const past = [];
  const future = [];
  let last = -Infinity;
  const restore = (current, profiles) => {
    const active = current.active_profile in profiles ? current.active_profile : Object.keys(profiles)[0];
    return { ...current, profiles, active_profile: active };
  };
  return {
    /** Call with the configuration before and after a change of the user's. */
    record(before, after) {
      if (JSON.stringify(before.profiles) === JSON.stringify(after.profiles)) return;
      if (now() - last >= ONE_STEP) past.push(before.profiles);
      if (past.length > KEPT) past.shift();
      last = now();
      // A new change leaves nothing to redo.
      future.length = 0;
    },
    /** `current` with the profiles as they were, or undefined with nothing to undo. */
    undo(current) {
      const profiles = past.pop();
      if (!profiles) return undefined;
      last = -Infinity;
      future.push(current.profiles);
      return restore(current, profiles);
    },
    /** `current` as it was before the last undo, or undefined. */
    redo(current) {
      const profiles = future.pop();
      if (!profiles) return undefined;
      last = -Infinity;
      past.push(current.profiles);
      return restore(current, profiles);
    },
    get redoSize() {
      return future.length;
    },
    get size() {
      return past.length;
    },
  };
}
