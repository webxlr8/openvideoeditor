//! Finish notifications (add-workspace-modes-and-background-access D5): an OS notification when an export or a
//! generation finishes or fails, unless the person turned notifications off in Settings → General. They are local
//! (the OS notification centre); nothing leaves the computer.
//!
//! - Exports run in `ove` worker processes, so a watcher thread reads the shared export queue and notifies once per
//!   job that finishes while the app runs (window open or not).
//! - Generations notify from their worker thread ([`generation_finished`]).
//! - The first time the window closes in background mode, one notice says the app still runs ([`still_running`]);
//!   it is sent even with notifications off, because it is how the person learns where the app went.
//!
//! Windows shows toasts through the WinRT toast API; clicking an export's toast opens its folder. macOS posts them
//! through the UserNotifications framework, asking the person's permission once (macOS shows its own prompt); clicking
//! one brings the app forward. A build that is not an app bundle (`cargo run`, tests) only logs them: the notification
//! centre refuses a program without a bundle.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::worker::relock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    ExportDone,
    ExportFailed,
    GenerationDone,
    GenerationFailed,
    StillRunning,
}

/// One notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub title: String,
    pub body: String,
    /// Opened when the notification is clicked (an export's folder).
    pub folder: Option<PathBuf>,
}

/// Native strings by key with arguments (`Strings::tr`).
pub type Text<'a> = dyn Fn(&str, &[(&str, &str)]) -> String + 'a;

/// Where notifications go: the OS, or a recorder in tests.
pub trait Sink: Send + Sync {
    fn show(&self, n: &Notice);
}

/// The app's notifier: decides whether a notice is sent and hands it to the sink.
pub struct Notifier {
    sink: Box<dyn Sink>,
}

impl Notifier {
    pub fn new(sink: Box<dyn Sink>) -> Self {
        Notifier { sink }
    }

    /// The OS notifier of this platform.
    pub fn os(identifier: &str) -> Self {
        Notifier::new(Box::new(OsSink { app_id: app_user_model_id(identifier) }))
    }

    /// Sends `n` when notifications are on (the "still running" notice is always sent). True when it was sent.
    pub fn deliver(&self, enabled: bool, n: &Notice) -> bool {
        if !enabled && n.kind != NoticeKind::StillRunning {
            tracing::debug!(kind = ?n.kind, "notifications are off; not shown");
            return false;
        }
        self.sink.show(n);
        true
    }
}

/// Sends `n` through the app's notifier, following the Notifications preference.
pub fn notify(app: &AppHandle, n: Notice) -> bool {
    let enabled = app.try_state::<crate::preferences::PreferencesStore>().is_none_or(|p| p.get().notifications);
    app.try_state::<Notifier>().is_some_and(|notifier| notifier.deliver(enabled, &n))
}

fn tr(app: &AppHandle, key: &str, args: &[(&str, &str)]) -> String {
    match app.try_state::<crate::i18n::NativeLanguage>() {
        Some(lang) => lang.strings().tr(key, args),
        None => key.to_string(),
    }
}

/// A generation finished (`error` None) or failed.
pub fn generation_finished(app: &AppHandle, kind: &str, prompt: &str, error: Option<&str>) {
    notify(app, generation_notice(kind, prompt, error, &|k, a| tr(app, k, a)));
}

/// The notice for a generation that finished (`error` None) or failed.
pub fn generation_notice(kind: &str, prompt: &str, error: Option<&str>, text: &Text) -> Notice {
    let what: String = prompt.chars().take(60).collect();
    match error {
        None => Notice {
            kind: NoticeKind::GenerationDone,
            title: text("notify.generation.done", &[("kind", kind)]),
            body: what,
            folder: None,
        },
        Some(e) => Notice {
            kind: NoticeKind::GenerationFailed,
            title: text("notify.generation.failed", &[("kind", kind)]),
            body: format!("{what}: {e}"),
            folder: None,
        },
    }
}

/// The one-time notice that the app keeps running after its window closed.
pub fn still_running(app: &AppHandle) {
    notify(
        app,
        Notice {
            kind: NoticeKind::StillRunning,
            title: tr(app, "notify.stillRunning.title", &[]),
            body: tr(app, "notify.stillRunning.body", &[]),
            folder: None,
        },
    );
}

