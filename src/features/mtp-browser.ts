/**
 * Browse SD (MTP) container: owns the connection state and talks to the Rust core.
 * Rendering is delegated to the presentational components in `src/components`.
 * Independent from the Install (DBIbackend) screen.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { renderBreadcrumbs } from "../components/breadcrumbs";
import { confirmButton } from "../components/confirm-button";
import { askChoice } from "../components/choice-bar";
import { dropdown } from "../components/dropdown";
import { fileList, type FileRowWithDetail } from "../components/file-list";
import { progressView } from "../components/progress";
import { icon, withIcon } from "../components/icons";
import {
  canPaste,
  clashes,
  currentParent,
  defaultStorage,
  enter,
  filterEntries,
  hitPath,
  listingNotice,
  sameDestination,
  pathLabel,
  progressLabel,
  summaryLabel,
  upTo,
  type Clipboard,
  type Destination,
  type Folder,
  type Hit,
  type Listing,
  type Summary,
  type TransferProgress,
} from "../explorer";
import { browseMascot } from "../mascot";
import type { MtpConnection, MtpEntry, MtpStorage } from "../types";
import { $, formatBytes, isTyping } from "../ui/dom";
import { log } from "../ui/log";

/** Upload choice when a name is already in the folder (see `Conflict` in mtp_files.rs). */
type Conflict = "skip" | "replace" | "keep_both";

/** Volume search results on screen instead of the folder. */
interface Results {
  query: string;
  hits: Hit[];
  truncated: boolean;
}

/** Rust messages (see mtp.rs) that mean the device handle is gone. */
const LOST = ["The console was disconnected", "Not connected"];

const state = {
  connection: null as MtpConnection | null,
  storage: null as MtpStorage | null,
  path: [] as Folder[],
  entries: [] as MtpEntry[],
  query: "",
  clipboard: null as Clipboard | null,
  results: null as Results | null,
  /** Verb of the running file operation, e.g. "Copying". */
  operation: null as string | null,
  progress: null as TransferProgress | null,
  /** Partial-listing warning for the folder on screen. */
  notice: "",
  /** Result of the last file operation. */
  message: "",
  busy: false,
  error: "",
  /** Counts connections, so answers and results from an older one are ignored. */
  session: 0,
  /** An upload question is open. */
  asking: false,
  /** Disconnect was pressed during an operation: disconnect once it stops. */
  disconnecting: false,
};

let isActive: () => boolean = () => false;
let list: ReturnType<typeof fileList>;
let progress: ReturnType<typeof progressView>;
let deleteButton: ReturnType<typeof confirmButton>;
let volumes: ReturnType<typeof dropdown>;
/** What the list shows now, so it is rebuilt only when it changes. */
let shown: { entries: MtpEntry[]; query: string; results: Results | null } | null = null;

const connected = () => state.connection !== null;
const writable = () => state.storage?.writable === true;
const can = (op: keyof MtpConnection["capabilities"]) =>
  state.connection?.capabilities[op] === true;
/** Rows on screen: the filtered folder, or the volume search results. */
const visibleRows = (): FileRowWithDetail[] =>
  state.results
    ? state.results.hits
    : filterEntries(state.entries, state.query);
const selectedEntries = () => visibleRows().filter((e) => list.selected.has(e.handle));

function reset() {
  state.session++;
  state.connection = null;
  state.storage = null;
  state.path = [];
  state.entries = [];
  state.notice = "";
  state.query = "";
  state.clipboard = null;
  state.results = null;
}

/** The folder an upload would land in now, or null when none is open. */
function destination(): Destination | null {
  if (!state.connection || !state.storage) return null;
  return { session: state.session, storage: state.storage.id, parent: currentParent(state.path) };
}

/** Runs one device task at a time; errors land in the card, never as an exception. */
async function run(task: () => Promise<void>) {
  if (state.busy) return;
  state.busy = true;
  state.error = "";
  deleteButton.disarm();
  render();
  try {
    await task();
  } catch (error) {
    // A cancel caused by Disconnect is not an error worth showing.
    if (!state.disconnecting) {
      state.error = String(error);
      log(`MTP: ${error}`);
    }
    if (LOST.some((prefix) => String(error).startsWith(prefix))) reset();
  } finally {
    state.busy = false;
    state.operation = null;
    state.progress = null;
    render();
  }
  if (state.disconnecting) {
    state.disconnecting = false;
    if (connected()) await disconnect();
  }
}

