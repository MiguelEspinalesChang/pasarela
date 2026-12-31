import { test } from "node:test";
import assert from "node:assert/strict";
import { currentParent, enter, pathLabel, upTo } from "../../src/explorer.ts";

const sw = { handle: "7", name: "switch" };
const dbi = { handle: "12", name: "dbi" };

test("entering folders builds the path and the parent handle", () => {
  const path = enter(enter([], sw), dbi);
  assert.deepEqual(path, [sw, dbi]);
  assert.equal(currentParent(path), "12");
  assert.equal(pathLabel("1: SD Card", path), "1: SD Card / switch / dbi");
});

test("the storage root has no parent handle", () => {
  assert.equal(currentParent([]), null);
  assert.equal(pathLabel("1: SD Card", []), "1: SD Card");
});

test("upTo goes back to a depth and clamps out-of-range values", () => {
  const path = [sw, dbi];
  assert.deepEqual(upTo(path, 1), [sw]);
  assert.deepEqual(upTo(path, 0), []);
  assert.deepEqual(upTo(path, -3), []);
  assert.deepEqual(upTo(path, 9), [sw, dbi]);
});
