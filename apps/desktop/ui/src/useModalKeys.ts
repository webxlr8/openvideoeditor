// The keyboard for a modal dialog: the focus moves into it when it opens (unless something inside already took it),
// Tab and Shift+Tab stay inside it, Escape closes it, and the focus goes back to where it was when it closes.

import { useEffect, useRef, useState } from "react";

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

function focusables(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((e) => !e.closest("[hidden], [inert]"));
}

/** Tab and Shift+Tab go round the dialog's controls and do not leave it (for a dialog that takes its keys itself). */
export function keepTabInside(root: HTMLElement, e: Pick<KeyboardEvent, "key" | "shiftKey" | "preventDefault">): void {
  if (e.key !== "Tab") return;
  const list = focusables(root);
  if (list.length === 0) return;
  const first = list[0];
  const last = list[list.length - 1];
  const at = document.activeElement;
  if (e.shiftKey && (at === first || at === root || !root.contains(at))) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (at === last || !root.contains(at))) {
    e.preventDefault();
    first.focus();
  }
}

/** Attach the returned ref to the dialog's box; it is given `tabIndex={-1}` so it can hold the focus itself. */
export function useModalKeys<T extends HTMLElement>(onClose: () => void) {
  const ref = useRef<T>(null);
  const close = useRef(onClose);
  // Where the focus was before the dialog drew: read while rendering, because a field inside with `autoFocus` has
  // taken the focus by the time the effect below runs.
  const [before] = useState(() =>
    document.activeElement instanceof HTMLElement ? document.activeElement : null,
  );
  useEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    if (!root.contains(document.activeElement)) {
      root.tabIndex = -1;
      root.focus({ preventScroll: true });
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if (e.key === "Escape") {
        e.preventDefault();
        close.current();
        return;
      }
      keepTabInside(root, e);
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      // A dialog still in the page is not closing (React's development check runs the effect twice).
      if (root.isConnected) return;
      if (before?.isConnected && (document.activeElement === document.body || root.contains(document.activeElement)))
        before.focus({ preventScroll: true });
    };
  }, [before]);
  return ref;
}
