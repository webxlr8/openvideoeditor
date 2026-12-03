//! What a tool call returns: JSON for programs, a line of text for people, and PNG images for agents that can see.

use serde_json::Value;

/// One PNG image.
#[derive(Debug, Clone, PartialEq)]
pub struct Png {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The result of a successful tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct Receipt {
    /// The structured result (MCP `structuredContent`, `--json` output).
    pub json: Value,
    /// The human-readable result (command-line output).
    pub text: String,
    /// Images, in order (frames, sheets, waveforms).
    pub images: Vec<Png>,
}

impl Receipt {
    pub fn new(json: Value, text: impl Into<String>) -> Receipt {
        Receipt { json, text: text.into(), images: Vec::new() }
    }

    pub fn with_images(mut self, images: Vec<Png>) -> Receipt {
        self.images = images;
        self
    }

    /// The receipt with every picture shrunk (aspect kept) so its long side is at most `max` pixels.
    pub fn fit_images(mut self, max: u32) -> Receipt {
        self.images = self.images.into_iter().map(|p| p.fit(max)).collect();
        self
    }
}

/// The long side of a picture an assistant sees through the app's chat or its built-in assistant, at most
/// (add-local-agents-and-onboarding 3.3a).
pub const SEEN_MAX_SIDE: u32 = 1280;

impl Png {
    /// This picture shrunk (aspect kept, area averaged) so its long side is at most `max` pixels. A picture that
    /// fits, or that cannot be read, is returned as it is; so is every picture in a build without `media`, which
    /// makes no pictures of media.
    pub fn fit(self, max: u32) -> Png {
        let max = max.max(1);
        if self.width.max(self.height) <= max {
            return self;
        }
        #[cfg(feature = "media")]
        {
            let scale = max as f64 / self.width.max(self.height) as f64;
            let (w, h) = (
                ((self.width as f64 * scale).round() as u32).clamp(1, max),
                ((self.height as f64 * scale).round() as u32).clamp(1, max),
            );
            let shrunk = ove_analyze::image::Image::from_png(&self.bytes).and_then(|i| i.resize(w, h).png());
            match shrunk {
                Ok(bytes) => Png { bytes, width: w, height: h },
                Err(e) => {
                    tracing::warn!(error = %e, "a picture could not be shrunk; sent as it is");
                    self
                }
            }
        }
        #[cfg(not(feature = "media"))]
        self
    }
}

/// Base64 (standard alphabet, padded) for image blocks.
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[cfg(feature = "media")]
    #[test]
    fn pictures_fit_the_long_side() {
        let png = |w, h| {
            let i = ove_analyze::Image::filled(w, h, [200, 30, 40, 255]);
            Png { bytes: i.png().unwrap(), width: w, height: h }
        };
        let r = Receipt::new(Value::Null, "").with_images(vec![png(3840, 2160), png(1080, 1920), png(640, 360)]);
        let r = r.fit_images(SEEN_MAX_SIDE);
        let sizes: Vec<(u32, u32)> = r.images.iter().map(|p| (p.width, p.height)).collect();
        assert_eq!(sizes, vec![(1280, 720), (720, 1280), (640, 360)]);
        for p in &r.images {
            let back = ove_analyze::Image::from_png(&p.bytes).unwrap();
            assert_eq!((back.width, back.height), (p.width, p.height), "the bytes are the stated size");
            assert_eq!(back.px(back.width / 2, back.height / 2), [200, 30, 40, 255]);
        }
        // Unreadable bytes are passed on unchanged.
        let bad = Png { bytes: vec![1, 2, 3], width: 4000, height: 10 };
        assert_eq!(bad.clone().fit(SEEN_MAX_SIDE), bad);
    }
}
