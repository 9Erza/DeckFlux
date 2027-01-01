import assert from "node:assert/strict";
import test from "node:test";
import { PAGES, pageControls } from "../src/pages.js";

test("a page fills only the keys the deck has, in order", () => {
  const controls = pageControls("monitor", 10, (key) => key);
  assert.equal(Object.keys(controls).length, 10);
  assert.equal(controls["key:0"].action.id, "back");
  assert.equal(controls["key:1"].action.params.source, "cpu");
});

test("shortcuts use the Command key on a Mac and the template stays as it was", () => {
  const controls = pageControls("editing", 15, (key) => key, true);
  assert.deepEqual(controls["key:1"].action.params.keys, ["meta", "c"]);
  assert.equal(controls["key:1"].label, "preset.copy");
  assert.deepEqual(PAGES.editing[0].action.params.keys, ["ctrl", "c"]);
});
