//! AI actions on clips (D6). Filled in by group 3.

use serde::{Deserialize, Serialize};

/// An action on a clip, recorded on its job so the result is placed as asked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActionRequest {
    /// The action (`upscale`, `reframe`, …).
    pub kind: String,
    /// The clip it changes.
    pub item_id: String,
    /// Swap the clip's media when done instead of placing a take.
    pub replace: bool,
}
