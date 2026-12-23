import { useEffect, useRef, useState } from "react";
import type { AppError, ProjectSummary_Serialize } from "./bindings";
import { ErrorBoundary } from "./ErrorBoundary";
import { reportError } from "./notify";
import { Essentials } from "./storage/Essentials";
import { type HelpActions, HelpMenu } from "./onboarding/HelpMenu";
import { ProjectActions } from "./ProjectActions";
import { Settings, type SettingsSection } from "./Settings";
import { FeedbackDialog, WhatsNew } from "./Support";
import { keyToAction } from "./keys";
import { shortcutOf } from "./keymap/live";
import { requestAction, useActionRequest } from "./keymap/actions";
import {
  PROJECT_TEMPLATES,
  type ProjectTemplate,
  type TemplateValues,
  missingFields,
  shown,
  shownLength,
  shownOption,
  templateDefaults,
  templateFields,
} from "./templates";
import { Icon, type IconName } from "./icons";
import { formatDuration, formatWhen } from "./timecode";
import { type MessageKey, useT } from "./i18n";
import { useModalKeys } from "./useModalKeys";

const NAV: { id: string; label: MessageKey; icon: IconName }[] = [
  { id: "home", label: "home.nav.home", icon: "home" },
  { id: "projects", label: "home.nav.projects", icon: "projects" },
];
const NAV_2: { id: string; label: MessageKey; icon: IconName }[] = [
  { id: "templates", label: "home.nav.templates", icon: "templates" },
];
const FOOTER: { id: string; label: MessageKey; icon: IconName }[] = [
  { id: "changelog", label: "home.nav.changelog", icon: "news" },
  { id: "feedback", label: "home.nav.feedback", icon: "flag" },
  { id: "settings", label: "home.nav.settings", icon: "settings" },
];
/** Starting points for the prompt: a chip fills it in for the person to finish (nothing starts until they send). */
export const CHIPS: { id: string; label: MessageKey; prompt: MessageKey }[] = [
  { id: "highlight", label: "home.chip.highlight", prompt: "home.chip.highlight.prompt" },
  { id: "travel", label: "home.chip.travel", prompt: "home.chip.travel.prompt" },
  { id: "interview", label: "home.chip.interview", prompt: "home.chip.interview.prompt" },
  { id: "tutorial", label: "home.chip.tutorial", prompt: "home.chip.tutorial.prompt" },
  { id: "productTour", label: "home.chip.productTour", prompt: "home.chip.productTour.prompt" },
  { id: "socialTeaser", label: "home.chip.socialTeaser", prompt: "home.chip.socialTeaser.prompt" },
  { id: "announcement", label: "home.chip.announcement", prompt: "home.chip.announcement.prompt" },
];

/** Projects whose name contains the search words. */
export function matchProjects(
  projects: ProjectSummary_Serialize[],
  query: string,
): ProjectSummary_Serialize[] {
  const q = query.trim().toLowerCase();
  return q ? projects.filter((p) => p.name.toLowerCase().includes(q)) : projects;
}

