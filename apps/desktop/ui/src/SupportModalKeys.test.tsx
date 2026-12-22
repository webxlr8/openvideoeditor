// Home's dialogs (Changelog, Send feedback, the feedback queue) answer the keyboard like the editor's: the focus moves
// in when they open, Tab stays inside, and the focus goes back to the control that opened them. Found in the UX pass:
// Tab from the last control of Send feedback left the dialog for the page behind it.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { Modal } from "./Support";

function Opener() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Open</button>
      {open && (
        <Modal label="Send feedback" testId="m" className="support-modal" onClose={() => setOpen(false)}>
          <textarea aria-label="Report" />
          <button>Copy</button>
        </Modal>
      )}
    </>
  );
}

function openDialog() {
  render(<Opener />);
  const open = screen.getByText("Open");
  open.focus();
  fireEvent.click(open);
  return open;
}

describe("Home's dialogs and the keyboard", () => {
  it("moves the focus into the dialog when it opens", () => {
    openDialog();
    expect(screen.getByRole("dialog").contains(document.activeElement)).toBe(true);
  });

  it("takes Tab from the last control back to the first", () => {
    openDialog();
    screen.getByText("Copy").focus();
    fireEvent.keyDown(window, { key: "Tab" });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close" }));
  });

  it("gives the focus back to the control that opened it when Escape closes it", () => {
    const open = openDialog();
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(open);
  });
});
