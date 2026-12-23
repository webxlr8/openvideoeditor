// The one Help entry, on Home (a sidebar row) and in the editor (a button in the transport bar): getting started,
// the welcome, the sample project and the keyboard shortcuts, each one step away.

import { useEffect, useRef, useState } from "react";
import { Icon } from "../icons";
import { useT } from "../i18n";
import { chordLabel } from "../keymap/keymap";
import { useKeymap } from "../keymap/live";
import "./onboarding.css";

/** What Help can reopen. The app provides these; without one, its entry shows disabled. */
export interface HelpActions {
  /** Shows the getting-started checklist again. */
  gettingStarted: () => void;
  /** Shows the welcome again. */
  welcome: () => void;
  /** Makes a new copy of the sample project and opens it. */
  sample: () => void;
  /** Reports agents drafted about the app, kept on this computer (Help → Feedback). */
  feedback?: () => void;
  /** Help → Send feedback: a report with an optional window screenshot, saved or copied by the person. */
  sendFeedback?: () => void;
}

export function HelpMenu({
  actions,
  onShortcuts,
  variant,
}: {
  actions?: HelpActions;
  /** Shows the keyboard shortcuts (Settings → Shortcuts on Home, the list in the editor). */
  onShortcuts: () => void;
  /** A labelled sidebar row, or an icon button. */
  variant: "nav" | "icon";
}) {
  const t = useT();
  const chords = useKeymap();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  // The keyboard as in the app's other menus (Menu.tsx): opening puts the focus on the first item, the arrow keys,
  // Home and End move it, and Escape gives it back to the Help button.
  useEffect(() => {
    if (!open) return;
    const choosable = () => [...(list.current?.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)") ?? [])];
    choosable()[0]?.focus({ preventScroll: true });
    const close = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        if (root.current?.contains(document.activeElement)) button.current?.focus({ preventScroll: true });
        return;
      }
      const items = choosable();
      const at = items.indexOf(document.activeElement as HTMLButtonElement);
      const next =
        e.key === "ArrowDown" ? (at + 1) % items.length
        : e.key === "ArrowUp" ? (at - 1 + items.length) % items.length
        : e.key === "Home" ? 0
        : e.key === "End" ? items.length - 1
        : null;
      if (next === null || items.length === 0) return;
      e.preventDefault();
      items[next].focus({ preventScroll: true });
    };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", keys);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", keys);
    };
  }, [open]);
  const items: { id: string; label: string; hint?: string; run?: () => void }[] = [
    { id: "getting-started", label: t("help.gettingStarted"), run: actions?.gettingStarted },
    { id: "welcome", label: t("help.welcome"), run: actions?.welcome },
    { id: "sample", label: t("help.sample"), run: actions?.sample },
    {
      id: "shortcuts",
      label: t("menu.help.shortcuts"),
      hint: chordLabel(chords.get("help")),
      run: onShortcuts,
    },
    { id: "send-feedback", label: t("help.sendFeedback"), run: actions?.sendFeedback },
    { id: "feedback", label: t("help.feedback"), run: actions?.feedback },
  ];
  return (
    <div className={`dropdown help-menu help-${variant}`} ref={root}>
      <button
        ref={button}
        className={variant === "nav" ? "nav-item" : `icon-btn${open ? " on" : ""}`}
        title={variant === "icon" ? t("help.title") : undefined}
        aria-label={t("help.title")}
        aria-haspopup="menu"
        aria-expanded={open}
        data-testid="help"
        onClick={() => setOpen((o) => !o)}
      >
        <Icon name="help" size={16} />
        {variant === "nav" && ` ${t("help.title")}`}
      </button>
      {open && (
        <div
          ref={list}
          className={`menu menu-up ${variant === "nav" ? "menu-left" : "menu-right"}`}
          role="menu"
          data-testid="help-menu"
        >
          {items.map((item) => (
            <button
              key={item.id}
              role="menuitem"
              className="menu-item"
              data-testid={`help-${item.id}`}
              disabled={!item.run}
              onClick={() => {
                setOpen(false);
                // The item goes away with the menu: the focus goes back to the Help button (a dialog the item opens
                // takes it from there).
                button.current?.focus({ preventScroll: true });
                item.run?.();
              }}
            >
              <span>{item.label}</span>
              {item.hint && item.hint !== "—" && (
                <kbd data-testid={`help-${item.id}-hint`}>{item.hint}</kbd>
              )}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
