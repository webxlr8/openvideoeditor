import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useActionRequest } from "./keymap/actions";
import type {
  AgentInfo,
  AgentStatus_Serialize,
  AppError,
  ChatItem_Serialize,
  DownloadProgress,
  ChatSummaryView,
  KeyCheck,
  MentionChip,
  ProjectView_Serialize,
  TurnReview,
  TurnUsageView,
  UsageTotals_Serialize,
} from "./bindings";
import { TERMINAL_AGENTS } from "./agents/AgentsSection";

/** The agents whose own tools (files, terminal) the app switches off for the chat (crates/ove-agents/src/lib.rs, the
 * Claude adapter's session options). Others keep what their own settings allow (Codex, 2026-12-14: it read files and
 * ran a command without asking; the app refused its file write). */
const TOOLS_OFF_AGENTS = ["claude"];
import { NoKeyCard } from "./agents/NoKeyCard";
import { ConnectorProgress } from "./agents/ConnectorProgress";
import { SignInCard, useAgentSignIn } from "./agents/SignInCard";
import { StartingLine } from "./agents/StartingLine";
import { commands, events } from "./bridge";
import { type MessageArgs, type MessageKey, useT } from "./i18n";
import { tRich } from "./i18n/rich";
import { Icon } from "./icons";
import { Dropdown } from "./Menu";
import { fire, reportError, runCommand, unlisten } from "./notify";
import { StarterPrompts } from "./onboarding/StarterPrompts";
import "./chat/chat.css";
import { ComposerMenu } from "./chat/ComposerMenu";
import { RemoveKeyConfirm } from "./settings/RemoveKeyConfirm";
import {
  MENTION_TABS,
  type MentionDraft,
  type MentionTab,
  type SlashEntry,
  fillMarked,
  filterMentions,
  filterSlash,
  mentionCandidates,
  mentionInputs,
  mentionKey,
  mentionQuery,
  slashQuery,
} from "./chat/mentions";
import { type AssistantRequest, onAssistantRequest, takeAssistantRequest } from "./chat/handoff";
import { setChatListening } from "./chat/listening";
import { TemplateIntake } from "./chat/TemplateIntake";
import { Reasoning } from "./chat/Reasoning";
import { PROJECT_TEMPLATES, type ProjectTemplate, shown } from "./templates";

interface Item {
  role: "user" | "assistant" | "tool" | "question" | "note" | "error" | "changes" | "usage" | "reasoning";
  text: string;
  id?: string | null;
  ok?: boolean | null;
  summary?: string;
  options?: string[];
  answered?: boolean;
  review?: TurnReview | null;
  usage?: TurnUsageView | null;
  /** role `user`: what the message mentioned. */
  mentions?: MentionChip[];
  /** role `reasoning`: when it started and ended streaming (ms). */
  started?: number;
  ended?: number;
}

/** The id of the reasoning block still streaming. */
const LIVE_REASONING = "live-reasoning";

/** Calls `f` at the next animation frame (a timer where there are none). */
function nextFrame(f: () => void): number {
  return typeof requestAnimationFrame === "function" ? requestAnimationFrame(f) : (setTimeout(f, 16) as unknown as number);
}

function cancelFrame(h: number) {
  if (typeof cancelAnimationFrame === "function") cancelAnimationFrame(h);
  else clearTimeout(h);
}

const MENTION_ICON = { item: "timeline", range: "scissors", media: "media", skill: "spark", track: "layout" } as const;

function chipOf(m: MentionDraft): MentionChip {
  return { kind: m.kind, label: m.label, ids: m.id ? [m.id] : [], image: m.media === "image" };
}

function fromChat(items: ChatItem_Serialize[]): Item[] {
  return items.map((i) => ({
    role: i.role as Item["role"],
    text: i.text,
    id: i.id,
    ok: i.ok,
    options: i.options,
    // A reloaded log belongs to a finished turn, so its questions are closed.
    answered: i.role === "question" ? true : undefined,
    review: i.review,
    usage: i.usage,
    mentions: i.mentions,
  }));
}

/** The / menu's templates, named in the interface language. */
function templateEntries(): SlashEntry[] {
  return PROJECT_TEMPLATES.map((x) => ({ kind: "template", id: x.id, label: shown(x.name) }));
}

/** The @ menu's tabs, and its row hints (an item's media kind or a mention's kind). */
const MENTION_TAB_KEYS: Record<MentionTab, MessageKey> = {
  all: "chatPanel.mention.tab.all",
  video: "chatPanel.mention.tab.video",
  image: "chatPanel.mention.tab.image",
  audio: "chatPanel.mention.tab.audio",
};
const MENTION_HINT_KEYS: Partial<Record<string, MessageKey>> = {
  video: "chatPanel.mention.kind.video",
  image: "chatPanel.mention.kind.image",
  audio: "chatPanel.mention.kind.audio",
  text: "chatPanel.mention.kind.text",
  caption: "chatPanel.mention.kind.caption",
  range: "chatPanel.mention.kind.range",
  media: "chatPanel.mention.kind.media",
  skill: "chatPanel.mention.kind.skill",
  track: "chatPanel.mention.kind.track",
};

/** A turn on an installed agent: how long it took and who pays for it, the person's plan with it or the API key in
 * their environment. */