export function Home({
  projects,
  onOpenFile,
  onBlank,
  onOpenProject,
  onPrompt,
  onTemplate,
  onError,
  onSample,
  help,
  onLibraryChanged,
  onProjectsChanged,
}: {
  projects: ProjectSummary_Serialize[];
  /** The library folder was changed in Settings: the project list is another one now. */
  onLibraryChanged?: () => void;
  /** A project was renamed or moved to the Trash from its card: the project list should be read again. */
  onProjectsChanged?: () => void;
  onOpenFile: () => void;
  onBlank: () => void;
  /** Opens a new copy of the sample project. */
  onSample?: () => void;
  /** What the Help entry reopens (the welcome, the checklist, the sample). */
  help?: HelpActions;
  onOpenProject: (bundle: string) => void;
  /** Starts a new project and hands the description to the assistant. */
  onPrompt?: (text: string) => void;
  onError?: (e: AppError) => void;
  /** Starts a project from a template with what the person filled in. */
  onTemplate?: (t: ProjectTemplate, values: TemplateValues) => void;
}) {
  const t = useT();
  const [chosen, setChosen] = useState<ProjectTemplate | null>(null);
  const [prompt, setPrompt] = useState("");
  const submit = () => {
    const text = prompt.trim();
    if (!text || !onPrompt) return;
    setPrompt("");
    onPrompt(text);
  };
  const [picked, setTab] = useState<"templates" | "projects" | null>(null);
  const tab = picked ?? (projects.length > 0 ? "projects" : "templates");
  const [page, setPage] = useState<
    "home" | "projects" | "settings" | "templates"
  >("home");
  const [dialog, setDialog] = useState<"changelog" | "feedback" | null>(null);
  /** The Settings section to open on (Help → Keyboard shortcuts goes straight to Shortcuts), and how many times
   * Settings was asked for: asking again shows that section even when Settings is already open on another. */
  const [settings, setSettings] = useState<{ section: SettingsSection; asked: number }>({
    section: "library",
    asked: 0,
  });
  const openSettings = (section: SettingsSection) => {
    setSettings((s) => ({ section, asked: s.asked + 1 }));
    setPage("settings");
  };
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const promptRef = useRef<HTMLTextAreaElement>(null);
  // Search Projects (⌘F / Ctrl+F by default, Settings → Shortcuts), from the keyboard or the app menu.
  useActionRequest("searchProjects", () => searchRef.current?.focus());
  useActionRequest("openSettings", () => openSettings("shortcuts"));
  // Help → Keyboard shortcuts in the app menu, and its key (? by default): Settings → Shortcuts, as Help does here.
  useActionRequest("help", () => openSettings("shortcuts"));
  // What's new → "Try it" on background mode.
  useActionRequest("openSettingsGeneral", () => openSettings("general"));
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const action = keyToAction(e)?.type;
      if (action === "searchProjects") {
        e.preventDefault();
        searchRef.current?.focus();
      } else if (action === "help") {
        e.preventDefault();
        requestAction("help");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const search = (q: string) => {
    setQuery(q);
    if (q.trim()) setPage("projects");
  };
  const found = matchProjects(projects, query);
  return (
    <div className="home" data-testid="home">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-mark" />
          OpenVideoEditor
        </div>
        <label className="search sidebar-search">
          <Icon name="search" size={15} />
          <input
            ref={searchRef}
            placeholder={t("home.search")}
            aria-label={t("home.search")}
            data-testid="home-search"
            value={query}
            onChange={(e) => search(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") search("");
            }}
          />
          <kbd>{shortcutOf("searchProjects")}</kbd>
        </label>
        <nav>
          {NAV.map((n) => (
            <button
              key={n.id}
              className={`nav-item${n.id === page ? " active" : ""}`}
              aria-current={n.id === page ? "page" : undefined}
              data-testid={`nav-${n.id}`}
              onClick={() => {
                setQuery("");
                setPage(n.id === "projects" ? "projects" : "home");
              }}
            >
              <Icon name={n.icon} size={16} /> {t(n.label)}
            </button>
          ))}
          <hr />
          {NAV_2.map((n) => (
            <button
              key={n.id}
              className={`nav-item${n.id === page ? " active" : ""}`}
              aria-current={n.id === page ? "page" : undefined}
              data-testid={`nav-${n.id}`}
              onClick={() => setPage("templates")}
            >
              <Icon name={n.icon} size={16} /> {t(n.label)}
            </button>
          ))}
        </nav>
        <div className="sidebar-footer">
          <HelpMenu
            variant="nav"
            actions={help}
            onShortcuts={() => openSettings("shortcuts")}
          />
          {FOOTER.map((n) => (
            <button
              key={n.id}
              className={`nav-item${n.id === page ? " active" : ""}`}
              aria-current={n.id === page ? "page" : undefined}
              data-testid={`nav-${n.id}`}
              onClick={() => {
                if (n.id === "settings") openSettings("library");
                else setDialog(n.id === "changelog" ? "changelog" : "feedback");
              }}
            >
              <Icon name={n.icon} size={16} /> {t(n.label)}
            </button>
          ))}
          <div
            className="profile"
            title={t("home.profile.title")}
          >
            <span className="avatar">L</span> {t("home.profile")}
          </div>
        </div>
      </aside>
      {dialog === "changelog" && <WhatsNew onClose={() => setDialog(null)} />}
      {dialog === "feedback" && (
        <FeedbackDialog
          onClose={() => setDialog(null)}
          onError={onError ?? reportError}
        />
      )}
      {chosen && (
        <TemplateDialog
          template={chosen}
          onClose={() => setChosen(null)}
          onStart={(values) => {
            setChosen(null);
            onTemplate?.(chosen, values);
          }}
        />
      )}
      {page === "templates" ? (
        <main className="home-main projects-page" data-testid="templates-page">
          <header className="projects-head">
            <div>
              <h2>{t("home.nav.templates")}</h2>
              <p className="muted">{t("home.templates.intro")}</p>
            </div>
          </header>
          <TemplateGrid templates={PROJECT_TEMPLATES} onPick={setChosen} />
        </main>
      ) : page === "settings" ? (
        <main className="home-main settings-page">
          <ErrorBoundary region={t("errorCard.region.settings")} className="settings">
            <Settings
              key={settings.asked}
              initialSection={settings.section}
              onError={onError ?? reportError}
              onLibraryChanged={onLibraryChanged}
            />
          </ErrorBoundary>
        </main>
      ) : page === "projects" ? (
        <main className="home-main projects-page" data-testid="projects-page">
          <header className="projects-head">
            <div>
              <h2>
                {query.trim()
                  ? t("home.projects.matching", { query: query.trim() })
                  : t("home.projects.title")}
              </h2>
              <p className="muted">{t("home.projects.intro")}</p>
            </div>
            <button className="btn primary" onClick={onBlank}>
              <Icon name="plus" size={15} /> {t("home.newProject")}
            </button>
          </header>
          {/* Above the grid, where the eye goes first (under the Blank project card it was easy to miss). */}
          {query.trim() && found.length === 0 && (
            <p className="muted search-empty" data-testid="search-empty">
              {t("home.projects.none", { query: query.trim() })}
            </p>
          )}
          <ProjectGrid
            projects={found}
            onOpen={onOpenProject}
            onBlank={onBlank}
            onChanged={onProjectsChanged}
            onError={onError}
          />
        </main>
      ) : (
        <main className="home-main">
          <section className="hero">
            <h1>{t("home.hero.title")}</h1>
            <p className="muted">{t("home.hero.subtitle")}</p>
            <div className="prompt-card">
              <button
                className="drop-target"
                title={t("home.openFile")}
                onClick={onOpenFile}
                data-testid="home-open"
              >
                <Icon name="upload" size={18} />
              </button>
              <textarea
                placeholder={t("home.prompt.placeholder")}
                rows={2}
                ref={promptRef}
                value={prompt}
                data-testid="home-prompt"
                onChange={(e) => setPrompt(e.target.value)}
                onKeyDown={(e) => {
                  // The Enter that ends a word typed with an input method (Japanese, Chinese…) only ends the word.
                  if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                    e.preventDefault();
                    submit();
                  }
                }}
              />
              <div className="prompt-row">
                <span className="grow" />
                {onSample && (
                  <button
                    className="btn"
                    title={t("home.sample.title")}
                    onClick={onSample}
                    data-testid="home-sample"
                  >
                    {t("home.sample")}
                  </button>
                )}
                <button
                  className="btn"
                  onClick={onBlank}
                  data-testid="home-blank"
                >
                  {t("home.blank")}
                </button>
                <button
                  className="send"
                  title={t("home.send.title")}
                  data-testid="home-send"
                  disabled={!prompt.trim() || !onPrompt}
                  onClick={submit}
                >
                  <Icon name="send" size={16} />
                </button>
              </div>
            </div>
            <div className="chips">
              {CHIPS.map((c) => (
                <button
                  key={c.id}
                  className="chip"
                  title={t("home.chip.title")}
                  data-testid={`chip-${c.id}`}
                  onClick={() => {
                    const starter = t(c.prompt);
                    setPrompt(starter);
                    const el = promptRef.current;
                    if (!el) return;
                    el.focus();
                    // The caret goes after the starter words once React has put them in.
                    requestAnimationFrame(() => el.setSelectionRange(starter.length, starter.length));
                  }}
                >
                  {t(c.label)}
                </button>
              ))}
            </div>
            <Essentials onError={onError ?? reportError} home />
          </section>
          <section className="shelf">
            <div className="tabs" role="tablist">
              <button
                role="tab"
                aria-selected={tab === "templates"}
                className={tab === "templates" ? "on" : ""}
                onClick={() => setTab("templates")}
              >
                {t("home.nav.templates")}
              </button>
              <button
                role="tab"
                aria-selected={tab === "projects"}
                className={tab === "projects" ? "on" : ""}
                onClick={() => setTab("projects")}
              >
                {t("home.projects.title")}
              </button>
            </div>
            <h3>
              {tab === "templates" ? t("home.shelf.templates") : t("home.shelf.recent")}
            </h3>
            {tab === "templates" ? (
              <TemplateGrid
                templates={PROJECT_TEMPLATES.slice(0, 4)}
                onPick={setChosen}
              />
            ) : (
              <ProjectGrid
                projects={projects.slice(0, 8)}
                onOpen={onOpenProject}
                onBlank={onBlank}
                onChanged={onProjectsChanged}
                onError={onError}
              />
            )}
          </section>
        </main>
      )}
    </div>
  );
}

