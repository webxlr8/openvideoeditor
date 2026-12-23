// The timeline: real tracks and items of the open project. Click to select (shift/⌘ to add), drag to move (also to
// another compatible track), drag an edge to trim (the start edge moves the in-point), right-click for actions.
// Snapping to the playhead, clip edges and markers is on by default. Every gesture commits one revision on release.

import { aiMenuItems, askAiAction, isTakeLane, loadClipActions, onTakesShown, takesShown } from "./ai/aiActions";
import { CLIP_DRAG_TYPE } from "./media/MediaPanel";
import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Ghost, ItemView_Serialize, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import { type EditResult, TIMELINE_FPS, addItems, firstTrack, linkDrift, trackAccepts, updateItem, updateItems, snapToFrame } from "./edit";
import { Icon, type IconName } from "./icons";
import { ClipAudioLayer } from "./ClipAudioLayer";
import { KeyframeLanes, LANE_H, laneProperties } from "./KeyframeLanes";
import { MarkerLane } from "./MarkerLane";
import { ActivityLayer } from "./activity/ActivityLayer";
import { ContextMenu, type MenuItem } from "./Menu";
import { useCutPreview } from "./cutPreview";
import { beginTwoUp, endTwoUp, requestTwoUp } from "./twoUpStore";
import { resetScrub, scrubAudio } from "./scrubAudio";
import type { Tool } from "./keys";
import { useT } from "./i18n";
import { shortcutOf } from "./keymap/live";
import { useActionRequest } from "./keymap/actions";
import { clipKindOf } from "./theme/clipColors";

export const HEADER_W = 188;
const ROW_H = 41;
/** Where the first track starts: below the ruler (30 px) and the marker lane (22 px). */
const TRACKS_TOP = 52;
const SNAP_PX = 8;
const NO_MARKERS: never[] = [];
const TRACK_ICON: Record<string, IconName> = { video: "media", caption: "captions", audio: "audio", adjustment: "effects", layout: "layout" };

export type SelectMode = "replace" | "toggle";

export interface TimelineProps {
  /** A source range dropped from the media panel (add-semantic-media-search): the track, the timeline time and the
   * drag payload (`ClipDrag` JSON). */
  onDropClip?: (trackId: string, time: number, payload: string) => void;
  project: ProjectView_Serialize | null;
  selection: string[];
  playhead: number;
  /** Pixels per second; null fits the whole timeline. */
  zoom: number | null;
  snap: boolean;
  onSelect: (item: ItemView_Serialize | null, offsetSeconds?: number, mode?: SelectMode) => void;
  onScrub: (t: number) => void;
  onEdit: (p: EditResult) => void;
  onCopy: (ids: string[]) => void;
  onPaste: (at: number) => void;
  canPaste: boolean;
  onFitWidth?: (pxPerSecond: number) => void;
  /** Items to mark (what an assistant turn changed, while the chat's "Show" is on). */
  highlight?: string[];
  /** The tool mode (select when absent). */
  tool?: Tool;
  /** Marked in and out points, seconds. */
  range?: { in: number | null; out: number | null };
  /** The marked range's menu (right-click on it in the ruler): export it, save it as media, render it in place. */
  rangeMenu?: (start: number, end: number) => MenuItem[];
  /** Opens a nested timeline in a tab (double-click on a nest or multicam item). */
  onOpenTimeline?: (id: string) => void;
}

/** Beat and downbeat times of one music item, timeline seconds. */
type BeatTimes = { item: string; beats: number[]; downbeats: number[] };

type Drag =
  | { kind: "move"; id: string; dx: number; dy: number; ids: string[] }
  | { kind: "trim"; id: string; edge: "start" | "end"; dt: number };

