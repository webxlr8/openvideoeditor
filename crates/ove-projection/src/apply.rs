//! Check and apply (spec: Diagnostics, Three-way merge, Base revision availability): parse → read → merge → one
//! validated batch of document ops. The caller commits the ops (an empty batch means no revision).

use std::collections::BTreeSet;
use std::path::Path;

use serde::Serialize;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};

use ove_core::timemap::Ripple;

use crate::merge::{Conflict, Prefer, Removed, merge_rebased};
use crate::parse::{Diagnostic, Pos, Severity, parse};
use crate::read::{Resolve, read};

/// Why an apply was refused.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    pub code: String,
    pub message: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        for d in &self.diagnostics {
            write!(f, "\n  {d}")?;
        }
        Ok(())
    }
}

/// A base revision lookup failure.
#[derive(Debug, Clone, PartialEq)]
pub struct BaseError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Markers added, changed or removed.
    #[serde(skip_serializing_if = "is_zero")]
    pub markers: usize,
    /// Speakers renamed or recoloured through the header.
    #[serde(skip_serializing_if = "is_zero")]
    pub speakers: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A planned apply.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub base_rev: i64,
    #[serde(skip)]
    pub ops: Vec<Op>,
    pub counts: Counts,
    pub conflicts: Vec<Conflict>,
    pub removed: Vec<Removed>,
    pub warnings: Vec<Diagnostic>,
    /// Items left alone in their link group by this apply (their partners were removed).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub orphaned_links: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// One-line human summary.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.counts.added > 0 {
            parts.push(format!("added {} item{}", self.counts.added, if self.counts.added == 1 { "" } else { "s" }));
        }
        if self.counts.updated > 0 {
            parts.push(format!(
                "updated {} item{}",
                self.counts.updated,
                if self.counts.updated == 1 { "" } else { "s" }
            ));
        }
        if !self.removed.is_empty() {
            let names: Vec<String> = self
                .removed
                .iter()
                .map(|r| if r.name.is_empty() { r.id.clone() } else { format!("{} \"{}\"", r.id, r.name) })
                .collect();
            parts.push(format!(
                "removed {} item{} ({})",
                self.removed.len(),
                if self.removed.len() == 1 { "" } else { "s" },
                names.join(", ")
            ));
        }
        if self.counts.markers > 0 {
            let n = self.counts.markers;
            parts.push(format!("changed {n} marker{}", if n == 1 { "" } else { "s" }));
        }
        if self.counts.speakers > 0 {
            let n = self.counts.speakers;
            parts.push(format!("changed {n} speaker{}", if n == 1 { "" } else { "s" }));
        }
        if parts.is_empty() && !self.ops.is_empty() {
            parts.push("updated tracks or settings".into());
        }
        if parts.is_empty() { "no changes".into() } else { parts.join(", ") }
    }
}

pub struct ApplyInput<'a> {
    pub text: &'a str,
    pub current: &'a Document,
    /// Reconstructs the document at a revision (the projection's base).
    pub base_for: &'a dyn Fn(i64) -> Result<Document, BaseError>,
    pub bundle: Option<&'a Path>,
    pub prefer: Prefer,
    pub now_ms: i64,
}

fn refuse(code: &str, message: impl Into<String>, diagnostics: Vec<Diagnostic>) -> Refusal {
    Refusal { code: code.into(), message: message.into(), diagnostics }
}

fn counts(ops: &[Op]) -> Counts {
    let mut c = Counts::default();
    let mut updated = BTreeSet::new();
    for op in ops {
        match op {
            Op::AddItem { .. } => c.added += 1,
            Op::RemoveItems { ids } => c.removed += ids.len(),
            Op::UpdateItem { id, .. } | Op::UnsetItemFields { id, .. } => {
                updated.insert(id.clone());
            }
            Op::AddMarker { .. } | Op::UpdateMarker { .. } => c.markers += 1,
            Op::RemoveMarkers { ids } => c.markers += ids.len(),
            _ => {}
        }
    }
    c.updated = updated.len();
    c
}

fn at(pos: Option<&Pos>, code: &str, message: String) -> Diagnostic {
    let p = pos.copied().unwrap_or_default();
    Diagnostic { severity: Severity::Error, line: p.line.max(1), column: p.column.max(1), code: code.into(), message }
}

/// Items that were in a link group of two or more in `before` and are alone in their group in `after`.
fn orphaned_links(before: &Document, after: &Document) -> Vec<String> {
    let was = crate::verify::link_groups(before);
    crate::verify::link_groups(after)
        .into_iter()
        .filter(|(link, members)| members.len() == 1 && was.get(link).is_some_and(|w| w.len() > 1))
        .flat_map(|(_, members)| members.into_iter().map(|m| m.id.clone()))
        .collect()
}

/// Checks a projection and plans its apply. `Err` means nothing may change.
pub fn plan(input: &ApplyInput) -> Result<Plan, Refusal> {
    plan_rebased(input, &|_| Vec::new())
}

