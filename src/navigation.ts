/** Top-level screens of the app. */
export type View = "home" | "help";

export interface Crumb {
  label: string;
  view: View;
  current: boolean;
}

const LABELS: Record<View, string> = { home: "Home", help: "Help & thanks" };

/** Breadcrumb trail for a view: always starts at Home, the last crumb is the current page. */
export function breadcrumbs(view: View): Crumb[] {
  const trail: View[] = view === "home" ? ["home"] : ["home", view];
  return trail.map((item, index) => ({
    label: LABELS[item],
    view: item,
    current: index === trail.length - 1,
  }));
}