function fmtTime(t: number) {
  const ms = Math.round(t * 1000);
  const s = Math.floor(ms / 1000);
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}.${String(Math.floor((ms % 1000) / 10)).padStart(2, "0")}`;
}

/** Whether Alt is held at the end of a drag: on the release itself, or at the last pointer move (Windows can report
 * the release without Alt when the key and the button come up together). */
export function altAt(ev: PointerEvent, lastMove: boolean): boolean {
  return ev.altKey || lastMove;
}

function fmtTick(s: number) {
  return s >= 60 ? `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}` : `${Math.round(s * 100) / 100}s`;
}

export function Timeline(props: TimelineProps) {
  const tr = useT();
  const { project, selection, playhead, zoom, snap, onSelect, onScrub, onEdit, onCopy, onPaste, canPaste, onFitWidth, highlight } = props;
  const tool = props.tool ?? "select";
  const range = props.range ?? { in: null, out: null };
  const scroller = useRef<HTMLDivElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const [viewW, setViewW] = useState(1000);
  const [drag, setDrag] = useState<Drag | null>(null);
  // Where the planner would put the items a drag also moves (link partners), shown as ghosts while the drag is held.
  const [ghosts, setGhosts] = useState<Ghost[]>([]);
  const previewSeq = useRef(0);
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; items: MenuItem[] } | null>(null);
  // Tracks whose keyframe lanes are open (view state: no revision).
  const [expanded, setExpanded] = useState<string[]>([]);
  // Keyframed properties per track, computed once per change of the items (lane toggles and row heights).
  const lanesByTrack = useMemo(() => {
    const byTrack = new Map<string, ItemView_Serialize[]>();
    for (const i of project?.items ?? []) if (i.keyframes?.length) byTrack.set(i.trackId, [...(byTrack.get(i.trackId) ?? []), i]);
    return new Map([...byTrack].map(([t, list]) => [t, laneProperties(list)]));
  }, [project?.items]);
  // Toggle Keyframe Lanes (U by default): every track with keyframes opens, or all close.
  useActionRequest("toggleKeyframeLanes", () =>
    setExpanded((open) => (open.length ? [] : [...lanesByTrack.keys()])),
  );
  const [syncNote, setSyncNote] = useState<string | null>(null);
  // Snap to beats: beat and downbeat times of the music items, fetched while the option is on.
  const [snapBeats, setSnapBeats] = useState(false);
  const [beatData, setBeatData] = useState<{ items: BeatTimes[]; modelMissing: boolean } | null>(null);
  const beatRev = project?.rev;
  useEffect(() => {
    if (!snapBeats) return;
    let live = true;
    const nums = (v: (number | null)[]) => v.filter((t): t is number => t !== null);
    commands
      .timelineBeats()
      .then((r) => {
        if (live && r.status === "ok")
          setBeatData({
            modelMissing: r.data.modelMissing,
            items: r.data.items.map((b) => ({ item: b.item, beats: nums(b.beats), downbeats: nums(b.downbeats) })),
          });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [snapBeats, beatRev]);
  const beatsOf = new Map((snapBeats ? (beatData?.items ?? []) : []).map((b) => [b.item, b]));
  const cutPreview = useCutPreview();
  const items = project?.items ?? [];
  // Lanes that hold AI takes can be hidden (Inspector → AI).
  const [showTakes, setShowTakes] = useState(takesShown);
  useEffect(() => onTakesShown(setShowTakes), []);
  const tracks = (project?.tracks ?? []).filter((t) => showTakes || !isTakeLane(t));

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => setViewW(el.clientWidth || 1000));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const total = Math.max(10, (project?.durationSeconds ?? 0) * 1.15, playhead + 1);
  const drift = linkDrift(items, project?.fps ?? TIMELINE_FPS);
  const linkCount = new Map<string, number>();
  for (const i of items) if (i.link) linkCount.set(i.link, (linkCount.get(i.link) ?? 0) + 1);
  const fitPps = Math.max(1, viewW - HEADER_W) / total;
  const pps = zoom ?? fitPps;
  const contentW = Math.max(viewW, HEADER_W + total * pps);
  const duration = (contentW - HEADER_W) / pps;

  useEffect(() => {
    onFitWidth?.(fitPps);
  }, [fitPps, onFitWidth]);

  const step = (() => {
    const minPx = 70;
    for (const s of [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600]) if (s * pps >= minPx) return s;
    return 1200;
  })();
  const ticks: number[] = [];
  for (let s = 0; s <= duration; s += step) ticks.push(Math.round(s * 1000) / 1000);

  const x = (t: number) => t * pps;
  const timeAt = (clientX: number) => {
    const r = scroller.current?.getBoundingClientRect();
    if (!r) return 0;
    return Math.max(0, (clientX - r.left + (scroller.current?.scrollLeft ?? 0) - HEADER_W) / pps);
  };

  /** Snaps a time to the playhead, 0 and other items' edges (within SNAP_PX). */
  const snapTime = (t: number, ignore: string[]) => {
    if (!snap) return t;
    const markerPoints = (project?.markers ?? []).flatMap((m) => ((m.dur ?? 0) > 0 ? [m.at ?? 0, (m.at ?? 0) + (m.dur ?? 0)] : [m.at ?? 0]));
    const points = [0, playhead, ...markerPoints, ...items.filter((i) => !ignore.includes(i.id)).flatMap((i) => [i.start ?? 0, i.end ?? 0])];
    const reach = SNAP_PX / pps;
    const nearest = (list: number[]) => {
      let best: number | null = null;
      let bestD = reach;
      for (const p of list) {
        const d = Math.abs(p - t);
        if (d < bestD) {
          best = p;
          bestD = d;
        }
      }
      return best;
    };
    const others = [...beatsOf.values()].filter((b) => !ignore.includes(b.item));
    const downbeats = others.flatMap((b) => b.downbeats);
    const beatTimes = others.flatMap((b) => b.beats);
    const best = nearest([...points, ...beatTimes, ...downbeats]);
    if (best === null) return t;
    // A beat in reach gives way to a downbeat in reach (downbeats rank first).
    if (beatTimes.includes(best) && !points.includes(best) && !downbeats.includes(best)) return nearest(downbeats) ?? best;
    return best;
  };

  const seekAt = (clientX: number) => {
    const t = timeAt(clientX);
    const order = new Map(tracks.map((tr, i) => [tr.id, i]));
    // The topmost visual clip under the playhead is previewed (sequence playback arrives with the compositor).
    const hit = items
      .filter((i) => i.mediaId && (i.start ?? 0) <= t && t < (i.end ?? 0))
      .sort((a, b) => (order.get(a.trackId) ?? 0) - (order.get(b.trackId) ?? 0))[0];
    if (hit) onSelect(hit, t - (hit.start ?? 0));
    else onScrub(t);
  };

  /** Clicking the ruler seeks; dragging along it scrubs, with a grain of the mix at each new time. */
  const startRulerScrub = (e: React.PointerEvent) => {
    resetScrub();
    seekAt(e.clientX);
    scrubAudio(timeAt(e.clientX));
    const move = (ev: PointerEvent) => {
      const t = timeAt(ev.clientX);
      onScrub(t);
      scrubAudio(t);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  // Rows are ROW_H tall, plus LANE_H per keyframe lane of an expanded track.
  const rowHeight = (trackId: string) => ROW_H + (expanded.includes(trackId) ? (lanesByTrack.get(trackId)?.length ?? 0) * LANE_H : 0);
  const rowTops = new Map<string, number>();
  let rowY = 0;
  for (const t of tracks) {
    rowTops.set(t.id, rowY);
    rowY += rowHeight(t.id);
  }

  const trackAtY = (clientY: number) => {
    const r = rows.current?.getBoundingClientRect();
    if (!r) return null;
    let y = clientY - r.top;
    for (const t of tracks) {
      const h = rowHeight(t.id);
      if (y < h) return t;
      y -= h;
    }
    return tracks[tracks.length - 1] ?? null;
  };

  /** Where a clip moved by `dx` pixels starts: its start, or its end if that is closer to a snap point, on a frame. The
   * drag shows the clip there, so it lands where it is drawn. */
  const movedStart = (item: ItemView_Serialize, dx: number, ignore: string[]) => {
    const raw = (item.start ?? 0) + dx / pps;
    const len = (item.end ?? 0) - (item.start ?? 0);
    // An edge with no snap point in reach does not count (it would always be the nearer one, at no distance).
    const start = snapTime(raw, ignore);
    const end = snapTime(raw + len, ignore);
    const dStart = start === raw ? Infinity : Math.abs(start - raw);
    const dEnd = end === raw + len ? Infinity : Math.abs(end - (raw + len));
    return snapToFrame(dStart === Infinity && dEnd === Infinity ? raw : dStart <= dEnd ? start : end - len);
  };

  const startMove = (e: React.PointerEvent, item: ItemView_Serialize) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (tool === "blade") {
      // The blade cuts where it is clicked (and the clip's link partners with it).
      const t = snapToFrame(timeAt(e.clientX));
      if (t > (item.start ?? 0) && t < (item.end ?? 0)) onEdit(commands.splitItem(item.id, t));
      return;
    }
    if (tool === "trim") {
      startSlip(e, item);
      return;
    }
    const additive = e.shiftKey || e.metaKey || e.ctrlKey;
    if (additive) {
      onSelect(item, undefined, "toggle");
      return;
    }
    const group = selection.includes(item.id) && selection.length > 1 ? selection : [item.id];
    // The playhead goes to the clicked point (not the clip's start), so "split at playhead" splits where clicked.
    if (!selection.includes(item.id) || selection.length <= 1) onSelect(item, Math.max(0, timeAt(e.clientX) - (item.start ?? 0)));
    const x0 = e.clientX;
    const y0 = e.clientY;
    let last: Drag | null = null;
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - x0;
      const dy = ev.clientY - y0;
      if (Math.abs(dx) > 3 || Math.abs(dy) > 6) {
        const start = movedStart(item, dx, group);
        last = { kind: "move", id: item.id, dx: (start - (item.start ?? 0)) * pps, dy, ids: group };
        setDrag(last);
        if (group.length === 1 && item.link) {
          // Ask the planner what the move does to the link group; the latest answer wins.
          const seq = ++previewSeq.current;
          const request = { op: "move", item: item.id, start, linked: !ev.altKey, crossfade: true };
          commands.editPreview(JSON.stringify(request)).then(
            (r) => {
              if (seq === previewSeq.current && r.status === "ok") setGhosts(r.data.ghosts.filter((g) => g.id !== item.id));
            },
            () => undefined, // A failed preview only means no ghost.
          );
        }
      }
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDrag(null);
      previewSeq.current++;
      setGhosts([]);
      if (!last) return;
      const start = movedStart(item, ev.clientX - x0, group);
      const delta = start - (item.start ?? 0);
      const target = trackAtY(ev.clientY);
      const changeTrack = group.length === 1 && target && target.id !== item.trackId && trackAccepts(target.kind, item.kind) ? target.id : null;
      if (group.length > 1) {
        const edits = items
          .filter((i) => group.includes(i.id))
          .map((i) => {
            const s = Math.max(0, (i.start ?? 0) + delta);
            return { id: i.id, set: { startTime: s, endTime: s + ((i.end ?? 0) - (i.start ?? 0)) } };
          });
        onEdit(updateItems(edits, `move ${edits.length} items`));
      } else if (Math.abs(delta) > 1e-6 || changeTrack) {
        // Alt moves this item alone, out of its link group's sync.
        onEdit(commands.moveItem(item.id, start, changeTrack, ev.altKey ? false : null));
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  /** Trim tool: dragging a clip slips its source (content follows the pointer); Alt-drag slides it between its
   * neighbours. */
  const startSlip = (e: React.PointerEvent, item: ItemView_Serialize) => {
    onSelect(item);
    const x0 = e.clientX;
    let moved = false;
    // Alt as last seen during the drag: some systems report the release without it (see `altAt`).
    let alt = e.altKey;
    const slipRequest = (ev: PointerEvent) => {
      const dt = (ev.clientX - x0) / pps;
      return altAt(ev, alt) ? { op: "slide", item: item.id, delta: dt } : { op: "slip", item: item.id, delta: -dt };
    };
    beginTwoUp();
    const move = (ev: PointerEvent) => {
      if (Math.abs(ev.clientX - x0) > 3) moved = true;
      alt = ev.altKey;
      // The viewer shows the frames at the edit points the drag would make (two-up).
      if (moved) requestTwoUp(slipRequest(ev));
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      endTwoUp();
      if (!moved) return;
      onEdit(commands.editPlan(JSON.stringify(slipRequest(ev))));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const startTrim = (e: React.PointerEvent, item: ItemView_Serialize, edge: "start" | "end") => {
    if (e.button !== 0) return;
    e.stopPropagation();
    onSelect(item);
    const x0 = e.clientX;
    let moved = false;
    const base = edge === "start" ? (item.start ?? 0) : (item.end ?? 0);
    // Trim tool: an edit point between two touching clips rolls (both edges move together).
    const neighbour =
      tool === "trim"
        ? items.find((o) => o.trackId === item.trackId && o.id !== item.id && Math.abs((edge === "start" ? (o.end ?? 0) : (o.start ?? 0)) - base) < 1e-6)
        : undefined;
    const rollRequest = (n: ItemView_Serialize, to: number, altKey: boolean) => {
      const [left, right] = edge === "start" ? [n.id, item.id] : [item.id, n.id];
      return { op: "roll", left, right, to: snapToFrame(to), linked: !altKey };
    };
    if (neighbour) beginTwoUp();
    let alt = e.altKey;
    // The edge snaps while it is dragged, so it is drawn where it will land.
    const edgeAt = (clientX: number) => snapToFrame(snapTime(base + (clientX - x0) / pps, [item.id]));
    const move = (ev: PointerEvent) => {
      moved = true;
      alt = ev.altKey;
      setDrag({ kind: "trim", id: item.id, edge, dt: edgeAt(ev.clientX) - base });
      // A roll shows the frames either side of the new edit point (two-up).
      if (neighbour) requestTwoUp(rollRequest(neighbour, edgeAt(ev.clientX), ev.altKey));
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDrag(null);
      if (neighbour) endTwoUp();
      if (!moved) return;
      const t = edgeAt(ev.clientX);
      if (neighbour) {
        onEdit(commands.editPlan(JSON.stringify(rollRequest(neighbour, t, altAt(ev, alt)))));
        return;
      }
      // Alt trims this side only (a J or L cut).
      onEdit(commands.trimItem(item.id, edge, t, altAt(ev, alt) ? false : null));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  // The AI submenu: each action, disabled with its reason when it does not fit the clip.
  const aiMenu = (at: { x: number; y: number }, item: ItemView_Serialize) => {
    const audio = (project?.media ?? []).filter((m) => m.kind === "audio").map((m) => ({ id: m.id, name: m.name }));
    loadClipActions(item.id)
      .then((actions) =>
        setMenu({ at, items: aiMenuItems(actions, (a) => askAiAction({ itemId: item.id, itemName: item.name || item.id, action: a, audio })) }),
      )
      .catch(() => undefined);
  };

  const clipMenu = (e: React.MouseEvent, item: ItemView_Serialize) => {
    e.preventDefault();
    e.stopPropagation();
    openClipMenu({ x: e.clientX, y: e.clientY }, item);
  };
  const openClipMenu = (at: { x: number; y: number }, item: ItemView_Serialize) => {
    if (!selection.includes(item.id)) onSelect(item);
    const ids = selection.includes(item.id) ? selection : [item.id];
    const inside = playhead > (item.start ?? 0) && playhead < (item.end ?? 0);
    const sound = item.kind === "video" || item.kind === "audio";
    const list: MenuItem[] = [
      ...(inside ? [{ id: "split", label: tr("clipMenu.split"), hint: shortcutOf("split"), onSelect: () => onEdit(commands.splitItem(item.id, playhead)) }] : []),
      { id: "duplicate", label: tr("clipMenu.duplicate"), hint: shortcutOf("duplicate"), onSelect: () => onEdit(commands.duplicateItems(ids)) },
      { id: "copy", label: tr("clipMenu.copy"), hint: shortcutOf("copy"), onSelect: () => onCopy(ids) },
      ...(canPaste ? [{ id: "paste", label: tr("clipMenu.paste"), hint: shortcutOf("paste"), onSelect: () => onPaste(playhead) }] : []),
      ...(sound ? [{ id: "mute", label: tr(item.muted ? "clipMenu.unmute" : "clipMenu.mute"), hint: shortcutOf("muteSelected"), onSelect: () => onEdit(updateItem(item.id, { muted: !item.muted }, [], item.muted ? "unmute" : "mute")) }] : []),
      { id: "hide", label: tr(item.hidden ? "clipMenu.show" : "clipMenu.hide"), onSelect: () => onEdit(updateItem(item.id, { hidden: !item.hidden }, [], item.hidden ? "show" : "hide")) },
      { id: "delete", label: tr("clipMenu.delete", { count: ids.length }), hint: shortcutOf("deleteSelected"), danger: true, onSelect: () => onEdit(commands.removeItems(ids)) },
      { id: "nest", label: tr("clipMenu.nest", { count: ids.length }), onSelect: () => onEdit(commands.timelineNest(ids, null)) },
      ...(item.nested && props.onOpenTimeline ? [{ id: "open-nested", label: tr("clipMenu.openTimeline"), onSelect: () => props.onOpenTimeline?.(item.nested!) }] : []),
      ...(item.kind === "nest" ? [{ id: "flatten", label: tr("clipMenu.flatten"), onSelect: () => onEdit(commands.timelineFlatten(item.id)) }] : []),
      ...(syncable(item, ids).length > 0 ? [{ id: "sync", label: tr("clipMenu.sync"), onSelect: () => synchronise(item, ids) }] : []),
      ...(item.kind === "video" || item.kind === "image" || item.kind === "audio" ? [{ id: "ai", label: tr("clipMenu.ai"), onSelect: () => aiMenu(at, item) }] : []),
    ];
    setMenu({ at, items: list });
  };

  // Synchronise selection: the other selected sound items line up against the clicked one (a camera, usually).
  const syncable = (item: ItemView_Serialize, ids: string[]) => {
    const isSound = (i: ItemView_Serialize | undefined) => !!i && (i.kind === "video" || i.kind === "audio") && !!i.mediaId;
    if (!isSound(item)) return [];
    return ids.filter((id) => id !== item.id && isSound(items.find((i) => i.id === id)));
  };
  const synchronise = (item: ItemView_Serialize, ids: string[]) => {
    const p = commands.syncItems({ reference: item.id, targets: syncable(item, ids), mode: "auto" });
    onEdit(
      p.then((r) => {
        if (r.status !== "ok") return r;
        setSyncNote(r.data.summary);
        return { status: "ok" as const, data: r.data.view };
      }),
    );
  };

  const laneMenu = (e: React.MouseEvent, trackId: string, trackKind: string) => {
    e.preventDefault();
    const t = snapToFrame(timeAt(e.clientX));
    const list: MenuItem[] = [];
    if (canPaste) list.push({ id: "paste", label: tr("laneMenu.paste"), onSelect: () => onPaste(t) });
    if (trackKind === "video")
      list.push({
        id: "add-text",
        label: tr("laneMenu.addText"),
        onSelect: () =>
          onEdit(addItems([{ trackId, type: "text", startTime: t, endTime: t + 3, name: "Text", textContent: "Your text", fontSize: 96, fontWeight: 700, color: "#ffffff" }], "add text")),
      });
    if (trackKind === "caption")
      list.push({
        id: "add-caption",
        label: tr("laneMenu.addCaption"),
        onSelect: () =>
          onEdit(
            addItems(
              [{ trackId, type: "caption", startTime: t, endTime: t + 3, name: "Caption", captionText: "Your words here", captionSegments: [{ id: "s1", text: "Your words here", startTime: 0, endTime: 3 }] }],
              "add caption",
            ),
          ),
      });
    if (list.length === 0) list.push({ id: "none", label: tr("laneMenu.nothing") });
    setMenu({ at: { x: e.clientX, y: e.clientY }, items: list });
  };

  // Keyboard: the clips are one tab stop (the selected clip, else the first); the arrows move along a track and
  // between tracks, selecting as they go. A mouse press does not focus a clip, so after a click the arrows still step
  // frames.
  const byTrack = tracks
    .map((t) => items.filter((i) => i.trackId === t.id).sort((a, b) => (a.start ?? 0) - (b.start ?? 0)))
    .filter((list) => list.length > 0);
  const primary = selection[selection.length - 1];
  const tabStop = byTrack.some((list) => list.some((i) => i.id === primary)) ? primary : byTrack[0]?.[0]?.id;
  // The clip that had the keyboard focus, so the focus can go to its neighbour when it is deleted.
  const focused = useRef<{ id: string; trackId: string; start: number } | null>(null);
  const focusClip = (id: string) => rows.current?.querySelector<HTMLElement>(`.clip[data-id="${CSS.escape(id)}"]`)?.focus();
  const clipKey = (e: React.KeyboardEvent, item: ItemView_Serialize) => {
    if (e.target !== e.currentTarget) return;
    // The menu key (Shift+F10 where there is none) opens the clip's menu under it, as a right-click does.
    if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey)) {
      e.preventDefault();
      e.stopPropagation();
      const r = e.currentTarget.getBoundingClientRect();
      openClipMenu({ x: r.left, y: r.bottom }, item);
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    const row = byTrack.findIndex((list) => list[0].trackId === item.trackId);
    const list = byTrack[row] ?? [];
    const at = list.findIndex((i) => i.id === item.id);
    let next: ItemView_Serialize | undefined;
    if (e.key === "ArrowLeft") next = list[at - 1];
    else if (e.key === "ArrowRight") next = list[at + 1];
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      // The clip of the next track with clips that is nearest in time.
      const other = byTrack[row + (e.key === "ArrowUp" ? -1 : 1)] ?? [];
      const t = item.start ?? 0;
      const dist = (i: ItemView_Serialize) => ((i.start ?? 0) <= t && t < (i.end ?? 0) ? 0 : Math.min(Math.abs((i.start ?? 0) - t), Math.abs((i.end ?? 0) - t)));
      next = [...other].sort((a, b) => dist(a) - dist(b))[0];
    } else return;
    // At the first or last clip the arrow does nothing rather than stepping a frame.
    e.preventDefault();
    e.stopPropagation();
    if (!next) return;
    onSelect(next);
    focusClip(next.id);
  };
  useLayoutEffect(() => {
    const last = focused.current;
    if (!last || items.some((i) => i.id === last.id)) return;
    focused.current = null;
    if (document.activeElement && document.activeElement !== document.body) return;
    // The focused clip went (deleted, cut): the next clip on its track takes the focus, else the one before.
    const list = byTrack.find((l) => l[0].trackId === last.trackId) ?? [];
    const next = list.find((i) => (i.start ?? 0) >= last.start) ?? list[list.length - 1];
    if (next) focusClip(next.id);
  });

  const geometry = (i: ItemView_Serialize) => {
    let start = i.start ?? 0;
    let end = i.end ?? 0;
    let top = 0;
    if (drag?.kind === "move" && drag.ids.includes(i.id)) {
      start += drag.dx / pps;
      end += drag.dx / pps;
      if (drag.id === i.id && drag.ids.length === 1) top = drag.dy;
    }
    if (drag?.kind === "trim" && drag.id === i.id) {
      if (drag.edge === "start") start = Math.min(end - 0.04, Math.max(0, start + drag.dt));
      else end = Math.max(start + 0.04, end + drag.dt);
    }
    return { left: x(Math.max(0, start)), width: Math.max(4, x(end - Math.max(0, start))), top };
  };

  return (
    <div className={`timeline tool-${tool}`} data-testid="timeline" data-tool={tool}>
      <div className="tl-scroll" ref={scroller}>
        <div className="tl-content" style={{ width: contentW }}>
          <div
            className="ruler"
            // The right button opens the marked range's menu instead of scrubbing.
            onPointerDown={(e) => e.button !== 2 && startRulerScrub(e)}
            onContextMenu={(e) => {
              const t = timeAt(e.clientX);
              if (range.in === null || range.out === null || t < range.in || t > range.out) return;
              e.preventDefault();
              const list = props.rangeMenu?.(range.in, range.out) ?? [];
              if (list.length) setMenu({ at: { x: e.clientX, y: e.clientY }, items: list });
            }}
            data-testid="ruler"
          >
            {range.in !== null && <span className="range-in" data-testid="range-in" style={{ left: HEADER_W + x(range.in) }} />}
            {range.out !== null && <span className="range-out" data-testid="range-out" style={{ left: HEADER_W + x(range.out) }} />}
            {range.in !== null && range.out !== null && range.out > range.in && (
              <span
                className="range-mark"
                data-testid="range"
                data-in={range.in}
                data-out={range.out}
                style={{ left: HEADER_W + x(range.in), width: x(range.out - range.in) }}
              />
            )}
            <div className="ruler-head small">{fmtTime(playhead)}</div>
            <div className="ruler-ticks">
              {ticks.map((s) => (
                <span key={s} className={s === 0 ? "tick-start" : undefined} style={{ left: x(s) }}>
                  {fmtTick(s)}
                </span>
              ))}
            </div>
          </div>
          <MarkerLane markers={project?.markers ?? NO_MARKERS} pps={pps} headerW={HEADER_W} onEdit={onEdit} onSeek={onScrub} />
          <div className="tracks" ref={rows}>
            {tracks.map((t) => (
              <Fragment key={t.id}>
              <div className={`track${t.visible ? "" : " track-hidden"}`} key={t.id} data-testid={`track-${t.name}`}>
                <div className="track-head">
                  <Icon name={TRACK_ICON[t.kind] ?? "media"} size={14} />
                  <span>{t.name}</span>
                  <span className="track-tools">
                    {(lanesByTrack.get(t.id)?.length ?? 0) > 0 && (
                      <button
                        className={`tiny kf-toggle${expanded.includes(t.id) ? " on" : ""}`}
                        data-testid={`kf-toggle-${t.name}`}
                        title={expanded.includes(t.id) ? tr("timeline.hideKeyframes") : tr("timeline.showKeyframes")}
                        onClick={() => setExpanded((e) => (e.includes(t.id) ? e.filter((x) => x !== t.id) : [...e, t.id]))}
                      >
                        ◆
                      </button>
                    )}
                    {t.kind !== "caption" && (
                      <button
                        className={`tiny${t.muted ? " on" : ""}`}
                        aria-label={tr("timeline.muteTrack")}
                        aria-pressed={t.muted}
                        title={t.muted ? tr("timeline.unmuteTrack") : tr("timeline.muteTrack")}
                        onClick={() => onEdit(commands.setTrackFlag(t.id, "muted", !t.muted))}
                      >
                        M
                      </button>
                    )}
                    <button
                      className={`tiny${t.visible ? "" : " on"}`}
                      aria-label={tr("timeline.visibility")}
                      aria-pressed={t.visible}
                      title={t.visible ? tr("timeline.hideTrack") : tr("timeline.showTrack")}
                      onClick={() => onEdit(commands.setTrackFlag(t.id, "visible", !t.visible))}
                    >
                      <Icon name="eye" size={14} />
                    </button>
                  </span>
                </div>
                <div
                  className="track-lane"
                  data-testid={`lane-${t.name}`}
                  role={items.some((i) => i.trackId === t.id) ? "listbox" : undefined}
                  aria-label={items.some((i) => i.trackId === t.id) ? t.name : undefined}
                  aria-multiselectable={items.some((i) => i.trackId === t.id) ? true : undefined}
                  onPointerDown={(e) => (e.target === e.currentTarget && e.button === 0 ? seekAt(e.clientX) : undefined)}
                  onContextMenu={(e) => laneMenu(e, t.id, t.kind)}
                  onDragOver={(e) => {
                    if (props.onDropClip && e.dataTransfer.types.includes(CLIP_DRAG_TYPE)) e.preventDefault();
                  }}
                  onDrop={(e) => {
                    const payload = e.dataTransfer.getData(CLIP_DRAG_TYPE);
                    if (!payload || !props.onDropClip) return;
                    e.preventDefault();
                    props.onDropClip(t.id, snapToFrame(timeAt(e.clientX)), payload);
                  }}
                >
                  {ghosts
                    .filter((g) => g.trackId === t.id)
                    .map((g) => (
                      <div
                        key={`ghost-${g.id}`}
                        className="clip-ghost"
                        data-testid="ghost"
                        data-id={g.id}
                        style={{ left: x(g.start ?? 0), width: Math.max(4, x((g.end ?? 0) - (g.start ?? 0))) }}
                      />
                    ))}
                  {items
                    .filter((i) => i.trackId === t.id)
                    .map((i) => {
                      const g = geometry(i);
                      const thumb = project?.media.find((m) => m.id === i.mediaId)?.thumbnail;
                      const sel = selection.includes(i.id);
                      const label = i.kind === "text" || i.kind === "caption" ? (i.text ?? i.name) : i.name;
                      return (
                        <div
                          key={i.id}
                          className={`clip kind-${i.kind}${sel ? " selected" : ""}${highlight?.includes(i.id) ? " reviewed" : ""}${i.pending ? " pending" : ""}${i.hidden ? " is-hidden" : ""}${
                            drag && "id" in drag && drag.id === i.id ? " dragging" : ""
                          }`}
                          data-clip-kind={clipKindOf(i, project?.media) ?? undefined}
                          style={{ left: g.left, width: g.width, transform: g.top ? `translateY(${g.top}px)` : undefined, backgroundImage: thumb ? `url(${thumb})` : undefined }}
                          title={`${i.name} · ${fmtTime(i.start ?? 0)}–${fmtTime(i.end ?? 0)}`}
                          role="option"
                          aria-selected={sel}
                          aria-label={tr("timeline.clipLabel", { name: label, start: fmtTime(i.start ?? 0), end: fmtTime(i.end ?? 0) })}
                          tabIndex={i.id === tabStop ? 0 : -1}
                          data-testid="clip"
                          data-id={i.id}
                          onKeyDown={(e) => clipKey(e, i)}
                          onFocus={(e) => {
                            if (e.target === e.currentTarget) focused.current = { id: i.id, trackId: i.trackId, start: i.start ?? 0 };
                          }}
                          onBlur={(e) => {
                            // Focus that moved elsewhere ends it; a clip removed while focused keeps it (see above).
                            if (e.target === e.currentTarget && e.relatedTarget) focused.current = null;
                          }}
                          onMouseDown={(e) => {
                            e.preventDefault();
                            // As a press anywhere else would: the field or control that had the focus lets it go.
                            const active = document.activeElement;
                            if (active instanceof HTMLElement && !e.currentTarget.contains(active)) active.blur();
                          }}
                          onPointerDown={(e) => startMove(e, i)}
                          onContextMenu={(e) => clipMenu(e, i)}
                          onDoubleClick={i.nested && props.onOpenTimeline ? () => props.onOpenTimeline?.(i.nested!) : undefined}
                          data-nested={i.nested ?? undefined}
                        >
                          {i.audio && i.mediaId && !i.pending && <ClipAudioLayer item={i} width={g.width} height={ROW_H - 8} onEdit={onEdit} onClickAt={(cx) => onSelect(i, Math.max(0, timeAt(cx) - (i.start ?? 0)))} />}
                          {beatsOf.get(i.id)?.beats.map((t) => {
                            const down = beatsOf.get(i.id)!.downbeats.includes(t);
                            return (
                              <span
                                key={`beat-${t}`}
                                className={`beat-mark${down ? " downbeat" : ""}`}
                                data-testid={down ? "downbeat-mark" : "beat-mark"}
                                style={{ left: x(t - (i.start ?? 0)) }}
                              />
                            );
                          })}
                          {(i.transitionIn ?? 0) > 0 && <span className="fade-in" style={{ width: x(i.transitionIn ?? 0) }} />}
                          {(i.transitionOut ?? 0) > 0 && <span className="fade-out" style={{ width: x(i.transitionOut ?? 0) }} />}
                          <span className="clip-label">
                            {i.muted && <Icon name="mute" size={11} />} {label}
                            {i.kind === "multicam" && i.angle && <em className="angle-tag"> {tracks.find((t) => t.id === i.angle)?.member?.label ?? project?.tracks.find((t) => t.id === i.angle)?.member?.label ?? i.angle}</em>}
                            {(i.speed ?? 1) !== 1 && <em className="speed-tag"> {i.speed}×</em>}
                          </span>
                          {i.link && (linkCount.get(i.link) ?? 0) > 1 && (
                            <span className="link-badge" data-testid="link-badge" title={tr("timeline.linked")}>
                              <Icon name="link" size={11} />
                            </span>
                          )}
                          {drift.has(i.id) && (
                            <span className="drift-chip" data-testid="drift-chip" title={tr("timeline.drift")}>
                              {drift.get(i.id)! > 0 ? "+" : ""}
                              {drift.get(i.id)}f
                            </span>
                          )}
                          {sel && (
                            <>
                              <span className="trim trim-start" data-testid="trim-start" onPointerDown={(e) => startTrim(e, i, "start")} />
                              <span className="trim trim-end" data-testid="trim-end" onPointerDown={(e) => startTrim(e, i, "end")} />
                            </>
                          )}
                        </div>
                      );
                    })}
                </div>
              </div>
              {expanded.includes(t.id) && <KeyframeLanes items={items.filter((i) => i.trackId === t.id)} pps={pps} headerW={HEADER_W} onEdit={onEdit} />}
              </Fragment>
            ))}
            {!items.length && (
              <div className="timeline-empty muted" data-testid="timeline-empty">
                {project?.media.length ? tr("timeline.emptyWithMedia") : tr("timeline.empty")}
              </div>
            )}
          </div>
          {cutPreview.map((r) => (
            <div
              key={`${r.start}-${r.end}`}
              className="cut-preview"
              style={{ left: HEADER_W + x(r.start), width: Math.max(1, x(r.end) - x(r.start)) }}
              data-testid="cut-preview"
            />
          ))}
          <ActivityLayer items={items} tracks={tracks} x={x} headerW={HEADER_W} rowH={ROW_H} rowTop={(id) => rowTops.get(id) ?? 0} rulerH={31} tracksTop={TRACKS_TOP} />
          <div className="playhead" style={{ left: HEADER_W + x(playhead) }} data-testid="playhead" />
        </div>
      </div>
      <ContextMenu at={menu?.at ?? null} items={menu?.items ?? []} onClose={() => setMenu(null)} testId="clip-menu" />
      <button
        className={`beats-toggle icon-btn${snapBeats ? " on" : ""}`}
        aria-label={tr("timeline.snapBeats")}
        aria-pressed={snapBeats}
        data-testid="snap-beats"
        title={
          beatData?.modelMissing
            ? tr("timeline.snapBeatsNoModel")
            : snapBeats
              ? tr("timeline.snapBeatsOn")
              : tr("timeline.snapBeats")
        }
        onClick={() => setSnapBeats(!snapBeats)}
      >
        ♩
      </button>
      {syncNote && (
        <div className="sync-summary" role="status" data-testid="sync-summary">
          <span>{syncNote}</span>
          <button className="ghost" onClick={() => setSyncNote(null)} aria-label={tr("timeline.dismiss")} data-testid="sync-summary-close">
            ×
          </button>
        </div>
      )}
    </div>
  );
}

/** First track that can hold an item kind (for adding items from panels). */
export function trackFor(p: ProjectView_Serialize, kind: string): string | null {
  if (kind === "text") return firstTrack(p, "video", "t_text");
  if (kind === "caption") return firstTrack(p, "caption", "t_captions");
  if (kind === "audio") return firstTrack(p, "audio", "t_audio");
  return firstTrack(p, "video", "t_main");
}