/// [`plan`] with rebase over ripple edits: `ripples_since(rev)` returns the ripples committed after the
/// projection's base revision, oldest first (see [`crate::merge::merge_rebased`]).
pub fn plan_rebased(input: &ApplyInput, ripples_since: &dyn Fn(i64) -> Vec<Ripple>) -> Result<Plan, Refusal> {
    let parsed = parse(input.text);
    let mut diags = parsed.diagnostics.clone();
    let rev = match &parsed.rev {
        None => {
            return Err(refuse(
                "rev.missing",
                "the projection has no `rev:` line in its header; print the timeline again",
                diags,
            ));
        }
        Some(Err(m)) => return Err(refuse("rev.malformed", format!("{m}; print the timeline again"), diags)),
        Some(Ok(r)) => *r,
    };
    if rev > input.current.project.rev {
        return Err(refuse(
            "rev.newer",
            format!(
                "the projection's rev {rev} is newer than the project's current revision {}; print the timeline again",
                input.current.project.rev
            ),
            diags,
        ));
    }
    let base = (input.base_for)(rev)
        .map_err(|e| refuse(&e.code, format!("{}; print the timeline again", e.message), diags.clone()))?;
    let Some(root) = &parsed.root else {
        return Err(refuse("check.failed", "the projection has errors", diags));
    };
    // The file edits one timeline (add-timelines-nesting-and-multicam D2): merge on that timeline's views.
    let timeline = crate::scope::timeline_of(root);
    if input.current.timeline(&timeline).is_none() {
        return Err(refuse(
            "timeline.missing",
            format!("the project has no timeline {timeline}; list timelines with `ove timeline list`"),
            diags,
        ));
    }
    let views = crate::scope::views(timeline, &base, input.current);
    let (model, read_diags) = read(root, Resolve { base: &views.base, current: &views.current, bundle: input.bundle });
    diags.extend(read_diags);
    crate::scope::check_file(&views.timeline, &model, &mut diags);
    diags.sort_by_key(|d| (d.line, d.column));
    if diags.iter().any(Diagnostic::is_error) {
        return Err(refuse("check.failed", "the projection has errors; nothing was applied", diags));
    }
    let ripples = if rev < input.current.project.rev { ripples_since(rev) } else { Vec::new() };
    let mut merged = merge_rebased(&views.base, &views.current, &model, input.prefer, input.now_ms, &ripples);
    // Per-word styles past the last word are dropped, with a warning, from items whose text or spans the apply
    // changes (design D8).
    let text_of =
        |i: &ove_core::model::Item| ["textContent", "captionText", "textSpans"].map(|k| i.fields.get(k).cloned());
    let edited: BTreeSet<String> = merged
        .target
        .project
        .items
        .values()
        .filter(|i| input.current.item(&i.id).is_none_or(|was| text_of(was) != text_of(i)))
        .map(|i| i.id.clone())
        .collect();
    let dropped = crate::spans::drop_out_of_range(&mut merged.target, &|id| edited.contains(id));
    for d in &dropped {
        let p = merged.positions.get(&d.item_id).copied().unwrap_or_default();
        diags.push(Diagnostic {
            severity: Severity::Warning,
            line: p.line.max(1),
            column: p.column.max(1),
            code: "textSpans.dropped".into(),
            message: d.message(),
        });
    }
    // Lottie animations with features the renderer does not draw (task 5.3).
    for (id, message) in crate::lottie::unsupported(&merged.target) {
        let p = merged.positions.get(&id).copied().unwrap_or_default();
        diags.push(Diagnostic {
            severity: Severity::Warning,
            line: p.line.max(1),
            column: p.column.max(1),
            code: "lottie.unsupported".into(),
            message,
        });
    }
    let mut target = if views.scoped {
        crate::scope::splice(&views, &base, input.current, &model, &mut merged, input.prefer, input.now_ms)
    } else {
        std::mem::replace(&mut merged.target, Document::new("", "", 0))
    };
    // Speaker names and colours from the header (add-speakers-and-caption-tools D3).
    let mut speakers_changed = 0;
    match crate::speakers::parse_header(input.text) {
        Some(Ok(header)) => {
            let o = crate::speakers::apply(&header, &base, input.current, &mut target);
            speakers_changed = o.changed;
            for message in o.warnings {
                diags.push(Diagnostic {
                    severity: Severity::Warning,
                    line: 1,
                    column: 1,
                    code: "speakers.ignored".into(),
                    message,
                });
            }
        }
        Some(Err(message)) => diags.push(Diagnostic {
            severity: Severity::Warning,
            line: 1,
            column: 1,
            code: "speakers.unreadable".into(),
            message,
        }),
        None => {}
    }
    let ops = ove_core::diff::diff_documents(input.current, &target);
    if !ops.is_empty()
        && let Err(e) = apply_batch(input.current, &ops)
    {
        let mut errs = Vec::new();
        for issue in &e.all {
            let id = issue
                .path
                .split('.')
                .next()
                .unwrap_or("")
                .trim_start_matches("items[")
                .trim_start_matches("tracks[")
                .trim_start_matches("markers[")
                .trim_start_matches("timelines[")
                .trim_end_matches(']');
            errs.push(at(merged.positions.get(id), issue.code, issue.message.clone()));
        }
        errs.sort_by_key(|d| (d.line, d.column));
        return Err(refuse("check.failed", "the result would be invalid; nothing was applied", errs));
    }
    let warnings: Vec<Diagnostic> = diags.into_iter().filter(|d| !d.is_error()).collect();
    let orphaned_links = orphaned_links(input.current, &target);
    let mut counts = counts(&ops);
    counts.speakers = speakers_changed;
    Ok(Plan {
        orphaned_links,
        base_rev: rev,
        counts,
        ops,
        conflicts: merged.conflicts,
        removed: merged.removed,
        warnings,
    })
}
