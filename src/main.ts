import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { selectCompanion } from "./mascot";
import { serverButton } from "./controls";
import { breadcrumbs, type View } from "./navigation";
import { addSpan, coveredBytes, fileProgress, transferEnded, type Span } from "./transfer";
import type { DbiEventEnvelope, Device, EnvStatus, FileEntry, ServerStatus } from "./types";

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

const state = {
  env: null as EnvStatus | null,
  files: [] as FileEntry[],
  devices: [] as Device[],
  status: "stopped" as ServerStatus,
  session: 0,
  notice: "",
  /** Unique bytes of each file that reached the console (drives the % bar). */
  sentByFile: new Map<string, number>(),
  /** Byte spans already served per file, merged so repeated reads count once. */
  spans: new Map<string, Span[]>(),
  /** The range being served right now, if any. */
  inFlight: null as { name: string; offset: number; bytes: number } | null,
  activeFile: null as string | null,
  lastActivity: 0,
  totalSent: 0,
  speed: 0,
};

const MAX_LOG_LINES = 500;
const logLines: string[] = [];

const isRunning = () => !["stopped", "error"].includes(state.status);

// ---------------------------------------------------------------------------
// DOM helpers
// ---------------------------------------------------------------------------

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}

function log(message: string) {
  const time = new Date().toLocaleTimeString();
  logLines.push(`[${time}] ${message}`);
  if (logLines.length > MAX_LOG_LINES) logLines.splice(0, logLines.length - MAX_LOG_LINES);
  const pre = $("log");
  pre.textContent = logLines.join("\n");
  pre.scrollTop = pre.scrollHeight;
}

const TOAST_MS = 6000;

/** Shows a short-lived alert above the footer. */
function toast(title: string, detail: string) {
  const item = el("div", "toast");
  item.append(el("p", "toast-title", title), el("p", "toast-detail", detail));
  $("toasts").append(item);
  setTimeout(() => item.remove(), TOAST_MS);
}

// ---------------------------------------------------------------------------
// Rendering (throttled to ~10 fps)
// ---------------------------------------------------------------------------

let renderQueued = false;
function scheduleRender() {
  if (renderQueued) return;
  renderQueued = true;
  setTimeout(() => {
    renderQueued = false;
    render();
  }, 100);
}

const STATUS_VIEW: Record<ServerStatus, { label: string; dot: string }> = {
  stopped: { label: "Stopped", dot: "bg-idle" },
  starting: { label: "Starting…", dot: "bg-warn pulse" },
  waiting: { label: "Waiting for console", dot: "bg-warn pulse" },
  connected: { label: "Connected", dot: "bg-ok" },
  transferring: { label: "Transferring", dot: "bg-busy pulse" },
  error: { label: "Error", dot: "bg-danger" },
};

const DEVICE_VIEW: Record<Device["state"], { label: string; badge: string }> = {
  ready: { label: "Ready", badge: "bg-ok/15 text-ok" },
  busy: { label: "In use by another app", badge: "bg-warn/15 text-warn" },
  wrong_mode: { label: "Open DBI → Run DBIbackend", badge: "bg-idle/20 text-muted" },
};

function render() {
  renderStatus();
  renderEnv();
  renderCompanion();
  renderDevices();
  renderFiles();
  renderFooter();
}

let companionSrc = "";
function renderCompanion() {
  const companion = selectCompanion({
    status: state.status,
    hasFiles: state.files.length > 0,
    envOk: state.env?.ok ?? true,
  });
  const section = $("companion");
  section.dataset.size = companion.size;
  $("companion-title").textContent = companion.title;
  $("companion-text").textContent = companion.text;
  // Only swap the image when the pose changes, never on progress updates.
  if (companion.src !== companionSrc) {
    companionSrc = companion.src;
    const img = $<HTMLImageElement>("companion-img");
    delete img.dataset.missing;
    img.src = companion.src;
  }
}

function renderStatus() {
  const view = STATUS_VIEW[state.status];
  $("status-text").textContent = view.label;
  $("status-dot").className = `size-2 rounded-full ${view.dot}`;
}

function renderEnv() {
  const env = state.env;
  const banner = $("env-banner");
  banner.classList.toggle("hidden", !env || env.ok);
  if (env && !env.ok) {
    const missing = env.missing ?? [];
    $("env-title").textContent = missing.length
      ? `To run Pasarela, install: ${missing.join(", ")}`
      : "Pasarela needs a few things to run";
    $("env-message").textContent = env.message ?? "";
    $("env-hint").textContent = env.hint ?? "";
  }
}

