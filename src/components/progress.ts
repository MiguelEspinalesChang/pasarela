/** A labelled progress row: text plus a determinate bar. */

export interface ProgressView {
  show(text: string, fraction: number | null): void;
  hide(): void;
}

export function progressView(root: HTMLElement, text: HTMLElement, fill: HTMLElement): ProgressView {
  return {
    show(label, fraction) {
      root.classList.remove("hidden");
      text.textContent = label;
      fill.style.width = fraction === null ? "100%" : `${Math.round(fraction * 100)}%`;
      fill.classList.toggle("pulse", fraction === null);
    },
    hide() {
      root.classList.add("hidden");
      fill.style.width = "0%";
    },
  };
}
