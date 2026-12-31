/** Top-level screens of the app. `home` is the DBIbackend install screen. */
export type View = "home" | "mtp" | "help";

/** Screens reachable from the protocol tab bar; each one is a separate protocol. */
export type Tab = Exclude<View, "help">;

export interface Crumb {
  label: string;
  view: View;
  current: boolean;
}

export interface TabInfo {
  view: Tab;
  label: string;
  protocol: string;
}

/** The two protocols, kept apart so one never affects the other. */
export const TABS: TabInfo[] = [
  { view: "home", label: "Install", protocol: "DBIbackend" },
  { view: "mtp", label: "Browse SD", protocol: "MTP" },
];

const LABELS: Record<View, string> = { home: "Home", mtp: "Browse SD (MTP)", help: "Help & thanks" };

/** Breadcrumb trail for a view: always starts at Home, the last crumb is the current page. */
export function breadcrumbs(view: View): Crumb[] {
  const trail: View[] = view === "home" ? ["home"] : ["home", view];
  return trail.map((item, index) => ({
    label: LABELS[item],
    view: item,
    current: index === trail.length - 1,
  }));
}
