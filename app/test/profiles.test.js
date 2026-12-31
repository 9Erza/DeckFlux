import assert from "node:assert";
import { addProfiles, effects } from "../src/profiles.js";
const run = { id: "run", version: 1, params: { program: "calc.exe", args: ["-x"], switch: true } };
const go = { id: "switch_profile", version: 1, params: { profile: "a" } };
const incoming = { a: { name: "Default", apps: ["x.exe"], folders: { root: {
  "key:0": { action: { id: "sequence", version: 1, params: { steps: [run, go] } } } } } } };
assert.deepEqual(effects(incoming), ["run: calc.exe -x"]);
const plugin = { id: "plugin", params: { plugin: "hello", action: "greet", values: { who: "Ada" } } };
assert.deepEqual(effects({ a: { folders: { root: { "key:0": { double_action: plugin } } } } }), ["plugin: hello greet Ada"]);
const long = (end) => ({ id: "text", params: { text: "x".repeat(300) + end, extra: null } });
const two = { a: { folders: { root: { "key:0": { action: long("a"), long_action: long("b") } } } } };
assert.equal(effects(two).length, 2);
const config = { profiles: { a: { name: "Default", folders: { root: {} } } } };
assert.deepEqual(addProfiles(config, incoming, () => "new"), ["new"]);
assert.equal(config.profiles.new.name, "Default (2)");
assert.equal(config.profiles.new.apps, undefined);
assert.equal(config.profiles.new.folders.root["key:0"].action.params.steps[1].params.profile, "new");
