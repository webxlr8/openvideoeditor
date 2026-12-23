// The export dialog, the Exports panel and subtitle files: what a person sees and can reach while exporting.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { commands } from "./bridge";
import { ExportDialog } from "./ExportDialog";
import { ExportsPanel } from "./Panels";

const noop = () => undefined;

afterEach(() => {
  window.__oveMock!.exportHold = false;
});

// Opening a project and the dialog takes a few seconds on a busy machine.
vi.setConfig({ testTimeout: 30_000 });

/** The dialog for a 10 s timeline of an open project, with its settings checked. */
async function openDialog() {
  await commands.createProject("Sample", null);
  render(<ExportDialog projectName="Sample" duration={10} onClose={noop} onError={noop} />);
  const dialog = await screen.findByTestId("export-dialog");
  await within(dialog).findByTestId("export-presets");
  await waitFor(() => expect(screen.getByTestId("export-summary").textContent).not.toBe(""));
  return dialog;
}

describe("Exports panel", () => {
  it("says in plain words what the empty list is for", async () => {
    render(<ExportsPanel onError={noop} />);
    const panel = await screen.findByTestId("exports-panel");
    await waitFor(() =>
      expect(panel.textContent).toContain(
        "Your exports show here while they wait, run and finish, including the ones started from the command line or by an agent.",
      ),
    );
  });
});

describe("export dialog", () => {
  it("keeps the reason Export cannot start beside the button, in the footer that stays in view", async () => {
    await openDialog();
    const footer = screen.getByTestId("export-start").parentElement!;
    expect(footer.contains(screen.getByTestId("export-summary"))).toBe(true);
    fireEvent.click(screen.getByTestId("export-range-part"));
    fireEvent.change(screen.getByTestId("export-range-end"), { target: { value: "99" } });
    const why = await screen.findByTestId("export-invalid");
    expect(footer.contains(why)).toBe(true);
  });
});
