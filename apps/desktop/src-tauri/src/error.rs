//! The structured error every bridge command returns.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Machine-readable error category. The UI switches on this; `message` is shown to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotFound,
    Unsupported,
    Corrupt,
    MediaOffline,
    NoMedia,
    InvalidArgument,
    WorkerPanic,
    Gpu,
    Io,
    Internal,
}

/// Error returned by every command: a code plus a plain-language message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        AppError { code, message: plain_os_errors(message.into()) }
    }
}

/// The operating system's text for the failures people meet most (`No space left on device (os error 28)`), in the
/// words the rest of a message uses. Messages are built with `format!("…: {e}")` in many places; this keeps them
/// readable without each place knowing the codes. Other OS errors are left as they are.
fn plain_os_errors(message: String) -> String {
    let Some(start) = message.find(" (os error ") else { return message };
    let rest = &message[start + " (os error ".len()..];
    let Some(end) = rest.find(')') else { return message };
    let Ok(code) = rest[..end].parse::<i32>() else { return message };
    // Windows: ERROR_FILE_NOT_FOUND 2, ERROR_PATH_NOT_FOUND 3, ERROR_ACCESS_DENIED 5, ERROR_HANDLE_DISK_FULL 39,
    // ERROR_DISK_FULL 112. Unix: ENOENT 2, EACCES 13, ENOSPC 28, EROFS 30, EDQUOT (macOS 69, Linux 122).
    let plain = if cfg!(windows) {
        match code {
            2 | 3 => "the file or folder is not there",
            5 => "this account may not change it (no permission)",
            39 | 112 => "the disk is full",
            _ => return message,
        }
    } else {
        match code {
            2 => "the file or folder is not there",
            13 | 1 => "this account may not change it (no permission)",
            28 | 69 | 122 => "the disk is full",
            30 => "the disk is read-only",
            _ => return message,
        }
    };
    // The OS text runs from the start of the sentence it is in (after ": ") up to the code.
    let head = &message[..start];
    let from = head.rfind(": ").map(|i| i + 2).unwrap_or(0);
    format!("{}{plain}{}", &message[..from], &rest[end + 1..])
}

impl From<ove_gpu::GpuError> for AppError {
    fn from(e: ove_gpu::GpuError) -> Self {
        AppError::new(ErrorCode::Gpu, format!("The viewer could not draw: {e}"))
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_errors_people_meet_are_said_in_plain_words() {
        let raw = std::io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 });
        let e = AppError::new(ErrorCode::Io, format!("Could not save the report: {raw}"));
        assert_eq!(e.message, "Could not save the report: the disk is full");
        let missing = std::io::Error::from_raw_os_error(2);
        let e = AppError::new(ErrorCode::Io, format!("Could not open /x/y.mov: {missing}. Relink it."));
        assert_eq!(e.message, "Could not open /x/y.mov: the file or folder is not there. Relink it.");
        // Unknown codes and messages without one are unchanged.
        let odd = std::io::Error::from_raw_os_error(if cfg!(windows) { 1450 } else { 35 });
        let text = format!("Could not read: {odd}");
        assert_eq!(AppError::new(ErrorCode::Io, text.clone()).message, text);
        assert_eq!(AppError::new(ErrorCode::Io, "plain").message, "plain");
    }
}
