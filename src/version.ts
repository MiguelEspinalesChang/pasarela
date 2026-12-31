/** Version and build date shown in the UI. The date is fixed by Vite at build time. */

/** Local calendar day as YYYY-MM-DD. */
export function buildDate(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** For example `v1.0.0-beta.2 · built 2026-12-31`. */
export function versionLabel(version: string, date: string, dev: boolean): string {
  return `v${version} · ${dev ? "development build" : `built ${date}`}`;
}
