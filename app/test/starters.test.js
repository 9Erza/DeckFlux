import assert from "node:assert";
import { STARTERS, applyStarters } from "../src/starters.js";

const controls = { "key:0": { label: "mine" } };
const added = applyStarters(controls, Object.keys(STARTERS), 10, (key) => key, true);
assert.equal(controls["key:0"].label, "mine");
assert.equal(added.filter((c) => c.startsWith("key:")).length, 9);
assert.equal(controls["knob-press:0"].action.params.command, "mute");
const copy = Object.values(controls).find((b) => b.label === "preset.copy");
assert.deepEqual(copy.action.params.keys, ["meta", "c"]);
assert.equal(controls["knob-right:1"].action.params.program, "@playing");
assert.equal(controls["side:2"].action.id, "now_playing");
assert.equal(controls["strip-tap:2"].action.params.command, "member");
// An empty start adds nothing beyond what was there.
assert.equal(applyStarters({}, [], 10, (key) => key).length, 0);
