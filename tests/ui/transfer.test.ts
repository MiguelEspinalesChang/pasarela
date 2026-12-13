import { test } from "node:test";
import assert from "node:assert/strict";
import { MAX_SPANS, TRANSFER_IDLE_MS, addSpan, coveredBytes, fileProgress, transferEnded, type Span } from "../../src/transfer.ts";

test("a transfer stays active between back-to-back ranges", () => {
  assert.equal(transferEnded(1_000, 1_000 + TRANSFER_IDLE_MS - 1), false);
});

test("a transfer ends after the idle window without new ranges", () => {
  assert.equal(transferEnded(1_000, 1_000 + TRANSFER_IDLE_MS), true);
});

test("a range still in flight never ends the transfer, however long it takes", () => {
  assert.equal(transferEnded(1_000, 1_000 + TRANSFER_IDLE_MS * 10, true), false);
});

test("repeated and overlapping ranges count each byte once", () => {
  let spans = addSpan([], 0, 100);
  spans = addSpan(spans, 0, 100);
  spans = addSpan(spans, 50, 150);
  assert.deepEqual(spans, [[0, 150]]);
  assert.equal(coveredBytes(spans), 150);
});

test("disjoint ranges keep their gap uncovered", () => {
  const spans = addSpan(addSpan([], 200, 300), 0, 100);
  assert.deepEqual(spans, [[0, 100], [200, 300]]);
  assert.equal(coveredBytes(spans), 200);
});

test("file progress is the sent share of the file size", () => {
  assert.equal(fileProgress(512, 1024), 50);
});

test("file progress is clamped to 0-100 and safe for empty files", () => {
  assert.equal(fileProgress(4096, 1024), 100);
  assert.equal(fileProgress(-1, 1024), 0);
  assert.equal(fileProgress(0, 0), 0);
});

test("addSpan ignores empty ranges", () => {
  assert.deepEqual(addSpan([[0, 10]], 50, 50), [[0, 10]]);
});

test("addSpan caps fragments so a hostile peer cannot grow state forever", () => {
  let spans: Span[] = [];
  for (let i = 0; i < MAX_SPANS + 500; i++) spans = addSpan(spans, i * 2, i * 2 + 1);
  assert.equal(spans.length, MAX_SPANS);
});

test("addSpan merges ranges that bridge neighbours", () => {
  assert.deepEqual(addSpan([[0, 10], [20, 30]], 10, 20), [[0, 30]]);
});
