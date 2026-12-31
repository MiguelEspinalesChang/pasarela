/**
 * Custom single-choice dropdown (ARIA listbox). Replaces a native `<select>` where each
 * option needs an icon and secondary text. Keyboard: ↑/↓, Home/End, Enter/Space, Esc, Tab.
 */
import { el } from "../ui/dom";
import { icon, type IconName } from "./icons";

export interface DropdownOption {
  value: string;
  label: string;
  /** Secondary text, e.g. free space. */
  detail?: string;
  icon?: IconName;
  /** Short tag shown at the end, e.g. "Read-only". */
  badge?: string;
}

export interface Dropdown {
  setOptions(options: DropdownOption[], selected: string | null): void;
  setDisabled(disabled: boolean): void;
  readonly value: string | null;
}

let uid = 0;

export function dropdown(
  root: HTMLElement,
  { label, onChange }: { label: string; onChange: (value: string) => void },
): Dropdown {
  const id = `dropdown-${++uid}`;
  root.classList.add("dropdown");
  const button = el("button", "dropdown-button");
  button.type = "button";
  button.setAttribute("aria-haspopup", "listbox");
  button.setAttribute("aria-expanded", "false");
  button.setAttribute("aria-label", label);
  const list = el("ul", "dropdown-list hidden");
  list.id = id;
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", label);
  list.tabIndex = -1;
  button.setAttribute("aria-controls", id);
  root.replaceChildren(button, list);

  let options: DropdownOption[] = [];
  let value: string | null = null;
  let active = 0;

  const content = (option: DropdownOption, compact: boolean) => {
    const parts: Node[] = [];
    if (option.icon) parts.push(icon(option.icon, "dropdown-icon"));
    const text = el("span", "dropdown-text");
    text.append(el("span", "dropdown-label", option.label));
    if (option.detail && !compact) text.append(el("span", "dropdown-detail", option.detail));
    parts.push(text);
    if (option.badge) parts.push(el("span", "dropdown-badge", option.badge));
    return parts;
  };

  const paintButton = () => {
    const current = options.find((o) => o.value === value);
    button.replaceChildren(
      ...(current ? content(current, false) : [el("span", "dropdown-label", label)]),
      el("span", "dropdown-chevron"),
    );
  };

  const paintActive = () => {
    [...list.children].forEach((item, index) => {
      item.classList.toggle("is-active", index === active);
      if (index === active) {
        list.setAttribute("aria-activedescendant", item.id);
        (item as HTMLElement).scrollIntoView({ block: "nearest" });
      }
    });
  };

  const isOpen = () => !list.classList.contains("hidden");
  const close = (focusButton = true) => {
    if (!isOpen()) return;
    list.classList.add("hidden");
    button.setAttribute("aria-expanded", "false");
    if (focusButton) button.focus();
  };
  const open = () => {
    if (button.disabled || options.length === 0) return;
    active = Math.max(0, options.findIndex((o) => o.value === value));
    list.classList.remove("hidden");
    button.setAttribute("aria-expanded", "true");
    paintActive();
    list.focus();
  };
  const choose = (index: number) => {
    const option = options[index];
    close();
    if (!option || option.value === value) return;
    value = option.value;
    paintButton();
    onChange(option.value);
  };

  button.addEventListener("click", () => (isOpen() ? close() : open()));
  button.addEventListener("keydown", (event) => {
    if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
      event.preventDefault();
      open();
    }
  });
  list.addEventListener("keydown", (event) => {
    const last = options.length - 1;
    const moves: Record<string, () => void> = {
      ArrowDown: () => (active = Math.min(last, active + 1)),
      ArrowUp: () => (active = Math.max(0, active - 1)),
      Home: () => (active = 0),
      End: () => (active = last),
    };
    if (moves[event.key]) {
      moves[event.key]();
      paintActive();
    } else if (event.key === "Enter" || event.key === " ") {
      choose(active);
    } else if (event.key === "Escape") {
      close();
    } else if (event.key === "Tab") {
      close(false);
      return;
    } else {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  });
  // A click outside closes it without choosing.
  document.addEventListener("mousedown", (event) => {
    if (isOpen() && !root.contains(event.target as Node)) close(false);
  });

  return {
    setOptions(next, selected) {
      // Skip identical updates, so an open menu keeps its place.
      if (selected === value && JSON.stringify(next) === JSON.stringify(options)) return;
      options = next;
      value = selected;
      list.replaceChildren(
        ...next.map((option, index) => {
          const item = el("li", "dropdown-option");
          item.id = `${id}-${index}`;
          item.setAttribute("role", "option");
          item.setAttribute("aria-selected", String(option.value === value));
          item.append(...content(option, false));
          item.addEventListener("mousemove", () => {
            if (active !== index) {
              active = index;
              paintActive();
            }
          });
          item.addEventListener("click", () => choose(index));
          return item;
        }),
      );
      paintButton();
    },
    setDisabled(disabled) {
      button.disabled = disabled;
      if (disabled) close(false);
    },
    get value() {
      return value;
    },
  };
}
