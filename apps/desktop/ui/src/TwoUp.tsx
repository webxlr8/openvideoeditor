// The two-up view over the viewer while a slip, slide or roll is dragged: the outgoing frame on the left, the incoming
// frame on the right (for a slip: the item's new first and last frames). It covers the normal picture until the drag
// ends. `data-latency` is the time from the pointer move to both frames on screen, for the newest pair.
import { useRef, useState } from "react";
import type { TwoUpFrame } from "./bindings";
import { useTwoUp } from "./twoUpStore";

function fmt(s: number) {
  const m = Math.floor(s / 60);
  return `${m}:${(s - m * 60).toFixed(2).padStart(5, "0")}`;
}

function Side({ frame, side, onLoad }: { frame: TwoUpFrame | null; side: "left" | "right"; onLoad: () => void }) {
  return (
    <figure className="two-up-side" data-testid={`two-up-${side}`} data-item={frame?.item ?? ""}>
      {frame?.url ? <img src={frame.url} alt="" onLoad={onLoad} draggable={false} /> : <div className="two-up-none" />}
      {frame && <figcaption>{fmt(frame.source ?? 0)}</figcaption>}
    </figure>
  );
}

export function TwoUp() {
  const s = useTwoUp();
  const box = useRef<HTMLDivElement>(null);
  // Images loaded for the pair on screen.
  const loaded = useRef<{ of: object | null; n: number }>({ of: null, n: 0 });
  const [count, setCount] = useState(0);
  if (!s) return null;
  const want = (s.left?.url ? 1 : 0) + (s.right?.url ? 1 : 0);
  const onLoad = () => {
    if (loaded.current.of !== s) loaded.current = { of: s, n: 0 };
    loaded.current.n += 1;
    if (loaded.current.n === want && box.current) {
      box.current.dataset.latency = (performance.now() - s.asked).toFixed(1);
      box.current.dataset.coreMs = s.coreMs.toFixed(1);
      setCount((n) => n + 1);
    }
  };
  return (
    <div className="two-up" ref={box} data-testid="two-up" data-shown={count}>
      <Side frame={s.left} side="left" onLoad={onLoad} />
      <Side frame={s.right} side="right" onLoad={onLoad} />
    </div>
  );
}
