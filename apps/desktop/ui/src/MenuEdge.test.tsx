// A dropdown list that would run past the window's edge opens toward the other side. Found in the layout sweep: in a
// 1024 px window the transport bar wraps, the Layout menu's button lands at the left, and its right-aligned list ran
// 15 px off the window ("✓ Edit" cut).
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Dropdown } from "./Menu";

function rectAt(left: number, width = 210): DOMRect {
  return { left, right: left + width, top: 0, bottom: 100, width, height: 100, x: left, y: 0, toJSON: () => ({}) };
}

function open(align: "left" | "right", menuLeft: number) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return this.classList.contains("menu") ? rectAt(menuLeft) : rectAt(0, 40);
  });
  render(
    <Dropdown label="Layout" testId="m" align={align} direction="up" items={[{ id: "a", label: "Edit", onSelect: () => {} }]} />,
  );
  fireEvent.click(screen.getByRole("button", { name: /Layout/ }));
  return screen.getByTestId("m-menu");
}

afterEach(() => vi.restoreAllMocks());

describe("a dropdown at the window's edge", () => {
  it("opens to the right when its right-aligned list would start left of the window", () => {
    const menu = open("right", -15);
    expect(menu.className).toContain("menu-left");
    expect(menu.className).not.toContain("menu-right");
  });

  it("opens to the left when its left-aligned list would end past the window's right edge", () => {
    const menu = open("left", window.innerWidth - 100);
    expect(menu.className).toContain("menu-right");
  });

  it("keeps its side when the list fits", () => {
    expect(open("right", 200).className).toContain("menu-right");
  });

  it("starts from its own side again the next time it opens", () => {
    const menu = open("right", -15);
    expect(menu.className).toContain("menu-left");
    const button = screen.getByRole("button", { name: /Layout/ });
    fireEvent.click(button);
    vi.restoreAllMocks();
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return this.classList.contains("menu") ? rectAt(200) : rectAt(0, 40);
    });
    fireEvent.click(button);
    expect(screen.getByTestId("m-menu").className).toContain("menu-right");
  });
});
