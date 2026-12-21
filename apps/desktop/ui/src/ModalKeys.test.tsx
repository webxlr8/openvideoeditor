// Dialogs answer the keyboard: Escape closes them, the focus moves in when they open and stays inside on Tab, and it
// goes back to the control that opened them when they close. Found in the UX pass: Export and History ignored
// Escape and left the focus behind them on the page.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { ExportDialog } from "./ExportDialog";
import { HistoryPanel } from "./HistoryPanel";
import { useModalKeys } from "./useModalKeys";

function Box({ onClose }: { onClose: () => void }) {
  const box = useModalKeys<HTMLDivElement>(onClose);
  return (
    <div role="dialog" aria-label="Box" ref={box}>
      <button>First</button>
      <input aria-label="Middle" />
      <button>Last</button>
    </div>
  );
}

function Opener() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Open</button>
      {open && <Box onClose={() => setOpen(false)} />}
    </>
  );
}

const escape = () => act(() => void fireEvent.keyDown(window, { key: "Escape" }));

describe("dialog keys", () => {
  it("closes the Export dialog on Escape", () => {
    const onClose = vi.fn();
    render(<ExportDialog projectName="Sample" onClose={onClose} onError={() => undefined} />);
    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("closes History on Escape", () => {
    const onClose = vi.fn();
    render(<HistoryPanel rev={1} onClose={onClose} onEdit={() => undefined} onError={() => undefined} />);
    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("moves the focus into a dialog when it opens", () => {
    render(<Opener />);
    const open = screen.getByText("Open");
    open.focus();
    fireEvent.click(open);
    expect(screen.getByRole("dialog").contains(document.activeElement)).toBe(true);
  });

  it("keeps Tab and Shift+Tab inside the dialog", () => {
    render(<Box onClose={() => undefined} />);
    screen.getByText("Last").focus();
    fireEvent.keyDown(window, { key: "Tab" });
    expect(document.activeElement).toBe(screen.getByText("First"));
    fireEvent.keyDown(window, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(screen.getByText("Last"));
  });

  it("gives the focus back to the control that opened the dialog", () => {
    render(<Opener />);
    const open = screen.getByText("Open");
    open.focus();
    fireEvent.click(open);
    escape();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(open);
  });
});
