import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { HelpMenu } from "../onboarding/HelpMenu";
import { initPreferences } from "../prefs/store";
import { Shortcuts } from "../Shortcuts";
import { keyToAction } from "../keys";
import { exportKeymap } from "./keymap";
import { rebindAction } from "./live";
import { ShortcutsSettings } from "./ShortcutsSettings";

const mock = () => window.__oveMock!;
const bind = (id: string) => screen.getByTestId(`bind-${id}`);
const capture = (id: string, init: KeyboardEventInit) => {
  fireEvent.click(bind(id));
  fireEvent.keyDown(window, init);
};

describe("Settings → Shortcuts (6.3)", () => {
  it("names the other action on a conflict and changes nothing until Swap or Cancel", async () => {
    render(<ShortcutsSettings />);
    // Mute Selected onto S, which Toggle Snapping uses.
    capture("muteSelected", { key: "s", code: "KeyS" });
    const box = await screen.findByTestId("keymap-conflict");
    expect(box.textContent).toContain("Snapping on / off");
    expect(bind("muteSelected").textContent).toBe("M");
    expect(bind("toggleSnapping").textContent).toBe("S");
    fireEvent.click(screen.getByTestId("keymap-cancel"));
    expect(screen.queryByTestId("keymap-conflict")).toBeNull();
    expect(bind("muteSelected").textContent).toBe("M");

    capture("muteSelected", { key: "s", code: "KeyS" });
    fireEvent.click(await screen.findByTestId("keymap-swap"));
    await waitFor(() => expect(bind("muteSelected").textContent).toBe("S"));
    expect(bind("toggleSnapping").textContent).toBe("M");
    // Both show Reset; the stored keymap has the swap.
    expect(screen.getByTestId("bind-reset-toggleSnapping")).toBeTruthy();
    await waitFor(() => expect(mock().preferences.keymap.overrides.muteSelected?.key).toBe("s"));
  });

  it("refuses a chord the app or the OS keeps, with the reason", async () => {
    render(<ShortcutsSettings />);
    capture("export", { key: "Delete", ctrlKey: true, altKey: true });
    expect((await screen.findByTestId("keymap-message")).textContent).toContain("operating system uses this shortcut");
    capture("export", { key: "D", code: "KeyD", ctrlKey: true, shiftKey: true });
    expect(screen.getByTestId("keymap-message").textContent).toContain("app keeps this key");
    expect(bind("export").textContent).toBe("Ctrl+E");
  });

  it("chooses a preset, keeps own rebinds, and resets to the preset", async () => {
    render(<ShortcutsSettings />);
    capture("export", { key: "X", code: "KeyX", ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(bind("export").textContent).toBe("Ctrl+Shift+X"));
    fireEvent.change(screen.getByTestId("keymap-preset"), { target: { value: "resolve" } });
    await waitFor(() => expect(bind("toggleSnapping").textContent).toBe("N"));
    expect(bind("toggleFullscreen").textContent).toBe("P");
    expect(bind("export").textContent).toBe("Ctrl+Shift+X");
    fireEvent.click(screen.getByTestId("bind-reset-all"));
    await waitFor(() => expect(bind("export").textContent).toBe("Ctrl+E"));
    expect(bind("toggleSnapping").textContent).toBe("N");
  });

  it("searches actions by name and by chord", () => {
    render(<ShortcutsSettings />);
    fireEvent.change(screen.getByTestId("keymap-search"), { target: { value: "snapping" } });
    expect(screen.getAllByTestId(/^keymap-row-/).map((r) => r.dataset.testid)).toEqual(["keymap-row-toggleSnapping"]);
    fireEvent.change(screen.getByTestId("keymap-search"), { target: { value: "ctrl+shift+e" } });
    expect(screen.getAllByTestId(/^keymap-row-/).map((r) => r.dataset.testid)).toEqual(["keymap-row-exportFrame"]);
    fireEvent.change(screen.getByTestId("keymap-search"), { target: { value: "zzzz" } });
    expect(screen.getByTestId("keymap-empty")).toBeTruthy();
  });

  it("refuses an invalid keymap file and keeps the keymap", async () => {
    render(<ShortcutsSettings />);
    capture("split", { key: "g", code: "KeyG" });
    await waitFor(() => expect(bind("split").textContent).toBe("G"));
    const before = structuredClone(mock().preferences.keymap);
    mock().keymapFiles = { open: '{"hello": "world"}' };
    await act(async () => fireEvent.click(screen.getByTestId("keymap-import")));
    expect(screen.getByTestId("keymap-message").textContent).toBe("This file is not a keymap. Nothing changed.");
    expect(mock().preferences.keymap).toEqual(before);
    expect(bind("split").textContent).toBe("G");
  });

  it("exports a keymap file and imports it back, reporting what it skipped", async () => {
    render(<ShortcutsSettings />);
    capture("split", { key: "g", code: "KeyG" });
    await waitFor(() => expect(bind("split").textContent).toBe("G"));
    await act(async () => fireEvent.click(screen.getByTestId("keymap-export")));
    const saved = JSON.parse(mock().keymapFiles!.saved!) as { bindings: Record<string, unknown> };
    expect(saved.bindings.split).toMatchObject({ key: "g" });
    // A file from another computer: macOS Command chords, an action this version lacks.
    mock().keymapFiles = {
      open: exportKeymap({
        preset: "finalcut",
        overrides: { export: { key: "x", mod: true, shift: true }, teleport: { key: "t" } },
      }),
    };
    await act(async () => fireEvent.click(screen.getByTestId("keymap-import")));
    expect(screen.getByTestId("keymap-message").textContent).toBe(
      "Keymap imported. 1 shortcut was not applied: teleport.",
    );
    expect(bind("export").textContent).toBe("Ctrl+Shift+X");
    expect(bind("split").textContent).toBe("Ctrl+B");
    expect(screen.getByTestId<HTMLSelectElement>("keymap-preset").value).toBe("finalcut");
  });
});

describe("one source for menus and the overlay (6.4)", () => {
  it("a rebind updates the overlay, the in-window menus and the app menu accelerators at once", async () => {
    await act(async () => initPreferences());
    render(
      <>
        <Shortcuts onClose={() => {}} />
        <HelpMenu variant="icon" onShortcuts={() => {}} />
      </>,
    );
    const row = (what: string) =>
      screen.getByText(what).closest(".shortcut-row")?.querySelector("kbd")?.textContent;
    expect(row("Export")).toBe("Ctrl+E");
    expect(mock().appMenu?.accelerators.export).toBe("CmdOrCtrl+E");
    await act(async () => {
      rebindAction("export", { key: "x", mod: true, shift: true });
      rebindAction("help", { key: "F1" });
    });
    expect(row("Export")).toBe("Ctrl+Shift+X");
    expect(mock().appMenu?.accelerators.export).toBe("CmdOrCtrl+Shift+X");
    fireEvent.click(screen.getByTestId("help"));
    expect(screen.getByTestId("help-shortcuts-hint").textContent).toBe("F1");
    expect(row("Show this list")).toBe("F1");
  });

  it("the app menu runs an action as its chord would (macOS menu bar)", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    await act(async () => mock().menuClick("help"));
    expect(await screen.findByTestId("shortcuts-overlay")).toBeTruthy();
  });
});

