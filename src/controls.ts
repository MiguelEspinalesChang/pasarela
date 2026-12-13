import type { ServerStatus } from "./types";

export interface ServerButton {
  label: string;
  variant: "primary" | "danger";
  disabled: boolean;
}

/** State of the Start/Stop button. Pure so it can be unit tested. */
export function serverButton({
  status,
  hasFiles,
  envOk,
}: {
  status: ServerStatus;
  hasFiles: boolean;
  envOk: boolean;
}): ServerButton {
  // Until start_server returns, Rust has not registered the server yet,
  // so a stop request in this window would be lost.
  if (status === "starting") return { label: "Starting…", variant: "danger", disabled: true };
  if (status !== "stopped" && status !== "error") return { label: "Stop", variant: "danger", disabled: false };
  return { label: status === "error" ? "Retry" : "Start", variant: "primary", disabled: !hasFiles || !envOk };
}
