use super::{Route, encode_paths, encode_paths_smooth};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("unsupported EcoPathSet version")]
    Version,
    #[error("invalid or non-canonical EcoPathSet v6")]
    Invalid,
}
use DecodeError::Invalid;

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn word(&mut self) -> Result<u32, DecodeError> {
        let (word, rest) = self.0.split_first_chunk::<4>().ok_or(Invalid)?;
        self.0 = rest;
        Ok(u32::from_be_bytes(*word))
    }
    fn count(&mut self, max: usize) -> Result<usize, DecodeError> {
        let n = self.word()? as usize;
        if n > max || self.word()? != 0 {
            return Err(Invalid);
        }
        Ok(n)
    }
    fn skip(&mut self, n: usize) -> Result<(), DecodeError> {
        self.0 = self.0.get(n..).ok_or(Invalid)?;
        Ok(())
    }
}

/// Decode a complete standalone section emitted by either SDK encoder.
/// Re-encoding verifies tangent values, incidence rings and all references.
/// Rejects custom splines, sparse save slots and trailing bytes. The caller
/// chooses the original encoder when writing the returned routes again.
pub fn decode_paths(bytes: &[u8]) -> Result<Vec<Route>, DecodeError> {
    let mut r = Reader(bytes);
    if r.word()? != 6 {
        return Err(DecodeError::Version);
    }
    let n = r.count(65536)?;
    let mut points = Vec::with_capacity(n);
    for _ in 0..n {
        points.push([r.word()?, r.word()?, r.word()?].map(f32::from_bits));
    }
    let tangents = r.count(131072)?;
    let start = bytes.len() - r.0.len();
    let end = start + 12 * tangents;
    r.skip(12 * tangents)?;
    let segments = r.count(65536)?;
    let mut ends = Vec::with_capacity(segments);
    for _ in 0..segments {
        ends.push((r.word()? as usize, r.word()? as usize));
        r.skip(20)?;
    }
    if r.word()? as usize != n {
        return Err(Invalid);
    }
    r.skip(16 * n)?;
    let count = r.count(4096)?;
    let mut routes = Vec::with_capacity(count);
    let mut next = 0;
    for _ in 0..count {
        let entry_id = r.word()?;
        let first = r.word()? as usize;
        let last = r.word()? as usize;
        r.skip(12)?;
        if first != next || last < first || last >= segments {
            return Err(Invalid);
        }
        let mut vertices = vec![*points.get(ends[first].0).ok_or(Invalid)?];
        for &(_, b) in &ends[first..=last] {
            vertices.push(*points.get(b).ok_or(Invalid)?);
        }
        routes.push(Route { entry_id, vertices });
        next = last + 1;
    }
    if next != segments || r.0 != [0; 8] {
        return Err(Invalid);
    }
    for encode in [encode_paths, encode_paths_smooth] {
        if encode(&routes).is_ok_and(|b| {
            // Welding keeps only the first sign of zero at a shared point.
            // Tangent subtraction can retain a later occurrence's sign.
            b.len() == bytes.len()
                && b[..start] == bytes[..start]
                && b[end..] == bytes[end..]
                && b[start..end]
                    .chunks_exact(4)
                    .zip(bytes[start..end].chunks_exact(4))
                    .all(|(a, b)| {
                        a == b
                            || (a[0] ^ b[0] == 128
                                && a[0] & 127 == 0
                                && a[1..] == [0; 3]
                                && b[1..] == [0; 3])
                    })
        }) {
            return Ok(routes);
        }
    }
    Err(Invalid)
}

#[test]
fn round_trip_and_corruption() {
    let routes = [
        Route {
            entry_id: 1,
            vertices: vec![[0.; 3], [1.; 3], [2.; 3]],
        },
        Route {
            entry_id: 2,
            vertices: vec![[2.; 3], [3.; 3], [0.; 3]],
        },
    ];
    for encode in [encode_paths, encode_paths_smooth] {
        let mut bytes = encode(&routes).unwrap();
        assert_eq!(decode_paths(&bytes).unwrap(), routes);
        assert_eq!(decode_paths(&encode(&[]).unwrap()).unwrap(), []);
        for end in 0..bytes.len() {
            assert!(decode_paths(&bytes[..end]).is_err())
        }
        bytes[4] = 255;
        assert!(decode_paths(&bytes).is_err());
        bytes[4] = 0;
        bytes.push(0);
        assert!(decode_paths(&bytes).is_err());
    }
}

#[test]
fn welded_signed_zero() {
    let routes = [
        Route {
            entry_id: 1,
            vertices: vec![[0.; 3], [1.; 3]],
        },
        Route {
            entry_id: 2,
            vertices: vec![[0., 1., 0.], [-0., 0., 0.]],
        },
    ];
    for encode in [encode_paths, encode_paths_smooth] {
        assert_eq!(decode_paths(&encode(&routes).unwrap()).unwrap(), routes);
    }
}
