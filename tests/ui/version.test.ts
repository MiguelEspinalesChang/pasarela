import { test } from "node:test";
import assert from "node:assert/strict";
import { buildDate, versionLabel } from "../../src/version.ts";

test("a release shows its version and build date", () => {
  assert.equal(versionLabel("1.0.0-beta.2", "2026-12-31", false), "v1.0.0-beta.2 · built 2026-12-31");
});

test("a development build says so instead of a date", () => {
  assert.equal(versionLabel("1.0.0-beta.2", "2026-12-31", true), "v1.0.0-beta.2 · development build");
});

test("the build date is the local calendar day, zero-padded", () => {
  assert.equal(buildDate(new Date(2027, 0, 5, 23, 59)), "2027-01-05");
});