/// Notices for export jobs that finished since the last look. `seen` holds the ids already notified (or already
/// finished when the watcher started).
pub fn export_notices(jobs: &[ove_render::queue::ExportJob], seen: &mut HashSet<String>, text: &Text) -> Vec<Notice> {
    use ove_render::queue::JobStatus;
    let mut out = Vec::new();
    for j in jobs {
        if !j.status.finished() || !seen.insert(j.id.clone()) {
            continue;
        }
        let file = j.out.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        match j.status {
            JobStatus::Done => out.push(Notice {
                kind: NoticeKind::ExportDone,
                title: text("notify.export.done", &[]),
                body: file,
                folder: j.out.parent().map(PathBuf::from),
            }),
            JobStatus::Failed => out.push(Notice {
                kind: NoticeKind::ExportFailed,
                title: text("notify.export.failed", &[]),
                body: match &j.error {
                    Some(e) => format!("{file}: {e}"),
                    None => file,
                },
                folder: None,
            }),
            // A cancel is the person's own action: nothing to tell.
            _ => {}
        }
    }
    out
}

/// How often the export watcher reads the queue.
const EXPORT_POLL: std::time::Duration = std::time::Duration::from_secs(2);

/// Starts the export watcher: jobs already finished now are not notified.
pub fn watch_exports(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("export-notices".into()).spawn(move || {
        let Ok(queue) = ove_tools::tools::export_queue::queue() else { return };
        let mut seen: HashSet<String> =
            queue.list().into_iter().filter(|j| j.status.finished()).map(|j| j.id).collect();
        loop {
            std::thread::sleep(EXPORT_POLL);
            let text = |k: &str, a: &[(&str, &str)]| tr(&app, k, a);
            for n in export_notices(&queue.list(), &mut seen, &text) {
                notify(&app, n);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "export notifications are off for this run");
    }
}

/// The identity Windows shows a toast under: the installed app's (its Start-menu shortcut carries it), or the
/// PowerShell one for a development build, which has no shortcut of its own.
fn app_user_model_id(identifier: &str) -> String {
    if cfg!(debug_assertions) {
        r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe".to_string()
    } else {
        identifier.to_string()
    }
}

struct OsSink {
    #[cfg_attr(not(windows), allow(dead_code))]
    app_id: String,
}

impl Sink for OsSink {
    fn show(&self, n: &Notice) {
        #[cfg(windows)]
        if let Err(e) = toast::show(&self.app_id, n) {
            tracing::warn!(error = %e, "the notification could not be shown");
        }
        #[cfg(target_os = "macos")]
        if !mac::show(n) {
            tracing::info!(title = %n.title, body = %n.body, "notification (not an app bundle: logged only)");
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        tracing::info!(title = %n.title, body = %n.body, "notification (shown by the OS on Windows and macOS only)");
    }
}

/// A sink that keeps what it was given (tests, and the diagnostics of a test build).
#[derive(Default)]
pub struct Recorder {
    pub shown: Mutex<Vec<Notice>>,
}

impl Sink for std::sync::Arc<Recorder> {
    fn show(&self, n: &Notice) {
        relock(&self.shown).push(n.clone());
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter,
    };

    /// The notification centre exists only for an app bundle (it throws for a bare program).
    fn bundled() -> bool {
        let main = NSBundle::mainBundle();
        main.bundleIdentifier().is_some() && main.bundlePath().to_string().ends_with(".app")
    }

    /// Posts `n`; `false` when this is not an app bundle. Permission is asked for once, before the first notice.
    pub fn show(n: &super::Notice) -> bool {
        if !bundled() {
            return false;
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        static ASKED: std::sync::Once = std::sync::Once::new();
        ASKED.call_once(|| {
            let answered = block2::RcBlock::new(|granted: objc2::runtime::Bool, error: *mut NSError| {
                // SAFETY: the framework passes a valid error or null for the call's duration.
                let error = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
                tracing::info!(granted = granted.as_bool(), error, "notification permission");
            });
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &answered,
            );
        });
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&n.title));
        content.setBody(&NSString::from_str(&n.body));
        let id = format!("ove-{}", ove_core::Clock::now_ms(&ove_core::SystemClock));
        let request =
            UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
        let done = block2::RcBlock::new(|error: *mut NSError| {
            // SAFETY: as above.
            if let Some(e) = unsafe { error.as_ref() } {
                tracing::warn!(error = %e.localizedDescription(), "the notification could not be shown");
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
        true
    }
}

#[cfg(windows)]
mod toast {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::core::HSTRING;

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }

    pub fn show(app_id: &str, n: &super::Notice) -> windows::core::Result<()> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(format!(
            "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
            escape(&n.title),
            escape(&n.body)
        )))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        if let Some(dir) = n.folder.clone() {
            toast.Activated(&TypedEventHandler::new(move |_, _| {
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                Ok(())
            }))?;
        }
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?.Show(&toast)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ove_render::queue::{ExportJob, JobStatus};

    use super::*;

    fn job(id: &str, status: JobStatus, out: &str, error: Option<&str>) -> ExportJob {
        let mut j: ExportJob = serde_json::from_value(serde_json::json!({
            "id": id, "project": "/p.ove", "projectName": "P", "rev": 1, "settings": {}, "out": out,
            "status": "queued", "progress": 0.0, "frame": 0, "totalFrames": 0, "warnings": [],
            "requestedBy": "person", "createdAt": 0, "updatedAt": 0, "attempt": 0
        }))
        .expect("a job");
        j.status = status;
        j.error = error.map(str::to_string);
        j
    }

    fn text(k: &str, _: &[(&str, &str)]) -> String {
        k.to_string()
    }

    #[test]
    fn exports_notify_once_when_done_or_failed_and_not_when_cancelled() {
        let mut seen = HashSet::from(["old".to_string()]);
        let jobs = vec![
            job("old", JobStatus::Done, "/out/old.mp4", None),
            job("a", JobStatus::Running, "/out/a.mp4", None),
            job("b", JobStatus::Done, "/out/b.mp4", None),
            job("c", JobStatus::Failed, "/out/c.mov", Some("the disk is full")),
            job("d", JobStatus::Cancelled, "/out/d.mp4", None),
        ];
        let n = export_notices(&jobs, &mut seen, &text);
        assert_eq!(n.len(), 2, "{n:?}");
        assert_eq!((n[0].kind, n[0].body.as_str()), (NoticeKind::ExportDone, "b.mp4"));
        assert_eq!(n[0].folder.as_deref(), Some(std::path::Path::new("/out")), "clicking opens the folder");
        assert_eq!((n[1].kind, n[1].body.as_str()), (NoticeKind::ExportFailed, "c.mov: the disk is full"));
        // The next look notifies nothing new.
        assert!(export_notices(&jobs, &mut seen, &text).is_empty());
    }

    #[test]
    fn generations_notify_success_and_failure() {
        let ok = generation_notice("image", "a red fox", None, &text);
        assert_eq!((ok.kind, ok.body.as_str()), (NoticeKind::GenerationDone, "a red fox"));
        let bad = generation_notice("video", "a red fox", Some("the provider refused"), &text);
        assert_eq!((bad.kind, bad.body.as_str()), (NoticeKind::GenerationFailed, "a red fox: the provider refused"));
        // With notifications off, neither reaches the OS.
        let rec = Arc::new(Recorder::default());
        let notifier = Notifier::new(Box::new(rec.clone()));
        assert!(!notifier.deliver(false, &ok) && !notifier.deliver(false, &bad));
        assert!(relock(&rec.shown).is_empty());
    }

    #[test]
    fn notices_follow_the_switch_except_still_running() {
        let rec = Arc::new(Recorder::default());
        let notifier = Notifier::new(Box::new(rec.clone()));
        let n = |kind| Notice { kind, title: "t".into(), body: "b".into(), folder: None };
        for kind in
            [NoticeKind::ExportDone, NoticeKind::ExportFailed, NoticeKind::GenerationDone, NoticeKind::GenerationFailed]
        {
            assert!(notifier.deliver(true, &n(kind)), "{kind:?} on");
            assert!(!notifier.deliver(false, &n(kind)), "{kind:?} off");
        }
        assert!(notifier.deliver(false, &n(NoticeKind::StillRunning)));
        let kinds: Vec<_> = relock(&rec.shown).iter().map(|n| n.kind).collect();
        assert_eq!(
            kinds,
            [
                NoticeKind::ExportDone,
                NoticeKind::ExportFailed,
                NoticeKind::GenerationDone,
                NoticeKind::GenerationFailed,
                NoticeKind::StillRunning
            ]
        );
    }
}
