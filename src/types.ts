export interface FileEntry {
  name: string;
  path: string;
  size: number;
}

export type DeviceState = "ready" | "busy" | "wrong_mode";

export interface Device {
  id: string;
  vid: string;
  pid: string;
  state: DeviceState;
  serial: string | null;
}

export interface EnvStatus {
  ok: boolean;
  python?: string;
  message?: string;
  hint?: string;
  /** What to install, in install order, e.g. ["libusb", "pyusb"]. */
  missing?: string[];
}

/** Events forwarded by the Rust core from the adapter (plus `stopped` and `log`). */
export type DbiEvent =
  | { event: "ready"; count: number }
  | { event: "waiting" }
  | { event: "connected" }
  | { event: "list"; count: number }
  | { event: "range"; name: string; offset: number; size: number }
  | { event: "progress"; name: string; bytes: number }
  | { event: "range_done"; name: string; size: number }
  | { event: "file_done"; name: string; size: number }
  | { event: "disconnected" }
  | { event: "exit" }
  | { event: "error"; message: string }
  | { event: "fatal"; message: string }
  | { event: "stopped"; code: number | null; expected: boolean }
  | { event: "log"; message: string };

export interface DbiEventEnvelope {
  session: number;
  payload: DbiEvent;
}

export type ServerStatus = "stopped" | "starting" | "waiting" | "connected" | "transferring" | "error";

/** MTP storage (SD card, NAND, ...). Ids are strings: they are u64 in Rust. */
export interface MtpStorage {
  id: string;
  name: string;
  free: number;
  total: number;
  /** Accepts uploads, deletes and renames. */
  writable: boolean;
}

/** What the console says it supports over MTP. */
export interface MtpCapabilities {
  upload: boolean;
  delete: boolean;
  rename: boolean;
  move: boolean;
  copy: boolean;
  create_folder: boolean;
}

export interface MtpConnection {
  model: string;
  storages: MtpStorage[];
  capabilities: MtpCapabilities;
}

export interface MtpEntry {
  handle: string;
  name: string;
  folder: boolean;
  size: number;
}
