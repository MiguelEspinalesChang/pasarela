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

/** Display path such as `1: SD Card / switch / dbi`. */
export function pathLabel(storage: string, path: Folder[]): string {
  return [storage, ...path.map((folder) => folder.name)].join(" / ");
}