function TemplateGrid({
  templates,
  onPick,
}: {
  templates: ProjectTemplate[];
  onPick: (t: ProjectTemplate) => void;
}) {
  const t = useT();
  return (
    <div className="cards template-cards" data-testid="template-grid">
      {templates.map((tpl, i) => (
        <button
          key={tpl.id}
          className={`card card-${i % 4} template-card`}
          onClick={() => onPick(tpl)}
          data-testid={`template-${tpl.id}`}
        >
          <span className="template-meta">
            {t("template.meta", {
              aspect: tpl.aspect,
              length: shownLength(tpl.length),
              ai: tpl.generation ? "yes" : "no",
            })}
          </span>
          <span className="template-frame" style={{ aspectRatio: tpl.aspect.replace(":", " / ") }} aria-hidden="true" />
          <span className="card-label">{shown(tpl.name)}</span>
          <span className="template-desc">{shown(tpl.description)}</span>
          <span className="template-bring">{t("home.templates.bring", { what: shown(tpl.bring) })}</span>
        </button>
      ))}
    </div>
  );
}

function TemplateDialog({
  template: tpl,
  onClose,
  onStart,
}: {
  template: ProjectTemplate;
  onClose: () => void;
  onStart: (values: TemplateValues) => void;
}) {
  const t = useT();
  const box = useModalKeys<HTMLDivElement>(onClose);
  const [values, setValues] = useState<TemplateValues>(() =>
    templateDefaults(tpl),
  );
  const [missing, setMissing] = useState<string[]>([]);
  const set = (id: string, v: string) => {
    setValues((cur) => ({ ...cur, [id]: v }));
    setMissing([]);
  };
  const start = () => {
    const m = missingFields(tpl, values);
    if (m.length) {
      setMissing(m);
      // The first field to fill in takes the focus (on a short window it can be scrolled out of view).
      const first = templateFields(tpl).find((f) => m.includes(f.label));
      if (first) document.getElementById(`tf-${first.id}`)?.focus();
      return;
    }
    onStart(values);
  };
  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={shown(tpl.name)}
      data-testid="template-dialog"
    >
      <div className="modal xp-modal" ref={box}>
        <header>
          <h3>{shown(tpl.name)}</h3>
          <button className="icon-btn" aria-label={t("home.template.close")} onClick={onClose}>
            <Icon name="close" size={16} />
          </button>
        </header>
        <p>{shown(tpl.description)}</p>
        <p className="muted small">
          {shown(tpl.category)} · {tpl.aspect} · {shownLength(tpl.length)}
        </p>
        <p className="small">
          <strong>{t("home.template.bring")}</strong> {shown(tpl.bring)}
        </p>
        {tpl.generation && <p className="small xp-error">{t("home.template.generation")}</p>}
        <div className="template-fields" data-testid="template-fields">
          {templateFields(tpl).map((f, i) => {
            const bad = missing.includes(f.label);
            const common = {
              id: `tf-${f.id}`,
              className: bad ? "invalid" : undefined,
              value: values[f.id] ?? "",
              "aria-invalid": bad || undefined,
              "aria-required": f.required || undefined,
              "data-testid":
                f.id === "details" ? "template-details" : `template-field-${f.id}`,
              autoFocus: i === 0,
            };
            return (
              <label key={f.id} htmlFor={common.id}>
                <span>
                  {shown(f.label)}
                  {f.required ? (
                    <span className="field-error" aria-hidden>
                      {" "}
                      *
                    </span>
                  ) : (
                    <span className="muted small"> {t("home.template.optional")}</span>
                  )}
                </span>
                {f.kind === "select" ? (
                  <select
                    {...common}
                    onChange={(e) => set(f.id, e.target.value)}
                  >
                    {(f.options ?? []).map((o) => (
                      <option key={o} value={o}>
                        {shownOption(f, o)}
                      </option>
                    ))}
                  </select>
                ) : f.kind === "textarea" ? (
                  <textarea
                    {...common}
                    rows={f.id === "details" || f.id === "media" ? 2 : 3}
                    placeholder={f.placeholder && shown(f.placeholder)}
                    onChange={(e) => set(f.id, e.target.value)}
                  />
                ) : (
                  <input
                    {...common}
                    placeholder={f.placeholder && shown(f.placeholder)}
                    onChange={(e) => set(f.id, e.target.value)}
                    onKeyDown={(e) => {
                      // Enter in a one-line field starts, as in the app's other dialogs.
                      if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                        e.preventDefault();
                        start();
                      }
                    }}
                  />
                )}
              </label>
            );
          })}
        </div>
        {missing.length > 0 && (
          <p className="field-error small" role="alert" data-testid="template-missing">
            {t("home.template.missing", { fields: missing.map(shown).join(", ") })}
          </p>
        )}
        <p className="muted small">{t("home.template.note")}</p>
        <div className="xp-actions">
          <button className="btn" onClick={onClose}>
            {t("home.template.cancel")}
          </button>
          <button
            className="btn primary"
            onClick={start}
            data-testid="template-start"
          >
            {t("home.template.start")}
          </button>
        </div>
      </div>
    </div>
  );
}

