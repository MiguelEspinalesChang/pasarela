/** Short-lived alert shown above the footer. */
import { $, el } from "../ui/dom";

const TOAST_MS = 6000;

export function toast(title: string, detail: string) {
  const item = el("div", "toast");
  item.append(el("p", "toast-title", title), el("p", "toast-detail", detail));
  $("toasts").append(item);
  setTimeout(() => item.remove(), TOAST_MS);
}
