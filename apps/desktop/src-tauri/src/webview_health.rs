//! The page's WebView2 processes in the log. When the renderer, the browser or another WebView2 process ends, the log
//! says which, why, its exit code and how much memory the computer had left, so a page that died during a session (or
//! an end-to-end run) can be explained afterwards.

/// Logs every process failure of `window`'s WebView2. A renderer or browser that ends, or a renderer that stops
/// answering, is an ERROR (the page is gone or frozen); WebView2 restarts its other processes, so those are WARN.
#[cfg(windows)]
pub fn watch(window: &tauri::WebviewWindow) {
    use webview2_com::ProcessFailedEventHandler;

    let scheduled = window.with_webview(|wv| {
        let run = || -> windows::core::Result<()> {
            // SAFETY: with_webview runs on the main thread with the live controller; the handler borrows nothing.
            unsafe {
                let core = wv.controller().CoreWebView2()?;
                let handler = ProcessFailedEventHandler::create(Box::new(|_, args| {
                    // WebView2 calls the handler on the main thread with live event arguments.
                    if let Some(args) = args {
                        report(&args);
                    }
                    Ok(())
                }));
                let mut token = 0i64;
                core.add_ProcessFailed(&handler, &mut token)
            }
        };
        if let Err(e) = run() {
            tracing::warn!(error = %e, "cannot watch the page's WebView2 processes");
        }
    });
    if let Err(e) = scheduled {
        tracing::warn!(error = %e, "cannot watch the page's WebView2 processes");
    }
}

#[cfg(not(windows))]
pub fn watch(_window: &tauri::WebviewWindow) {}

/// # Safety
/// `args` are the live arguments of a ProcessFailed event, on the thread WebView2 called the handler on.
#[cfg(windows)]
unsafe fn report(args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ProcessFailedEventArgs) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_REASON, ICoreWebView2ProcessFailedEventArgs2,
    };
    use windows::core::{Interface, PWSTR};

    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(-1);
    let mut reason = COREWEBVIEW2_PROCESS_FAILED_REASON(-1);
    let mut exit_code = 0i32;
    let mut description = String::new();
    // SAFETY: the out pointers are live locals; the description string is WebView2's to hand over and ours to free.
    unsafe {
        let _ = args.ProcessFailedKind(&mut kind);
        if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
            let _ = more.Reason(&mut reason);
            let _ = more.ExitCode(&mut exit_code);
            let mut text = PWSTR::null();
            if more.ProcessDescription(&mut text).is_ok() && !text.is_null() {
                description = text.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(text.0.cast()));
            }
        }
    }
    let (kind_name, page_lost) = kind_name(kind.0);
    let reason_name = reason_name(reason.0);
    let (available_mb, load_percent) = memory();
    if page_lost {
        tracing::error!(
            kind = kind_name,
            reason = reason_name,
            exit_code,
            process = %description,
            available_mb,
            memory_load_percent = load_percent,
            "the page's WebView2 process failed"
        );
    } else {
        tracing::warn!(
            kind = kind_name,
            reason = reason_name,
            exit_code,
            process = %description,
            available_mb,
            memory_load_percent = load_percent,
            "a WebView2 process failed; WebView2 restarts it"
        );
    }
}

/// The failure kind's name and whether the page is lost with it (COREWEBVIEW2_PROCESS_FAILED_KIND).
#[cfg(any(windows, test))]
fn kind_name(kind: i32) -> (&'static str, bool) {
    match kind {
        0 => ("browser process exited", true),
        1 => ("render process exited", true),
        2 => ("render process unresponsive", true),
        3 => ("frame render process exited", false),
        4 => ("utility process exited", false),
        5 => ("sandbox helper process exited", false),
        6 => ("GPU process exited", false),
        7 => ("PPAPI plugin process exited", false),
        8 => ("PPAPI broker process exited", false),
        9 => ("unknown process exited", false),
        _ => ("unknown failure", false),
    }
}

/// The failure reason's name (COREWEBVIEW2_PROCESS_FAILED_REASON).
#[cfg(any(windows, test))]
fn reason_name(reason: i32) -> &'static str {
    match reason {
        0 => "unexpected",
        1 => "unresponsive",
        2 => "terminated",
        3 => "crashed",
        4 => "launch failed",
        5 => "out of memory",
        6 => "profile deleted",
        _ => "not given",
    }
}

/// Physical memory still available (MB) and the memory load (percent), or zeros when Windows does not say.
#[cfg(windows)]
fn memory() -> (u64, u32) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `status` is a live MEMORYSTATUSEX with its length set, as the call requires.
    match unsafe { GlobalMemoryStatusEx(&mut status) } {
        Ok(()) => (status.ullAvailPhys / (1024 * 1024), status.dwMemoryLoad),
        Err(_) => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_reasons_have_names() {
        // The values of WebView2's COREWEBVIEW2_PROCESS_FAILED_KIND and _REASON enumerations.
        assert_eq!(kind_name(1), ("render process exited", true));
        assert_eq!(kind_name(6), ("GPU process exited", false));
        assert_eq!(reason_name(5), "out of memory");
        assert_eq!(reason_name(42), "not given");
    }
}
