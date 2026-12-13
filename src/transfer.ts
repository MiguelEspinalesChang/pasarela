/**
 * DBI asks for files in 1 MiB ranges, many per second. Treat a burst of ranges as one
 * transfer so the UI does not flip between "connected" and "transferring" on every range.
 */
export const TRANSFER_IDLE_MS = 2000;

/** True once no range is in flight and none has been seen for the idle window. */
export function transferEnded(lastActivity: number, now: number, inFlight = false): boolean {
  return !inFlight && now - lastActivity >= TRANSFER_IDLE_MS;
}

/** Half-open byte interval [start, end). */
export type Span = [number, number];

/** Merges [start, end) into sorted, non-overlapping spans (a new array). */
export function addSpan(spans: Span[], start: number, end: number): Span[] {
  const merged: Span[] = [];
  for (const [s, e] of [...spans, [start, end] as Span].sort((a, b) => a[0] - b[0])) {
    const last = merged[merged.length - 1];
    if (last && s <= last[1]) last[1] = Math.max(last[1], e);
    else merged.push([s, e]);
  }
  return merged;
}

/** Unique bytes covered by merged spans: repeated reads never count twice. */
export function coveredBytes(spans: Span[]): number {
  return spans.reduce((sum, [s, e]) => sum + (e - s), 0);
}

/** Percentage (0-100) of a file already sent. */
export function fileProgress(sent: number, size: number): number {
  if (size <= 0) return 0;
  return Math.min(100, Math.max(0, (sent / size) * 100));
}
