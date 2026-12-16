// Settings' text goes through the localization runtime (add-preferences-i18n-and-keymaps task 4.1): in the en-XA
// pseudo-locale no plain English is left in any section, apart from names that are not text (the product's, the
// providers' and the assistants' names, commands, paths, key names, a language's own name) and what the native side
// sends as data (provider and model descriptions, cache kinds, skill names and sources, version details).
import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { commands } from "./bridge";
import { setLanguage } from "./i18n";
import { Settings, type SettingsSection } from "./Settings";

afterEach(() => setLanguage("en"));

/** Visible text and the text people meet as titles, placeholders and labels. */
function texts(root: HTMLElement): string[] {
  const out: string[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    // Key names (⌘F, Ctrl+F, also on the shortcut buttons), commands to copy and file contents are not text.
    if (!n.parentElement?.closest("kbd, .kbd-btn, code, pre, textarea")) out.push(n.textContent ?? "");
  }
  for (const el of root.querySelectorAll("[title], [placeholder], [aria-label]")) {
    for (const a of ["title", "placeholder", "aria-label"]) {
      const v = el.getAttribute(a);
      if (v) out.push(v);
    }
  }
  return out.map((s) => s.trim()).filter((s) => /[A-Za-z]{2,}/.test(s));
}

function data<T>(r: { status: "ok"; data: T } | { status: "error" }): T {
  if (r.status !== "ok") throw new Error("the mock refused");
  return r.data;
}

/** Names and data the native side sends, shown as they are. */
async function nativeData(): Promise<Set<string>> {
  const out: (string | null | undefined)[] = [];
  const catalog = JSON.parse(await commands.generationCatalog()) as {
    keys: { label: string; usedFor?: string; keyUrl: string }[];
  };
  for (const k of catalog.keys) out.push(k.label, k.usedFor, k.keyUrl);
  const info = data(await commands.appInfo());
  out.push(info.libraryDir, info.logDir, info.decodeCapabilities);
  for (const a of data(await commands.detectAgents())) out.push(a.name, a.vendor);
  for (const c of data(await commands.connectors())) out.push(c.name, c.configFile);
  const models = data(await commands.localModels());
  out.push(models.root);
  for (const m of models.models) out.push(m.purpose, m.id, m.host, m.location, m.licence);
  for (const r of data(await commands.storageUsage()).rows) out.push(r.label);
  const skills = data(await commands.skillsView());
  out.push(skills.root);
  for (const s of skills.skills) out.push(s.name, s.id, s.description, s.source);
  return new Set(out.filter((s): s is string => !!s));
}

/** Not text: product and language names, commands, variables and paths shown in the code face, example input. */
const NAMES = [
  "OpenVideoEditor",
  "Anthropic",
  "English",
  "sk-ant-…",
  "OVE_LIBRARY",
  "ove",
  "/usr/bin/ove",
  "ove docs agents",
  "ove mcp",
];

/** Each section, and an element that is there once the section has loaded what it shows. */
const SECTIONS: [SettingsSection, string][] = [
  ["general", "general-settings"],
  ["library", "library-dir"],
  ["keys", "key-fal"],
  ["generation", "catalog-settings"],
  ["assistant", "assistant-limits"],
  ["agents", "connector-cursor"],
  ["skills", "skill-caption-styling"],
  ["shortcuts", "shortcut-table"],
  ["appearance", "settings"],
  ["storage", "cache-thumbnails"],
  ["activity", "activity-no-project"],
  ["rendering", "compositing-status"],
  ["privacy", "privacy-list"],
  ["about", "check-updates"],
];

describe("Settings in the en-XA pseudo-locale", () => {
  it.each(SECTIONS)("shows no plain English text in %s", async (section, ready) => {
    window.__oveMock!.agent.hasKey = true;
    const allowed = new Set([...NAMES, ...(await nativeData())]);
    setLanguage("en-XA");
    render(<Settings onError={() => {}} initialSection={section} />);
    await screen.findAllByTestId(ready);
    await waitFor(() => {
      // A bracket marks pseudo-locale text; a message cut around an element (a path in the code face) leaves pieces
      // that carry only its opening or only its closing bracket.
      const plain = texts(screen.getByTestId("settings")).filter((s) => !allowed.has(s) && !/[[\]]/.test(s));
      expect(plain).toEqual([]);
    });
  });

  it("keeps the English text, apostrophes included", async () => {
    render(<Settings onError={() => {}} initialSection="skills" />);
    await screen.findByTestId("skill-caption-styling");
    expect(screen.getByTestId("skills-section").textContent).toContain(
      "A skill is text only. It can't run anything, and it can't give an agent more tools.",
    );
  });
});