async function loadFolder(storage: MtpStorage, path: Folder[]) {
  const listing = await invoke<Listing>("mtp_list", {
    storage: storage.id,
    parent: currentParent(path),
  });
  if (state.storage?.id !== storage.id || currentParent(state.path) !== currentParent(path)) {
    state.query = "";
    $<HTMLInputElement>("mtp-search").value = "";
  }
  state.storage = storage;
  state.path = path;
  state.results = null;
  state.entries = listing.entries;
  state.notice = listingNotice(listing);
}

function connect() {
  return run(async () => {
    reset();
    state.message = "";
    const connection = await invoke<MtpConnection>("mtp_connect");
    state.connection = connection;
    const first = defaultStorage(connection.storages);
    if (first) await loadFolder(first, []);
  });
}

function disconnect(): Promise<void> {
  if (state.busy) {
    // Stop what is running; `run` disconnects as soon as it ends.
    state.disconnecting = true;
    invoke("mtp_cancel").catch(() => undefined);
    render();
    return Promise.resolve();
  }
  return run(async () => {
    await invoke("mtp_disconnect");
    reset();
    state.message = "";
  });
}

/** Listings that take longer than this show the progress row, with Cancel. */
const SLOW_LISTING_MS = 400;

function open(path: Folder[], storage: MtpStorage | null = state.storage) {
  return run(async () => {
    if (!storage) return;
    const slow = setTimeout(() => {
      state.operation = "Opening folder";
      render();
    }, SLOW_LISTING_MS);
    try {
      await loadFolder(storage, path);
    } finally {
      clearTimeout(slow);
    }
  });
}

/** Runs a file operation, shows its summary and reloads the folder. */
function fileOperation(verb: string, done: string, call: () => Promise<Summary>) {
  return run(async () => {
    state.operation = verb;
    state.message = "";
    render();
    let refreshError: unknown = null;
    try {
      const summary = await call();
      state.message = summaryLabel(done, summary);
    } finally {
      if (state.storage && connected()) {
        await loadFolder(state.storage, state.path).catch((error) => (refreshError = error));
      }
    }
    // The operation's summary stays; a lost console still resets the screen.
    if (refreshError) throw refreshError;
  });
}

async function copyFromMac(paths?: string[]) {
  if (!state.storage || !writable() || !can("upload") || state.busy || state.asking) return;
  // Bound to the folder open now: answers given after it changed copy nothing.
  const target = destination();
  if (!target) return;
  const picked = paths ?? (await invoke<string[]>("mtp_pick_upload"));
  if (picked.length === 0) return;
  if (!sameDestination(target, destination())) {
    state.message = "The open folder changed, so nothing was copied.";
    render();
    return;
  }
  let conflict: Conflict = "skip";
  const taken = clashes(picked, state.entries);
  if (taken.length) {
    const which = taken.length === 1 ? `"${taken[0]}" is` : `${taken.length} items are`;
    state.asking = true;
    renderBrowser();
    const answer = await askChoice<Conflict>(
      $("mtp-choice"),
      `${which} already in this folder. Replace overwrites files with the same name; folders are merged.`,
      [
        { value: "replace", label: "Replace", primary: true },
        { value: "keep_both", label: "Keep both" },
        { value: "skip", label: "Skip" },
      ],
    );
    state.asking = false;
    renderBrowser();
    if (!answer) return;
    conflict = answer;
  }
  if (!sameDestination(target, destination()) || state.busy) {
    state.message = "The open folder changed, so nothing was copied.";
    render();
    return;
  }
  const storage = state.storage!;
  await fileOperation("Copying", "Copied", () =>
    invoke<Summary>("mtp_upload", {
      storage: storage.id,
      parent: target.parent,
      paths: picked,
      conflict,
    }),
  );
}

async function copyToMac() {
  const items = selectedEntries();
  if (!state.storage || items.length === 0 || state.busy) return;
  const dest = await invoke<string | null>("mtp_pick_folder");
  if (!dest) return;
  const storage = state.storage;
  await fileOperation("Copying", "Copied", () =>
    invoke<Summary>("mtp_download", {
      storage: storage.id,
      handles: items.map((e) => e.handle),
      dest,
    }),
  );
}

