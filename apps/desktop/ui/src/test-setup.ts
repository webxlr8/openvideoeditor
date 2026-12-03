import { afterEach } from "vitest";
import { cleanup } from "@testing-library/react";
import { resetPreferencesForTests } from "./prefs/store";
import { MOCK_DEFAULT_PREFERENCES } from "./prefs/mockPrefs";

afterEach(() => {
  cleanup();
  // Remembered choices (assistant open, shortcuts, preferences) must not leak from one test into the next.
  localStorage.clear();
  if (window.__oveMock) {
    window.__oveMock.preferences = structuredClone(MOCK_DEFAULT_PREFERENCES);
    window.__oveMock.preferencesRecovered = null;
    window.__oveMock.olderInstall = false;
    window.__oveMock.agentPaused = false;
    window.__oveMock.importDialogPaths = undefined;
    window.__oveMock.appVersion = undefined;
    window.__oveMock.activityUsage = undefined;
  }
  resetPreferencesForTests();
});

// jsdom lacks these.
if (!window.matchMedia) {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      addEventListener() {},
      removeEventListener() {},
    }) as unknown as MediaQueryList;
}
