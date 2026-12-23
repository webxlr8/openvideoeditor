import { type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal, flushSync } from "react-dom";
import { formatIn } from "./i18n";
import { Icon } from "./icons";

/** The English of the tooltip for a control kept visible for a feature that isn't in this version. Controls show
 * `t("menu.comingLater")`, in the interface language. */
export const COMING_LATER = formatIn("en", "menu.comingLater");

export interface MenuItem {
  id: string;
  label: string;
  hint?: string;
  danger?: boolean;
  title?: string;
  /** Without it the item shows disabled: a note ("No conversations yet") or a feature that isn't here yet. */
  onSelect?: () => void;
}

/** The keyboard and the pointer for an open dropdown menu: opening puts the focus on the first item that can be chosen,
 * the arrow keys (and Home/End) move between the items, Escape closes it and gives the focus back to its button, Tab
 * closes it and goes on from its button, and a press outside closes it. */
export function useMenuKeys(
  open: boolean,
  setOpen: (open: boolean) => void,
  refs: {
    root: RefObject<HTMLElement | null>;
    button: RefObject<HTMLButtonElement | null>;
    list: RefObject<HTMLElement | null>;
  },
) {
  const { root, button, list } = refs;
  useEffect(() => {
    if (!open) return;
    const choosable = () => [...(list.current?.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)") ?? [])];
    choosable()[0]?.focus({ preventScroll: true });
    const close = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const keys = (e: KeyboardEvent) => {
      const inside = root.current?.contains(document.activeElement) ?? false;
      if (e.key === "Escape") {
        // Handled here: a dialog the menu is in stays open.
        e.preventDefault();
        setOpen(false);
        if (inside) button.current?.focus({ preventScroll: true });
        return;
      }
      if (e.key === "Tab") {
        // The list goes before the browser moves the focus, so Tab goes on from the button (it left the focus on an
        // item of a menu still open, or on nothing once the list was gone).
        if (inside) button.current?.focus({ preventScroll: true });
        flushSync(() => setOpen(false));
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
  }, [open, setOpen, root, button, list]);
}

/** A button that opens a dropdown list. The list is rendered by the web view, so it draws over
 * the native viewer (candidate 1) like any other web content. */
export function Dropdown({
  label,
  items,
  testId,
  align = "right",
  direction = "down",
  icon,
  title,
}: {
  label: ReactNode;
  items: MenuItem[];
  testId: string;
  align?: "left" | "right";
  direction?: "down" | "up";
  icon?: ReactNode;
  /** The button's name and tooltip, for a button that shows only an icon. */
  title?: string;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [side, setSide] = useState(align);
  // A list that would run past the window's edge opens toward the other side (the Layout menu when the transport bar
  // wraps onto two rows in a narrow window, its button then at the left).
  useLayoutEffect(() => {
    const r = open ? list.current?.getBoundingClientRect() : undefined;
    if (!r) return setSide(align);
    if (align === "right" && r.left < 0) setSide("left");
    else if (align === "left" && r.right > window.innerWidth) setSide("right");
  }, [open, align]);
  useMenuKeys(open, setOpen, { root, button, list });
  return (
    <div className="dropdown" ref={root}>
      <button
        ref={button}
        className="pill"
        data-testid={`${testId}-button`}
        title={title}
        aria-label={title}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        {icon}
        {label}
        <Icon name="chevronDown" size={14} />
      </button>
      {open && (
        <div ref={list} className={`menu menu-${side} menu-${direction}`} role="menu" data-testid={`${testId}-menu`}>
          {items.map((item) => (
            <button
              key={item.id}
              role="menuitem"
              className={`menu-item${item.danger ? " danger" : ""}`}
              data-testid={`${testId}-item-${item.id}`}
              disabled={!item.onSelect}
              title={item.title}
              onClick={() => {
                setOpen(false);
                // The item goes away with the menu: the focus goes back to the button (a dialog the item opens takes
                // it from there and gives it back when it closes).
                button.current?.focus({ preventScroll: true });
                item.onSelect?.();
              }}
            >
              <span>{item.label}</span>
              {item.hint && <kbd>{item.hint}</kbd>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Right-click menu positioned at the pointer. */
export function ContextMenu({
  at,
  items,
  onClose,
  testId = "context-menu",
}: {
  at: { x: number; y: number } | null;
  items: MenuItem[];
  onClose: () => void;
  testId?: string;
}) {
  const list = useRef<HTMLDivElement>(null);
  // As in the dropdown: opening puts the focus on the first item and closing gives it back to where it was (a menu
  // opened from the keyboard on a clip goes back to the clip).
  useEffect(() => {
    if (!at) return;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    list.current?.querySelector<HTMLButtonElement>("[role=menuitem]:not(:disabled)")?.focus({ preventScroll: true });
    return () => {
      if (before?.isConnected && (!document.activeElement || document.activeElement === document.body)) before.focus({ preventScroll: true });
    };
  }, [at]);
  useEffect(() => {
    if (!at) return;
    const close = () => onClose();
    const esc = (e: KeyboardEvent) => {
      if (e.key === "Escape") return onClose();
      const items = [...(list.current?.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)") ?? [])];
      const now = items.indexOf(document.activeElement as HTMLButtonElement);
      const next =
        e.key === "ArrowDown" ? (now + 1) % items.length
        : e.key === "ArrowUp" ? (now - 1 + items.length) % items.length
        : e.key === "Home" ? 0
        : e.key === "End" ? items.length - 1
        : null;
      if (next === null || items.length === 0 || now < 0) return;
      e.preventDefault();
      items[next].focus({ preventScroll: true });
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc);
      window.removeEventListener("blur", close);
    };
  }, [at, onClose]);
  if (!at) return null;
  return createPortal(
    <div
      ref={list}
      className="menu context-menu"
      role="menu"
      data-testid={testId}
      style={{ left: Math.min(at.x, window.innerWidth - 240), top: Math.min(at.y, window.innerHeight - 40 - items.length * 30) }}
      onMouseDown={(e) => e.stopPropagation()}
    >
      {items.map((item) => (
        <button
          key={item.id}
          role="menuitem"
          className={`menu-item${item.danger ? " danger" : ""}`}
          data-testid={`menu-${item.id}`}
          disabled={!item.onSelect}
          title={item.title}
          onClick={() => {
            onClose();
            item.onSelect?.();
          }}
        >
          <span>{item.label}</span>
          {item.hint && <kbd>{item.hint}</kbd>}
        </button>
      ))}
    </div>,
    document.body,
  );
}
