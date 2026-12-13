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

/**
 * A real transfer reads ranges in order and stays at one span; a peer sending scattered
 * tiny ranges must not be able to grow this list (and the work per event) without limit.
 * Matches MAX_SPANS in the adapter.
 */
export const MAX_SPANS = 1024;

/**
 * Merges [start, end) into sorted, non-overlapping spans (a new array). Empty ranges are
 * ignored; a range that would create fragment number MAX_SPANS + 1 is dropped.
 */
export function addSpan(spans: Span[], start: number, end: number): Span[] {
  if (end <= start) return spans;
  // Spans touching or overlapping [start, end) are those from lo to hi - 1.
  let lo = 0;
  while (lo < spans.length && spans[lo][1] < start) lo++;
  let hi = lo;
  while (hi < spans.length && spans[hi][0] <= end) hi++;
  if (lo === hi && spans.length >= MAX_SPANS) return spans;
  if (lo < hi) {
    start = Math.min(start, spans[lo][0]);
    end = Math.max(end, spans[hi - 1][1]);
  }
  return [...spans.slice(0, lo), [start, end], ...spans.slice(hi)];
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
