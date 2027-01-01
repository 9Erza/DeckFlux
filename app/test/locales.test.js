import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";

const en = JSON.parse(fs.readFileSync(new URL("../src/locales/en.json", import.meta.url), "utf8"));
const pl = JSON.parse(fs.readFileSync(new URL("../src/locales/pl.json", import.meta.url), "utf8"));

test("en and pl locales match keys and error placeholders", () => {
  assert.deepEqual(Object.keys(en).sort(), Object.keys(pl).sort());
  for (const key of ["error.homeFailed", "error.pluginFailed", "error.pluginSlow", "error.webhook"]) {
    assert.ok(en[key].includes("{arg}"), `${key} en`);
    assert.ok(pl[key].includes("{arg}"), `${key} pl`);
    assert.ok(!en[key].includes("{detail}"), `${key} en literal detail`);
    assert.ok(!pl[key].includes("{detail}"), `${key} pl literal detail`);
  }
  for (const key of ["error.noOutput", "error.noPlace", "error.noValue", "error.fileTooLarge", "inspector.black"]) {
    assert.ok(key in en, `missing ${key} in en`);
    assert.ok(key in pl, `missing ${key} in pl`);
  }
});
