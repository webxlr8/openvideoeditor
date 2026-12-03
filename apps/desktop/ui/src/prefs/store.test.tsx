import { act, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  getPreferences,
  initPreferences,
  OLD_CRASH_KEY,
  OLD_SHORTCUTS_KEY,
  takeRecoveredNotice,
  updatePreferences,
  usePreferences,
} from "./store";

function Lang({ id }: { id: string }) {
  const p = usePreferences();
  return <span data-testid={id}>{`${p.language}|${p.notifications ? "on" : "off"}`}</span>;
}

describe("preferences store", () => {
  it("shows a change made in another window at once", async () => {
    await act(async () => initPreferences());
    render(
      <>
        <Lang id="a" />
        <Lang id="b" />
      </>,
    );
    expect(screen.getByTestId("a").textContent).toBe("system|on");
    // Another window writes the file; the native side tells every window.
    await act(async () => window.__oveMock!.otherWindowPrefs({ language: "de", notifications: false }));
    expect(screen.getByTestId("a").textContent).toBe("de|off");
    expect(screen.getByTestId("b").textContent).toBe("de|off");
    // A change made here reaches the file, so the other windows hear it too.
    await act(async () => updatePreferences({ language: "fr" }));
    expect(screen.getByTestId("a").textContent).toBe("fr|off");
    expect(window.__oveMock!.preferences.language).toBe("fr");
  });

  it("moves the old web-storage keys into the file once and deletes them", async () => {
    window.__oveMock!.preferences.webStorageMigrated = false;
    window.__oveMock!.olderInstall = true;
    localStorage.setItem(OLD_SHORTCUTS_KEY, JSON.stringify({ split: "g", addMarker: "" }));
    localStorage.setItem(OLD_CRASH_KEY, "on");
    await act(async () => initPreferences());
    const p = getPreferences();
    expect(p.webStorageMigrated).toBe(true);
    expect(p.crashReports).toBe(true);
    expect(p.keymap.overrides.split?.key).toBe("g");
    expect(p.keymap.overrides.addMarker).toBeNull();
    expect(p.keymapNotice).toBe("pending");
    expect(localStorage.getItem(OLD_SHORTCUTS_KEY)).toBeNull();
    expect(localStorage.getItem(OLD_CRASH_KEY)).toBeNull();
    expect(window.__oveMock!.calls.filter((c) => c === "preferencesMigrateWeb")).toHaveLength(1);
  });

  it("reports an unreadable preferences file once", async () => {
    window.__oveMock!.preferencesRecovered = "/config/preferences.invalid-1.json";
    await act(async () => initPreferences());
    expect(takeRecoveredNotice()).toBe("/config/preferences.invalid-1.json");
    expect(takeRecoveredNotice()).toBeNull();
  });
});
