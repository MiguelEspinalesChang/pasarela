/**
 * UI icons: original drawings made for Pasarela with Codex (sources in `assets/icons/`).
 * Built with the DOM API from path data, so no markup string is ever parsed.
 */

import { fileKind } from "../explorer";

const NS = "http://www.w3.org/2000/svg";

const ICONS = {
  "cancel": { fill: false, paths: ["M5.5 5.5l13 13m0-13-13 13"] },
  "cut": { fill: false, paths: ["M9 7.2a2.7 2.7 0 1 1-5.4 0 2.7 2.7 0 0 1 5.4 0Z", "M9 16.8a2.7 2.7 0 1 1-5.4 0 2.7 2.7 0 0 1 5.4 0Z", "M8.3 9 20 20M8.3 15 20 4"] },
  "delete": { fill: false, paths: ["M3.5 6.5h17M9 6.5V4.2c0-.7.5-1.2 1.2-1.2h3.6c.7 0 1.2.5 1.2 1.2v2.3", "M5.5 6.5l.8 12.6c.1 1.1.9 1.9 2 1.9h7.4c1.1 0 1.9-.8 2-1.9l.8-12.6", "M9.5 10.5l.3 6.5m4.7-6.5-.3 6.5"] },
  "download": { fill: false, paths: ["M12 3.5V15m-4-4 4 4 4-4", "M4 14v4.5c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V14"] },
  "file": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20"] },
  "file-archive": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M8.5 3v2h2v2h-2v2h2v2", "M8.2 14h2.6v3H8.2Z"] },
  "file-audio": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M13.5 16.5v-5.7l3 1.2", "M13.5 16.5c0 1.1-1 2-2.2 2-1.1 0-1.8-.6-1.8-1.5 0-1.1 1-2 2.2-2 1.1 0 1.8.6 1.8 1.5Z"] },
  "file-binary": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M10.5 13.2v3.6c0 .8-.6 1.4-1.4 1.4H9c-.8 0-1.4-.6-1.4-1.4v-3.6c0-.8.6-1.4 1.4-1.4h.1c.8 0 1.4.6 1.4 1.4Z", "M14 13l1.5-1.2v6.4m-1.5 0h3"] },
  "file-code": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M10 12l-3 3 3 3m4-6 3 3-3 3"] },
  "file-data": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M16 12.5c0 .7-1.8 1.3-4 1.3s-4-.6-4-1.3 1.8-1.3 4-1.3 4 .6 4 1.3Z", "M8 12.5v4.8c0 .7 1.8 1.3 4 1.3s4-.6 4-1.3v-4.8M8 15c0 .7 1.8 1.3 4 1.3s4-.6 4-1.3"] },
  "file-image": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M7.5 18l3.2-4 2.2 2.5 1.6-1.8 2 3.3", "M16 12.2a1 1 0 1 1-2 0 1 1 0 0 1 2 0Z"] },
  "file-json": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M10 11.5h-.5c-.8 0-1.3.5-1.3 1.3v.7c0 .8-.4 1.3-1.2 1.5.8.2 1.2.7 1.2 1.5v.7c0 .8.5 1.3 1.3 1.3h.5", "M14 11.5h.5c.8 0 1.3.5 1.3 1.3v.7c0 .8.4 1.3 1.2 1.5-.8.2-1.2.7-1.2 1.5v.7c0 .8-.5 1.3-1.3 1.3H14"] },
  "file-key": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M12 13.5a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 0 1 4.4 0Z", "M11.4 15.1l4.6 3.4m-2-1.5 1.3-1.7"] },
  "file-log": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M7.5 12h3m-3 3h2m-2 3h2", "M17.5 15a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z", "M14.5 13.5V15l1 .7"] },
  "file-text": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M8 12h8m-8 3h8m-8 3h5"] },
  "file-video": { fill: false, paths: ["M13.5 3H6.2C5 3 4 4 4 5.2v13.6C4 20 5 21 6.2 21h11.6c1.2 0 2.2-1 2.2-2.2V9.5L13.5 3Z", "M13.5 3v4.8c0 .9.8 1.7 1.7 1.7H20", "M9.5 11.5l7 3.5-7 3.5v-7Z"] },
  "folder": { fill: true, paths: ["M4 5h5.1c.6 0 1 .2 1.4.6L12.9 8H20c1.1 0 2 .9 2 2v8c0 1.1-.9 2-2 2H4c-1.1 0-2-.9-2-2V7c0-1.1.9-2 2-2Z"] },
  "folder-open": { fill: true, paths: ["M4 5h5.1c.6 0 1 .2 1.4.6L12.9 8H20c1.1 0 2 .9 2 2H6.6c-1.2 0-2.2.8-2.5 2L2 19V7c0-1.1.9-2 2-2Z", "M6.8 11.5H21c.7 0 1.1.5.9 1.2l-1.7 5.9c-.2.8-.9 1.4-1.8 1.4H3.5l2.1-7.5c.2-.6.6-1 1.2-1Z"] },
  "info": { fill: false, paths: ["M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z", "M12 7.2v.3m-1.5 3.3H12v6m-1.5 0h3"] },
  "paste": { fill: false, paths: ["M8.5 5H6c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2h-2.5", "M10 3h4c.8 0 1.5.7 1.5 1.5V7h-7V4.5C8.5 3.7 9.2 3 10 3Z", "M8.5 12h7m-7 4h5"] },
  "refresh": { fill: false, paths: ["M20.3 10a8.5 8.5 0 0 0-14.5-4L3.5 8.5m0-4.8v4.8h4.8", "M3.7 14a8.5 8.5 0 0 0 14.5 4l2.3-2.5m0 4.8v-4.8h-4.8"] },
  "sd-card": { fill: false, paths: ["M9 3h8.8c1.2 0 2.2 1 2.2 2.2v13.6c0 1.2-1 2.2-2.2 2.2H6.2C5 21 4 20 4 18.8V8l5-5Z", "M10 6v3m3.5-3v3M17 6v3", "M8 14h8v4H8Z"] },
  "search": { fill: false, paths: ["M17.5 10.5a7 7 0 1 1-14 0 7 7 0 0 1 14 0Z", "M15.5 15.5 21 21"] },
  "upload": { fill: false, paths: ["M12 15V3.5m-4 4 4-4 4 4", "M4 14v4.5c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V14"] },
  "usb": { fill: false, paths: ["M8 9V5c0-1.1.9-2 2-2h4c1.1 0 2 .9 2 2v4", "M6 9h12v6.5c0 1.4-1.1 2.5-2.5 2.5h-7C7.1 18 6 16.9 6 15.5V9Z", "M10.5 6h3M12 18v3"] },
  "volume": { fill: false, paths: ["M5.8 5h12.4c.8 0 1.4.5 1.6 1.3l1.2 4.2V18c0 1.1-.9 2-2 2H5c-1.1 0-2-.9-2-2v-7.5l1.2-4.2C4.4 5.5 5 5 5.8 5Z", "M3 10.5h18", "M6.5 15h3m7.5 0h.5"] },
  "volume-locked": { fill: false, paths: ["M5.8 5h12.4c.8 0 1.4.5 1.6 1.3l1.2 4.2V18c0 1.1-.9 2-2 2H5c-1.1 0-2-.9-2-2v-7.5l1.2-4.2C4.4 5.5 5 5 5.8 5Z", "M3 10.5h18", "M6.5 15h3", "M14 14v-1.5a2 2 0 0 1 4 0V14", "M13 14h6v4h-6Z"] },
} as const;

export type IconName = keyof typeof ICONS;

export function icon(name: IconName, className = ""): SVGSVGElement {
  const spec = ICONS[name];
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", `icon ${className}`.trim());
  if (spec.fill) {
    svg.setAttribute("fill", "currentColor");
  } else {
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "1.75");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
  }
  for (const d of spec.paths) {
    const path = document.createElementNS(NS, "path");
    path.setAttribute("d", d);
    svg.append(path);
  }
  return svg;
}

/** Puts an icon before a button's label (once). */
export function withIcon(button: HTMLElement, name: IconName) {
  if (button.querySelector("svg")) return;
  button.prepend(icon(name));
}

const isIcon = (name: string): name is IconName => name in ICONS;

/** Icon for a file list row: folders, or the file family from its extension. */
export function entryIcon(name: string, folder: boolean): SVGSVGElement {
  if (folder) return icon("folder", "icon-folder");
  const kind = fileKind(name);
  return icon(isIcon(kind) ? kind : "file", "icon-file");
}
