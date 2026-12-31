/**
 * File list with checkboxes: a click on a row selects it, a click on a folder name (or a
 * double click on its row) opens it. Rows are rebuilt only by `setRows`; selection changes
 * only toggle classes, so big folders stay smooth.
 */
import { el, formatBytes } from "../ui/dom";
import { entryIcon } from "./icons";

export interface FileRow {
  handle: string;
  name: string;
  folder: boolean;
  size: number;
  /** A file row that opens like a folder (e.g. a search result). */
  openable?: boolean;
}

export interface FileList {
  setRows(rows: FileRow[], emptyText: string): void;
  readonly selected: ReadonlySet<string>;
  setSelected(handles: Iterable<string>): void;
  setDisabled(disabled: boolean): void;
  /** Turns a row's name into a text field; Enter commits, Esc or blur cancels. */
  editName(handle: string, onCommit: (name: string) => void): void;
  /** Scrolls a row into view. */
  reveal(handle: string): void;
}

/** Extra line under a name, e.g. a search result's folder. */
export interface FileRowWithDetail extends FileRow {
  detail?: string;
}

export function fileList(
  list: HTMLElement,
  { onOpen, onSelectionChange }: {
    onOpen: (row: FileRow) => void;
    onSelectionChange: (selected: ReadonlySet<string>) => void;
  },
): FileList {
  let selected = new Set<string>();
  const rows = new Map<string, { item: HTMLElement; box: HTMLInputElement; label: HTMLElement }>();

  const paint = () => {
    for (const [handle, { item, box }] of rows) {
      const on = selected.has(handle);
      item.classList.toggle("is-selected", on);
      item.setAttribute("aria-selected", String(on));
      box.checked = on;
    }
  };
  const toggle = (handle: string) => {
    if (selected.has(handle)) selected.delete(handle);
    else selected.add(handle);
    paint();
    onSelectionChange(selected);
  };

  return {
    setRows(entries: FileRowWithDetail[], emptyText) {
      rows.clear();
      list.replaceChildren();
      // Keep only selections that are still visible.
      const visible = new Set(entries.map((e) => e.handle));
      selected = new Set([...selected].filter((h) => visible.has(h)));
      if (entries.length === 0) {
        list.append(el("li", "file-empty", emptyText));
      }
      for (const entry of entries) {
        const item = el("li", "file-row");
        item.setAttribute("role", "option");
        const box = el("input", "checkbox");
        box.type = "checkbox";
        box.setAttribute("aria-label", `Select ${entry.name}`);
        box.addEventListener("click", (event) => {
          event.stopPropagation();
          toggle(entry.handle);
        });

        const name = el("span", "file-name");
        name.append(entryIcon(entry.name, entry.folder));
        if (entry.folder || entry.openable) {
          const open = el("button", "file-open", entry.name);
          open.title = entry.folder ? `Open ${entry.name}` : `Show ${entry.name} in its folder`;
          open.addEventListener("click", (event) => {
            event.stopPropagation();
            onOpen(entry);
          });
          name.append(open);
          item.addEventListener("dblclick", () => onOpen(entry));
        } else {
          name.append(el("span", "truncate", entry.name));
        }
        const label = name.lastElementChild as HTMLElement;
        if (entry.detail) {
          const text = el("span", "file-text");
          text.append(label, el("span", "file-detail", entry.detail));
          name.append(text);
        }
        name.title = entry.detail ? `${entry.detail} / ${entry.name}` : entry.name;

        const size = el("span", "file-size", entry.folder ? "—" : formatBytes(entry.size));
        item.append(box, name, size);
        item.addEventListener("click", () => toggle(entry.handle));
        rows.set(entry.handle, { item, box, label });
        list.append(item);
      }
      paint();
      onSelectionChange(selected);
    },
    get selected() {
      return selected;
    },
    setSelected(handles) {
      selected = new Set(handles);
      paint();
      onSelectionChange(selected);
    },
    editName(handle, onCommit) {
      const row = rows.get(handle);
      if (!row) return;
      const original = row.label.textContent ?? "";
      const input = el("input", "file-rename");
      input.value = original;
      input.setAttribute("aria-label", `New name for ${original}`);
      input.spellcheck = false;
      let finished = false;
      const finish = (commit: boolean) => {
        if (finished) return;
        finished = true;
        input.replaceWith(row.label);
        const next = input.value.trim();
        if (commit && next && next !== original) onCommit(next);
      };
      input.addEventListener("click", (event) => event.stopPropagation());
      input.addEventListener("dblclick", (event) => event.stopPropagation());
      input.addEventListener("keydown", (event) => {
        event.stopPropagation();
        if (event.key === "Enter") finish(true);
        else if (event.key === "Escape") finish(false);
      });
      input.addEventListener("blur", () => finish(false));
      row.label.replaceWith(input);
      input.focus();
      // Select the name without its extension, like Finder.
      const dot = original.lastIndexOf(".");
      input.setSelectionRange(0, dot > 0 ? dot : original.length);
    },
    reveal(handle) {
      rows.get(handle)?.item.scrollIntoView({ block: "center" });
    },
    setDisabled(disabled) {
      list.classList.toggle("is-disabled", disabled);
      list.setAttribute("aria-busy", String(disabled));
    },
  };
}
