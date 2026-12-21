// Exporting an empty timeline: the media-file export cannot start, and the dialog says why and what to do instead of
// refusing only after a file was chosen.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ExportDialog } from "./ExportDialog";

const noop = () => undefined;

async function openDialog(duration: number) {
  render(<ExportDialog projectName="Sample" duration={duration} onClose={noop} onError={noop} />);
  const dialog = await screen.findByTestId("export-dialog");
  await within(dialog).findByTestId("export-presets");
  return dialog;
}

describe("export dialog with an empty timeline", () => {
  it("disables Export and says the timeline is empty", async () => {
    await openDialog(0);
    expect(screen.getByTestId("export-empty").textContent).toBe("The timeline is empty. Add a clip first.");
    expect(screen.getByTestId<HTMLButtonElement>("export-start").disabled).toBe(true);
  });

  it("keeps Export disabled when a part of the empty timeline is chosen", async () => {
    await openDialog(0);
    fireEvent.click(screen.getByTestId("export-range-part"));
    expect(screen.getByTestId("export-empty").textContent).toBe("The timeline is empty. Add a clip first.");
    expect(screen.getByTestId<HTMLButtonElement>("export-start").disabled).toBe(true);
  });

  it("allows Export when the timeline has something on it", async () => {
    await openDialog(12.5);
    await waitFor(() => expect(screen.getByTestId<HTMLButtonElement>("export-start").disabled).toBe(false));
    expect(screen.queryByTestId("export-empty")).toBeNull();
  });
});
