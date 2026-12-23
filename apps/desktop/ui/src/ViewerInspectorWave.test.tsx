import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { NumberField } from "./Inspector";
import { GuidesMenu } from "./overlay/GuideLayer";
import { NO_GUIDES } from "./overlay/guides";
import { ViewerOverlay } from "./overlay/ViewerOverlay";
import { commands } from "./bridge";
import { addItems, type Fields } from "./edit";

async function editorWithClip() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1));
  await screen.findByTestId("inspector");
}

async function inspectClip() {
  fireEvent.pointerDown(screen.getAllByTestId("clip")[0], { button: 0, clientX: 300 });
  fireEvent.pointerUp(window);
  await screen.findByTestId("inspector");
}

async function clipDetail(): Promise<Fields> {
  const v = await commands.projectView();
  const id = v.status === "ok" && v.data ? v.data.items.find((i) => i.kind === "video")!.id : "";
  const d = await commands.itemDetail(id);
  return d.status === "ok" ? (JSON.parse(d.data) as Fields) : {};
}

/** Rendering the whole app is slow on a busy machine. */
const SLOW = 60_000;

const options = (select: HTMLElement) => [...(select as HTMLSelectElement).options].map((o) => [o.value, o.text]);

describe("transition easing and direction words", () => {
  it("the Transitions panel shows words for the catalogue's easings and directions", async () => {
    await editorWithClip();
    fireEvent.click(screen.getByTestId("rail-transitions"));
    const easing = await screen.findByTestId("transition-easing");
    expect(options(easing)).toEqual([
      ["linear", "Linear"],
      ["ease-in", "Ease in"],
      ["ease-out", "Ease out"],
      ["ease-in-out", "Ease in-out"],
    ]);
    expect((await screen.findByTestId("transition-dir-left")).textContent).toBe("← Left");
    expect(screen.getByTestId("transition-dir-down").textContent).toBe("↓ Down");
    // The stored value is still the catalogue's id.
    fireEvent.change(easing, { target: { value: "ease-out" } });
    fireEvent.click(screen.getByTestId("transition-dir-up"));
    fireEvent.click((await screen.findByTestId("transition-wipe")).querySelector("button")!);
    await waitFor(async () =>
      expect((await clipDetail()).transitionIn).toEqual({ type: "wipe", duration: 0.5, easing: "ease-out", direction: "up" }),
    );
  }, SLOW);

  it("the inspector's transition editor shows the same words and keeps an easing it does not list", async () => {
    await editorWithClip();
    const v = await commands.projectView();
    const id = v.status === "ok" && v.data ? v.data.items.find((i) => i.kind === "video")!.id : "";
    await commands.updateItem(id, JSON.stringify({ transitionIn: { type: "wipe", duration: 0.5, easing: "steps", direction: "left" } }), [], null);
    await inspectClip();
    fireEvent.click(screen.getByTestId("insp-tab-general"));
    const easing = await screen.findByTestId("insp-transitionIn-easing");
    await waitFor(() => expect((easing as HTMLSelectElement).value).toBe("steps"));
    expect(options(easing).slice(1)).toEqual([
      ["linear", "Linear"],
      ["ease-in", "Ease in"],
      ["ease-out", "Ease out"],
      ["ease-in-out", "Ease in-out"],
    ]);
    expect(screen.getByTestId("insp-transitionIn-dir-right").textContent).toBe("Right");
  }, SLOW);
});

describe("viewer toolbar on a narrow viewer", () => {
  it("the zoom menu also enters full screen (a narrow viewer hides the full-screen button)", async () => {
    await editorWithClip();
    fireEvent.click(screen.getByTestId("viewer-zoom-button"));
    const item = await screen.findByTestId("viewer-zoom-item-fullscreen");
    expect(item.textContent).toContain("Full screen");
    fireEvent.click(item);
    await waitFor(() => expect(screen.getByTestId("viewer-area").dataset.full).toBe("true"));
  }, SLOW);
});

describe("inspector number fields", () => {
  const field = (value = 64, step?: number) => {
    const onCommit = vi.fn();
    render(<NumberField label="Size" unit="px" value={value} step={step} testId="n" onCommit={onCommit} />);
    return { input: screen.getByTestId<HTMLInputElement>("n"), onCommit };
  };
  const type = (input: HTMLInputElement, text: string) => {
    fireEvent.change(input, { target: { value: text } });
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.blur(input);
  };

  it("an emptied field goes back to its value instead of setting 0", () => {
    const { input, onCommit } = field();
    type(input, "");
    type(input, "   ");
    type(input, "big");
    expect(onCommit).not.toHaveBeenCalled();
    expect(input.value).toBe("64");
  });

  it("takes a number typed with its unit", () => {
    const { input, onCommit } = field();
    type(input, "72px");
    type(input, " 80 px ");
    expect(onCommit.mock.calls).toEqual([[72], [80]]);
  });

  it("the arrow keys step the value, Shift by ten steps, one commit a press", () => {
    const { input, onCommit } = field(1, 0.05);
    fireEvent.keyDown(input, { key: "ArrowUp" });
    fireEvent.keyDown(input, { key: "ArrowUp" });
    fireEvent.keyUp(input, { key: "ArrowUp" });
    expect(onCommit.mock.calls).toEqual([[1.1]]);
    fireEvent.keyDown(input, { key: "ArrowDown", shiftKey: true });
    fireEvent.keyUp(input, { key: "ArrowDown", shiftKey: true });
    expect(onCommit.mock.calls[1]).toEqual([0.5]);
  });
});

