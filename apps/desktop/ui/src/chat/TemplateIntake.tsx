// A template picked from the chat's `/` menu asks for its details first (the same fields as on Home); its request,
// with the details filled in, then goes into the chat input.

import { useState } from "react";
import { useT } from "../i18n";
import { Icon } from "../icons";
import {
  type ProjectTemplate,
  type TemplateValues,
  missingFields,
  shown,
  shownOption,
  templateDefaults,
  templateFields,
  templateMessage,
} from "../templates";
import { useModalKeys } from "../useModalKeys";

export function TemplateIntake({
  template: tpl,
  onClose,
  onDone,
}: {
  template: ProjectTemplate;
  onClose: () => void;
  /** The request to place in the input (English: the assistant reads it). */
  onDone: (request: string) => void;
}) {
  const t = useT();
  const box = useModalKeys<HTMLDivElement>(onClose);
  const [values, setValues] = useState<TemplateValues>(() => templateDefaults(tpl));
  const [missing, setMissing] = useState<string[]>([]);
  const done = () => {
    const m = missingFields(tpl, values);
    if (m.length) return setMissing(m);
    onDone(templateMessage(tpl, values));
  };
  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={shown(tpl.name)}
      data-testid="template-intake"
    >
      <div className="modal xp-modal" ref={box}>
        <header>
          <h3>{shown(tpl.name)}</h3>
          <button className="icon-btn" aria-label={t("template.close")} onClick={onClose}>
            <Icon name="close" size={16} />
          </button>
        </header>
        <p className="muted small">{shown(tpl.description)}</p>
        <div className="template-fields">
          {templateFields(tpl).map((f, i) => {
            const bad = missing.includes(f.label);
            const common = {
              id: `ti-${f.id}`,
              value: values[f.id] ?? "",
              "aria-invalid": bad || undefined,
              "data-testid": `intake-${f.id}`,
              autoFocus: i === 0,
              onChange: (e: { target: { value: string } }) => {
                setValues((cur) => ({ ...cur, [f.id]: e.target.value }));
                setMissing([]);
              },
            };
            return (
              <label key={f.id} htmlFor={common.id}>
                <span>
                  {shown(f.label)}
                  {!f.required && <span className="muted small"> {t("template.optional")}</span>}
                </span>
                {f.kind === "select" ? (
                  <select {...common}>
                    {(f.options ?? []).map((o) => (
                      <option key={o} value={o}>
                        {shownOption(f, o)}
                      </option>
                    ))}
                  </select>
                ) : f.kind === "textarea" ? (
                  <textarea {...common} rows={2} placeholder={f.placeholder && shown(f.placeholder)} />
                ) : (
                  <input {...common} placeholder={f.placeholder && shown(f.placeholder)} />
                )}
              </label>
            );
          })}
        </div>
        {missing.length > 0 && (
          <p className="field-error small" role="alert" data-testid="intake-missing">
            {t("template.missing", { fields: missing.map(shown).join(", ") })}
          </p>
        )}
        <div className="xp-actions">
          <button className="btn" onClick={onClose}>
            {t("template.cancel")}
          </button>
          <button className="btn primary" onClick={done} data-testid="intake-done">
            {t("template.toChat")}
          </button>
        </div>
      </div>
    </div>
  );
}
