import { test } from "node:test";
import assert from "node:assert/strict";
import { breadcrumbs, TABS } from "../../src/navigation.ts";

test("home has a single, current crumb", () => {
  assert.deepEqual(breadcrumbs("home"), [{ label: "Home", view: "home", current: true }]);
});

test("help links back to home and marks itself as current", () => {
  assert.deepEqual(breadcrumbs("help"), [
    { label: "Home", view: "home", current: false },
    { label: "Help & thanks", view: "help", current: true },
  ]);
});

test("the tab bar keeps the two protocols separate, Install first", () => {
  assert.deepEqual(
    TABS.map((tab) => [tab.view, tab.protocol]),
    [
      ["home", "DBIbackend"],
      ["mtp", "MTP"],
    ],
  );
});

test("the MTP browser links back to home", () => {
  assert.deepEqual(breadcrumbs("mtp"), [
    { label: "Home", view: "home", current: false },
    { label: "Browse SD (MTP)", view: "mtp", current: true },
  ]);
});
