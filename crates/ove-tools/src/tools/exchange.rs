//! Leaving the editor: `export_video`, `export_timeline_file`, `import_timeline_file`.

use std::path::PathBuf;

use serde_json::json;

use crate::ctx::{ToolCtx, edit, read, via};
use crate::fail::{Fail, now_ms};
use crate::receipt::Receipt;
use crate::spec::Args;

fn interchange_format(file: &std::path::Path, format: Option<&str>) -> Result<ove_interchange::Format, Fail> {
    match format {
        Some(f) => ove_interchange::Format::parse(f),
        None => ove_interchange::Format::from_path(file),
    }
    .map_err(|e| Fail::new("format.unknown", e.to_string()))
}

/// An import's FCPXML target (overriding the one the file names) and expected version; other formats refuse them.
fn import_target(
    f: ove_interchange::Format,
    a: &Args,
) -> Result<(Option<ove_interchange::Target>, Option<String>), Fail> {
    let bad = |e: ove_interchange::Error| Fail::new("format.unsupported", e.to_string());
    let (target, version) = (a.str("target"), a.str("version"));
    if f != ove_interchange::Format::Fcpxml && (target.is_some() || version.is_some()) {
        return Err(Fail::new(
            "format.unsupported",
            format!("a target and version apply to FCPXML only, not to {}", f.label()),
        ));
    }
    let target = target.map(ove_interchange::Target::parse).transpose().map_err(bad)?;
    let version = version.map(ove_interchange::Version::parse).transpose().map_err(bad)?.map(|v| v.label());
    Ok((target, version))
}

pub fn export_timeline_file(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let file = PathBuf::from(a.req_str("file")?);
    let f = interchange_format(&file, a.str("format"))?;
    let fps = a.f64("fps").unwrap_or(30.0);
    let opts = ove_interchange::ExportOptions::new(f, ove_interchange::Rate::from_fps(fps))
        .with_target(a.str("target"), a.str("version"))
        .map_err(|e| Fail::new("format.unsupported", e.to_string()))?;
    let bundle = ctx.bundle(a.project())?;
    let out = read(ctx, &bundle, |p| Ok(ove_interchange::export_with(p.doc(), Some(p.bundle()), &opts)))?;
    std::fs::write(&file, &out.text)
        .map_err(|e| Fail::new("file.unwritable", format!("could not write {}: {e}", file.display())))?;
    let mut text = match f {
        ove_interchange::Format::Fcpxml => format!(
            "wrote {} (FCPXML {} for {})",
            file.display(),
            opts.fcpxml.version.label(),
            opts.fcpxml.target.label()
        ),
        _ => format!("wrote {} ({})", file.display(), f.label()),
    };
    for line in out.report.lines() {
        text.push_str(&format!("\n  {line}"));
    }
    Ok(Receipt::new(
        if f == ove_interchange::Format::Fcpxml {
            json!({"path": file, "format": f.extension(), "target": opts.fcpxml.target.id(), "version": opts.fcpxml.version.label(), "bytes": out.text.len(), "report": out.report.to_json()})
        } else {
            json!({"path": file, "format": f.extension(), "bytes": out.text.len(), "report": out.report.to_json()})
        },
        text,
    ))
}

pub fn import_timeline_file(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let file = PathBuf::from(a.req_str("file")?);
    let f = interchange_format(&file, a.str("format"))?;
    let fps = a.f64("fps").unwrap_or(30.0);
    let text = std::fs::read_to_string(&file)
        .map_err(|e| Fail::new("file.unreadable", format!("could not read {}: {e}", file.display())))?;
    let (target, version) = import_target(f, a)?;
    if let Some(want) = &version {
        let got = ove_interchange::fcpxml::version_of(&text).unwrap_or_default();
        if &got != want {
            return Err(Fail::new("import.version", format!("{} is FCPXML {got}, not {want}", file.display())));
        }
    }
    let tl = ove_interchange::read_with(&text, f, ove_interchange::Rate::from_fps(fps), target)
        .map_err(|e| Fail::new("import.invalid", format!("{}: {e}", file.display())))?;
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let (ops, summary) = ove_interchange::to_ops(w.doc(), &tl, now_ms());
        if ops.is_empty() {
            return Err(Fail::new("import.empty", format!("{} has no clips", file.display())));
        }
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let rev = w.apply(ops, format!("import {name} ({} clips)", summary.clips))?;
        let v = json!({"rev": rev, "tracks": summary.tracks, "clips": summary.clips, "mediaAdded": summary.media_added, "missing": summary.missing, "notRestored": summary.not_restored});
        let text = format!(
            "rev {rev}: imported {} clips on {} tracks ({} new media{}){}{}",
            summary.clips,
            summary.tracks,
            summary.media_added,
            if summary.missing.is_empty() {
                String::new()
            } else {
                format!("; missing: {}", summary.missing.join(", "))
            },
            summary.not_restored.iter().map(|n| format!("\n  not restored: {n}")).collect::<String>(),
            via(w)
        );
        Ok(Receipt::new(v, text))
    })
}
