// Settings, as a person uses it with the keyboard (the pre-alpha UI pass): what Enter does in a field, where the focus
// goes after an action, what a screen reader is told, and what asks before it deletes.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { ShortcutsSettings } from "./keymap/ShortcutsSettings";
import { Settings } from "./Settings";
import { CatalogSettings } from "./settings/CatalogSettings";
import { GenerationSpend } from "./settings/GenerationSpend";
import { SkillsSection } from "./skills/SkillsSection";
import { initialSkills, skillText } from "./skills/skillsMock";

const mock = () => window.__oveMock!;
const noError = (e: { message: string }) => {
  throw new Error(e.message);
};

beforeEach(() => {
  mock().agent.hasKey = false;
  mock().agent.keyWorks = true;
});

describe("API keys", () => {
  it("saves the Anthropic key on Enter and keeps the focus in the field, also after Remove", async () => {
    render(<Settings onError={noError} initialSection="keys" />);
    const field = await screen.findByLabelText<HTMLInputElement>("Anthropic API key");
    field.focus();
    fireEvent.change(field, { target: { value: "sk-ant-abcdefghijk" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(mock().agent.hasKey).toBe(true));
    await waitFor(() => expect(field.value).toBe(""));
    expect(document.activeElement).toBe(field);
    expect(field.placeholder).toBe("Replace the key…");

    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    fireEvent.click(await screen.findByTestId("key-remove-yes"));
    await waitFor(() => expect(mock().agent.hasKey).toBe(false));
    await waitFor(() => expect(document.activeElement).toBe(field));
  });

  it("saves a service key on Enter and keeps the focus in the field", async () => {
    render(<Settings onError={noError} initialSection="keys" />);
    const field = await screen.findByLabelText<HTMLInputElement>("ElevenLabs API key");
    field.focus();
    fireEvent.change(field, { target: { value: "el-abcdefghijklmnop" } });
    await act(async () => fireEvent.keyDown(field, { key: "Enter" }));
    await waitFor(() => expect(screen.getByTestId("key-elevenlabs").textContent).toContain("key saved"));
    expect(field.value).toBe("");
    expect(document.activeElement).toBe(field);
  });
});

describe("Agents & command line", () => {
  it("names every Copy button after what it copies, and Copied goes back to Copy", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: () => Promise.resolve() },
      configurable: true,
    });
    try {
      mock().localAgents = ["opencode"];
      render(<Settings onError={noError} initialSection="agents" />);
      expect(await screen.findByRole("button", { name: "Copy ove doctor" })).toBeTruthy();
      expect(await screen.findByRole("button", { name: "Copy the steps for OpenCode" })).toBeTruthy();
      const copy = await screen.findByRole("button", { name: "Copy the configuration for Cursor" });
      await act(async () => fireEvent.click(copy));
      await waitFor(() => expect(copy.textContent).toBe("Copied"));
      await act(async () => vi.advanceTimersByTime(2000));
      expect(copy.textContent).toBe("Copy");
    } finally {
      mock().localAgents = [];
      Reflect.deleteProperty(navigator, "clipboard");
      vi.useRealTimers();
    }
  });
});

describe("Skills", () => {
  beforeEach(() => {
    mock().skills = initialSkills();
    mock().skills.store.push({ id: "my-cut", kind: "local", text: skillText("My cut", "How I cut.", "Steps.") });
  });

  it("asks before Remove deletes a skill of the person's own; Escape and Cancel keep it", async () => {
    render(<SkillsSection onError={noError} />);
    fireEvent.click(await screen.findByTestId("skills-tab-local"));
    fireEvent.click(await screen.findByTestId("skill-remove-my-cut"));
    const ask = await screen.findByTestId("skill-remove-confirm");
    expect(ask.textContent).toContain("My cut");
    expect(document.activeElement).toBe(screen.getByTestId("skill-remove-cancel"));
    expect(mock().skills.store.some((k) => k.id === "my-cut")).toBe(true);
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("skill-remove-confirm")).toBeNull());
    expect(mock().skills.store.some((k) => k.id === "my-cut")).toBe(true);

    fireEvent.click(screen.getByTestId("skill-remove-my-cut"));
    fireEvent.click(await screen.findByTestId("skill-remove-yes"));
    await waitFor(() => expect(mock().skills.store.some((k) => k.id === "my-cut")).toBe(false));
    expect((await screen.findByTestId("skills-message")).getAttribute("role")).toBe("status");
  });

  it("puts the focus in the editor it opens, names it, and says whether Export is open", async () => {
    render(<SkillsSection onError={noError} />);
    fireEvent.click(await screen.findByTestId("skill-open-caption-styling"));
    const text = await screen.findByTestId("skill-editor-text");
    expect(document.activeElement).toBe(text);
    expect(screen.getByRole("textbox", { name: "caption-styling (builtin, read-only)" })).toBe(text);
    const exp = screen.getByTestId("skill-export-caption-styling");
    expect(exp.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(exp);
    expect(exp.getAttribute("aria-expanded")).toBe("true");
  });
});

