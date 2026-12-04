use crate::{Reader, Result, invalid};
use serde::Serialize;

pub const MAX_PCM_BYTES: usize = 256 * 1024 * 1024;
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcmInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub frames: u64,
}
pub struct Pcm<'a> {
    pub info: PcmInfo,
    pub samples: &'a [u8],
}

/// v65 CAkSrcBankPCM requires fmt.wFormatTag == 0xFFFE, data ending at EOF.
pub fn encode(samples: &[u8], channels: u16, rate: u32) -> Result<Vec<u8>> {
    if ![1, 2].contains(&channels) || ![32000, 44100, 48000].contains(&rate) {
        return Err(invalid("unsupported PCM channel count or sample rate"));
    }
    let align = channels * 2;
    if samples.is_empty()
        || samples.len() % usize::from(align) != 0
        || samples.len() > MAX_PCM_BYTES
    {
        return Err(invalid("invalid PCM payload size"));
    }
    let mut out = Vec::with_capacity(68 + samples.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(60 + samples.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&0xfffeu16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    out.extend_from_slice(&align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&22u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&(if channels == 1 { 4u32 } else { 3u32 }).to_le_bytes());
    out.extend_from_slice(&[
        1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
    ]);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    out.extend_from_slice(samples);
    Ok(out)
}
pub fn parse(data: &[u8]) -> Result<Pcm<'_>> {
    if data.len() > MAX_PCM_BYTES + 4096 {
        return Err(invalid("PCM exceeds size limit"));
    }
    let mut r = Reader::new(data);
    if r.bytes(4)? != b"RIFF" {
        return Err(invalid("not RIFF"));
    }
    if r.u32()? as usize + 8 != data.len() || r.bytes(4)? != b"WAVE" {
        return Err(invalid("invalid RIFF length or form"));
    }
    let mut fmt = None;
    let mut samples = None;
    while r.pos < data.len() {
        let tag = r.bytes(4)?;
        let n = r.u32()? as usize;
        let body = r.bytes(n)?;
        match tag {
            b"fmt " => {
                if fmt.is_some() {
                    return Err(invalid("duplicate fmt"));
                }
                fmt = Some(body);
            }
            b"data" => {
                if samples.is_some() || r.pos != data.len() {
                    return Err(invalid("data must be unique and last"));
                }
                samples = Some(body);
            }
            _ => {}
        }
        if n % 2 != 0 {
            r.bytes(1)?;
        }
    }
    let f = fmt.ok_or_else(|| invalid("missing fmt"))?;
    let s = samples.ok_or_else(|| invalid("missing data"))?;
    if f.len() != 40
        || u16::from_le_bytes(f[0..2].try_into().unwrap()) != 0xfffe
        || f[14..18] != [16, 0, 22, 0]
        || f[18..20] != [16, 0]
        || f[24..]
            != [
                1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
            ]
    {
        return Err(invalid("requires extensible PCM16 WEM"));
    }
    let channels = u16::from_le_bytes(f[2..4].try_into().unwrap());
    let sample_rate = u32::from_le_bytes(f[4..8].try_into().unwrap());
    let canonical = encode(s, channels, sample_rate)?;
    if canonical[20..60] != *f {
        return Err(invalid("invalid PCM format rates or channel mask"));
    }
    Ok(Pcm {
        info: PcmInfo {
            channels,
            sample_rate,
            frames: (s.len() / usize::from(channels * 2)) as u64,
        },
        samples: s,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_roundtrip_and_truncation() {
        let bytes = encode(&[1, 2, 3, 4], 1, 48000).unwrap();
        assert_eq!(parse(&bytes).unwrap().info.frames, 2);
        for n in 0..bytes.len() {
            assert!(parse(&bytes[..n]).is_err());
        }
        let mut bad = bytes;
        bad[20] = 1;
        assert!(parse(&bad).is_err());
    }
}
