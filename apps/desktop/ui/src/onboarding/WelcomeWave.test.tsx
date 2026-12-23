// The welcome covers the window: Tab and Shift+Tab stay on its buttons. Found in the alpha UI pass: Tab from the
// last button went on to Home behind the welcome, where Enter opened pages and dialogs nobody could see.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Welcome } from "./Welcome";

function renderWelcome() {
  render(
    <>
      <button>Behind</button>
      <Welcome onFinish={vi.fn()} onSkip={vi.fn()} />
    </>,
  );
}

describe("the welcome keeps the focus", () => {
  it("takes Tab from its last button back to its first", () => {
    renderWelcome();
    const next = screen.getByTestId("welcome-next");
    expect(document.activeElement).toBe(next);
    fireEvent.keyDown(next, { key: "Tab" });
    expect(document.activeElement).toBe(screen.getByTestId("welcome-skip"));
  });

  it("takes Shift+Tab from its first button to its last", () => {
    renderWelcome();
    const skip = screen.getByTestId("welcome-skip");
    skip.focus();
    fireEvent.keyDown(skip, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(screen.getByTestId("welcome-next"));
  });

  it("brings the focus back inside when it is on the window behind", () => {
    renderWelcome();
    const behind = screen.getByRole("button", { name: "Behind" });
    behind.focus();
    fireEvent.keyDown(behind, { key: "Tab" });
    expect(screen.getByTestId("welcome").contains(document.activeElement)).toBe(true);
  });
});