function cut() {
  const items = selectedEntries();
  if (!state.storage || items.length === 0 || !writable() || !can("move")) return;
  state.clipboard = {
    storage: state.storage.id,
    parent: currentParent(state.path),
    items: items.map((e) => ({ handle: e.handle, name: e.name })),
  };
  state.message = `${items.length} item${items.length === 1 ? "" : "s"} cut. Open the destination folder and press Paste.`;
  list.setSelected([]);
  render();
}

async function paste() {
  const clip = state.clipboard;
  if (!clip || !state.storage || !canPaste(clip, state.storage, state.path) || state.busy) return;
  const target = state.storage;
  await fileOperation("Moving", "Moved", async () => {
    const summary = await invoke<Summary>("mtp_move", {
      from: clip.storage,
      handles: clip.items.map((item) => item.handle),
      to: target.id,
      parent: currentParent(state.path),
    });
    state.clipboard = null;
    return summary;
  });
}

async function remove() {
  const items = selectedEntries();
  if (!state.storage || items.length === 0 || !writable() || !can("delete")) return;
  const storage = state.storage;
  await fileOperation("Deleting", "Deleted", () =>
    invoke<Summary>("mtp_delete", { storage: storage.id, handles: items.map((e) => e.handle) }),
  );
}

function startRename() {
  const items = selectedEntries();
  const storage = state.storage;
  if (items.length !== 1 || !storage || !writable() || !can("rename") || state.busy) return;
  if (state.results) return;
  const item = items[0];
  list.editName(item.handle, (name) =>
    fileOperation("Renaming", "Renamed", () =>
      invoke<Summary>("mtp_rename", { storage: storage.id, handle: item.handle, name }),
    ),
  );
}

function searchVolume() {
  const query = state.query.trim();
  const storage = state.storage;
  if (!query || !storage || state.busy) return;
  return run(async () => {
    state.operation = "Searching";
    state.message = "";
    render();
    const found = await invoke<{ hits: Hit[]; truncated: boolean }>("mtp_search", {
      storage: storage.id,
      query,
    });
    state.results = { query, ...found };
    list.setSelected([]);
  });
}

function closeResults() {
  state.results = null;
  render();
}

