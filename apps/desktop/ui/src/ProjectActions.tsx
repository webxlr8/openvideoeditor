// Home → Projects: a project card's menu renames the project or moves it to the Trash without opening it. Moving it
// to the Trash asks first and names the project. The list is read again after either, also when it failed (the
// project may have changed or gone elsewhere).

import { useState } from "react";
import type { AppError, ProjectSummary_Serialize } from "./bindings";
import { type Result, commands } from "./bridge";
import { useT } from "./i18n";
import { Dropdown } from "./Menu";
import { runCommand } from "./notify";
import { useModalKeys } from "./useModalKeys";

/** Windows calls it the Recycle Bin; elsewhere it is the Trash. */
function trashWords() {
  const windows = typeof navigator !== "undefined" && /^win/i.test(navigator.platform);
  return windows
    ? ({ action: "home.project.recycle", confirm: "home.project.recycleConfirm" } as const)
    : ({ action: "home.project.trash", confirm: "home.project.trashConfirm" } as const);
}

export function ProjectActions({
  project,
  onChanged,
  onError,
}: {
  project: ProjectSummary_Serialize;
  /** The project list should be read again. */
  onChanged: () => void;
  onError?: (e: AppError) => void;
}) {
  const t = useT();
  const [asking, setAsking] = useState<"rename" | "trash" | null>(null);
  const run = (p: Promise<Result<null>>) => {
    setAsking(null);
    runCommand(p.finally(onChanged), undefined, onError);
  };
  return (
    <>
      <Dropdown
        testId="project-actions"
        label={null}
        title={t("home.project.actions", { name: project.name })}
        items={[
          ...(project.damaged
            ? []
            : [{ id: "rename", label: t("home.project.rename"), onSelect: () => setAsking("rename") }]),
          { id: "trash", label: t(trashWords().action), danger: true, onSelect: () => setAsking("trash") },
        ]}
      />
      {asking === "rename" && (
        <RenameProjectDialog
          name={project.name}
          onCancel={() => setAsking(null)}
          onRename={(name) => run(commands.renameLibraryProject(project.bundle, name))}
        />
      )}
      {asking === "trash" && (
        <TrashProjectConfirm
          name={project.name}
          onCancel={() => setAsking(null)}
          onTrash={() => run(commands.trashProject(project.bundle))}
        />
      )}
    </>
  );
}

function RenameProjectDialog({
  name,
  onRename,
  onCancel,
}: {
  name: string;
  onRename: (name: string) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const box = useModalKeys<HTMLFormElement>(onCancel);
  const [value, setValue] = useState(name);
  const next = value.trim();
  return (
    <div className="modal-backdrop" onMouseDown={onCancel} data-testid="project-rename">
      <form
        className="modal xp-modal project-dialog"
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={t("home.project.renameTitle")}
        onMouseDown={(e) => e.stopPropagation()}
        onSubmit={(e) => {
          e.preventDefault();
          if (next && next !== name) onRename(next);
          else onCancel();
        }}
      >
        <h3>{t("home.project.renameTitle")}</h3>
        <label className="xp-field">
          <span>{t("home.project.nameLabel")}</span>
          <input
            value={value}
            autoFocus
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => setValue(e.target.value)}
            data-testid="project-rename-input"
          />
        </label>
        <div className="xp-actions">
          <button type="button" className="btn" onClick={onCancel}>
            {t("home.project.cancel")}
          </button>
          <button type="submit" className="btn primary" disabled={!next} data-testid="project-rename-ok">
            {t("home.project.renameConfirm")}
          </button>
        </div>
      </form>
    </div>
  );
}

function TrashProjectConfirm({
  name,
  onTrash,
  onCancel,
}: {
  name: string;
  onTrash: () => void;
  onCancel: () => void;
}) {
  const t = useT();
  const box = useModalKeys<HTMLDivElement>(onCancel);
  const words = trashWords();
  return (
    <div className="modal-backdrop" onMouseDown={onCancel} data-testid="project-trash">
      <div
        className="modal xp-modal project-dialog"
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={t(words.action)}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <p>{t(words.confirm, { name })}</p>
        <div className="xp-actions">
          <button className="btn" onClick={onCancel} data-testid="project-trash-cancel">
            {t("home.project.cancel")}
          </button>
          <button className="btn primary warn" onClick={onTrash} data-testid="project-trash-yes">
            {t(words.action)}
          </button>
        </div>
      </div>
    </div>
  );
}
