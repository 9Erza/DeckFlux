import assert from "node:assert";
import { createHistory } from "../src/history.js";

let time = 0;
const history = createHistory(() => time);
const config = (name) => ({ brightness: 1, active_profile: name, profiles: { [name]: {} } });

history.record(config("a"), config("b"));
time = 100;
history.record(config("b"), config("c"));
time = 1000;
history.record(config("c"), config("c"));
history.record(config("c"), config("d"));
assert.equal(history.size, 2);
assert.equal(history.undo(config("d")).active_profile, "c");
const first = history.undo(config("c"));
assert.deepEqual([first.active_profile, first.brightness], ["a", 1]);
assert.equal(history.undo(first), undefined);

// Redo brings an undone change back until something new is changed.
{
  let time = 0;
  const redo = createHistory(() => (time += 1000));
  const at = (name) => ({ active_profile: "a", profiles: { a: { name } } });
  redo.record(at("one"), at("two"));
  const undone = redo.undo(at("two"));
  assert.strictEqual(undone.profiles.a.name, "one");
  assert.strictEqual(redo.redo(undone).profiles.a.name, "two");
  redo.undo(at("two"));
  redo.record(at("one"), at("three"));
  assert.strictEqual(redo.redoSize, 0);
}
