import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { commands } from "../bridge";

async function stock() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  fireEvent.click(screen.getByTestId("rail-media"));
  fireEvent.click(await screen.findByTestId("stock-open"));
  return screen.findByTestId("stock");
}

describe("stock media", () => {
  it("asks for a Pexels key in place, then searches, picks and adds to the Stock folder", async () => {
    await commands.clearProviderKey("pexels");
    const view = await stock();
    // No key: the Pexels key entry, not a search box.
    const entry = await within(view).findByTestId("key-pexels");
    expect(screen.queryByTestId("stock-query")).toBeNull();
    fireEvent.change(entry.querySelector("input")!, { target: { value: "pexels-test-key-0123456789" } });
    fireEvent.click(within(entry).getByText("Save"));
    const box = await screen.findByTestId<HTMLInputElement>("stock-query");

    fireEvent.change(box, { target: { value: "harbour at dawn" } });
    fireEvent.click(screen.getByTestId("stock-search"));
    await waitFor(() => expect(screen.getAllByTestId("stock-tile").length).toBe(6));
    fireEvent.click(screen.getByTestId("stock-more"));
    await waitFor(() => expect(screen.getAllByTestId("stock-tile").length).toBe(12));
    expect(screen.queryByTestId("stock-more")).toBeNull();

    const tiles = screen.getAllByTestId("stock-tile");
    fireEvent.click(tiles[0]);
    fireEvent.click(tiles[2]);
    expect(screen.getByTestId("stock-add").textContent).toBe("Add 2 to project");
    fireEvent.click(screen.getByTestId("stock-add"));
    await waitFor(() => expect(screen.getByTestId("stock-add").textContent).toBe("Pick to add"));
    const v = await commands.projectView();
    const added = v.status === "ok" ? (v.data?.media ?? []).filter((m) => m.folder === "Stock") : [];
    expect(added.map((m) => m.name)).toEqual(["harbour at dawn 1", "harbour at dawn 3"]);
    expect(added[0].tags).toEqual(["Pexels", "by Author 1"]);

    // Videos search the same words.
    fireEvent.click(screen.getByTestId("stock-kind-video"));
    await waitFor(() => expect(window.__oveMock!.calls).toContain("stockSearch:video:harbour at dawn:1"));
    fireEvent.click(screen.getByTestId("stock-close"));
    expect(await screen.findByTestId("media-search")).toBeTruthy();
    await commands.clearProviderKey("pexels");
  });
});
