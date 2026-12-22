// Home, found in the alpha UI pass: a template's Start left the focus on the button when a field was missing (on a
// short window the field was scrolled out of view) and Enter in a field did nothing; a long project name could not
// be read anywhere on its card; "No projects match" sat under the Blank project card; and a double click on Blank
// project made two projects while the first was still being made.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { ProjectSummary_Serialize } from "./bindings";
import { type Result, commands } from "./bridge";
import { Home } from "./Home";
import { PROJECT_TEMPLATES, templateFields } from "./templates";

const LONG = "Summer trip to the coast with the whole family and friends, final cut v3";

const summary = (name: string, bundle: string): ProjectSummary_Serialize => ({
  bundle,
  id: bundle,
  name,
  updatedAt: Date.now(),
  aspectRatio: "16:9",
  durationSeconds: 12,
  itemCount: 2,
  damaged: null,
  thumbnail: null,
});

function renderHome(props: Partial<Parameters<typeof Home>[0]> = {}) {
  render(
    <Home
      projects={[]}
      onOpenFile={vi.fn()}
      onBlank={vi.fn()}
      onOpenProject={vi.fn()}
      {...props}
    />,
  );
}

/** A template with a required one-line field. */
const TEMPLATE = PROJECT_TEMPLATES.find((t) =>
  templateFields(t).some((f) => f.required && f.kind === "text"),
)!;

function openTemplate() {
  fireEvent.click(screen.getByTestId("nav-templates"));
  fireEvent.click(screen.getByTestId(`template-${TEMPLATE.id}`));
  return screen.getByTestId("template-dialog");
}

// The first render of Home loads a lot under a busy machine.
describe("Home, alpha UI pass", { timeout: 30_000 }, () => {
  it("puts the focus on the first missing field when Start is pressed", () => {
    renderHome();
    const dialog = openTemplate();
    const start = within(dialog).getByTestId("template-start");
    start.focus();
    fireEvent.click(start);
    const first = templateFields(TEMPLATE).find((f) => f.required)!;
    expect(document.activeElement).toBe(dialog.querySelector(`#tf-${first.id}`));
  });

  it("starts the project on Enter in a one-line field", () => {
    const onTemplate = vi.fn();
    renderHome({ onTemplate });
    const dialog = openTemplate();
    for (const f of templateFields(TEMPLATE).filter((f) => f.required))
      fireEvent.change(dialog.querySelector(`#tf-${f.id}`)!, { target: { value: "Something" } });
    const line = templateFields(TEMPLATE).find((f) => f.kind === "text")!;
    fireEvent.keyDown(dialog.querySelector(`#tf-${line.id}`)!, { key: "Enter" });
    expect(onTemplate).toHaveBeenCalledOnce();
  });

  it("shows a project's whole name in its card's tooltip", () => {
    renderHome({ projects: [summary(LONG, "/library/long.ove")] });
    fireEvent.click(screen.getByTestId("nav-projects"));
    const card = screen.getByTestId("project-card");
    expect(card.getAttribute("title")).toContain(LONG);
  });

  it("says that no project matches above the grid", () => {
    renderHome({ projects: [summary("Beach day", "/library/beach.ove")] });
    fireEvent.change(screen.getByTestId("home-search"), { target: { value: "zzz" } });
    const empty = screen.getByTestId("search-empty");
    const grid = screen.getByTestId("project-grid");
    expect(empty.compareDocumentPosition(grid) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("makes one project when Blank project is clicked twice while it is being made", async () => {
    let finish: (r: Result<never>) => void = () => {};
    const create = vi
      .spyOn(commands, "createProject")
      .mockImplementation(() => new Promise((resolve) => (finish = resolve)));
    try {
      render(<App />);
      const blank = await screen.findByTestId("home-blank");
      fireEvent.click(blank);
      fireEvent.click(blank);
      expect(create).toHaveBeenCalledTimes(1);
      await act(async () => finish({ status: "error", error: { kind: "io", message: "Disk full." } as never }));
      // Once the first attempt is over (here it failed), Blank project works again.
      await waitFor(() => expect(screen.getByTestId("home-blank")).toBeTruthy());
      fireEvent.click(screen.getByTestId("home-blank"));
      expect(create).toHaveBeenCalledTimes(2);
    } finally {
      create.mockRestore();
    }
  });
});
