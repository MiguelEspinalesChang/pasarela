import { test } from "node:test";
import assert from "node:assert/strict";
import { browseMascot, selectCompanion } from "../../src/mascot.ts";

const cases = [
  // [status, hasFiles, envOk, pose, size, title]
  ["stopped", false, true, "welcome", "large", "Welcome to Pasarela"],
  ["stopped", true, true, "welcome", "compact", "Ready when you are"],
  ["starting", true, true, "connecting", "compact", "Starting…"],
  ["waiting", true, true, "connecting", "compact", "Waiting for console"],
  ["connected", true, true, "welcome", "compact", "Connected"],
  ["transferring", true, true, "sharing", "compact", "Sending files…"],
  ["error", true, true, "error", "compact", "Something went wrong"],
] as const;

for (const [status, hasFiles, envOk, pose, size, title] of cases) {
  test(`${status} with${hasFiles ? "" : "out"} files shows ${pose}`, () => {
    const companion = selectCompanion({ status, hasFiles, envOk });
    assert.equal(companion.pose, pose);
    assert.equal(companion.size, size);
    assert.equal(companion.title, title);
    assert.equal(companion.src, `/mascot/pasarela-${pose}.png`);
    assert.ok(companion.text.length > 0);
  });
}

test("missing dependencies show the error pose while stopped", () => {
  const companion = selectCompanion({ status: "stopped", hasFiles: false, envOk: false });
  assert.equal(companion.pose, "error");
  assert.equal(companion.title, "Setup needed");
});

test("environment problems do not override a running server", () => {
  const companion = selectCompanion({ status: "transferring", hasFiles: true, envOk: false });
  assert.equal(companion.pose, "sharing");
});

test("leaving a transfer returns to the real next state", () => {
  assert.equal(selectCompanion({ status: "connected", hasFiles: true, envOk: true }).pose, "welcome");
  assert.equal(selectCompanion({ status: "waiting", hasFiles: true, envOk: true }).pose, "connecting");
});

test("Browse SD shows the cable pose before connecting", () => {
  assert.deepEqual(browseMascot({ connected: false, error: false }), {
    src: "/mascot/pasarela-browse-connect.png",
    size: "large",
  });
});

test("Browse SD shows the magnifying glass while browsing", () => {
  const browsing = { src: "/mascot/pasarela-browse-explore.png", size: "compact" };
  assert.deepEqual(browseMascot({ connected: true, error: false }), browsing);
  assert.deepEqual(browseMascot({ connected: true, error: true }), browsing);
});

test("Browse SD shows the error pose when connecting failed", () => {
  assert.deepEqual(browseMascot({ connected: false, error: true }), {
    src: "/mascot/pasarela-error.png",
    size: "large",
  });
});
