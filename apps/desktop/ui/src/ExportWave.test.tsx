// The export dialog, the Exports panel and subtitle files: what a person sees and can reach while exporting.
import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ExportsPanel } from "./Panels";

const noop = () => undefined;

afterEach(() => {
  window.__oveMock!.exportHold = false;
});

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
