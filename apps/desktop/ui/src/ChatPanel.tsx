import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useActionRequest } from "./keymap/actions";
import type {
  AgentInfo,
  AgentStatus_Serialize,
  AppError,
  ChatItem_Serialize,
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
import { commands, events } from "./bridge";
import { Icon } from "./icons";
import { COMING_LATER, Dropdown } from "./Menu";
import { fire, reportError, runCommand, unlisten } from "./notify";
import { StarterPrompts } from "./onboarding/StarterPrompts";
import "./chat/chat.css";
import { ComposerMenu } from "./chat/ComposerMenu";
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
import { TemplateIntake } from "./chat/TemplateIntake";
import { Reasoning } from "./chat/Reasoning";
import { IntegrationAskCard, type IntegrationAskView } from "./chat/IntegrationAskCard";
import { PROJECT_TEMPLATES, type ProjectTemplate } from "./templates";

interface Item {
  role: "user" | "assistant" | "tool" | "question" | "note" | "error" | "changes" | "usage" | "reasoning" | "ask";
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
  /** role `ask`: an integration tool the agent asks to use, and the person's answer once given. */
  ask?: IntegrationAskView;
  asked?: "allowed" | "refused";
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

/** The / menu's templates. */
const TEMPLATE_ENTRIES: SlashEntry[] = PROJECT_TEMPLATES.map((t) => ({ kind: "template", id: t.id, label: t.name, hint: "Template" }));

/** Who pays for a turn on an installed agent: the person's plan with it, or the API key in their environment. */
export function billing(plan: string, apiKeyEnv?: string | null): string {
  return apiKeyEnv ? `billed to the ${apiKeyEnv} in your environment` : `uses your ${plan} plan`;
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
  const [status, setStatus] = useState<AgentStatus_Serialize | null>(null);
  const [chats, setChats] = useState<ChatSummaryView[]>([]);
  const [chatId, setChatId] = useState<string | null>(null);
  const [items, setItems] = useState<Item[]>([]);
  const [running, setRunning] = useState(false);
  const [thinking, setThinking] = useState(false);
  // What an installed agent is doing before it says anything (starting).
  const [starting, setStarting] = useState<string | null>(null);
  const [text, setText] = useState(() => draft ?? takeDraft());
  const [footer, setFooter] = useState<string | null>(null);
  const [totals, setTotals] = useState<UsageTotals_Serialize | null>(null);
  const [keyCheck, setKeyCheck] = useState<KeyCheck | null>(null);
  const chatRef = useRef<string | null>(null);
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
  const slashRows = slash === null ? [] : filterSlash([...(skills ?? []), ...TEMPLATE_ENTRIES], slash);
  useEffect(() => {
    if (slash === null || skills !== null) return;
    runCommand(
      commands.skillsView(),
      (v) =>
        setSkills(
          v.skills
            .filter((x) => !x.invalid)
            .map((x) => ({ kind: "skill" as const, id: x.id, label: x.name, hint: "Skill" })),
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
    label: `Chat with ${a.name} (your plan)`,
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
      if (ev.kind !== "thinkingDelta" && ev.kind !== "seek" && ev.kind !== "retrying") endReasoning();
      if (ev.kind !== "status" && ev.kind !== "turnStarted" && ev.kind !== "seek") setStarting(null);
      switch (ev.kind) {
        case "status":
          setStarting(ev.message);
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
          setChatId(ev.chatId);
          setRunning(true);
          setFooter(null);
          break;
        case "textDelta":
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
          setThinking(true);
          reasoningBuf.current += ev.text;
          if (reasoningFrame.current === null) reasoningFrame.current = nextFrame(flushReasoning);
          break;
        case "toolCall":
          setThinking(false);
          setItems((xs) => [...xs.map((x) => (x.id === "live" ? { ...x, id: null } : x)), { role: "tool", text: ev.label, id: ev.id, ok: null }]);
          break;
        case "toolResult":
          setItems((xs) => xs.map((x) => (x.id === ev.id && x.role === "tool" ? { ...x, ok: ev.ok, summary: ev.summary } : x)));
          break;
        case "question":
          setItems((xs) => [...xs, { role: "question", text: ev.question, id: ev.id, options: ev.options, answered: false }]);
          break;
        case "integrationAsk":
          setThinking(false);
          setItems((xs) => [
            ...xs.map((x) => (x.id === "live" ? { ...x, id: null } : x)),
            {
              role: "ask",
              text: "",
              id: ev.id,
              ask: {
                id: ev.id,
                integration: ev.integration,
                name: ev.name,
                tool: ev.tool,
                arguments: ev.arguments,
                hosts: ev.hosts,
                everyCall: ev.everyCall,
                reviewed: ev.reviewed,
              },
            },
          ]);
          break;
        case "notice":
          setItems((xs) => [...xs, { role: "note", text: ev.message }]);
          break;
        case "retrying":
          setFooter(`${ev.message} (in ${Math.round(ev.seconds ?? 0)}s)`);
          break;
        case "error":
          setItems((xs) => [...xs, { role: "error", text: ev.message }]);
          break;
        case "turnDone": {
          setRunning(false);
          setThinking(false);
          const cost = ev.costUsd ?? 0;
          const secs = (ev.durationMs ?? 0) / 1000;
          // A limit the turn stopped at shows in the log (it is kept there), not twice. A turn on an installed
          // agent runs on the person's plan with it: no price.
          setFooter(
            ev.stopped
              ? "Stopped."
              : ev.note
                ? null
                : ev.plan
                  ? `${secs.toFixed(1)}s · ${billing(ev.plan, ev.apiKeyEnv)}`
                  : `${secs.toFixed(1)}s · ≈${usd(cost)}`,
          );
          // A failed start (sign-in) changes what the chat shows about the agent.
          if (ev.plan) loadStatus();
          loadChat(ev.chatId);
          loadChats();
          loadTotals(ev.chatId);
          break;
        }
        case "seek":
          if (ev.seconds != null && Number.isFinite(ev.seconds)) onSeek?.(Math.max(0, ev.seconds));
          break;
      }
    });
    return () => unlisten(un);
  }, [loadChat, loadChats, loadTotals, loadStatus, report, onSeek, endReasoning, flushReasoning]);

  useEffect(() => {
    scroller.current?.scrollTo?.({ top: scroller.current.scrollHeight });
  }, [items, thinking]);

  const send = async () => {
    const t = text.trim();
    if (!t || running) return;
    const sent = mentions;
    setNotices([]);
    setText("");
    setMentions([]);
    setMenu(null);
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

  const answerAsk = async (id: string, allow: boolean, dontAsk: boolean) => {
    setItems((xs) => xs.map((x) => (x.id === id && x.role === "ask" ? { ...x, asked: allow ? "allowed" : "refused" } : x)));
    const r = await commands.answerIntegrationAsk(id, allow, dontAsk);
    if (r.status === "error") report(r.error);
  };

  const openChat = (id: string) => {
    chatRef.current = id;
    setChatId(id);
    onShowTurn?.(null, []);
    loadChat(id);
  };

  const newChat = () => {
    chatRef.current = null;
    setChatId(null);
    setItems([]);
    setFooter(null);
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
          title={chatId || items.length ? "Start a new conversation" : "This is a new conversation"}
          disabled={!chatId && items.length === 0}
        >
          New conversation
        </button>
        <span className="chat-header-tools">
          {terminalAgents.length > 0 && (
            <Dropdown
              testId="chat-terminal"
              label="Terminal"
              items={terminalAgents.map((a) => ({
                id: a.id,
                label: `Open ${a.name} in a terminal`,
                title: `Start ${a.name} in a terminal in this project's folder, with the app's editing tools for that session`,
                onSelect: () => runCommand(commands.openAgentTerminal(a.id), undefined, report),
              }))}
            />
          )}
          <Dropdown
            testId="chat-history"
            label=""
            icon={<Icon name="history" size={16} />}
            items={
              chats.length
                ? chats.map((c) => ({ id: c.id, label: c.title, hint: c.id === chatId ? "open" : undefined, onSelect: () => openChat(c.id) }))
                : [{ id: "none", label: "No conversations yet" }]
            }
          />
          <button className="icon-btn" title="Hide assistant" onClick={onClose} data-testid="close-chat">
            <Icon name="close" size={16} />
          </button>
        </span>
      </header>

      {totals && (totals.project.turns ?? 0) > 0 && (
        <div
          className="chat-usage muted small"
          data-testid="chat-usage"
          title={
            `This project, all chats: ${tokens(totals.project.inputTokens)} tokens in, ${tokens(totals.project.outputTokens)} out (${tokens(totals.project.cacheReadTokens)} read from cache), ≈${usd(totals.project.costUsd)}.\n` +
            `This month: ≈${usd(totals.month.costUsd)}${totals.monthCapUsd != null ? ` of your ${usd(totals.monthCapUsd)} cap` : ""}. Estimates from the API's token counts; Anthropic bills you directly.`
          }
        >
          {totals.chat && (totals.chat.turns ?? 0) > 0 && (
            <span>
              This chat: {tokens(totals.chat.inputTokens)} in · {tokens(totals.chat.outputTokens)} out · ≈{usd(totals.chat.costUsd)}
            </span>
          )}
          <span>Project: ≈{usd(totals.project.costUsd)}</span>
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
              {keyCheck.ok ? "Key works. " : ""}
              {keyCheck.ok ? "You're ready." : keyCheck.message}
            </p>
          )}
          {local && (
            <p className="muted small" data-testid="chat-agent-note">
              {status?.agentName} answers here,{" "}
              {status?.agentApiKeyEnv
                ? `billed to the ${status.agentApiKeyEnv} in your environment (not your ${status.agentName} plan)`
                : `on your own ${status?.agentName} plan`}
              . It sees this project's timeline, frames and sound measurements and edits only this project
              {status?.assistant && TOOLS_OFF_AGENTS.includes(status.assistant)
                ? "; it gets no files and no terminal"
                : ". Its own settings decide whether it may also read files or run commands on this computer"}
              . Its changes show up here and can be undone.
            </p>
          )}
          <p>Ask for a cut, captions, or a fresh idea.</p>
          <p className="muted small">I edit this project's timeline; every change is one undo step.</p>
          <StarterPrompts onPick={setText} />
        </div>
      ) : (
        <div className="chat-log" ref={scroller} data-testid="chat-log">
          {items.map((it, i) => (
            <ChatLine
              key={i}
              item={it}
              onAnswer={(id, value) => fire(answer(id, value), report)}
              onAnswerAsk={(id, allow, dontAsk) => fire(answerAsk(id, allow, dontAsk), report)}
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
          {running && starting && (
            <div className="chat-thinking muted small" role="status" data-testid="chat-starting">
              {starting}
            </div>
          )}
          {running && thinking && !items.some((x) => x.id === LIVE_REASONING) && (
            <div className="chat-thinking muted small">Thinking…</div>
          )}
        </div>
      )}

      {footer && <div className="chat-footer muted small" data-testid="chat-footer">{footer}</div>}
      {local && status?.needsSignIn && (
        <div className="chat-footer key-error small" role="status" data-testid="chat-sign-in">
          {status.agentName} needs you to sign in.{" "}
          {status.assistant && (
            <button
              className="link"
              data-testid="chat-sign-in-terminal"
              onClick={() => runCommand(commands.openAgentTerminal(status.assistant!), undefined, report)}
            >
              Open {status.agentName} in Terminal
            </button>
          )}{" "}
          and sign in there, then send your message again.
        </div>
      )}
      <div className="composer">
        {slash !== null && !menu && (
          <ComposerMenu
            testId="slash-menu"
            title="Skills and templates"
            rows={slashRows.map((x) => ({ key: `${x.kind}:${x.id}`, label: x.label, hint: x.hint, icon: x.kind === "skill" ? "spark" : "templates" }))}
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
            title="Mention"
            tabs={MENTION_TABS}
            tab={tab}
            onTab={(t) => {
              setTab(t as MentionTab);
              setActive(0);
            }}
            rows={rows.map((m) => ({ key: mentionKey(m), label: m.label, hint: m.kind === "item" ? m.media : m.kind, icon: MENTION_ICON[m.kind] }))}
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
                  aria-label={`Remove ${m.label}`}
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
          placeholder={status && !ready ? "Choose an assistant above to start." : "Describe an edit… (@ to mention)"}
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
        <div className="composer-row">
          <button className="icon-btn" title={COMING_LATER} aria-label="Attach files" data-testid="attach" disabled>
            <Icon name="attach" size={16} />
          </button>
          <span className="grow" />
          {status && local && (
            <Dropdown
              testId="agent-picker"
              direction="up"
              label={status.agentName ?? "Assistant"}
              items={[
                ...agentRows,
                {
                  id: "api-key",
                  label: "Use the built-in assistant (API key)",
                  onSelect: () => choose("api-key"),
                },
              ]}
            />
          )}
          {status && !local && (
            <Dropdown
              testId="agent-picker"
              direction="up"
              label={model ? shortModel(model.label) : "Model"}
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
                        label: "Remove API key",
                        danger: true,
                        onSelect: () => runCommand(commands.agentClearKey(), setStatus, report),
                      },
                    ]
                  : []),
              ]}
            />
          )}
          {running ? (
            <button className="send stop" title="Stop" data-testid="stop" onClick={() => runCommand(commands.agentStop(), undefined, report)}>
              <span className="stop-square" />
            </button>
          ) : (
            <button
              className="send"
              title="Send (Enter)"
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
  onAnswerAsk,
  shown = false,
  onShow,
  onUndoTurn,
  busy = false,
}: {
  item: Item;
  onAnswer: (id: string, value: string) => void;
  onAnswerAsk?: (id: string, allow: boolean, dontAsk: boolean) => void;
  /** This turn's changes are highlighted on the timeline. */
  shown?: boolean;
  onShow?: (review: TurnReview | null) => void;
  onUndoTurn?: (turnId: string) => void;
  /** A turn is running (undoing one waits for it). */
  busy?: boolean;
}) {
  const [custom, setCustom] = useState("");
  switch (item.role) {
    case "changes": {
      const r = item.review;
      if (!r) return null;
      const n = r.count;
      return (
        <div className={`turn-review${r.undone ? " undone" : ""}`} data-testid="turn-review">
          <div className="turn-review-row">
            <span className="grow">{n > 0 ? `Changed ${n} item${n === 1 ? "" : "s"}` : "Changed the project"}</span>
            {r.undone ? (
              <span className="muted small">Undone</span>
            ) : (
              <>
                {(r.changedIds.length > 0 || r.removed.length > 0) && (
                  <button
                    className={`btn small${shown ? " on" : ""}`}
                    aria-pressed={shown}
                    onClick={() => onShow?.(shown ? null : r)}
                    data-testid="turn-show"
                  >
                    {shown ? "Hide" : "Show"}
                  </button>
                )}
                <button
                  className="btn small"
                  disabled={busy}
                  title="Revert everything this turn changed, as one step you can undo"
                  onClick={() => onUndoTurn?.(r.turnId)}
                  data-testid="turn-undo"
                >
                  Undo this turn
                </button>
              </>
            )}
          </div>
          {shown && r.removed.length > 0 && (
            <div className="muted small" data-testid="turn-removed">
              Removed: {r.removed.join(", ")}
            </div>
          )}
          {shown && r.changedIds.length > 0 && (
            <div className="muted small">Highlighted on the timeline.</div>
          )}
        </div>
      );
    }
    case "usage": {
      const u = item.usage;
      if (!u) return null;
      return (
        <div className="turn-usage muted small" data-testid="turn-usage">
          {u.plan ? (
            <>
              {((u.durationMs ?? 0) / 1000).toFixed(1)}s · {billing(u.plan, u.apiKeyEnv)}
            </>
          ) : (
            <>
              {((u.durationMs ?? 0) / 1000).toFixed(1)}s · {tokens(u.inputTokens)} in · {tokens(u.outputTokens)} out · ≈
              {usd(u.costUsd)}
            </>
          )}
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
                <span className={`mention-chip kind-${m.kind}`} key={i} title={m.image ? "Attached as an image" : undefined}>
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
                placeholder="Or type an answer…"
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
    case "ask":
      return item.ask ? (
        <IntegrationAskCard
          ask={item.ask}
          answer={item.asked}
          onAnswer={(allow, dontAsk) => onAnswerAsk?.(item.ask!.id, allow, dontAsk)}
        />
      ) : null;
    case "note":
      return <div className="msg-note muted small">{item.text}</div>;
    case "reasoning":
      return <Reasoning text={item.text} started={item.started} ended={item.ended} />;
    case "error":
      return (
        <div className="msg-error" role="alert" data-testid="msg-error">
          {item.text}
        </div>
      );
  }
}

/** What the assistant sends, and what it never sends. */
export function AssistantDataList() {
  return (
    <ul className="data-list small" data-testid="assistant-data">
      <li>
        Sent to the assistant's provider (Anthropic for the built-in assistant, or the provider of an assistant
        installed on this computer): the timeline as text (item names and times, text and caption words, media file
        names), this chat, what you mention in it, and the results of the assistant's tools. When the assistant looks
        at the picture, that includes still frames of the timeline; a picture you mention is attached to the built-in
        assistant's message, downscaled.
      </li>
      <li>Never sent: your media files themselves.</li>
      <li>Nothing else leaves this computer, and there is no telemetry.</li>
    </ul>
  );
}

function KeyCard({ onSaved }: { onSaved: (s: AgentStatus_Serialize, check: KeyCheck | null) => void }) {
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
      <h3>Connect your assistant</h3>
      <p className="muted">
        The assistant runs on your own Anthropic API key, kept in your system's credential store. You can create a key
        in the Anthropic Console.
      </p>
      <AssistantDataList />
      <input
        type="password"
        placeholder="sk-ant-…"
        value={key}
        aria-label="Anthropic API key"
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
        {checking ? "Checking the key…" : "Save key"}
      </button>
      {unchecked && (
        <button className="btn" onClick={() => onSaved(unchecked, null)} data-testid="key-continue">
          Use the saved key anyway
        </button>
      )}
    </div>
  );
}
