/** Breadcrumb trail: every crumb but the last is a button. */
import { el } from "../ui/dom";

export interface Crumb {
  label: string;
  onSelect?: () => void;
}

export function renderBreadcrumbs(
  list: HTMLElement,
  crumbs: Crumb[],
  { disabled = false, current = "page" }: { disabled?: boolean; current?: "page" | "location" } = {},
) {
  list.replaceChildren();
  crumbs.forEach((crumb, index) => {
    const item = el("li", "breadcrumb");
    if (index === crumbs.length - 1 || !crumb.onSelect) {
      const here = el("span", "breadcrumb-current", crumb.label);
      here.setAttribute("aria-current", current);
      item.append(here);
    } else {
      const link = el("button", "breadcrumb-link", crumb.label);
      link.disabled = disabled;
      link.addEventListener("click", crumb.onSelect);
      item.append(link);
    }
    list.append(item);
  });
}
