// The app's dropdown menus answer the keyboard like menus elsewhere: opening one puts the focus on its first item, the
// arrow keys (and Home/End) move between the items, and Escape closes it and gives the focus back to its button. Found
// in the app audit: the focus stayed on the button and the arrow keys did nothing.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Dropdown } from "./Menu";

function menu() {
  const pick = vi.fn();
  render(
    <Dropdown
      label="Help"
      testId="m"
      items={[
        { id: "a", label: "Shortcuts", onSelect: pick },
        { id: "b", label: "Not yet" },
        { id: "c", label: "Docs", onSelect: pick },
        { id: "d", label: "Send feedback", onSelect: pick },
      ]}
    />,
  );
  const button = screen.getByRole("button", { name: /Help/ });
  button.focus();
  fireEvent.click(button);
  return button;
}

const key = (k: string) => act(() => void fireEvent.keyDown(document.activeElement ?? window, { key: k }));

describe("dropdown menus and the keyboard", () => {
  it("puts the focus on the first item when the menu opens", () => {
    menu();
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Shortcuts" }));
  });

  it("moves with the arrow keys over the items that can be chosen, wrapping at the ends", () => {
    menu();
    key("ArrowDown");
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Docs" }));
    key("ArrowDown");
    key("ArrowDown");
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Shortcuts" }));
    key("ArrowUp");
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Send feedback" }));
    key("Home");
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Shortcuts" }));
    key("End");
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Send feedback" }));
  });

  it("closes on Escape and gives the focus back to its button", () => {
    const button = menu();
    key("Escape");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(button);
  });

  it("gives the focus back to its button when an item is chosen", () => {
    const button = menu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Shortcuts" }));
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(button);
  });
});