/** Opens the folder of a search result (or the folder itself) and selects the item. */
async function openHit(hit: Hit) {
  const path = hit.folder ? [...hitPath(hit), { handle: hit.handle, name: hit.name }] : hitPath(hit);
  // Clear the filter first, so the found item is not hidden in its folder.
  state.query = "";
  $<HTMLInputElement>("mtp-search").value = "";
  await open(path);
  if (!hit.folder && !state.results && !state.error) {
    list.setSelected([hit.handle]);
    list.reveal(hit.handle);
  }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

function renderCard() {
  const on = connected();
  const connectButton = $<HTMLButtonElement>("mtp-connect");
  connectButton.disabled = state.busy;
  connectButton.textContent = state.busy && !on ? "Connecting…" : on ? "Reconnect" : "Connect";
  const disconnectButton = $<HTMLButtonElement>("mtp-disconnect");
  disconnectButton.classList.toggle("hidden", !on);
  disconnectButton.disabled = state.disconnecting;
  disconnectButton.textContent = state.disconnecting ? "Disconnecting…" : "Disconnect";

  const art = browseMascot({ connected: on, error: state.error !== "" });
  $("mtp-companion").dataset.size = art.size;
  const mascot = $<HTMLImageElement>("mtp-mascot");
  if (!mascot.src.endsWith(art.src)) {
    delete mascot.dataset.missing;
    mascot.src = art.src;
  }

  $("mtp-status-idle").classList.toggle("hidden", on);
  const status = $("mtp-status-connected");
  status.classList.toggle("hidden", !on);
  status.textContent = on ? `Connected to ${state.connection!.model || "the console"}.` : "";

  const error = $("mtp-error");
  error.textContent = state.error;
  error.classList.toggle("hidden", !state.error);
}

function renderBrowser() {
  const storage = state.storage;
  $("mtp-browser").classList.toggle("hidden", !connected() || !storage);
  if (!storage || !state.connection) return;

  volumes.setOptions(
    state.connection.storages.map((s) => ({
      value: s.id,
      label: s.name,
      detail: s.total ? `${formatBytes(s.free)} free of ${formatBytes(s.total)}` : undefined,
      icon: s.writable ? "volume" : "volume-locked",
      badge: s.writable ? undefined : "Read-only",
    })),
    storage.id,
  );
  volumes.setDisabled(state.busy);

  renderBreadcrumbs(
    $("mtp-path"),
    [storage.name, ...state.path.map((f) => f.name)].map((label, depth) => ({
      label,
      onSelect: () => open(upTo(state.path, depth)),
    })),
    { disabled: state.busy, current: "location" },
  );
  $("mtp-path").parentElement!.title = pathLabel(storage.name, state.path);

  const count = list.selected.size;
  const results = state.results;
  // Search results come from many folders: only copying to the Mac applies to them.
  const on = !state.busy && !results;
  $<HTMLButtonElement>("mtp-refresh").disabled = state.busy;
  $<HTMLButtonElement>("mtp-upload").disabled =
    !on || state.asking || !writable() || !can("upload");
  $<HTMLButtonElement>("mtp-download").disabled = state.busy || count === 0;
  $<HTMLButtonElement>("mtp-rename").disabled =
    !on || count !== 1 || !writable() || !can("rename");
  $<HTMLButtonElement>("mtp-search-volume").disabled = state.busy || !state.query.trim();
  $<HTMLButtonElement>("mtp-cut").disabled = !on || count === 0 || !writable() || !can("move");
  $<HTMLButtonElement>("mtp-paste").disabled =
    !on || !can("move") || !canPaste(state.clipboard, storage, state.path);
  const del = $<HTMLButtonElement>("mtp-delete");
  del.disabled = !on || count === 0 || !writable() || !can("delete");
  if (del.disabled) deleteButton.disarm();

  const clip = state.clipboard ? ` · ${state.clipboard.items.length} cut` : "";
  const total = visibleRows().length;
  $("mtp-selection").textContent = `${count ? `${count} selected` : `${total} items`}${clip}`;
  $("mtp-results").classList.toggle("hidden", !results);
  if (results) {
    const n = results.hits.length;
    $("mtp-results-text").textContent =
      `${results.truncated ? `First ${n}` : n} result${n === 1 ? "" : "s"} for “${results.query}” in ${storage.name}. Click a name to open its folder.`;
  }
  $<HTMLButtonElement>("mtp-upload").title = writable()
    ? "Copy files or folders from your Mac into this folder"
    : "This volume is read-only on the console";

  if (state.operation) {
    const p = state.progress;
    progress.show(
      p ? progressLabel(state.operation, p) : `${state.operation}…`,
      p && p.total_bytes > 0 ? p.done_bytes / p.total_bytes : null,
    );
  } else {
    progress.hide();
  }

  for (const [id, text] of [
    ["mtp-message", state.message],
    ["mtp-notice", state.notice],
  ] as const) {
    $(id).textContent = text;
    $(id).classList.toggle("hidden", !text);
  }

  list.setDisabled(state.busy);
  if (
    shown?.entries !== state.entries ||
    shown.query !== state.query ||
    shown.results !== state.results
  ) {
    shown = { entries: state.entries, query: state.query, results: state.results };
    if (results) {
      list.setRows(
        results.hits.map((hit) => ({
          ...hit,
          openable: true,
          detail: pathLabel(storage.name, hit.path),
        })),
        "Nothing on this volume matches.",
      );
    } else {
      list.setRows(
        filterEntries(state.entries, state.query),
        state.query ? "No items in this folder match. Press Enter to search the whole volume." : "This folder is empty.",
      );
    }
  }
  const all = $<HTMLInputElement>("mtp-select-all");
  const visible = visibleRows();
  all.checked = visible.length > 0 && visible.every((e) => list.selected.has(e.handle));
  all.indeterminate = !all.checked && count > 0;
}

export function render() {
  renderCard();
  renderBrowser();
}

// ---------------------------------------------------------------------------
// Wiring
// ---------------------------------------------------------------------------

/** Finder drag and drop: copy into the open folder. */
export function handleDrop(kind: "enter" | "over" | "leave" | "drop", paths: string[] = []) {
  const accepts = connected() && writable() && can("upload") && !state.busy && !state.asking;
  $("mtp-drop").classList.toggle("hidden", !(accepts && (kind === "enter" || kind === "over")));
  if (kind === "drop" && accepts && paths.length) copyFromMac(paths);
}

function onKey(event: KeyboardEvent) {
  if (!isActive() || !connected() || isTyping(event.target)) return;
  const cmd = event.metaKey || event.ctrlKey;
  if (cmd && event.key === "x") cut();
  else if (cmd && event.key === "v") paste();
  else if (event.key === "F2") startRename();
  else if (cmd && event.key === "a") {
    list.setSelected(visibleRows().map((e) => e.handle));
  } else if (cmd && event.key === "f") $("mtp-search").focus();
  else if (cmd && event.key === "Backspace") $("mtp-delete").click();
  else if (event.key === "Escape" && list.selected.size) list.setSelected([]);
  else if (event.key === "Escape" && state.results) closeResults();
  else return;
  event.preventDefault();
}

export async function initMtpBrowser(options: { isActive: () => boolean }) {
  isActive = options.isActive;
  list = fileList($("mtp-entries"), {
    onOpen: (row) => {
      const hit = state.results?.hits.find((h) => h.handle === row.handle);
      if (hit) openHit(hit);
      else open(enter(state.path, { handle: row.handle, name: row.name }));
    },
    onSelectionChange: () => {
      // A delete confirmation covers only the selection it was armed for.
      deleteButton?.disarm();
      renderBrowser();
    },
  });
  volumes = dropdown($("mtp-volume"), {
    label: "Volume",
    onChange: (id) => {
      const storage = state.connection?.storages.find((s) => s.id === id);
      if (storage) open([], storage);
    },
  });
  progress = progressView($("mtp-progress"), $("mtp-progress-text"), $("mtp-progress-fill"));
  deleteButton = confirmButton($<HTMLButtonElement>("mtp-delete"), {
    label: () => "Delete",
    confirmLabel: () => `Delete ${list.selected.size}? Click again`,
    onConfirm: remove,
  });

  for (const [id, name] of [
    ["mtp-upload", "upload"],
    ["mtp-download", "download"],
    ["mtp-cut", "cut"],
    ["mtp-paste", "paste"],
    ["mtp-delete", "delete"],
    ["mtp-search-volume", "search"],
    ["mtp-cancel", "cancel"],
  ] as const) {
    withIcon($(id), name);
  }
  $("mtp-refresh").replaceChildren(icon("refresh"));
  $("mtp-search-icon").replaceChildren(icon("search"));

  $("mtp-connect").addEventListener("click", connect);
  $("mtp-disconnect").addEventListener("click", disconnect);
  $("mtp-refresh").addEventListener("click", () => open(state.path));
  $("mtp-upload").addEventListener("click", () => copyFromMac());
  $("mtp-download").addEventListener("click", copyToMac);
  $("mtp-cut").addEventListener("click", cut);
  $("mtp-paste").addEventListener("click", paste);
  $("mtp-cancel").addEventListener("click", () => invoke("mtp_cancel"));
  $("mtp-rename").addEventListener("click", startRename);
  $("mtp-search-volume").addEventListener("click", () => searchVolume());
  $("mtp-results-close").addEventListener("click", closeResults);
  $<HTMLInputElement>("mtp-search").addEventListener("input", (event) => {
    state.query = (event.currentTarget as HTMLInputElement).value;
    renderBrowser();
  });
  $<HTMLInputElement>("mtp-search").addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      searchVolume();
    } else if (event.key === "Escape" && state.results) {
      event.preventDefault();
      closeResults();
    }
  });
  $<HTMLInputElement>("mtp-select-all").addEventListener("change", (event) => {
    const on = (event.currentTarget as HTMLInputElement).checked;
    list.setSelected(on ? visibleRows().map((e) => e.handle) : []);
  });
  $<HTMLImageElement>("mtp-mascot").addEventListener("error", (event) => {
    (event.currentTarget as HTMLImageElement).dataset.missing = "";
  });
  document.addEventListener("keydown", onKey);

  await listen<TransferProgress>("mtp-progress", ({ payload }) => {
    state.progress = payload;
    renderBrowser();
  });
  render();
}
