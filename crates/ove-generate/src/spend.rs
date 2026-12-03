//! Spend control (extend-ai-generation-actions D5): estimates from the catalog's price rules. The ledger and the
//! budgets are in [`ledger`].

pub mod ledger;

use crate::catalog::{Per, Price};

/// What a request makes, for its estimate.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Units {
    /// Seconds of output.
    pub seconds: f64,
    /// Characters of text (voice).
    pub chars: usize,
    /// Images.
    pub count: u32,
    /// Output resolution (`720p`, `1080p`, …), for per-resolution prices.
    pub resolution: Option<String>,
    /// The model's sound is turned off.
    pub audio_off: bool,
    /// A draft at the draft rate.
    pub draft: bool,
}

/// The rate per unit that applies: the draft rate, else the audio-off rate, else the rate at the resolution, else
/// the base rate.
fn rate(p: &Price, u: &Units) -> Option<f64> {
    if u.draft
        && let Some(r) = p.draft_usd
    {
        return Some(r);
    }
    if u.audio_off
        && let Some(r) = p.audio_off_usd
    {
        return Some(r);
    }
    if let Some(r) = u.resolution.as_deref().and_then(|res| p.by_resolution.get(res)) {
        return Some(*r);
    }
    p.usd
}

/// Estimated cost in USD (rounded to a tenth of a cent), when the price is known.
pub fn estimate(p: &Price, u: &Units) -> Option<f64> {
    let r = rate(p, u)?;
    let v = match p.per {
        Per::Image => r * u.count.max(1) as f64,
        Per::Second => r * u.seconds.max(0.0),
        Per::KiloChar => r * u.chars as f64 / 1000.0,
        Per::Flat => r,
        Per::Unknown => return None,
    };
    (v.is_finite() && v >= 0.0).then(|| (v * 1000.0).round() / 1000.0)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn secs(s: f64) -> Units {
        Units { seconds: s, ..Default::default() }
    }

    #[test]
    fn per_image() {
        let p = Price::new(Per::Image, 0.025);
        assert_eq!(estimate(&p, &Units::default()), Some(0.025), "one image at least");
        assert_eq!(estimate(&p, &Units { count: 4, ..Default::default() }), Some(0.1));
    }

    #[test]
    fn per_second() {
        let p = Price::new(Per::Second, 0.056);
        assert_eq!(estimate(&p, &secs(10.0)), Some(0.56));
        assert_eq!(estimate(&p, &secs(-1.0)), Some(0.0));
    }

    #[test]
    fn per_second_by_resolution() {
        let p = Price {
            by_resolution: BTreeMap::from([("720p".into(), 0.05), ("1080p".into(), 0.1)]),
            ..Price::new(Per::Second, 0.08)
        };
        let at = |r: &str| Units { resolution: Some(r.into()), ..secs(4.0) };
        assert_eq!(estimate(&p, &at("720p")), Some(0.2));
        assert_eq!(estimate(&p, &at("1080p")), Some(0.4));
        assert_eq!(estimate(&p, &at("4k")), Some(0.32), "an unlisted resolution uses the base rate");
    }

    #[test]
    fn per_thousand_characters() {
        let p = Price::new(Per::KiloChar, 0.3);
        assert_eq!(estimate(&p, &Units { chars: 2500, ..Default::default() }), Some(0.75));
    }

    #[test]
    fn flat() {
        let p = Price::new(Per::Flat, 0.5);
        assert_eq!(estimate(&p, &secs(100.0)), Some(0.5));
    }

    #[test]
    fn audio_off_discount() {
        let p = Price { audio_off_usd: Some(0.25), ..Price::new(Per::Second, 0.4) };
        assert_eq!(estimate(&p, &secs(8.0)), Some(3.2));
        assert_eq!(estimate(&p, &Units { audio_off: true, ..secs(8.0) }), Some(2.0));
    }

    #[test]
    fn draft_rate() {
        let p = Price { draft_usd: Some(0.02), audio_off_usd: Some(0.25), ..Price::new(Per::Second, 0.4) };
        assert_eq!(estimate(&p, &Units { draft: true, audio_off: true, ..secs(5.0) }), Some(0.1));
    }

    #[test]
    fn unknown() {
        assert_eq!(estimate(&Price::default(), &secs(5.0)), None);
        assert_eq!(estimate(&Price { per: Per::Second, ..Default::default() }, &secs(5.0)), None);
    }
}