describe("the changed-keys notice", () => {
  it("shows once to an older install and Keep my old keys restores S, B, M and D", async () => {
    mock().preferences.webStorageMigrated = false;
    mock().olderInstall = true;
    render(<App />);
    const notice = await screen.findByTestId("keymap-notice");
    expect(within(notice).getByText("Four shortcuts changed")).toBeTruthy();
    fireEvent.click(screen.getByTestId("keymap-notice-keep"));
    await waitFor(() => expect(screen.queryByTestId("keymap-notice")).toBeNull());
    expect(mock().preferences.keymapNotice).toBe("done");
    const k = { shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, target: document.body };
    expect(keyToAction({ ...k, key: "s", code: "KeyS" })).toEqual({ type: "split" });
    expect(keyToAction({ ...k, key: "b", code: "KeyB" })).toEqual({ type: "tool", tool: "blade" });
    expect(keyToAction({ ...k, key: "m", code: "KeyM" })).toEqual({ type: "addMarker" });
    expect(keyToAction({ ...k, key: "d", code: "KeyD" })).toEqual({ type: "duplicate" });
  });

  it("does not show on a new install", async () => {
    mock().preferences.webStorageMigrated = false;
    render(<App />);
    await waitFor(() => expect(mock().preferences.webStorageMigrated).toBe(true));
    expect(screen.queryByTestId("keymap-notice")).toBeNull();
  });
});
