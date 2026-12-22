// The Help menu answers the keyboard like the app's other menus. Found in the alpha UI pass: opening it left the
// focus on the Help button and the arrow keys did nothing, so the items could not be reached without a pointer.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { HelpMenu } from "./HelpMenu";

function renderHelp() {
  const actions = { gettingStarted: vi.fn(), welcome: vi.fn(), sample: vi.fn() };
  render(<HelpMenu variant="nav" actions={actions} onShortcuts={vi.fn()} />);
  return actions;
}

describe("the Help menu and the keyboard", () => {
  it("puts the focus on the first item when it opens", () => {
    renderHelp();
    fireEvent.click(screen.getByTestId("help"));
    expect(document.activeElement).toBe(screen.getByTestId("help-getting-started"));
  });

  it("moves through the items with the arrow keys, Home and End", () => {
    renderHelp();
    fireEvent.click(screen.getByTestId("help"));
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(screen.getByTestId("help-welcome"));
    fireEvent.keyDown(document.activeElement!, { key: "End" });
    expect(document.activeElement).toBe(screen.getByTestId("help-shortcuts"));
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(screen.getByTestId("help-getting-started"));
    fireEvent.keyDown(document.activeElement!, { key: "ArrowUp" });
    expect(document.activeElement).toBe(screen.getByTestId("help-shortcuts"));
    fireEvent.keyDown(document.activeElement!, { key: "Home" });
    expect(document.activeElement).toBe(screen.getByTestId("help-getting-started"));
  });

  it("gives the focus back to the Help button on Escape", () => {
    renderHelp();
    fireEvent.click(screen.getByTestId("help"));
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.queryByTestId("help-menu")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("help"));
  });

  it("gives the focus back to the Help button when an item is chosen", () => {
    const actions = renderHelp();
    fireEvent.click(screen.getByTestId("help"));
    fireEvent.click(screen.getByTestId("help-welcome"));
    expect(actions.welcome).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(screen.getByTestId("help"));
  });
});
