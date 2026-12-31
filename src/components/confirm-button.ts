/**
 * Two-step button for destructive actions: the first click arms it, a second click within
 * `timeoutMs` confirms. No native dialog is needed, and a stray click never deletes.
 */

export interface ConfirmButton {
  disarm(): void;
  readonly armed: boolean;
}

export function confirmButton(
  button: HTMLButtonElement,
  { label, confirmLabel, timeoutMs = 4000, onConfirm }: {
    label: () => string;
    confirmLabel: () => string;
    timeoutMs?: number;
    onConfirm: () => void;
  },
): ConfirmButton {
  let timer: ReturnType<typeof setTimeout> | null = null;
  // Replace only the text, so an icon in the button stays.
  const setLabel = (text: string) => {
    const node = [...button.childNodes].find((n) => n.nodeType === Node.TEXT_NODE);
    if (node) node.textContent = text;
    else button.append(text);
  };
  const disarm = () => {
    if (timer) clearTimeout(timer);
    timer = null;
    button.classList.remove("btn-armed");
    setLabel(label());
  };
  button.addEventListener("click", () => {
    if (timer) {
      disarm();
      onConfirm();
      return;
    }
    button.classList.add("btn-armed");
    setLabel(confirmLabel());
    timer = setTimeout(disarm, timeoutMs);
  });
  return {
    disarm,
    get armed() {
      return timer !== null;
    },
  };
}