describe("Shortcuts", () => {
  const capture = (id: string, init: KeyboardEventInit) => {
    const button = screen.getByTestId(`bind-${id}`);
    button.focus(); // As a click does in the window.
    fireEvent.click(button);
    fireEvent.keyDown(window, init);
  };
  /** The table row just below the action's own row. */
  const rowAfter = (id: string) => screen.getByTestId(`keymap-row-${id}`).nextElementSibling;

  it("asks about a conflict under the row, with the focus on Cancel, and Escape cancels", async () => {
    render(<ShortcutsSettings />);
    capture("muteSelected", { key: "s", code: "KeyS" });
    const box = await screen.findByTestId("keymap-conflict");
    expect(rowAfter("muteSelected")?.contains(box)).toBe(true);
    expect(document.activeElement).toBe(screen.getByTestId("keymap-cancel"));
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("keymap-conflict")).toBeNull());
    expect(screen.getByTestId("bind-muteSelected").textContent).toBe("M");
    expect(document.activeElement).toBe(screen.getByTestId("bind-muteSelected"));
  });

  it("says why a chord is refused under the row it was meant for", async () => {
    render(<ShortcutsSettings />);
    capture("export", { key: "Delete", ctrlKey: true, altKey: true });
    const said = await screen.findByTestId("keymap-message");
    expect(rowAfter("export")?.contains(said)).toBe(true);
  });

  it("names each shortcut button and Reset button after its action", async () => {
    render(<ShortcutsSettings />);
    expect(screen.getByRole("button", { name: "Snapping on / off: S" })).toBeTruthy();
    capture("split", { key: "g", code: "KeyG" });
    expect(await screen.findByRole("button", { name: "Reset the shortcut for “Split at the playhead”" })).toBeTruthy();
  });
});

describe("Generation and Assistant", () => {
  it("saves the spending limit on Enter and announces a refused amount", async () => {
    render(<Settings onError={() => {}} initialSection="generation" />);
    const field = await screen.findByTestId<HTMLInputElement>("spend-cap-input");
    await waitFor(() => expect(field.value).not.toBe(""));
    fireEvent.change(field, { target: { value: "-1" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect((await screen.findByRole("alert")).textContent).toContain("$0 or more");
    fireEvent.change(field, { target: { value: "7" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(mock().spendCap).toBe(7));
  });

  it("saves the assistant's limits on Enter", async () => {
    mock().agent.hasKey = true;
    render(<Settings onError={noError} initialSection="assistant" />);
    const field = await screen.findByTestId<HTMLInputElement>("limit-requests");
    fireEvent.change(field, { target: { value: "41" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(screen.getByTestId("limits-save").textContent).toBe("Saved"));
  });

  it("saves the open project's generation budget on Enter", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    render(<GenerationSpend onError={noError} />);
    const field = await screen.findByTestId("project-budget");
    fireEvent.change(field, { target: { value: "-3" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(await screen.findByRole("alert")).toBeTruthy();
    fireEvent.change(field, { target: { value: "0.25" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(mock().calls).toContain("setProjectBudget:0.25"));
  });

  it("keeps a refused catalog address flagged when another catalog setting changes", async () => {
    render(<CatalogSettings onError={() => {}} />);
    const url = await screen.findByTestId<HTMLInputElement>("catalog-url");
    fireEvent.change(url, { target: { value: "http://catalog.example/c.json" } });
    fireEvent.keyDown(url, { key: "Enter" });
    expect((await screen.findByTestId("catalog-message")).textContent).toContain("https://");
    fireEvent.click(screen.getByTestId("catalog-refresh"));
    await act(async () => {});
    expect(screen.getByTestId("catalog-message").textContent).toContain("https://");
    expect(screen.getByTestId<HTMLInputElement>("catalog-refresh").checked).toBe(false);
  });
});

describe("Privacy and Storage", () => {
  it("shows a long crash summary whole on hover, and no endless … where there is no log folder", async () => {
    const summary = "panicked at 'index out of bounds', crates/ove-engine/src/timeline/a/very/long/path/mod.rs:1234:56";
    mock().crashReports = [{ path: "/r/1.txt", at: 1, summary, seen: true }];
    try {
      render(<Settings onError={noError} initialSection="privacy" />);
      expect((await screen.findByText(summary)).getAttribute("title")).toBe(summary);
      await waitFor(() => expect(screen.queryByText("…")).toBeNull());
    } finally {
      mock().crashReports = [];
    }
  });

  it("announces what removing a model did", async () => {
    mock().runtime.installed = true;
    render(<Settings onError={noError} initialSection="storage" />);
    fireEvent.click(await screen.findByTestId("model-remove-onnxruntime"));
    expect((await screen.findByTestId("models-message")).getAttribute("role")).toBe("status");
  });
});
