import { test } from "node:test";
import assert from "node:assert/strict";
import { breadcrumbs } from "../../src/navigation.ts";

test("home has a single, current crumb", () => {
  assert.deepEqual(breadcrumbs("home"), [{ label: "Home", view: "home", current: true }]);
});

test("help links back to home and marks itself as current", () => {
  assert.deepEqual(breadcrumbs("help"), [
    { label: "Home", view: "home", current: false },
    { label: "Help & thanks", view: "help", current: true },
  ]);
});