describe("inspector colour wells", () => {
  it("dragging in the colour picker makes one revision, when the picker closes", async () => {
    await editorWithClip();
    fireEvent.click(screen.getByTestId("rail-effects"));
    fireEvent.click(await screen.findByTestId("effect-duotone-clip"));
    await waitFor(async () => expect(((await clipDetail()).effects as Fields[] | undefined)?.[0]?.type).toBe("duotone"));
    await inspectClip();
    fireEvent.click(screen.getByTestId("insp-tab-effects"));
    const well = await screen.findByTestId<HTMLInputElement>("fx-duotone-shadows");
    const rev = async () => {
      const v = await commands.projectView();
      return v.status === "ok" ? (v.data?.rev ?? -1) : -1;
    };
    const before = await rev();
    // The picker sends an input event for every move.
    for (const c of ["#ff0000", "#ee1100", "#dd2200"]) fireEvent.input(well, { target: { value: c } });
    await new Promise((r) => setTimeout(r, 50));
    expect(await rev()).toBe(before);
    expect(well.value).toBe("#dd2200");
    // Closing the picker sends change.
    fireEvent.change(well, { target: { value: "#cc3300" } });
    await waitFor(async () => expect(((await clipDetail()).effects as Fields[])[0].shadows).toEqual([0.8, 0.2, 0]));
    expect(await rev()).toBe(before + 1);
  }, SLOW);
});

describe("viewer handles", () => {
  it("each corner's scale cursor points along its own diagonal", async () => {
    await commands.createProject("Corners", null);
    const r = await addItems([{ id: "clip", trackId: "t_main", type: "video", startTime: 0, endTime: 5, mediaItemId: "m" }], "setup");
    if (r.status !== "ok") throw new Error(r.error.message);
    render(
      <ViewerOverlay
        project={r.data}
        time={1}
        playing={false}
        selection={["clip"]}
        width={320}
        height={180}
        onSelect={() => {}}
        onEdit={() => {}}
        onError={(e) => {
          throw new Error(e.message);
        }}
      />,
    );
    await screen.findByTestId("handle-scale-3");
    expect([0, 1, 2, 3].map((i) => (screen.getByTestId(`handle-scale-${i}`) as unknown as SVGElement).style.cursor)).toEqual([
      "nwse-resize",
      "nesw-resize",
      "nwse-resize",
      "nesw-resize",
    ]);
  });
});

describe("guides menu", () => {
  it("opens up from the full-screen controls at the bottom of the screen", async () => {
    await editorWithClip();
    fireEvent.click(screen.getByTestId("viewer-fullscreen"));
    fireEvent.click(await screen.findByTestId("fs-guides-button"));
    expect(screen.getByTestId("fs-guides-menu").className).toContain("menu-up");
  }, SLOW);

  it("Esc closes it and gives the focus back to its button", () => {
    render(<GuidesMenu guides={NO_GUIDES} presets={[]} onChange={() => {}} onPresets={() => {}} />);
    fireEvent.click(screen.getByTestId("guides-button"));
    screen.getByTestId("guides-thirds").focus();
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.queryByTestId("guides-menu")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("guides-button"));
  });
});

describe("rotate handle of a full-frame layer", () => {
  it("sits inside the picture's top edge when above it would leave the picture", async () => {
    await commands.createProject("Full frame", null);
    const r = await addItems([{ id: "clip", trackId: "t_main", type: "video", startTime: 0, endTime: 5, mediaItemId: "m" }], "setup");
    if (r.status !== "ok") throw new Error(r.error.message);
    render(
      <ViewerOverlay
        project={r.data}
        time={1}
        playing={false}
        selection={["clip"]}
        width={320}
        height={180}
        onSelect={() => {}}
        onEdit={() => {}}
        onError={(e) => {
          throw new Error(e.message);
        }}
      />,
    );
    const handle = await screen.findByTestId("handle-rotate");
    expect(Number(handle.getAttribute("cx"))).toBe(160);
    expect(Number(handle.getAttribute("cy"))).toBe(28);
  });
});
