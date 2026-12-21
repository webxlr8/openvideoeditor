// Home's "Changelog" (what's new in this release) and "Send feedback" (a report the tester copies; nothing is sent
// from the app).

import { useEffect, useState, type ReactNode } from "react";
import type { AppError, CrashReport, FeedbackDraft_Serialize, FeedbackInfo_Serialize } from "./bindings";
import { ScreenshotSection, type ScreenshotState } from "./feedback/Screenshot";
import { commands } from "./bridge";
import { copyText } from "./clipboard";
import { useT } from "./i18n";
import { tRich } from "./i18n/rich";
import { Icon } from "./icons";
import { fire, logError, runCommand } from "./notify";
import { getPreferences } from "./prefs/store";
import { RELEASE_NOTES } from "./releaseNotes";
import "./support.css";

/** Settings → Privacy: whether the person agreed to put crash reports in feedback (the preferences file). */
export function crashReportsOptedIn(): boolean {
  return getPreferences().crashReports;
}

/** The text "Copy report" puts on the clipboard. It is read by the people who fix the app, so it stays English. */
export function buildReport(
  description: string,
  environment: string,
  crash?: { at: number | null; text: string } | null,
): string {
  const parts = [
    description.trim() || "(no description)",
    `--- Environment ---\n${environment}`,
  ];
  if (crash)
    parts.push(
      `--- Latest crash report${crash.at ? ` (${new Date(crash.at).toISOString()})` : ""} ---\n${crash.text.trim()}`,
    );
  return parts.join("\n\n") + "\n";
}

