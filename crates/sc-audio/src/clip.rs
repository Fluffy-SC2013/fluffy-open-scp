use crate::{Result, invalid};
use serde::{Deserialize, Serialize};

/// v65 AkTrackSrcInfo, milliseconds. play_at is track placement, not source seek.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicClip {
    pub track_id: u32,
    pub source_id: u32,
    pub play_at: f64,
    pub begin_trim: f64,
    pub end_trim: f64,
    pub source_duration: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipWindow {
    pub start_sample: u64,
    pub duration_samples: u64,
    pub timeline_start_ms: f64,
    pub repeats_source: bool,
}
impl MusicClip {
    pub fn validate(&self) -> Result<()> {
        if ![
            self.play_at,
            self.begin_trim,
            self.end_trim,
            self.source_duration,
        ]
        .iter()
        .all(|v| v.is_finite())
            || self.source_duration <= 0.0
            || !self.duration_ms().is_finite()
            || !(self.play_at + self.begin_trim).is_finite()
            || self.duration_ms() <= 0.0
        {
            return Err(invalid("invalid music clip timing"));
        }
        Ok(())
    }
    pub fn duration_ms(&self) -> f64 {
        self.source_duration + self.end_trim - self.begin_trim
    }
    /// Matches v65 AddPlaylistItem: trims wrap across the original full source.
    pub fn window(&self, sample_rate: u32) -> Result<ClipWindow> {
        self.validate()?;
        if sample_rate == 0 {
            return Err(invalid("zero sample rate"));
        }
        let samples = |ms: f64| -> Result<i64> {
            let n = (ms * f64::from(sample_rate) / 1000.0).round();
            if !n.is_finite() || n.abs() >= i64::MAX as f64 {
                return Err(invalid("clip sample overflow"));
            }
            Ok(n as i64)
        };
        let source = samples(self.source_duration)?;
        let duration = samples(self.duration_ms())?;
        if source <= 0 || duration <= 0 {
            return Err(invalid("clip shorter than one sample"));
        }
        let start = samples(self.begin_trim)?.rem_euclid(source);
        Ok(ClipWindow {
            start_sample: start as u64,
            duration_samples: duration as u64,
            timeline_start_ms: self.play_at + self.begin_trim,
            repeats_source: self.begin_trim < 0.0
                || self.end_trim > 0.0
                || start + duration > source,
        })
    }
}

/// Render source selection only; timeline placement is returned separately.
pub fn render_pcm16(source: &[u8], channels: u16, rate: u32, clip: &MusicClip) -> Result<Vec<u8>> {
    let window = clip.window(rate)?;
    let frame = usize::from(channels)
        .checked_mul(2)
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid("invalid channels"))?;
    if source.is_empty() || source.len() % frame != 0 {
        return Err(invalid("unaligned PCM source"));
    }
    let frames = source.len() / frame;
    let expected = (clip.source_duration * f64::from(rate) / 1000.0).round() as u64;
    if (frames as u64).abs_diff(expected) > 1 || expected == 0 {
        return Err(invalid(
            "clip source duration does not match decoded samples",
        ));
    }
    let size = window
        .duration_samples
        .checked_mul(frame as u64)
        .filter(|v| *v <= 256 * 1024 * 1024)
        .ok_or_else(|| invalid("render exceeds 256 MiB"))? as usize;
    let mut out = Vec::with_capacity(size);
    let period = usize::try_from(expected)
        .ok()
        .and_then(|n| n.checked_mul(frame))
        .ok_or_else(|| invalid("source period overflow"))?;
    let mut at = window.start_sample as usize * frame;
    while out.len() < size {
        let count = (period - at).min(size - out.len());
        let available = source.len().min(at + count).saturating_sub(at);
        if available > 0 {
            out.extend_from_slice(&source[at..at + available]);
        }
        // Native millisecond clip metadata can differ from decoder length by
        // one frame. Zero-fill only this quantization gap; larger drift fails.
        out.resize(out.len() + count - available, 0);
        at = 0;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retail_clip_and_negative_trim() {
        let mut c = MusicClip {
            track_id: 0,
            source_id: 1,
            play_at: 0.0,
            begin_trim: 62000.0,
            end_trim: -210000.0,
            source_duration: 312000.0,
        };
        assert_eq!(c.duration_ms(), 40000.0);
        assert_eq!(c.window(48000).unwrap().start_sample, 2976000);
        c.source_duration = 4.0;
        c.begin_trim = -1.0;
        c.end_trim = 1.0;
        let bytes = [0i16, 1, 2, 3]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>();
        let rendered = render_pcm16(&bytes, 1, 1000, &c).unwrap();
        assert_eq!(
            rendered,
            [3i16, 0, 1, 2, 3, 0]
                .into_iter()
                .flat_map(i16::to_le_bytes)
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn rejects_invalid_and_duration_mismatch() {
        let mut c = MusicClip {
            track_id: 0,
            source_id: 1,
            play_at: 0.0,
            begin_trim: 0.0,
            end_trim: 0.0,
            source_duration: 4.0,
        };
        assert!(render_pcm16(&[0, 0], 1, 1000, &c).is_err());
        c.begin_trim = f64::NAN;
        assert!(c.validate().is_err());
    }
    #[test]
    fn permits_only_one_frame_duration_quantization() {
        let c = MusicClip {
            track_id: 0,
            source_id: 1,
            play_at: 0.0,
            begin_trim: 0.0,
            end_trim: 0.0,
            source_duration: 4.0,
        };
        let src = [1i16, 2, 3]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(
            render_pcm16(&src, 1, 1000, &c).unwrap(),
            [1i16, 2, 3, 0]
                .into_iter()
                .flat_map(i16::to_le_bytes)
                .collect::<Vec<_>>()
        );
        assert!(render_pcm16(&src[..4], 1, 1000, &c).is_err());
    }
}
