import { test } from "node:test";
import assert from "node:assert/strict";
import {
  canPaste,
  clashes,
  currentParent,
  defaultStorage,
  enter,
  fileKind,
  filterEntries,
  hitPath,
  sameDestination,
  listingNotice,
  pathLabel,
  progressLabel,
  summaryLabel,
  upTo,
} from "../../src/explorer.ts";

const sw = { handle: "7", name: "apps" };
const dbi = { handle: "12", name: "dbi" };

test("entering folders builds the path and the parent handle", () => {
  const path = enter(enter([], sw), dbi);
  assert.deepEqual(path, [sw, dbi]);
  assert.equal(currentParent(path), "12");
  assert.equal(pathLabel("1: SD Card", path), "1: SD Card / apps / dbi");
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

test("a complete listing has no notice", () => {
  assert.equal(listingNotice({ entries: [], skipped: 0, truncated: false }), "");
});

test("partial listings say what is missing", () => {
  const entries = [{ handle: "1", name: "a", folder: false, size: 1 }];
  assert.equal(
    listingNotice({ entries, skipped: 2, truncated: false }),
    "2 items could not be read and are not shown.",
  );
  assert.equal(
    listingNotice({ entries, skipped: 1, truncated: false }),
    "1 item could not be read and is not shown.",
  );
  assert.equal(
    listingNotice({ entries, skipped: 0, truncated: true }),
    "Showing the first 1 items only: this folder has more.",
  );
  assert.equal(
    listingNotice({ entries, skipped: 1, truncated: true }),
    "Showing the first 1 items only: this folder has more. 1 item could not be read and is not shown.",
  );
});

const rows = [
  { handle: "1", name: "Pokemon Snap (USA).z64", folder: false, size: 1 },
  { handle: "2", name: "roms", folder: true, size: 0 },
  { handle: "3", name: "Spider-Man (USA).z64", folder: false, size: 1 },
];

test("search filters the open folder by name, ignoring case and spaces", () => {
  assert.deepEqual(filterEntries(rows, "  usa ").map((e) => e.handle), ["1", "3"]);
  assert.deepEqual(filterEntries(rows, "ROMS").map((e) => e.handle), ["2"]);
  assert.equal(filterEntries(rows, "").length, 3);
  assert.equal(filterEntries(rows, "zelda").length, 0);
});

test("paste needs a cut, a writable storage and a different folder", () => {
  const cut = { storage: "1", parent: null, items: [{ handle: "2", name: "roms" }] };
  const sd = { id: "1", writable: true };
  assert.equal(canPaste(null, sd, [sw]), false);
  assert.equal(canPaste(cut, { id: "1", writable: false }, [sw]), false);
  assert.equal(canPaste(cut, sd, []), false, "same folder");
  assert.equal(canPaste(cut, sd, [sw]), true);
  assert.equal(canPaste(cut, { id: "5", writable: true }, []), true, "another storage");
  assert.equal(canPaste(cut, sd, [{ handle: "2", name: "roms" }, dbi]), false, "into itself");
});

test("progress reads as file, count and percent", () => {
  assert.equal(
    progressLabel("Copying", { name: "a.z64", done_bytes: 50, total_bytes: 200, done_files: 1, total_files: 3 }),
    "Copying a.z64 · 2 of 3 · 25%",
  );
  assert.equal(
    progressLabel("Copying", { name: "", done_bytes: 0, total_bytes: 0, done_files: 0, total_files: 0 }),
    "Copying…",
  );
});

test("summaries say what was done and what was skipped", () => {
  assert.equal(summaryLabel("Copied", { done: 2, bytes: 0, skipped: [] }), "Copied 2 items.");
  assert.equal(
    summaryLabel("Deleted", { done: 1, bytes: 0, skipped: ["a: busy", "b: busy"] }),
    "Deleted 1 item. 2 skipped: a: busy; b: busy",
  );
});

test("the default volume is the largest one, the first on a tie", () => {
  const v = (id: string, total: number) => ({ id, name: id, free: 0, total, writable: true });
  assert.equal(defaultStorage([v("nand", 32), v("sd", 128), v("games", 128)])?.id, "sd");
  assert.equal(defaultStorage([v("album", 0), v("logs", 0)])?.id, "album");
  assert.equal(defaultStorage([]), undefined);
});

test("clashes lists picked items whose name is already in the folder, any letter case", () => {
  const entries = [{ name: "Game.NSP" }, { name: "roms" }];
  assert.deepEqual(
    clashes(["/Users/me/game.nsp", "/Users/me/new.bin", "/Volumes/X/roms/"], entries),
    ["game.nsp", "roms"],
  );
  assert.deepEqual(clashes(["/a/new.bin"], entries), []);
});

test("fileKind picks the icon family from the extension", () => {
  const cases: [string, string][] = [
    ["readme.TXT", "file-text"],
    ["hbmenu.nro", "file-binary"],
    ["config.json", "file-json"],
    ["save.dat", "file-data"],
    ["dbi.log", "file-log"],
    ["shot.jpg", "file-image"],
    ["clip.mp4", "file-video"],
    ["song.mp3", "file-audio"],
    ["script.py", "file-code"],
    ["prod.keys", "file-key"],
    ["Game.nsp", "file-archive"],
    ["Super Mario Strikers (USA).nkit.iso", "file-archive"],
    ["noext", "file"],
    [".hidden", "file"],
  ];
  for (const [name, kind] of cases) assert.equal(fileKind(name), kind, name);
});

test("hitPath turns a search result's folders into a path to open", () => {
  const hit = { path: [{ handle: "4", name: "tico" }, { handle: "9", name: "roms" }] };
  assert.deepEqual(hitPath(hit), [
    { handle: "4", name: "tico" },
    { handle: "9", name: "roms" },
  ]);
});

test("an upload goes ahead only if the open folder is still the one it was asked for", () => {
  const here = { session: 1, storage: "65537", parent: "12" };
  assert.equal(sameDestination(here, { ...here }), true);
  assert.equal(sameDestination(here, { ...here, parent: "13" }), false);
  assert.equal(sameDestination(here, { ...here, parent: null }), false);
  assert.equal(sameDestination(here, { ...here, storage: "65538" }), false);
  assert.equal(sameDestination(here, { ...here, session: 2 }), false);
  assert.equal(sameDestination(here, null), false);
});
