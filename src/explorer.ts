/** Pure helpers for the MTP folder browser. */

/** One opened folder: its MTP handle (as a string, see mtp.rs) and its name. */
export interface Folder {
  handle: string;
  name: string;
}

/** Opens `folder` inside the current path. */
export function enter(path: Folder[], folder: Folder): Folder[] {
  return [...path, folder];
}

/** Goes back to depth `depth` (0 = storage root). Out-of-range depths are clamped. */
export function upTo(path: Folder[], depth: number): Folder[] {
  return path.slice(0, Math.max(0, Math.min(depth, path.length)));
}

/** Handle of the folder being shown, or null for the storage root. */
export function currentParent(path: Folder[]): string | null {
  return path.length === 0 ? null : path[path.length - 1].handle;
}

/** Display path such as `1: SD Card / apps / dbi`. */
export function pathLabel(storage: string, path: Folder[]): string {
  return [storage, ...path.map((folder) => folder.name)].join(" / ");
}

/** What the MTP backend returns for one folder (see `Listing` in mtp.rs). */
export interface Listing {
  entries: { handle: string; name: string; folder: boolean; size: number }[];
  /** Objects the console listed but whose details could not be read. */
  skipped: number;
  /** True when the folder has more entries than were returned. */
  truncated: boolean;
}

/** Warning for a partial listing, or "" when the folder is shown in full. */
export function listingNotice(listing: Listing): string {
  const parts: string[] = [];
  if (listing.truncated) {
    parts.push(`Showing the first ${listing.entries.length} items only: this folder has more.`);
  }
  if (listing.skipped === 1) parts.push("1 item could not be read and is not shown.");
  else if (listing.skipped > 1) parts.push(`${listing.skipped} items could not be read and are not shown.`);
  return parts.join(" ");
}

type Entry = Listing["entries"][number];

/** Entries of the open folder whose name contains `query` (case-insensitive). */
export function filterEntries<T extends { name: string }>(entries: T[], query: string): T[] {
  const needle = query.trim().toLowerCase();
  return needle ? entries.filter((entry) => entry.name.toLowerCase().includes(needle)) : entries;
}

/** Items cut for a later paste (a move on the console). */
export interface Clipboard {
  storage: string;
  /** Folder they were cut from (null = storage root). */
  parent: string | null;
  items: Folder[];
}

/**
 * Paste is possible with something cut, into a writable storage, into another folder, and
 * never into a cut folder itself or one of its subfolders.
 */
export function canPaste(
  clipboard: Clipboard | null,
  storage: { id: string; writable: boolean } | null,
  path: Folder[],
): boolean {
  if (!clipboard || clipboard.items.length === 0 || !storage?.writable) return false;
  if (clipboard.storage !== storage.id) return true;
  if (clipboard.parent === currentParent(path)) return false;
  const cut = new Set(clipboard.items.map((item) => item.handle));
  return !path.some((folder) => cut.has(folder.handle));
}

/** Progress report sent by the Rust core (`mtp-progress`). */
export interface TransferProgress {
  name: string;
  done_bytes: number;
  total_bytes: number;
  done_files: number;
  total_files: number;
}

export function progressLabel(verb: string, p: TransferProgress): string {
  if (!p.name || p.total_files === 0) return `${verb}…`;
  const percent = p.total_bytes > 0 ? Math.floor((p.done_bytes / p.total_bytes) * 100) : 0;
  const current = Math.min(p.done_files + 1, p.total_files);
  return `${verb} ${p.name} · ${current} of ${p.total_files} · ${percent}%`;
}

/** Result of one file operation (see `Summary` in mtp_files.rs). */
export interface Summary {
  done: number;
  bytes: number;
  skipped: string[];
}

export function summaryLabel(verb: string, summary: Summary): string {
  const items = `${summary.done} item${summary.done === 1 ? "" : "s"}`;
  const skipped = summary.skipped.length
    ? ` ${summary.skipped.length} skipped: ${summary.skipped.join("; ")}`
    : "";
  return `${verb} ${items}.${skipped}`;
}

/** The volume opened by default: the largest one, the first on a tie. */
export function defaultStorage<T extends { total: number }>(storages: T[]): T | undefined {
  return storages.reduce<T | undefined>((best, s) => (!best || s.total > best.total ? s : best), undefined);
}

/** Last path segment of a Mac path (trailing slash ignored). */
function baseName(path: string): string {
  return path.replace(/\/+$/, "").split("/").pop() ?? path;
}

/** Names of picked Mac items that the open folder already has (letter case ignored). */
export function clashes(paths: string[], entries: { name: string }[]): string[] {
  const here = new Set(entries.map((entry) => entry.name.toLowerCase()));
  return paths.map(baseName).filter((name) => here.has(name.toLowerCase()));
}

const KINDS: [RegExp, string][] = [
  [/\.(nsp|nsz|xci|xcz|zip|rar|7z|iso|z64|n64|gcz|rvz|wbfs|cia|3ds)$/i, "file-archive"],
  [/\.(txt|md|ini|cfg|conf|toml|yaml|yml)$/i, "file-text"],
  [/\.(bin|nro|nso|nca|elf|exe|kip|ovl)$/i, "file-binary"],
  [/\.json$/i, "file-json"],
  [/\.(dat|db|sav|sqlite)$/i, "file-data"],
  [/\.log$/i, "file-log"],
  [/\.(png|jpe?g|bmp|gif|webp|heic)$/i, "file-image"],
  [/\.(mp4|mov|webm|mkv|avi)$/i, "file-video"],
  [/\.(mp3|wav|ogg|flac|m4a|bfstm)$/i, "file-audio"],
  [/\.(py|js|ts|sh|xml|html|css|lua)$/i, "file-code"],
  [/\.(key|keys|pem|cert|crt|tik)$/i, "file-key"],
];

/** Icon family for a file name, from its extension. */
export function fileKind(name: string): string {
  return KINDS.find(([pattern]) => pattern.test(name))?.[1] ?? "file";
}

/** A volume search result, as `mtp_search` returns it. */
export interface Hit {
  handle: string;
  name: string;
  folder: boolean;
  size: number;
  /** Folders from the volume root to the one holding the item. */
  path: Folder[];
}

/** The folder path to open so a search result is on screen. */
export function hitPath(hit: Pick<Hit, "path">): Folder[] {
  return hit.path.map(({ handle, name }) => ({ handle, name }));
}

/** Where an upload lands: connection session, volume and folder (null = volume root). */
export interface Destination {
  session: number;
  storage: string;
  parent: string | null;
}

/** True when `now` is still exactly the destination the user answered for. */
export function sameDestination(asked: Destination, now: Destination | null): boolean {
  return (
    now !== null &&
    asked.session === now.session &&
    asked.storage === now.storage &&
    asked.parent === now.parent
  );
}

export type { Entry };