function ProjectGrid({
  projects,
  onOpen,
  onBlank,
  onChanged,
  onError,
}: {
  projects: ProjectSummary_Serialize[];
  onOpen: (bundle: string) => void;
  onBlank: () => void;
  onChanged?: () => void;
  onError?: (e: AppError) => void;
}) {
  const t = useT();
  return (
    <div className="project-grid" data-testid="project-grid">
      <button
        className="project-card new"
        onClick={onBlank}
        data-testid="project-new"
      >
        <Icon name="plus" size={22} />
        <span>{t("home.blank")}</span>
      </button>
      {projects.map((p) => (
        <div key={p.bundle} className="project-card-wrap">
          <button
            className={`project-card${p.damaged ? " damaged" : ""}`}
            onClick={() => !p.damaged && onOpen(p.bundle)}
            disabled={!!p.damaged}
            // The whole name: the card cuts a long one short. The picture says where the project is kept.
            title={p.name}
            data-testid="project-card"
          >
            <div
              className={`project-thumb aspect-${(p.aspectRatio || "16:9").replace(":", "x")}`}
              title={p.damaged ?? p.bundle}
            >
              {p.thumbnail && <img src={p.thumbnail} alt="" />}
              <span className="badge">
                {p.damaged ? t("home.project.damaged") : formatDuration(p.durationSeconds ?? 0)}
              </span>
            </div>
            <div className="project-meta">
              <strong>{p.name}</strong>
              <span className="muted small">
                {p.damaged
                  ? p.damaged
                  : t("home.project.meta", {
                      count: p.itemCount,
                      aspect: p.aspectRatio,
                      when: formatWhen(p.updatedAt ?? 0),
                    })}
              </span>
            </div>
          </button>
          <ProjectActions project={p} onChanged={onChanged ?? (() => {})} onError={onError} />
        </div>
      ))}
    </div>
  );
}
