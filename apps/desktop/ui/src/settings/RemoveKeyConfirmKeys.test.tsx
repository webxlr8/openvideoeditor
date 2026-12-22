// "Remove the API key?" answers the keyboard: the focus moves to Cancel when it appears, Escape cancels, and the focus
// goes back to the Remove button. Found in the app audit: after Remove (Settings → API keys, or the chat's model menu)
// the focus stayed on the page behind, so a keyboard user had to Tab to find the question, and Escape did nothing.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { RemoveKeyConfirm } from "./RemoveKeyConfirm";

function Row() {
  const [asking, setAsking] = useState(false);
  const [removed, setRemoved] = useState(false);
  return (
    <>
      <button onClick={() => setAsking(true)}>Remove</button>
      {removed && <p>removed</p>}
      {asking && (
        <RemoveKeyConfirm
          provider="Anthropic"
          onRemove={() => {
            setAsking(false);
            setRemoved(true);
          }}
          onCancel={() => setAsking(false)}
        />
      )}
    </>
  );
}

function ask() {
  render(<Row />);
  const remove = screen.getByRole("button", { name: "Remove" });
  remove.focus();
  fireEvent.click(remove);
  return remove;
}

describe("removing an API key, from the keyboard", () => {
  it("moves the focus to Cancel when the question appears", () => {
    ask();
    expect(document.activeElement).toBe(screen.getByTestId("key-remove-cancel"));
  });

  it("cancels on Escape, keeps the key and gives the focus back to Remove", () => {
    const remove = ask();
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(screen.queryByTestId("key-remove-confirm")).toBeNull();
    expect(screen.queryByText("removed")).toBeNull();
    expect(document.activeElement).toBe(remove);
  });
});
