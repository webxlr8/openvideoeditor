// Home → Projects on Windows: the project card's menu and its question name the Recycle Bin, as Windows does.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";

beforeAll(async () => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue("Win32");
  window.__oveMock!.localAgents = [];
  window.__oveMock!.onboarding.assistant = null;
  await commands.createProject("Garden tour", null);
  await commands.closeProject();
});

afterAll(() => vi.restoreAllMocks());

describe("managing projects on Windows", () => {
  it("names the Recycle Bin", async () => {
    render(<App />);
    fireEvent.click(await screen.findByTestId("nav-projects"));
    const card = await waitFor(() => {
      const c = screen
        .getAllByTestId("project-card")
        .find((x) => x.querySelector("strong")?.textContent === "Garden tour");
      expect(c).toBeTruthy();
      return c!.closest(".project-card-wrap") as HTMLElement;
    });
    fireEvent.click(within(card).getByRole("button", { name: "Actions for “Garden tour”" }));
    expect(within(card).queryByRole("menuitem", { name: "Move to Trash" })).toBeNull();
    fireEvent.click(within(card).getByRole("menuitem", { name: "Move to Recycle Bin" }));
    const ask = await screen.findByRole("dialog", { name: "Move to Recycle Bin" });
    expect(ask.textContent).toContain(
      "Move “Garden tour” to the Recycle Bin? You can restore it from the Recycle Bin.",
    );
    expect(within(ask).getByRole("button", { name: "Move to Recycle Bin" })).toBeTruthy();
  });
});
