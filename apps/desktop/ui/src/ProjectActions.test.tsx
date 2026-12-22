// Home → Projects: a project can be renamed and moved to the Trash from its card, without opening it. Moving it to
// the Trash asks first; the list follows either change.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";

beforeAll(async () => {
  for (const name of ["Beach day", "Harbour walk"]) {
    await commands.createProject(name, null);
    await commands.closeProject();
  }
});

beforeEach(() => {
  window.__oveMock!.localAgents = [];
  window.__oveMock!.onboarding.assistant = null;
});

async function names(): Promise<string[]> {
  const r = await commands.listProjects();
  return r.status === "ok" ? r.data.map((p) => p.name) : [];
}

/** Home → Projects, and the card of the project named `name`. */
async function cardOf(name: string): Promise<HTMLElement> {
  render(<App />);
  fireEvent.click(await screen.findByTestId("nav-projects"));
  await waitFor(() => expect(cardNames()).toContain(name));
  const card = screen.getAllByTestId("project-card").find((c) => c.querySelector("strong")?.textContent === name);
  return card!.closest(".project-card-wrap") as HTMLElement;
}

/** The names on the cards of Home → Projects. */
function cardNames(): string[] {
  const page = screen.getByTestId("projects-page");
  return within(page)
    .queryAllByTestId("project-card")
    .map((c) => c.querySelector("strong")?.textContent ?? "");
}

describe("managing projects on Home", () => {
  it("renames a project without opening it", async () => {
    const card = await cardOf("Beach day");
    fireEvent.click(within(card).getByRole("button", { name: "Actions for “Beach day”" }));
    fireEvent.click(within(card).getByRole("menuitem", { name: "Rename…" }));
    const dialog = await screen.findByRole("dialog", { name: "Rename project" });
    const field = within(dialog).getByRole("textbox", { name: "Name" });
    expect(field).toHaveProperty("value", "Beach day");
    fireEvent.change(field, { target: { value: "Beach evening" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Rename" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(cardNames()).toContain("Beach evening"));
    expect(cardNames()).not.toContain("Beach day");
    expect(await names()).toContain("Beach evening");
    expect(await names()).not.toContain("Beach day");
    expect(screen.queryByTestId("editor")).toBeNull();
  });

  it("moves a project to the Trash only after asking", async () => {
    const card = await cardOf("Harbour walk");
    fireEvent.click(within(card).getByRole("button", { name: "Actions for “Harbour walk”" }));
    fireEvent.click(within(card).getByRole("menuitem", { name: "Move to Trash" }));
    const ask = await screen.findByRole("dialog", { name: "Move to Trash" });
    expect(ask.textContent).toContain("Move “Harbour walk” to the Trash? You can restore it from the Trash.");

    // Cancel keeps it.
    fireEvent.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await names()).toContain("Harbour walk");

    fireEvent.click(within(card).getByRole("button", { name: "Actions for “Harbour walk”" }));
    fireEvent.click(within(card).getByRole("menuitem", { name: "Move to Trash" }));
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Move to Trash" }));

    await waitFor(() => expect(cardNames()).not.toContain("Harbour walk"));
    expect(await names()).not.toContain("Harbour walk");
  });

  it("shows why a project could not be moved to the Trash", async () => {
    await commands.createProject("Gone already", null);
    await commands.closeProject();
    const card = await cardOf("Gone already");
    fireEvent.click(within(card).getByRole("button", { name: "Actions for “Gone already”" }));
    fireEvent.click(within(card).getByRole("menuitem", { name: "Move to Trash" }));
    const ask = await screen.findByRole("dialog");
    // Something else removed it while the question was open.
    const listed = await commands.listProjects();
    const bundle = listed.status === "ok" ? listed.data.find((p) => p.name === "Gone already")!.bundle : "";
    expect((await commands.trashProject(bundle)).status).toBe("ok");

    fireEvent.click(within(ask).getByRole("button", { name: "Move to Trash" }));
    expect(await screen.findByText("That project is not in the library.")).toBeTruthy();
  });

  it("refuses to move the open project to the Trash", async () => {
    const created = await commands.createProject("Being edited", null);
    const bundle = created.status === "ok" ? created.data.bundle : "";
    const r = await commands.trashProject(bundle);
    await commands.closeProject();
    expect(r.status === "error" && r.error.message).toBe(
      "This project is open in the editor. Close it, then move it to the Trash.",
    );
    expect(await names()).toContain("Being edited");
  });
});
