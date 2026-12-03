// What's-new slides after an update (add-workspace-modes-and-background-access task 6.3): shown once after an
// update, never on a fresh install, from slides bundled with the app.

import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../App";
import { FIRST_RUN, SETTLED } from "../onboarding/state";
import { resetPreferencesForTests } from "../prefs/store";
import { compareVersions, slidesDue, slidesFor } from "./WhatsNewSlides";

const mock = () => window.__oveMock!;

afterEach(() => {
  mock().onboarding = { ...SETTLED };
});

async function start() {
  resetPreferencesForTests();
  render(<App />);
  // Give the start-up checks time to run.
  await act(async () => {
    await new Promise((r) => setTimeout(r, 50));
  });
}

describe("what's new (6.3)", () => {
  it("orders versions, pre-releases before their release", () => {
    expect(compareVersions("0.1.0", "0.0.9")).toBe(1);
    expect(compareVersions("0.1.0-alpha.3", "0.1.0-alpha.2")).toBe(1);
    expect(compareVersions("0.1.0-alpha.3", "0.1.0")).toBe(-1);
    expect(compareVersions("0.1.0", "0.1.0")).toBe(0);
    expect(compareVersions("dev", "0.1.0")).toBeNull();
  });

  it("is due after an update only", () => {
    const shipped = slidesFor("0.1.0");
    expect(shipped.length).toBeGreaterThan(0);
    expect(slidesFor("0.1.0-alpha.3")).toEqual(shipped);
    expect(slidesDue("0.1.0", "0.0.9", false)).toEqual(shipped);
    expect(slidesDue("0.1.0", null, false)).toEqual(shipped);
    expect(slidesDue("0.1.0", null, true)).toEqual([]);
    expect(slidesDue("0.1.0", "0.1.0", false)).toEqual([]);
    expect(slidesDue("0.2.0", "0.1.0", false)).toEqual([]);
  });

  it("shows the slides at the first start after an update, and not at the second", async () => {
    mock().appVersion = "0.1.0";
    mock().onboarding = { ...SETTLED };
    mock().preferences.lastSeenVersion = "0.0.9";
    await start();
    const slide = await screen.findByTestId("whats-new-slide");
    expect(slide.textContent).toContain("Layouts for each kind of work");
    expect(screen.getByTestId("whats-new-try")).toBeTruthy();
    while (screen.queryByTestId("whats-new-next")) fireEvent.click(screen.getByTestId("whats-new-next"));
    fireEvent.click(screen.getByTestId("whats-new-done"));
    expect(screen.queryByTestId("whats-new-slides")).toBeNull();
    await waitFor(() => expect(mock().preferences.lastSeenVersion).toBe("0.1.0"));

    // The second start.
    cleanup();
    await start();
    expect(screen.queryByTestId("whats-new-slides")).toBeNull();
  });

  it("shows nothing on a fresh install and remembers the version", async () => {
    mock().appVersion = "0.1.0";
    mock().onboarding = { ...FIRST_RUN };
    mock().preferences.lastSeenVersion = null;
    await start();
    await waitFor(() => expect(mock().preferences.lastSeenVersion).toBe("0.1.0"));
    expect(screen.queryByTestId("whats-new-slides")).toBeNull();
  });

  it("makes no network request for slides", async () => {
    mock().appVersion = "0.1.0";
    mock().onboarding = { ...SETTLED };
    mock().preferences.lastSeenVersion = "0.0.9";
    const fetches: string[] = [];
    const real = globalThis.fetch;
    globalThis.fetch = ((u: string) => {
      fetches.push(String(u));
      return real(u);
    }) as typeof fetch;
    try {
      await start();
      await screen.findByTestId("whats-new-slide");
      expect(fetches).toEqual([]);
    } finally {
      globalThis.fetch = real;
    }
  });
});
