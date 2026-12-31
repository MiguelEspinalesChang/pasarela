/** The in-window log shared by every screen (also mirrored to a file by the Rust core). */
import { $ } from "./dom";

const MAX_LOG_LINES = 500;
const lines: string[] = [];

export function log(message: string) {
  const time = new Date().toLocaleTimeString();
  lines.push(`[${time}] ${message}`);
  if (lines.length > MAX_LOG_LINES) lines.splice(0, lines.length - MAX_LOG_LINES);
  const pre = $("log");
  pre.textContent = lines.join("\n");
  pre.scrollTop = pre.scrollHeight;
}
