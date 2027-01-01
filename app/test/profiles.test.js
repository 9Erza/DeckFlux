import assert from "node:assert";
import { addProfiles, effects, updateFolderRefs } from "../src/profiles.js";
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

// Timer with sound and dial with press/modes are reported without [object Object].
const timerSound = { id: "timer", version: 1, params: { minutes: 1, sound: "C:\\alarm.wav" } };
const timerSilent = { id: "timer", version: 1, params: { minutes: 1 } };
const dial = {
  id: "dial",
  version: 1,
  params: {
    modes: [{ function: "shortcuts", left: ["ctrl", "z"], right: ["ctrl", "y"], step: 1, accel: true }],
    press: { id: "switch_profile", version: 1, params: { profile: "a" } },
  },
};
const dialWithRun = {
  id: "dial",
  version: 1,
  params: {
    modes: [{ function: "brightness", step: 5, accel: true }],
    press: run,
  },
};
const warns = effects({
  a: {
    folders: {
      root: {
        "key:0": { action: timerSound },
        "key:1": { action: timerSilent },
        "knob-press:0": { action: dial },
        "knob-press:1": { action: dialWithRun },
      },
    },
  },
});
assert.ok(warns.some((w) => w.startsWith("timer:") && w.includes("alarm.wav")));
assert.ok(!warns.some((w) => w.includes("[object Object]")));
assert.ok(warns.some((w) => w === "run: calc.exe -x"));

// Dial press switch_profile relinks to new profile id.
const withDial = { a: { name: "Src", folders: { root: { "knob-press:0": { action: dial } } } } };
const cfg2 = { profiles: {} };
addProfiles(cfg2, withDial, () => "new-id");
assert.equal(cfg2.profiles["new-id"].folders.root["knob-press:0"].action.params.press.params.profile, "new-id");

// Folder rename and delete update action, long_action, double_action, and dial.press.
const folderProfile = {
  folders: {
    root: {
      "key:0": { long_action: { id: "open_folder", params: { folder: "Old" } } },
      "knob-press:0": {
        action: {
          id: "dial",
          params: { modes: [{ function: "volume" }], press: { id: "open_folder", params: { folder: "Old" } } },
        },
      },
    },
  },
};
updateFolderRefs(folderProfile, "Old", "New");
assert.equal(folderProfile.folders.root["key:0"].long_action.params.folder, "New");
assert.equal(folderProfile.folders.root["knob-press:0"].action.params.press.params.folder, "New");
updateFolderRefs(folderProfile, "New", null);
assert.equal(folderProfile.folders.root["key:0"], undefined);
assert.equal(folderProfile.folders.root["knob-press:0"].action.params.press, null);

const config = { profiles: { a: { name: "Default", folders: { root: {} } } } };
assert.deepEqual(addProfiles(config, incoming, () => "new"), ["new"]);
assert.equal(config.profiles.new.name, "Default (2)");
assert.equal(config.profiles.new.apps, undefined);
assert.equal(config.profiles.new.folders.root["key:0"].action.params.steps[1].params.profile, "new");

// Odd payloads neither crash the preview nor add broken profiles or folders.
assert.deepEqual(
  effects({
    a: {
      folders: {
        root: { "key:0": { action: { id: "dial", params: { modes: "x", press: 5 } } } },
      },
    },
  }),
  [],
);
const odd = {
  bad: null,
  list: [],
  weird: { name: 7, folders: [] },
  partial: { name: "", folders: { root: "broken", side: [] } },
};
const target = { profiles: {} };
let counter = 0;
const added = addProfiles(target, odd, () => `id${++counter}`);
assert.deepEqual(added, ["id1", "id2"]);
assert.deepEqual(target.profiles.id1.folders, { root: {} });
assert.deepEqual(target.profiles.id1.name, "weird");
assert.deepEqual(target.profiles.id2.folders, { root: {}, side: {} });
assert.deepEqual(target.profiles.id2.name, "partial");

const nested = {
  folders: {
    root: {
      "key:0": {
        action: {
          id: "toggle",
          params: {
            first: { id: "sequence", params: { steps: [{ id: "open_folder", params: { folder: "Old" } }, timerSound] } },
            second: { id: "open_folder", params: { folder: "Old" } },
          },
        },
      },
    },
  },
};
updateFolderRefs(nested, "Old", null);
assert.equal(nested.folders.root["key:0"].action.params.first.params.steps.length, 1);
assert.equal(nested.folders.root["key:0"].action.params.first.params.steps[0].id, "timer");
assert.deepEqual(nested.folders.root["key:0"].action.params.second, { id: "sequence", version: 1, params: { steps: [] } });
assert.deepEqual(addProfiles({ profiles: {} }, { constructor: null }), []);
