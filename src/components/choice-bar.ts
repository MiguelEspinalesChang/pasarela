/**
 * Inline question with a few answers, shown inside the page (no native dialog).
 * Resolves with the chosen value, or null when dismissed.
 */
import { el } from "../ui/dom";

export interface Choice<T extends string> {
  value: T;
  label: string;
  primary?: boolean;
}

export function askChoice<T extends string>(
  root: HTMLElement,
  question: string,
  choices: Choice<T>[],
): Promise<T | null> {
  return new Promise((resolve) => {
    const done = (value: T | null) => {
      root.classList.add("hidden");
      root.replaceChildren();
      document.removeEventListener("keydown", onKey, true);
      resolve(value);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        done(null);
      }
    };
    const buttons = choices.map((choice) => {
      const button = el("button", `${choice.primary ? "btn-primary" : "btn-secondary"} btn-sm`, choice.label);
      button.addEventListener("click", () => done(choice.value));
      return button;
    });
    const dismiss = el("button", "btn-ghost btn-sm", "Cancel");
    dismiss.addEventListener("click", () => done(null));
    root.replaceChildren(el("p", "choice-question", question), ...buttons, dismiss);
    root.classList.remove("hidden");
    document.addEventListener("keydown", onKey, true);
    buttons[0]?.focus();
  });
}
