import { test } from "node:test";
import assert from "node:assert/strict";
import { serverButton } from "../../src/controls.ts";

const ready = { hasFiles: true, envOk: true };

test("start is enabled with files and a valid environment", () => {
  assert.deepEqual(serverButton({ status: "stopped", ...ready }), { label: "Start", variant: "primary", disabled: false });
});

test("start is disabled without files or without a valid environment", () => {
  assert.equal(serverButton({ status: "stopped", hasFiles: false, envOk: true }).disabled, true);
  assert.equal(serverButton({ status: "stopped", hasFiles: true, envOk: false }).disabled, true);
});

test("error offers retry", () => {
  assert.deepEqual(serverButton({ status: "error", ...ready }), { label: "Retry", variant: "primary", disabled: false });
});

test("starting cannot be stopped until the server is registered", () => {
  assert.deepEqual(serverButton({ status: "starting", ...ready }), { label: "Starting…", variant: "danger", disabled: true });
});

for (const status of ["waiting", "connected", "transferring"] as const) {
  test(`${status} can always be stopped`, () => {
    assert.deepEqual(serverButton({ status, hasFiles: false, envOk: false }), { label: "Stop", variant: "danger", disabled: false });
  });
}
