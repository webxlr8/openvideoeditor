//! References in a request (D3): images, videos and audio the prompt addresses as `@Image1`, `@Video1`, `@Audio1`
//! (in the order they were added), first / last frames, and the source clip of an action. A tag without its
//! reference, or more references than the model takes, is refused before anything is uploaded or spent.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::catalog::Model;
use crate::providers::{GenError, Result};

/// What a reference is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// The first frame of a video.
    First,
    /// The last frame of a video.
    Last,
    Image,
    Video,
    Audio,
    /// The clip an action changes (video or audio).
    Source,
}

/// One reference: a media item of the project or a file, and optionally a range of it (seconds).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ref {
    pub role: Option<Role>,
    /// Media id in the project.
    pub media: Option<String>,
    /// A file (prepared, or picked by the person).
    pub path: Option<PathBuf>,
    /// `[in, out]` seconds of the media (videos and audio).
    pub range: Option<[f64; 2]>,
    /// The source is audio (an audio action's source); else video.
    pub audio: bool,
}

impl Ref {
    pub fn role(&self) -> Role {
        self.role.unwrap_or(Role::Image)
    }
}

/// The tag words and the kind of reference each addresses.
pub const TAG_KINDS: &[(&str, &str)] = &[("Image", "image"), ("Video", "video"), ("Audio", "audio")];

/// The `(kind, number)` of every tag in a prompt (`@Image2` → `("image", 2)`).
pub fn tags(prompt: &str) -> Vec<(&'static str, usize)> {
    let mut out = Vec::new();
    for (i, _) in prompt.match_indices('@') {
        let after = &prompt[i + 1..];
        for (word, kind) in TAG_KINDS {
            if let Some(rest) = after.strip_prefix(word) {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                if let Ok(n) = digits.parse::<usize>() {
                    out.push((*kind, n));
                }
            }
        }
    }
    out
}

/// How many references of each kind a request has: (images, videos, audios).
pub fn counts(refs: &[Ref]) -> (usize, usize, usize) {
    let n = |r: Role| refs.iter().filter(|x| x.role() == r).count();
    (n(Role::Image), n(Role::Video), n(Role::Audio))
}

/// Checks tags and limits: every tag has its reference, and the model takes this many references of each kind
/// (and frames together with references when it allows that).
pub fn validate(model: &Model, prompt: &str, refs: &[Ref]) -> Result<()> {
    let (images, videos, audios) = counts(refs);
    for (kind, n) in tags(prompt) {
        let have = match kind {
            "image" => images,
            "video" => videos,
            _ => audios,
        };
        if n == 0 || n > have {
            let word = TAG_KINDS.iter().find(|(_, k)| *k == kind).map_or("Image", |(w, _)| w);
            return Err(GenError::new(
                "refs.missing",
                format!(
                    "the prompt mentions @{word}{n} but {have} {kind} reference(s) are attached; nothing was spent"
                ),
            ));
        }
    }
    let caps = &model.caps;
    for (kind, have, max) in
        [("image", images, caps.max_images), ("video", videos, caps.max_videos), ("audio", audios, caps.max_audios)]
    {
        if have > max as usize {
            return Err(GenError::new(
                "refs.tooMany",
                format!("{} takes at most {max} {kind} reference(s); {have} are attached", model.label),
            ));
        }
    }
    let frames = refs.iter().any(|r| matches!(r.role(), Role::First | Role::Last));
    if frames && images + videos + audios > 0 && caps.frames_exclude_refs {
        return Err(GenError::new(
            "refs.conflict",
            format!("{} cannot use first / last frames and references together", model.label),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_in_order() {
        assert_eq!(
            tags("@Image1 walks into @Image2 with @Audio1, mail a@b"),
            [("image", 1), ("image", 2), ("audio", 1)]
        );
        assert!(tags("@image1 lower case is not a tag").is_empty());
    }
}
