import type { ServerStatus } from "./types";

export type Pose = "welcome" | "connecting" | "sharing" | "error";

export interface Companion {
  pose: Pose;
  size: "large" | "compact";
  title: string;
  text: string;
  src: string;
}

export interface CompanionInput {
  status: ServerStatus;
  hasFiles: boolean;
  envOk: boolean;
}

const RUNNING: ServerStatus[] = ["starting", "waiting", "connected", "transferring"];

function companion(pose: Pose, size: Companion["size"], title: string, text: string): Companion {
  return { pose, size, title, text, src: `/mascot/pasarela-${pose}.png` };
}

/**
 * Chooses the mascot pose and helper copy from the real app state.
 * Artwork follows state only; it never signals progress or success on its own.
 */
export function selectCompanion({ status, hasFiles, envOk }: CompanionInput): Companion {
  // A missing environment only matters while nothing is running.
  if (!envOk && !RUNNING.includes(status)) {
    return companion("error", "compact", "Setup needed", "Install the requirements shown above, then check again.");
  }

  switch (status) {
    case "starting":
      return companion("connecting", "compact", "Starting…", "Preparing the USB file bridge.");
    case "waiting":
      return companion("connecting", "compact", "Waiting for console", "Connect via USB-C and open DBIbackend.");
    case "connected":
      return companion("welcome", "compact", "Connected", "Waiting for the console to request files.");
    case "transferring":
      return companion("sharing", "compact", "Sending files…", "Keep your console connected.");
    case "error":
      return companion("error", "compact", "Something went wrong", "Check the message below, then retry.");
    case "stopped":
      return hasFiles
        ? companion("welcome", "compact", "Ready when you are", "Start sharing when your files are ready.")
        : companion("welcome", "large", "Welcome to Pasarela", "Add files or folders to get started.");
  }
}

/**
 * Mascot for the Browse SD (MTP) tab: the cable pose before connecting, the magnifying
 * glass while browsing, and the error pose when connecting failed. Sizes mirror Install:
 * large while idle, compact once there is content to look at.
 */
export function browseMascot({ connected, error }: { connected: boolean; error: boolean }): {
  src: string;
  size: Companion["size"];
} {
  if (connected) return { src: "/mascot/pasarela-browse-explore.png", size: "compact" };
  const src = error ? "/mascot/pasarela-error.png" : "/mascot/pasarela-browse-connect.png";
  return { src, size: "large" };
}