export function Modal({
  label,
  testId,
  className,
  onClose,
  children,
  hidden = false,
}: {
  label: string;
  testId: string;
  className: string;
  onClose: () => void;
  children: ReactNode;
  /** Kept mounted but not drawn (the feedback dialog while it captures the window). */
  hidden?: boolean;
}) {
  const t = useT();
  useEffect(() => {
    const esc = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);
  return (
    <div
      className="modal-backdrop"
      onMouseDown={onClose}
      data-testid={testId}
      style={hidden ? { visibility: "hidden" } : undefined}
    >
      <div
        className={`modal ${className}`}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <header>
          <h3>{label}</h3>
          <button className="icon-btn" onClick={onClose} aria-label={t("support.close")}>
            <Icon name="close" size={16} />
          </button>
        </header>
        {children}
      </div>
    </div>
  );
}

export function WhatsNew({ onClose }: { onClose: () => void }) {
  const t = useT();
  const n = RELEASE_NOTES;
  return (
    <Modal
      label={t("whatsNew.heading")}
      testId="whats-new"
      className="support-modal"
      onClose={onClose}
    >
      <p className="support-release">
        <strong>{n.name}</strong> <span className="muted small">{n.tag}</span>
      </p>
      <p className="muted">{n.intro}</p>
      <h4>{t("support.notes.highlights")}</h4>
      <ul className="support-list" data-testid="whats-new-highlights">
        {n.highlights.map((h) => (
          <li key={h.title}>
            <strong>{h.title}.</strong> {h.text}
          </li>
        ))}
      </ul>
      <h4>{t("support.notes.privacy")}</h4>
      <ul className="support-list">
        {n.privacy.map((p) => (
          <li key={p}>{p}</li>
        ))}
      </ul>
      <h4>{t("support.notes.limitations")}</h4>
      <ul className="support-list" data-testid="whats-new-limitations">
        {n.limitations.map((h) => (
          <li key={h.title}>
            <strong>{h.title}.</strong> {h.text}
          </li>
        ))}
      </ul>
      <p className="muted small">{t("support.notes.problem")}</p>
    </Modal>
  );
}

export function FeedbackDialog({
  onClose,
  onError,
}: {
  onClose: () => void;
  onError: (e: AppError) => void;
}) {
  const t = useT();
  const [text, setText] = useState("");
  const [info, setInfo] = useState<FeedbackInfo_Serialize | null>(null);
  const [optedIn] = useState(crashReportsOptedIn);
  const [latest, setLatest] = useState<CrashReport | null>(null);
  const [crashText, setCrashText] = useState<string | null>(null);
  const [attach, setAttach] = useState(true);
  const [copied, setCopied] = useState(false);
  // Workspace modes 6.1-6.2: an optional window screenshot, agents' drafts to review, and Save report.
  const [shot, setShot] = useState<ScreenshotState>({ options: null });
  const [capturing, setCapturing] = useState(false);
  const [drafts, setDrafts] = useState<FeedbackDraft_Serialize[]>([]);
  const [saved, setSaved] = useState<string | null>(null);
  useEffect(() => {
    runCommand(commands.feedbackDrafts(), setDrafts, logError);
    // The snapshot is dropped when the dialog closes.
    return () => runCommand(commands.feedbackDiscard(), undefined, logError);
  }, []);

  useEffect(() => {
    runCommand(commands.feedbackInfo(), setInfo, onError);
    fire(
      commands.crashReports().then((reports) => {
        const newest = reports[0] ?? null;
        setLatest(newest);
        // The report's text is read only when the person agreed to share crash reports.
        if (newest && optedIn)
          runCommand(
            commands.readCrashReport(newest.path),
            setCrashText,
            logError,
          );
      }),
      logError,
    );
  }, [onError, optedIn]);

  const environment = info?.environment ?? "…";
  const crash =
    optedIn && attach && latest && crashText !== null
      ? { at: latest.at, text: crashText }
      : null;
  const report = buildReport(text, environment, crash);

  const copy = () =>
    copyText(report)
      .then(() => {
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
      })
      .catch((e: unknown) =>
        onError({
          code: "internal",
          message: t("support.feedback.copyFailed", { reason: e instanceof Error ? e.message : String(e) }),
        }),
      );

  const save = () =>
    runCommand(commands.feedbackSave(report, shot.options), setSaved, onError);

  return (
    <Modal
      label={t("support.feedback.title")}
      testId="feedback-dialog"
      className="support-modal"
      onClose={onClose}
      hidden={capturing}
    >
      {drafts.length > 0 && (
        <div className="feedback-drafts" data-testid="feedback-drafts">
          <h4>{t("support.feedback.drafts")}</h4>
          <p className="muted small">{t("support.feedback.draftsNote")}</p>
          {drafts.map((d) => (
            <button
              key={d.id}
              className="btn"
              data-testid={`feedback-use-draft-${d.id}`}
              onClick={() => setText(d.report)}
            >
              {d.from}: {d.summary}
            </button>
          ))}
        </div>
      )}
      <p className="muted">{t("support.feedback.intro")}</p>
      <textarea
        className="support-text"
        rows={6}
        autoFocus
        value={text}
        placeholder={t("support.feedback.placeholder")}
        aria-label={t("support.feedback.label")}
        data-testid="feedback-text"
        onChange={(e) => setText(e.target.value)}
      />
      <h4>{t("support.feedback.added")}</h4>
      <pre className="support-env" data-testid="feedback-env">
        {environment}
      </pre>
      {latest &&
        (optedIn ? (
          <label className="gen-check">
            <input
              type="checkbox"
              checked={attach}
              disabled={crashText === null}
              onChange={(e) => setAttach(e.target.checked)}
              data-testid="feedback-attach-crash"
            />{" "}
            {t("support.feedback.crash", {
              hasAt: latest.at ? "yes" : "no",
              at: latest.at ? new Date(latest.at).toLocaleString() : "",
            })}
          </label>
        ) : (
          <p className="muted small" data-testid="feedback-crash-hint">
            {t("support.feedback.crashHint")}
          </p>
        ))}
      <ScreenshotSection onChange={setShot} onHide={setCapturing} onError={onError} />
      <details className="support-preview">
        <summary>{t("support.feedback.preview")}</summary>
        <pre data-testid="feedback-preview">{report}</pre>
      </details>
      <p className="muted small">
        {t("support.feedback.nothingSent", { page: info?.feedbackUrl ? "yes" : "no" })}
      </p>
      {saved && (
        <p className="small" data-testid="feedback-saved">
          {tRich("support.feedback.saved", {
            path: saved,
            show: (
              <button
                className="btn link"
                data-testid="feedback-show-folder"
                onClick={() => runCommand(commands.revealPath(saved), undefined, onError)}
              >
                {t("support.feedback.showFolder")}
              </button>
            ),
          })}
        </p>
      )}
      <div className="xp-actions">
        {info?.feedbackUrl && (
          <button
            className="btn"
            data-testid="feedback-open-page"
            onClick={() =>
              runCommand(commands.openUrl(info.feedbackUrl!), undefined, onError)
            }
          >
            {t("support.feedback.openPage")}
          </button>
        )}
        <button className="btn" onClick={onClose}>
          {t("support.close")}
        </button>
        <button className="btn" data-testid="feedback-save" disabled={!info} onClick={save}>
          {t("support.feedback.save")}
        </button>
        <button
          className="btn primary"
          data-testid="feedback-copy"
          disabled={!info}
          onClick={() => fire(copy(), onError)}
        >
          <Icon name="copy" size={14} /> {copied ? t("support.feedback.copied") : t("support.feedback.copy")}
        </button>
      </div>
    </Modal>
  );
}
