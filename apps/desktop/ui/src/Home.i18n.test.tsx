// Home's text goes through the localization runtime (add-preferences-i18n-and-keymaps task 4.1): in the en-XA
// pseudo-locale no plain English is left on it, apart from the person's own data and names that are not text.
import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { ProjectSummary_Serialize } from "./bindings";
import { Home } from "./Home";
import { setLanguage } from "./i18n";

afterEach(() => setLanguage("en"));

/** Visible text and the text people meet as titles, placeholders and labels. */
function texts(root: HTMLElement): string[] {
  const out: string[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    // Key names (⌘F, Ctrl+F) are not text.
    if (!n.parentElement?.closest("kbd")) out.push(n.textContent ?? "");
  }
  for (const el of root.querySelectorAll("[title], [placeholder], [aria-label]")) {
    for (const a of ["title", "placeholder", "aria-label"]) {
      const v = el.getAttribute(a);
      if (v) out.push(v);
    }
  }
  return out.map((s) => s.trim()).filter((s) => /[A-Za-z]{2,}/.test(s));
}

const project = {
  bundle: "/lib/Lisbon trip.ove",
  name: "Lisbon trip",
  itemCount: 3,
  aspectRatio: "16:9",
  durationSeconds: 12,
  updatedAt: 0,
} as unknown as ProjectSummary_Serialize;

describe("Home in the en-XA pseudo-locale", () => {
  it("shows no plain English text, the essentials card included", async () => {
    window.__oveMock!.captions = { installed: [], stepMs: 1 };
    window.__oveMock!.runtime = { installed: false, stepMs: 1 };
    window.__oveMock!.localAgents = ["claude"];
    setLanguage("en-XA");
    render(
      <Home projects={[project]} onOpenFile={() => {}} onBlank={() => {}} onOpenProject={() => {}} onPrompt={() => {}} />,
    );
    await screen.findByTestId("essentials-agent-claude");
    // Not text: the product's name, and the person's project name and its path.
    const allowed = new Set(["OpenVideoEditor", "Lisbon trip", "/lib/Lisbon trip.ove"]);
    const plain = texts(screen.getByTestId("home")).filter((s) => !allowed.has(s) && !s.includes("["));
    expect(plain).toEqual([]);
  });
});