function deviceChip(label: string, detail: string, badge: string, title = ""): HTMLElement {
  const chip = el("span", `chip ${badge}`);
  chip.append(el("span", "", label), el("span", "font-normal opacity-80", detail));
  if (title) chip.title = title;
  return chip;
}

function renderDevices() {
  const container = $("companion-devices");
  container.replaceChildren();
  const note = $("devices-note");
  note.classList.add("hidden");

  if (isRunning()) {
    // While serving, the watcher is paused: report the server's own view.
    const connected = ["connected", "transferring"].includes(state.status);
    container.append(
      connected
        ? deviceChip("Console", "Connected", "bg-ok/15 text-ok")
        : deviceChip("Console", "Not connected yet", "bg-warn/15 text-warn"),
    );
    return;
  }

  if (state.devices.length === 0) {
    container.append(deviceChip("No console", "Connect via USB-C", "bg-idle/15 text-muted"));
    return;
  }

  for (const device of state.devices) {
    const view = DEVICE_VIEW[device.state];
    const name = device.pid === "3000" ? "DBI console" : "Nintendo device";
    const title = `${device.vid}:${device.pid} · bus ${device.id}${device.serial ? ` · ${device.serial}` : ""}`;
    container.append(deviceChip(name, view.label, view.badge, title));
  }

  const ready = state.devices.filter((d) => d.state === "ready").length;
  if (ready > 1) {
    note.textContent = "v1 serves the first console only.";
    note.classList.remove("hidden");
  }
}

function renderFiles() {
  const running = isRunning();
  const list = $("file-list");
  const empty = state.files.length === 0;
  $("drop-empty").classList.toggle("hidden", !empty);
  list.classList.toggle("hidden", empty);
  const totalSize = state.files.reduce((sum, file) => sum + file.size, 0);
  $("files-summary").textContent = empty
    ? ""
    : `${state.files.length} ${state.files.length === 1 ? "file" : "files"} · ${formatBytes(totalSize)}`;
  $("files-lock").classList.toggle("hidden", !running);
  for (const id of ["add-paths", "clear-files"]) {
    $<HTMLButtonElement>(id).disabled = running || (id === "clear-files" && empty);
  }

  list.replaceChildren();
  for (const file of state.files) {
    const sent = state.sentByFile.get(file.name) ?? 0;
    const active = state.activeFile === file.name && state.status === "transferring";

    const row = el("li", `flex items-center gap-3 px-3 py-2 ${active ? "bg-busy/5" : ""}`);
    const dot = file.name.lastIndexOf(".");
    const ext = dot > 0 ? file.name.slice(dot + 1, dot + 5) : "file";
    row.append(el("span", "ext-badge", ext));

    const info = el("div", "min-w-0 flex-1");
    const title = el("p", "truncate text-sm font-medium", file.name);
    title.title = file.path;
    const meta = el("p", "text-xs text-muted", formatBytes(file.size));
    if (sent > 0) meta.textContent += ` · ${formatBytes(sent)} sent`;
    info.append(title, meta);
    if (active) {
      const percent = fileProgress(sent, file.size);
      const bar = el("div", "progress-bar mt-1.5");
      bar.setAttribute("role", "progressbar");
      bar.setAttribute("aria-label", `Sending ${file.name}`);
      bar.setAttribute("aria-valuenow", percent.toFixed(0));
      const fill = el("div", "progress-fill");
      fill.style.width = `${percent}%`;
      bar.append(fill);
      info.append(bar);
      meta.textContent += ` · ${percent.toFixed(0)}%`;
    }

    const remove = el("button", "btn-ghost", "✕");
    remove.title = `Remove ${file.name}`;
    remove.setAttribute("aria-label", `Remove ${file.name}`);
    remove.disabled = running;
    remove.addEventListener("click", () => removeFile(file.name));

    row.append(info, remove);
    list.append(row);
  }
}

function renderFooter() {
  const button = $<HTMLButtonElement>("toggle-server");
  const running = isRunning();
  const control = serverButton({ status: state.status, hasFiles: state.files.length > 0, envOk: !!state.env?.ok });
  button.textContent = control.label;
  button.className = control.variant === "danger" ? "btn-danger" : "btn-primary";
  button.disabled = control.disabled;

  let notice = state.notice;
  let tone = "text-danger";
  if (!notice && !running && state.files.length > 0) {
    if (!state.devices.some((d) => d.state === "ready")) {
      const busy = state.devices.some((d) => d.state === "busy");
      notice = busy ? "⚠ The console is in use by another app." : "No console ready — server will wait.";
      tone = busy ? "text-warn" : "text-muted";
    }
  }
  const noticeEl = $("notice");
  noticeEl.textContent = notice;
  noticeEl.className = `min-w-0 truncate text-xs ${tone}`;
  noticeEl.title = notice;
  $("speed").textContent = `${(state.speed / 1024 / 1024).toFixed(1)} MB/s`;
  $("total").textContent = formatBytes(state.totalSent);
}

