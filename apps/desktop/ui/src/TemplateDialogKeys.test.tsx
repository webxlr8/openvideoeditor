// The template dialog (Home → a template card) answers the keyboard like the other dialogs: Escape closes it, Tab
// stays inside it, and the focus goes back to the card that opened it. Found in the app audit: Escape did nothing and
// Tab from Start went on to the cards behind the dialog.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { useModalKeys } from "./useModalKeys";

function Box({ onClose }: { onClose: () => void }) {
  const box = useModalKeys<HTMLDivElement>(onClose);
  return (
    <div role="dialog" aria-label="Box" ref={box}>
      <input aria-label="First field" autoFocus />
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

async function openTemplate() {
  render(<App />);
  fireEvent.click(screen.getByTestId("nav-templates"));
  await screen.findByTestId("templates-page");
  const card = screen.getAllByTestId(/^template-/).find((e) => e.classList.contains("template-card"))!;
  card.focus();
  fireEvent.click(card);
  await screen.findByTestId("template-dialog");
  return card;
}

describe("the template dialog and the keyboard", () => {
  it("closes on Escape and gives the focus back to the card", async () => {
    const card = await openTemplate();
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(screen.queryByTestId("template-dialog")).toBeNull();
    expect(document.activeElement).toBe(card);
  });

  it("takes Tab from Start back to the first control of the dialog", async () => {
    await openTemplate();
    screen.getByTestId("template-start").focus();
    fireEvent.keyDown(window, { key: "Tab" });
    expect(screen.getByTestId("template-dialog").contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close" }));
  });

  it("gives the focus back to the opener when a field inside took it on open", () => {
    render(<Opener />);
    const open = screen.getByText("Open");
    open.focus();
    fireEvent.click(open);
    expect(document.activeElement).toBe(screen.getByLabelText("First field"));
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(document.activeElement).toBe(open);
  });
});