function planLine(t: (key: MessageKey, args?: MessageArgs) => string, ms: number | null | undefined, plan: string, apiKeyEnv?: string | null): string {
  const seconds = ((ms ?? 0) / 1000).toFixed(1);
  return apiKeyEnv ? t("chatPanel.turn.planEnv", { seconds, env: apiKeyEnv }) : t("chatPanel.turn.plan", { seconds, plan });
}

/** Dollars: four decimals under a cent, two above. */
export function usd(v: number | null | undefined): string {
  const c = v ?? 0;
  return `$${c < 0.01 ? c.toFixed(4) : c.toFixed(2)}`;
}

/** Token counts: 950, 12.3k, 1.2M. */
export function tokens(v: number | null | undefined): string {
  const n = v ?? 0;
  if (n < 1000) return String(Math.round(n));
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`;
  return `${(n / 1_000_000).toFixed(1)}M`;
}

/** Inline formatting: **bold** and `code`. */
function inline(text: string): ReactNode[] {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
  return parts.map((p, i) =>
    p.startsWith("**") && p.endsWith("**") ? (
      <strong key={i}>{p.slice(2, -2)}</strong>
    ) : p.startsWith("`") && p.endsWith("`") ? (
      <code key={i}>{p.slice(1, -1)}</code>
    ) : (
      <Fragment key={i}>{p}</Fragment>
    ),
  );
}

/** Markdown-lite: paragraphs, bullet and numbered lists, bold, inline code. */
export function MarkdownLite({ text }: { text: string }) {
  const blocks: ReactNode[] = [];
  let list: { ordered: boolean; items: string[] } | null = null;
  const flush = () => {
    if (!list) return;
    const items = list.items.map((t, i) => <li key={i}>{inline(t)}</li>);
    blocks.push(list.ordered ? <ol key={blocks.length}>{items}</ol> : <ul key={blocks.length}>{items}</ul>);
    list = null;
  };
  for (const line of text.split("\n")) {
    const bullet = line.match(/^\s*[-*]\s+(.*)$/);
    const num = line.match(/^\s*\d+[.)]\s+(.*)$/);
    if (bullet || num) {
      const ordered = !!num;
      if (!list || list.ordered !== ordered) {
        flush();
        list = { ordered, items: [] };
      }
      list.items.push((bullet ?? num)![1]);
      continue;
    }
    flush();
    if (line.trim()) blocks.push(<p key={blocks.length}>{inline(line)}</p>);
  }
  flush();
  return <>{blocks}</>;
}

let pendingDraft: string | null = null;

/** Prefills the next chat composer that mounts (used when a Home prompt could not be sent). */
export function setPendingDraft(text: string) {
  pendingDraft = text;
}

function takeDraft(): string {
  const d = pendingDraft ?? "";
  pendingDraft = null;
  return d;
}

function shortModel(label: string) {
  return label.replace(/^Claude /, "");
}

export function ChatPanel({
  onClose,
  projectId,
  draft,
  onError,
  onSeek,
  shownTurn,
  onShowTurn,
  project,
  range,
}: {
  onClose: () => void;
  /** Changes when another project opens (the chat list is per project). */
  projectId?: string | null;
  /** Text to prefill the composer with (e.g. a prompt typed on Home before a key was set). */
  draft?: string;
  onError?: (e: AppError) => void;
  /** The assistant's `seek_viewer` tool: show the timeline at this time (seconds). */
  onSeek?: (seconds: number) => void;
  /** The turn whose changes the timeline highlights, if any. */
  shownTurn?: string | null;
  /** Highlights a turn's changed items on the timeline (`null`: stop). */
  onShowTurn?: (turnId: string | null, ids: string[]) => void;
  /** The open project: what @ can mention. */
  project?: ProjectView_Serialize | null;
  /** The marked in and out points (mentionable as a range). */
  range?: { in: number | null; out: number | null };
}) {
  const t = useT();
  const [status, setStatus] = useState<AgentStatus_Serialize | null>(null);
  const [chats, setChats] = useState<ChatSummaryView[]>([]);
  const [chatId, setChatId] = useState<string | null>(null);
  const [items, setItems] = useState<Item[]>([]);
  const [running, setRunning] = useState(false);
  const [thinking, setThinking] = useState(false);
  // What an installed agent is doing before it says anything (starting, or downloading its connector first).
  const [starting, setStarting] = useState<{ message: string; progress?: DownloadProgress | null } | null>(null);
  const [text, setText] = useState(() => draft ?? takeDraft());
  const [footer, setFooter] = useState<string | null>(null);
  const [totals, setTotals] = useState<UsageTotals_Serialize | null>(null);
  const [keyCheck, setKeyCheck] = useState<KeyCheck | null>(null);
  const [removingKey, setRemovingKey] = useState(false);
  const chatRef = useRef<string | null>(null);
  // The chat whose turn is running: what it streams shows only while that chat is the one open.
  const turnChat = useRef<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  // Focus Chat (/ by default): the composer takes the keyboard.
  useActionRequest("focusChat", () => input.current?.focus());
  const [mentions, setMentions] = useState<MentionDraft[]>([]);
  // What the app said about the last message sent (images left out, mentions that no longer exist).
  const [notices, setNotices] = useState<string[]>([]);
  // The @ popover: the query typed after @ and where the @ is.
  const [menu, setMenu] = useState<{ query: string; at: number } | null>(null);
  const [tab, setTab] = useState<MentionTab>("all");
  const [active, setActive] = useState(0);
  const rows = menu ? filterMentions(mentionCandidates(project, range), menu.query, tab) : [];
  // The / menu: installed skills (loaded when it first opens) and project templates.
  const [skills, setSkills] = useState<SlashEntry[] | null>(null);
  const [slashClosed, setSlashClosed] = useState(false);
  const [intake, setIntake] = useState<ProjectTemplate | null>(null);
  const slash = slashClosed ? null : slashQuery(text);
  const slashRows = slash === null ? [] : filterSlash([...(skills ?? []), ...templateEntries()], slash);
  useEffect(() => {
    if (slash === null || skills !== null) return;
    runCommand(
      commands.skillsView(),
      (v) =>
        setSkills(
          v.skills
            .filter((x) => !x.invalid)
            .map((x) => ({ kind: "skill" as const, id: x.id, label: x.name })),
        ),
      () => setSkills([]),
    );
  }, [slash, skills]);
  // Reasoning deltas wait here and are drawn once per animation frame (design D4).
  const reasoningBuf = useRef("");
  const reasoningFrame = useRef<number | null>(null);
  const rangeRef = useRef(range);
  useEffect(() => {
    rangeRef.current = range;
  }, [range]);

  const report = useCallback((e: AppError) => (onError ? onError(e) : reportError(e)), [onError]);

  const loadChats = useCallback(
    () => runCommand(commands.agentChats(), setChats, report),
    [report],
  );

  const loadChat = useCallback(
    (id: string) => runCommand(commands.agentChat(id), (c) => setItems(fromChat(c)), report),
    [report],
  );

  const loadTotals = useCallback(
    (id: string | null) => runCommand(commands.agentUsage(id), setTotals, report),
    [report],
  );

  useEffect(() => loadTotals(chatId), [chatId, projectId, loadTotals]);

  const loadStatus = useCallback(() => {
    runCommand(
      commands.agentStatus(),
      (s) => {
        setStatus(s);
        setRunning(s.running);
      },
      report,
    );
  }, [report]);
  useEffect(loadStatus, [loadStatus]);

  /** Chooses who answers in this chat: an installed agent's id, or "api-key" for the built-in assistant. */
  const choose = (assistant: string) =>
    runCommand(commands.onboardingUpdate({ kind: "setAssistant", assistant }), loadStatus, report);
  /** The chat runs on an agent installed on this computer (no key needed). */
  const local = !!status?.agentName;
  const ready = !!status && (status.hasKey || local);
  const lastUsage = items.at(-1)?.role === "usage" ? items.at(-1)?.usage : null;
  const lastPlanLine = lastUsage?.plan ? planLine(t, lastUsage.durationMs, lastUsage.plan, lastUsage.apiKeyEnv) : null;
  // Claude and Codex: signed in? Asked when the chat opens, and again while it says no (sign-in before the first
  // message rather than after a failed one).
  const signedIn = useAgentSignIn(local ? status?.assistant : null, loadStatus);

  // The installed agents: each can answer in this chat (the picker), and some can be started in a terminal on this
  // project (add-agent-cli-and-mcp 3.5: Settings is on Home, where no project is open, so the editor offers it here).
  const [installedAgents, setInstalledAgents] = useState<AgentInfo[]>([]);
  useEffect(() => {
    runCommand(
      commands.detectAgents(),
      (all) => setInstalledAgents(all.filter((a) => a.state !== "notInstalled")),
      () => setInstalledAgents([]),
    );
  }, []);
  const terminalAgents = installedAgents.filter((a) => TERMINAL_AGENTS.includes(a.id));
  /** The picker's rows for answering through an installed agent, the chosen one ticked. */
  const agentRows = installedAgents.map((a) => ({
    id: `agent:${a.id}`,
    label: t("chatPanel.chatWith", { name: a.name }),
    hint: a.id === status?.assistant ? "✓" : undefined,
    onSelect: () => choose(a.id),
  }));

  const shownProject = useRef(projectId);
  useEffect(() => {
    if (shownProject.current !== projectId) {
      // Chats live in the project: another project starts with a fresh view.
      shownProject.current = projectId;
      chatRef.current = null;
      queueMicrotask(() => {
        setChatId(null);
        setItems([]);
      });
    }
    loadChats();
  }, [projectId, loadChats]);

  /** Draws the reasoning that arrived since the last frame. */
  const flushReasoning = useCallback(() => {
    reasoningFrame.current = null;
    const add = reasoningBuf.current;
    reasoningBuf.current = "";
    if (!add) return;
    setItems((xs) => {
      const last = xs[xs.length - 1];
      if (last && last.role === "reasoning" && last.id === LIVE_REASONING) {
        return [...xs.slice(0, -1), { ...last, text: last.text + add }];
      }
      return [...xs, { role: "reasoning", text: add, id: LIVE_REASONING, started: Date.now() }];
    });
  }, []);

  /** The reasoning block stops streaming (text, a tool call or the end of the turn followed it). */
  const endReasoning = useCallback(() => {
    if (reasoningFrame.current !== null) {
      cancelFrame(reasoningFrame.current);
      flushReasoning();
    }
    setItems((xs) =>
      xs.some((x) => x.id === LIVE_REASONING)
        ? xs.map((x) => (x.id === LIVE_REASONING ? { ...x, id: null, ended: Date.now() } : x))
        : xs,
    );
  }, [flushReasoning]);

  useEffect(() => {
    const un = events.agentUiEvent.listen((e) => {
      const ev = e.payload;
      /** The running turn belongs to a chat other than the one open. */
      const elsewhere = () => turnChat.current !== null && turnChat.current !== chatRef.current;
      if (ev.kind !== "thinkingDelta" && ev.kind !== "seek" && ev.kind !== "retrying") endReasoning();
      if (ev.kind !== "status" && ev.kind !== "turnStarted" && ev.kind !== "seek") setStarting(null);
      switch (ev.kind) {
        case "status":
          setStarting({ message: ev.message, progress: ev.progress });
          break;
        case "turnStarted":
          if (chatRef.current !== ev.chatId) {
            // A turn this panel did not start (e.g. the Home prompt): show what led to it.
            runCommand(
              commands.agentChat(ev.chatId),
              (chat) => setItems((cur) => [...fromChat(chat), ...cur.filter((x) => x.role !== "user")]),
              report,
            );
          }
          chatRef.current = ev.chatId;
          turnChat.current = ev.chatId;
          setChatId(ev.chatId);
          setRunning(true);
          setFooter(null);
          break;
        case "textDelta":
          if (elsewhere()) break;
          setThinking(false);
          setItems((xs) => {
            const last = xs[xs.length - 1];
            if (last && last.role === "assistant" && last.id === "live") {
              return [...xs.slice(0, -1), { ...last, text: last.text + ev.text }];
            }
            return [...xs, { role: "assistant", text: ev.text, id: "live" }];
          });
          break;
        case "thinkingDelta":
          if (elsewhere()) break;
          setThinking(true);
          reasoningBuf.current += ev.text;
          if (reasoningFrame.current === null) reasoningFrame.current = nextFrame(flushReasoning);
          break;
        case "toolCall":
          if (elsewhere()) break;
          setThinking(false);
          setItems((xs) => [...xs.map((x) => (x.id === "live" ? { ...x, id: null } : x)), { role: "tool", text: ev.label, id: ev.id, ok: null }]);
          break;
        case "toolResult":
          if (elsewhere()) break;
          setItems((xs) => xs.map((x) => (x.id === ev.id && x.role === "tool" ? { ...x, ok: ev.ok, summary: ev.summary } : x)));
          break;
        case "question":
          if (elsewhere()) break;
          setItems((xs) => [...xs, { role: "question", text: ev.question, id: ev.id, options: ev.options, answered: false }]);
          break;
        case "retrying":
          if (elsewhere()) break;
          setFooter(t("chatPanel.retrying", { message: ev.message, seconds: Math.round(ev.seconds ?? 0) }));
          break;
        case "error":
          if (elsewhere()) break;
          setItems((xs) => [...xs, { role: "error", text: ev.message }]);
          break;
        case "turnDone": {
          setRunning(false);
          setThinking(false);
          turnChat.current = null;
          // A failed start (sign-in) changes what the chat shows about the agent.
          if (ev.plan) loadStatus();
          loadChats();
          // Another chat is open: the finished turn stays in its own chat, shown when it is opened.
          if (ev.chatId !== chatRef.current) {
            loadTotals(chatRef.current);
            break;
          }
          const cost = ev.costUsd ?? 0;
          const secs = (ev.durationMs ?? 0) / 1000;
          // An error, or a limit the turn stopped at, shows in the log (it is kept there), not twice. A turn on an installed
          // agent runs on the person's plan with it: no price.
          setFooter(
            ev.stopped
              ? t("chatPanel.stopped")
              : ev.note
                ? null
                : ev.plan
                  ? planLine(t, ev.durationMs, ev.plan, ev.apiKeyEnv)
                  : t("chatPanel.turn.cost", { seconds: secs.toFixed(1), cost: usd(cost) }),
          );
          loadChat(ev.chatId);
          loadTotals(ev.chatId);
          break;
        }
        case "seek":
          if (ev.seconds != null && Number.isFinite(ev.seconds)) onSeek?.(Math.max(0, ev.seconds));
          break;
      }
    });
    // A turn from Home waits for this before it is sent. A failed subscription is reported by `unlisten`.
    let gone = false;
    un.then(
      () => !gone && setChatListening(true),
      () => {},
    );
    return () => {
      gone = true;
      setChatListening(false);
      unlisten(un);
    };
  }, [loadChat, loadChats, loadTotals, loadStatus, report, onSeek, endReasoning, flushReasoning, t]);

  // The log follows new text only while the person is at its end: scrolled up to read, it stays where they are.
  const atEnd = useRef(true);
  useEffect(() => {
    if (atEnd.current) scroller.current?.scrollTo?.({ top: scroller.current.scrollHeight });
  }, [items, thinking]);

  const send = async () => {
    const t = text.trim();
    // Enter does what the Send button does: nothing until an assistant is set up.
    if (!t || running || !ready) return;
    const sent = mentions;
    setNotices([]);
    setText("");
    setMentions([]);
    setMenu(null);
    atEnd.current = true;
    setItems((xs) => [...xs, { role: "user", text: t, mentions: sent.map(chipOf) }]);
    setRunning(true);
    const r = await commands.agentSendContext(chatRef.current, t, mentionInputs(sent));
    if (r.status === "error") {
      setRunning(false);
      setItems((xs) => [...xs, { role: "error", text: r.error.message }]);
      setText(t);
      setMentions(sent);
      return;
    }
    chatRef.current = r.data.chatId;
    setChatId(r.data.chatId);
    setNotices(r.data.notices ?? []);
  };

  /** A panel handed over a prepared request: it goes into the input, never sent from here. */
  const take = useCallback((r: AssistantRequest | null) => {
    if (!r) return;
    if (r.newChat) {
      chatRef.current = null;
      setChatId(null);
      setItems([]);
    }
    setText(r.prompt);
    setMentions(fillMarked(r.mentions ?? [], rangeRef.current));
    setMenu(null);
    setSlashClosed(true);
    queueMicrotask(() => input.current?.focus());
  }, []);
  useEffect(() => {
    // A request made before this chat mounted (the panel opened it) waits for it.
    queueMicrotask(() => take(takeAssistantRequest()));
    return onAssistantRequest(() => take(takeAssistantRequest()));
  }, [take]);

  /** Picks from the / menu: a skill becomes a chip (the assistant reads it first); a template asks for its details. */
  const pickSlash = (e: SlashEntry | undefined) => {
    if (!e) return;
    setActive(0);
    if (e.kind === "skill") {
      setText("");
      setMentions((ms) => (ms.some((m) => m.kind === "skill" && m.id === e.id) ? ms : [...ms, { kind: "skill", id: e.id, label: e.label }]));
      input.current?.focus();
      return;
    }
    const t = PROJECT_TEMPLATES.find((x) => x.id === e.id);
    setSlashClosed(true);
    if (t) setIntake(t);
  };

  /** The text was edited: open, follow or close the @ popover. */
  const edited = (value: string, caret: number | null) => {
    setText(value);
    setSlashClosed(false);
    const q = mentionQuery(value.slice(0, caret ?? value.length));
    setMenu(q);
    if (!q || q.query !== menu?.query) setActive(0);
  };

  /** Picks a mention from the popover: the @query text becomes a chip. */
  const pick = (m: MentionDraft | undefined) => {
    if (!m || !menu) return;
    const end = menu.at + 1 + menu.query.length;
    const next = (text.slice(0, menu.at) + text.slice(end)).replace(/ {2,}/g, " ");
    setText(next);
    setMentions((ms) => (ms.some((x) => mentionKey(x) === mentionKey(m)) ? ms : [...ms, m]));
    setMenu(null);
    setActive(0);
    input.current?.focus();
  };

  const onComposerKey = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (slash !== null && !menu) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = slashRows.length;
        if (n) setActive((a) => (a + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if ((e.key === "Enter" || e.key === "Tab") && slashRows.length) {
        e.preventDefault();
        pickSlash(slashRows[Math.min(active, slashRows.length - 1)]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setSlashClosed(true);
        return;
      }
      // No match: Enter sends the text as typed.
    }
    if (menu) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = rows.length;
        if (n) setActive((a) => (a + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if ((e.key === "Enter" || e.key === "Tab") && rows.length) {
        e.preventDefault();
        pick(rows[Math.min(active, rows.length - 1)]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setMenu(null);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      fire(send(), report);
    }
  };

  const answer = async (id: string, value: string) => {
    setItems((xs) => xs.map((x) => (x.id === id && x.role === "question" ? { ...x, answered: true, text: `${x.text}\n→ ${value}` } : x)));
    const r = await commands.agentAnswer(id, value);
    if (r.status === "error") report(r.error);
  };

  const openChat = (id: string) => {
    atEnd.current = true;
    chatRef.current = id;
    setChatId(id);
    setThinking(false);
    // What the panel said about the last turn and message belongs to the chat that was open.
    setFooter(null);
    setNotices([]);
    onShowTurn?.(null, []);
    loadChat(id);
  };

  const newChat = () => {
    atEnd.current = true;
    chatRef.current = null;
    setChatId(null);
    setItems([]);
    setThinking(false);
    setFooter(null);
    setNotices([]);
    onShowTurn?.(null, []);
  };

  const undoTurn = (turnId: string) => {
    const id = chatRef.current;
    if (!id) return;
    if (shownTurn === turnId) onShowTurn?.(null, []);
    runCommand(commands.agentUndoTurn(id, turnId), () => loadChat(id), report);
  };

  const model = status?.models.find((m) => m.id === status.model);

  return (
    <aside className="chat" data-testid="chat">
      <header className="chat-header">
        <button
          className="pill"
          onClick={newChat}
          data-testid="new-chat"
          title={chatId || items.length ? t("chatPanel.newChat.start") : t("chatPanel.newChat.current")}
          disabled={!chatId && items.length === 0}
        >
          {t("chatPanel.newChat")}
        </button>
        <span className="chat-header-tools">
          {terminalAgents.length > 0 && (
            <Dropdown
              testId="chat-terminal"
              label={t("chatPanel.terminal")}
              items={terminalAgents.map((a) => ({
                id: a.id,
                label: t("chatPanel.terminal.open", { name: a.name }),
                title: t("chatPanel.terminal.title", { name: a.name }),
                onSelect: () => runCommand(commands.openAgentTerminal(a.id), undefined, report),
              }))}
            />
          )}
          <Dropdown
            testId="chat-history"
            label=""
            title={t("chatPanel.history.title")}
            icon={<Icon name="history" size={16} />}
            items={
              chats.length
                ? chats.map((c) => ({ id: c.id, label: c.title, hint: c.id === chatId ? t("chatPanel.history.open") : undefined, onSelect: () => openChat(c.id) }))
                : [{ id: "none", label: t("chatPanel.history.none") }]
            }
          />
          <button className="icon-btn" title={t("chatPanel.hide")} onClick={onClose} data-testid="close-chat">
            <Icon name="close" size={16} />
          </button>
        </span>
      </header>

      {totals && (totals.project.turns ?? 0) > 0 && (
        <div
          className="chat-usage muted small"
          data-testid="chat-usage"
          title={t("chatPanel.usage.title", {
            input: tokens(totals.project.inputTokens),
            output: tokens(totals.project.outputTokens),
            cached: tokens(totals.project.cacheReadTokens),
            cost: usd(totals.project.costUsd),
            month: usd(totals.month.costUsd),
            cap: totals.monthCapUsd != null ? usd(totals.monthCapUsd) : "none",
          })}
        >
          {totals.chat && (totals.chat.turns ?? 0) > 0 && (
            <span>
              {t("chatPanel.usage.chat", {
                input: tokens(totals.chat.inputTokens),
                output: tokens(totals.chat.outputTokens),
                cost: usd(totals.chat.costUsd),
              })}
            </span>
          )}
          <span>{t("chatPanel.usage.project", { cost: usd(totals.project.costUsd) })}</span>
        </div>
      )}
      {status && !ready ? (
        <NoKeyCard onError={report} onChoose={choose}>
          <KeyCard
            onSaved={(s, check) => {
              setStatus(s);
              setKeyCheck(check);
            }}
          />
        </NoKeyCard>
      ) : items.length === 0 ? (
        <div className="chat-empty">
          <Icon name="spark" size={34} />
          {keyCheck && (
            <p className={keyCheck.ok ? "key-ok" : "key-error"} role="status" data-testid="key-check">
              {keyCheck.ok ? t("chatPanel.keyWorks") : keyCheck.message}
            </p>
          )}
          {local && (
            <p className="muted small" data-testid="chat-agent-note">
              {t("chatPanel.agentNote", {
                name: status?.agentName,
                env: status?.agentApiKeyEnv || "none",
                tools: status?.assistant && TOOLS_OFF_AGENTS.includes(status.assistant) ? "off" : "own",
              })}
            </p>
          )}
          <p>{t("chatPanel.empty.ask")}</p>
          <p className="muted small">{t("chatPanel.empty.edits")}</p>
          <StarterPrompts onPick={setText} />
        </div>
      ) : (
        <div
          className="chat-log"
          ref={scroller}
          data-testid="chat-log"
          onScroll={(e) => {
            const el = e.currentTarget;
            atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
          }}
        >
          {items.map((it, i) => (
            <ChatLine
              key={i}
              item={it}
              onAnswer={(id, value) => fire(answer(id, value), report)}
              shown={!!it.review && it.review.turnId === shownTurn}
              onShow={(r) => onShowTurn?.(r ? r.turnId : null, r ? r.changedIds : [])}
              onUndoTurn={undoTurn}
              busy={running}
            />
          ))}
          {notices.map((n) => (
            <div className="msg-note muted small" role="status" key={n} data-testid="chat-notice">
              {n}
            </div>
          ))}
          {running && starting && starting.progress && <ConnectorProgress progress={starting.progress} />}
          {running && starting && !starting.progress && (
            <StartingLine key={starting.message} message={starting.message} />
          )}
          {running && thinking && !items.some((x) => x.id === LIVE_REASONING) && (
            <div className="chat-thinking muted small">{t("chatPanel.thinking")}</div>
          )}
        </div>
      )}

      {footer && (
        // The log's last line says the same for a turn on the person's plan: shown once.
        <div className="chat-footer muted small" data-testid="chat-footer" hidden={footer === lastPlanLine}>
          {footer}
        </div>
      )}
      {local && signedIn === false && status?.assistant && (
        <SignInCard agent={status.assistant} name={status.agentName ?? ""} onError={report} />
      )}
      {local && status?.needsSignIn && signedIn !== false && (
        <div className="chat-footer key-error small" role="status" data-testid="chat-sign-in">
          {tRich("chatPanel.signIn", {
            name: status.agentName,
            open: status.assistant ? (
              <button
                className="link"
                data-testid="chat-sign-in-terminal"
                onClick={() => runCommand(commands.openAgentTerminal(status.assistant!), undefined, report)}
              >
                {t("chatPanel.signIn.open", { name: status.agentName })}
              </button>
            ) : (
              <></>
            ),
          })}
        </div>
      )}
      <div className="composer">
        {slash !== null && !menu && (
          <ComposerMenu
            testId="slash-menu"
            title={t("chatPanel.slash.title")}
            rows={slashRows.map((x) => ({
              key: `${x.kind}:${x.id}`,
              label: x.label,
              hint: x.kind === "skill" ? t("chatPanel.slash.skill") : t("chatPanel.slash.template"),
              icon: x.kind === "skill" ? "spark" : "templates",
            }))}
            active={active}
            onHover={setActive}
            onPick={(i) => pickSlash(slashRows[i])}
          />
        )}
        {intake && (
          <TemplateIntake
            template={intake}
            onClose={() => setIntake(null)}
            onDone={(request) => {
              setIntake(null);
              setText(request);
              input.current?.focus();
            }}
          />
        )}
        {menu && (
          <ComposerMenu
            testId="mention-menu"
            title={t("chatPanel.mention.title")}
            tabs={MENTION_TABS.map((x) => ({ id: x.id, label: t(MENTION_TAB_KEYS[x.id]) }))}
            tab={tab}
            onTab={(id) => {
              setTab(id as MentionTab);
              setActive(0);
            }}
            rows={rows.map((m) => {
              const kind = m.kind === "item" ? m.media : m.kind;
              const hint = kind ? MENTION_HINT_KEYS[kind] : undefined;
              return { key: mentionKey(m), label: m.label, hint: hint ? t(hint) : kind, icon: MENTION_ICON[m.kind] };
            })}
            active={active}
            onHover={setActive}
            onPick={(i) => pick(rows[i])}
          />
        )}
        {mentions.length > 0 && (
          <div className="composer-mentions" data-testid="composer-mentions">
            {mentions.map((m) => (
              <span className={`mention-chip kind-${m.kind}`} key={mentionKey(m)} data-testid="mention-chip">
                <Icon name={MENTION_ICON[m.kind]} size={12} />
                {m.label}
                <button
                  className="mention-remove"
                  aria-label={t("chatPanel.mention.remove", { label: m.label })}
                  onClick={() => setMentions((ms) => ms.filter((x) => mentionKey(x) !== mentionKey(m)))}
                >
                  <Icon name="close" size={10} />
                </button>
              </span>
            ))}
          </div>
        )}
        <textarea
          ref={input}
          placeholder={status && !ready ? t("chatPanel.composer.choose") : t("chatPanel.composer.placeholder")}
          rows={3}
          value={text}
          data-testid="composer"
          onChange={(e) => edited(e.target.value, e.target.selectionStart)}
          onKeyDown={onComposerKey}
          onBlur={() => {
            setMenu(null);
            setSlashClosed(true);
          }}
        />
        {removingKey && status?.hasKey && status.keySource === "keychain" && (
          <RemoveKeyConfirm
            provider="Anthropic"
            onRemove={() => {
              setRemovingKey(false);
              runCommand(commands.agentClearKey(), setStatus, report);
            }}
            onCancel={() => setRemovingKey(false)}
          />
        )}
        <div className="composer-row">
          <button className="icon-btn" title={t("menu.comingLater")} aria-label={t("chatPanel.attach")} data-testid="attach" disabled>
            <Icon name="attach" size={16} />
          </button>
          <span className="grow" />
          {status && local && (
            <Dropdown
              testId="agent-picker"
              direction="up"
              label={status.agentName ?? t("chatPanel.picker.assistant")}
              items={[
                ...agentRows,
                {
                  id: "api-key",
                  label: t("chatPanel.picker.builtIn"),
                  onSelect: () => choose("api-key"),
                },
              ]}
            />
          )}
          {status && !local && (
            <Dropdown
              testId="agent-picker"
              direction="up"
              label={model ? shortModel(model.label) : t("chatPanel.picker.model")}
              items={[
                ...status.models.map((m) => ({
                  id: m.id,
                  label: m.label,
                  hint: m.id === status.model ? "✓" : undefined,
                  onSelect: () => runCommand(commands.agentSetModel(m.id), setStatus, report),
                })),
                ...agentRows,
                ...(status.hasKey && status.keySource === "keychain"
                  ? [
                      {
                        id: "forget",
                        label: t("chatPanel.picker.removeKey"),
                        danger: true,
                        onSelect: () => setRemovingKey(true),
                      },
                    ]
                  : []),
              ]}
            />
          )}
          {running ? (
            <button className="send stop" title={t("chatPanel.stop")} data-testid="stop" onClick={() => runCommand(commands.agentStop(), undefined, report)}>
              <span className="stop-square" />
            </button>
          ) : (
            <button
              className="send"
              title={t("chatPanel.send")}
              data-testid="send"
              disabled={!text.trim() || !ready}
              onClick={() => fire(send(), report)}
            >
              <Icon name="send" size={16} />
            </button>
          )}
        </div>
      </div>
    </aside>
  );
}

function ChatLine({
  item,
  onAnswer,
  shown = false,
  onShow,
  onUndoTurn,
  busy = false,
}: {
  item: Item;
  onAnswer: (id: string, value: string) => void;
  /** This turn's changes are highlighted on the timeline. */
  shown?: boolean;
  onShow?: (review: TurnReview | null) => void;
  onUndoTurn?: (turnId: string) => void;
  /** A turn is running (undoing one waits for it). */
  busy?: boolean;
}) {
  const t = useT();
  const [custom, setCustom] = useState("");
  switch (item.role) {
    case "changes": {
      const r = item.review;
      if (!r) return null;
      const n = r.count;
      return (
        <div className={`turn-review${r.undone ? " undone" : ""}`} data-testid="turn-review">
          <div className="turn-review-row">
            <span className="grow">{t("chatPanel.review.changed", { count: Math.max(0, n) })}</span>
            {r.undone ? (
              <span className="muted small">{t("chatPanel.review.undone")}</span>
            ) : (
              <>
                {(r.changedIds.length > 0 || r.removed.length > 0) && (
                  <button
                    className={`btn small${shown ? " on" : ""}`}
                    aria-pressed={shown}
                    onClick={() => onShow?.(shown ? null : r)}
                    data-testid="turn-show"
                  >
                    {shown ? t("chatPanel.review.hide") : t("chatPanel.review.show")}
                  </button>
                )}
                <button
                  className="btn small"
                  disabled={busy}
                  title={t("chatPanel.review.undoTitle")}
                  onClick={() => onUndoTurn?.(r.turnId)}
                  data-testid="turn-undo"
                >
                  {t("chatPanel.review.undo")}
                </button>
              </>
            )}
          </div>
          {shown && r.removed.length > 0 && (
            <div className="muted small" data-testid="turn-removed">
              {t("chatPanel.review.removed", { names: r.removed.join(", ") })}
            </div>
          )}
          {shown && r.changedIds.length > 0 && (
            <div className="muted small">{t("chatPanel.review.highlighted")}</div>
          )}
        </div>
      );
    }
    case "usage": {
      const u = item.usage;
      if (!u) return null;
      return (
        <div className="turn-usage muted small" data-testid="turn-usage">
          {u.plan
            ? planLine(t, u.durationMs, u.plan, u.apiKeyEnv)
            : t("chatPanel.turn.usage", {
                seconds: ((u.durationMs ?? 0) / 1000).toFixed(1),
                input: tokens(u.inputTokens),
                output: tokens(u.outputTokens),
                cost: usd(u.costUsd),
              })}
        </div>
      );
    }
    case "user":
      return (
        <div className="msg msg-user" data-testid="msg-user">
          {item.text}
          {item.mentions && item.mentions.length > 0 && (
            <span className="msg-mentions" data-testid="msg-mentions">
              {item.mentions.map((m, i) => (
                <span className={`mention-chip kind-${m.kind}`} key={i} title={m.image ? t("chatPanel.mention.image") : undefined}>
                  <Icon name={MENTION_ICON[m.kind as keyof typeof MENTION_ICON] ?? "link"} size={12} />
                  {m.label}
                </span>
              ))}
            </span>
          )}
        </div>
      );
    case "assistant":
      return (
        <div className="msg msg-assistant" data-testid="msg-assistant">
          <MarkdownLite text={item.text} />
        </div>
      );
    case "tool":
      return (
        <div className={`tool-chip${item.ok === false ? " failed" : ""}`} title={item.summary} data-testid="tool-chip">
          <span className={`dot${item.ok === null || item.ok === undefined ? " busy" : ""}`} />
          {item.text}
          {item.summary && item.ok !== null && <span className="muted"> · {item.summary}</span>}
        </div>
      );
    case "question":
      return (
        <div className="question-card" data-testid="question-card">
          <div className="question-text">{item.text}</div>
          {!item.answered && item.id && (
            <>
              <div className="question-options">
                {(item.options ?? []).map((o) => (
                  <button key={o} className="chip" onClick={() => onAnswer(item.id!, o)}>
                    {o}
                  </button>
                ))}
              </div>
              <input
                className="question-input"
                placeholder={t("chatPanel.question.placeholder")}
                value={custom}
                onChange={(e) => setCustom(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && custom.trim()) onAnswer(item.id!, custom.trim());
                }}
              />
            </>
          )}
        </div>
      );
    case "note":
      return <div className="msg-note muted small">{inline(item.text)}</div>;
    case "reasoning":
      return <Reasoning text={item.text} started={item.started} ended={item.ended} />;
    case "error":
      return (
        <div className="msg-error" role="alert" data-testid="msg-error">
          {inline(item.text)}
        </div>
      );
  }
}

/** What the assistant sends, and what it never sends. */
export function AssistantDataList() {
  const t = useT();
  return (
    <ul className="data-list small" data-testid="assistant-data">
      <li>{t("assistant.data.sent")}</li>
      <li>{t("assistant.data.never")}</li>
      <li>{t("assistant.data.nothingElse")}</li>
    </ul>
  );
}

function KeyCard({ onSaved }: { onSaved: (s: AgentStatus_Serialize, check: KeyCheck | null) => void }) {
  const t = useT();
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [unchecked, setUnchecked] = useState<AgentStatus_Serialize | null>(null);
  const save = async () => {
    const r = await commands.agentSetKey(key);
    if (r.status === "error") return setError(r.error.message);
    setKey("");
    // Try the key for real (a free token count) so a wrong key shows up now, not at the first message.
    setChecking(true);
    const c = await commands.agentCheckKey().finally(() => setChecking(false));
    const check = c.status === "ok" ? c.data : null;
    if (check && !check.ok) {
      setError(check.message);
      // Keep the card up with the reason. The key stays saved: a network problem is not the key's fault.
      setUnchecked(r.data);
      return;
    }
    onSaved(r.data, check);
  };
  return (
    <div className="key-card" data-testid="key-card">
      <Icon name="spark" size={26} />
      <h3>{t("chatPanel.key.title")}</h3>
      <p className="muted">{t("chatPanel.key.intro")}</p>
      <AssistantDataList />
      <input
        type="password"
        placeholder="sk-ant-…"
        value={key}
        aria-label={t("chatPanel.key.label")}
        data-testid="key-input"
        onChange={(e) => {
          setKey(e.target.value);
          setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") fire(save(), (err) => setError(err.message));
        }}
      />
      {error && <p className="key-error" data-testid="key-error">{error}</p>}
      <button
        className="btn primary"
        disabled={!key.trim() || checking}
        onClick={() => fire(save(), (err) => setError(err.message))}
        data-testid="key-save"
      >
        {checking ? t("chatPanel.key.checking") : t("chatPanel.key.save")}
      </button>
      {unchecked && (
        <button className="btn" onClick={() => onSaved(unchecked, null)} data-testid="key-continue">
          {t("chatPanel.key.useAnyway")}
        </button>
      )}
    </div>
  );
}