// ---------------------------------------------------------------------------
// Navigation
// ---------------------------------------------------------------------------

let currentView: View = "home";

function renderBreadcrumbs() {
  const list = $("breadcrumbs");
  list.replaceChildren();
  for (const crumb of breadcrumbs(currentView)) {
    const item = el("li", "breadcrumb");
    if (crumb.current) {
      const here = el("span", "breadcrumb-current", crumb.label);
      here.setAttribute("aria-current", "page");
      item.append(here);
    } else {
      const link = el("button", "breadcrumb-link", crumb.label);
      link.addEventListener("click", () => showView(crumb.view));
      item.append(link);
    }
    list.append(item);
  }
}

/** Switches between the home screen and the help page. Server state is untouched. */
function showView(view: View) {
  currentView = view;
  $("home-view").classList.toggle("hidden", view !== "home");
  $("help-view").classList.toggle("hidden", view !== "help");
  const helpButton = $("help-open");
  helpButton.classList.toggle("text-ink", view === "help");
  if (view === "help") helpButton.setAttribute("aria-current", "page");
  else helpButton.removeAttribute("aria-current");
  renderBreadcrumbs();
  // Move focus to the new page so keyboard and screen-reader users land in it.
  (view === "help" ? $("help-title") : helpButton).focus();
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T | undefined> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    state.notice = String(error);
    log(`${command} failed: ${error}`);
    scheduleRender();
    return undefined;
  }
}

async function checkEnvironment() {
  state.env = (await call<EnvStatus>("check_environment")) ?? null;
  if (state.env?.ok) log(`Python ${state.env.python} ready`);
  render();
}

async function addPaths(paths: string[]) {
  if (paths.length === 0 || isRunning()) return;
  const files = await call<FileEntry[]>("add_paths", { paths });
  if (files) {
    state.files = files;
    state.notice = "";
  }
  render();
}

async function removeFile(name: string) {
  const files = await call<FileEntry[]>("remove_file", { name });
  if (files) state.files = files;
  render();
}

async function clearFiles() {
  const files = await call<FileEntry[]>("clear_files");
  if (files) state.files = files;
  render();
}

async function pickPaths() {
  const selected = await call<string[]>("pick_paths");
  if (selected) await addPaths(selected);
}

async function toggleServer() {
  if (state.status === "starting") return;
  if (isRunning()) {
    await call("stop_server");
    return;
  }
  state.notice = "";
  state.sentByFile.clear();
  state.spans.clear();
  state.inFlight = null;
  state.totalSent = 0;
  state.status = "starting";
  render();
  const session = await call<number>("start_server");
  if (session === undefined) {
    state.status = "stopped";
  } else {
    state.session = session;
    log(`Server started (${state.files.length} files)`);
  }
  render();
}

// ---------------------------------------------------------------------------
// Events from the Rust core
// ---------------------------------------------------------------------------

function handleDbiEvent({ session, payload }: DbiEventEnvelope) {
  // Session ids grow monotonically. Drop late events from older sessions, and adopt a
  // newer one only while starting (its first events can beat the start_server reply).
  if (session < state.session) return;
  if (session > state.session) {
    if (state.status !== "starting") return;
    state.session = session;
  }

  switch (payload.event) {
    case "ready":
    case "waiting":
      state.status = "waiting";
      break;
    case "connected":
      state.status = "connected";
      state.notice = "";
      log("Console connected");
      break;
    case "list":
      log(`Console listed ${payload.count} files`);
      break;
    case "range":
      state.status = "transferring";
      state.activeFile = payload.name;
      state.lastActivity = Date.now();
      state.inFlight = { name: payload.name, offset: payload.offset, bytes: 0 };
      break;
    case "progress": {
      const range = state.inFlight;
      if (!range || range.name !== payload.name) break;
      // Footer traffic counts every byte sent; the file % counts each byte once.
      state.totalSent += Math.max(0, payload.bytes - range.bytes);
      range.bytes = payload.bytes;
      state.lastActivity = Date.now();
      const spans = addSpan(state.spans.get(payload.name) ?? [], range.offset, range.offset + payload.bytes);
      state.sentByFile.set(payload.name, coveredBytes(spans));
      break;
    }
    case "range_done": {
      // Stay "transferring": the next range usually follows within milliseconds.
      // The ticker below ends the transfer after a quiet period.
      const range = state.inFlight;
      if (range && range.name === payload.name) {
        const spans = addSpan(state.spans.get(payload.name) ?? [], range.offset, range.offset + payload.size);
        state.spans.set(payload.name, spans);
        state.sentByFile.set(payload.name, coveredBytes(spans));
      }
      state.inFlight = null;
      state.lastActivity = Date.now();
      break;
    }
    case "file_done":
      state.sentByFile.set(payload.name, Math.max(state.sentByFile.get(payload.name) ?? 0, payload.size));
      log(`Sent ${payload.name} completely (${formatBytes(payload.size)})`);
      // The adapter only knows the bytes arrived; DBI decides whether the install succeeds.
      toast(`✓ ${payload.name} sent`, "Check the console for the install result.");
      break;
    case "disconnected":
      state.status = "waiting";
      log("Console disconnected");
      break;
    case "exit":
      state.status = "waiting";
      log("Console closed the DBI backend");
      break;
    case "error":
      state.notice = payload.message;
      log(`Error: ${payload.message}`);
      break;
    case "fatal":
      state.status = "error";
      state.notice = payload.message;
      log(`Fatal: ${payload.message}`);
      break;
    case "stopped":
      state.activeFile = null;
      if (payload.expected) {
        state.status = "stopped";
        log("Server stopped");
      } else {
        state.status = "error";
        state.notice = state.notice || `Stopped unexpectedly (code ${payload.code ?? "?"})`;
        log(`Server stopped unexpectedly (code ${payload.code ?? "?"})`);
      }
      break;
    case "log":
      log(payload.message);
      break;
  }
  // A range interrupted by a disconnect, exit or stop never finishes: drop it.
  if (state.status !== "transferring" && state.status !== "connected") {
    state.inFlight = null;
    state.activeFile = null;
  }
  scheduleRender();
}

let lastTotal = 0;
setInterval(() => {
  state.speed = state.totalSent - lastTotal;
  lastTotal = state.totalSent;
  if (state.status === "transferring" && transferEnded(state.lastActivity, Date.now(), state.inFlight !== null)) {
    state.status = "connected";
    state.activeFile = null;
  }
  if (isRunning() || state.speed !== 0) scheduleRender();
}, 1000);

// ---------------------------------------------------------------------------
// Boot
// ---------------------------------------------------------------------------

window.addEventListener("DOMContentLoaded", async () => {
  $("add-paths").addEventListener("click", pickPaths);
  // Missing artwork must never break the layout: keep the text, hide the image.
  $<HTMLImageElement>("companion-img").addEventListener("error", (event) => {
    (event.currentTarget as HTMLImageElement).dataset.missing = "";
  });
  $("clear-files").addEventListener("click", clearFiles);
  $("toggle-server").addEventListener("click", toggleServer);
  $("env-retry").addEventListener("click", checkEnvironment);
  $("help-open").addEventListener("click", () => showView("help"));
  $("help-back").addEventListener("click", () => showView("home"));
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && currentView !== "home") showView("home");
  });
  $("help-issues").addEventListener("click", () => call("open_link", { target: "issues" }));
  $("help-repo").addEventListener("click", () => call("open_link", { target: "repo" }));
  $("help-log").addEventListener("click", () => call("reveal_log_file"));
  getVersion()
    .then((version) => ($("app-version").textContent = `v${version}`))
    .catch(() => undefined);
  $("env-copy").addEventListener("click", () => navigator.clipboard.writeText(state.env?.hint ?? ""));

  const dropZone = $("drop-zone");
  await getCurrentWebview().onDragDropEvent(({ payload }) => {
    const hovering = payload.type === "enter" || payload.type === "over";
    dropZone.classList.toggle("border-accent", hovering && !isRunning());
    dropZone.classList.toggle("bg-accent/5", hovering && !isRunning());
    if (payload.type === "drop") addPaths(payload.paths);
  });

  await listen<DbiEventEnvelope>("dbi-event", ({ payload }) => handleDbiEvent(payload));
  await listen<{ items: Device[] }>("devices-event", ({ payload }) => {
    state.devices = payload.items;
    scheduleRender();
  });

  state.files = (await call<FileEntry[]>("list_files")) ?? [];
  state.devices = (await call<Device[]>("list_devices")) ?? [];
  await checkEnvironment();
});
