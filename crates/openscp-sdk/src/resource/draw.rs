//! Per-scene shadow of successful numeric graphics submissions. No COM handles.
#[repr(C)]
pub struct State {
    scalar: [u32; 768],
    constants: [[u32; 4]; 512],
    known: [u32; 40],
}
impl State {
    pub fn clear(&mut self) {
        self.known.fill(0);
    }
    fn valid(&self, n: usize) -> bool {
        self.known[n / 32] & (1 << (n % 32)) != 0
    }
    fn mark(&mut self, n: usize) {
        self.known[n / 32] |= 1 << (n % 32);
    }
    pub fn scalar(&mut self, index: usize, value: u32, commit: bool) -> bool {
        if index >= 768 {
            return false;
        }
        if commit {
            self.scalar[index] = value;
            self.mark(index);
        }
        self.valid(index) && self.scalar[index] == value
    }
    // Vector validity is packed in 32-register words after the scalar flags.
    // Both callers already checked the bank limits and excluded empty ranges.
    fn vector_masks(offset: usize, end: usize) -> (usize, usize, u32, u32) {
        let first = (768 + offset) / 32;
        let last = (768 + end - 1) / 32;
        let left = u32::MAX << (offset % 32);
        let right = u32::MAX >> (31 - (end - 1) % 32);
        (first, last, left, right)
    }

    fn vectors_known(&self, offset: usize, end: usize) -> bool {
        let (first, last, left, right) = Self::vector_masks(offset, end);
        if first == last {
            return !self.known[first] & (left & right) == 0;
        }
        !self.known[first] & left == 0
            && !self.known[last] & right == 0
            && self.known[first + 1..last]
                .iter()
                .all(|&word| word == u32::MAX)
    }

    /// Narrow one update without splitting it into multiple driver calls.
    /// Unknown registers always count as dirty, even when the bits are zero.
    pub fn dirty(&self, offset: usize, data: &[[u32; 4]]) -> std::ops::Range<usize> {
        let n = data.len();
        if offset >= 512 || n > 256 - offset % 256 {
            return 0..n;
        }
        let same = |i: usize| self.valid(768 + offset + i) && self.constants[offset + i] == data[i];
        let mut lo = 0;
        while lo < n && same(lo) {
            lo += 1;
        }
        let mut hi = n;
        while hi > lo && same(hi - 1) {
            hi -= 1;
        }
        lo..hi
    }
    pub fn vectors(&mut self, offset: usize, data: &[[u32; 4]], commit: bool) -> bool {
        if data.is_empty() || offset >= 512 || data.len() > 256 - offset % 256 {
            return false;
        }
        let end = offset + data.len();
        if commit {
            self.constants[offset..end].copy_from_slice(data);
            // A successful write already establishes equality. Do not reread the
            // constants or recheck every bit just set.
            let (first, last, left, right) = Self::vector_masks(offset, end);
            if first == last {
                self.known[first] |= left & right;
            } else {
                self.known[first] |= left;
                self.known[first + 1..last].fill(u32::MAX);
                self.known[last] |= right;
            }
            return true;
        }
        self.constants[offset..end] == *data && self.vectors_known(offset, end)
    }
}

// Keep the original four slots for small interactive queues. Large bursts
// during camera movement can use up to four sidecar slots, loading uses twelve.
pub fn texture_budget(phase: u32, pending: u32) -> u32 {
    match phase {
        2 | 4 | 6 => 12,
        0 if pending >= 8 => 4,
        _ => 0,
    }
}
#[test]
fn exact_state_and_overlap() {
    let mut s = State {
        scalar: [0; 768],
        constants: [[0; 4]; 512],
        known: [0; 40],
    };
    assert!(!s.scalar(1, 0, false));
    assert!(s.scalar(1, 0, true));
    assert!(!s.scalar(2, 0, false));
    assert!(s.vectors(2, &[[0; 4]; 3], true));
    assert!(s.vectors(3, &[[0; 4]], false));
    assert!(s.vectors(3, &[[0x80000000; 4]], true));
    assert!(!s.vectors(2, &[[0; 4]; 3], false));
    assert!(!s.vectors(255, &[[0; 4]; 2], true));
    assert!(!s.vectors(259, &[[0x80000000; 4]], false));
    s.clear();
    assert!(!s.scalar(1, 0, false));
    assert!(!s.vectors(3, &[[0x80000000; 4]], false));
    assert_eq!(
        [
            texture_budget(0, 7),
            texture_budget(0, 8),
            texture_budget(2, 1),
            texture_budget(7, 20)
        ],
        [0, 4, 12, 0]
    );
}

#[test]
fn vector_masks_preserve_bank_edges_and_unknown_equal_data() {
    let mut state = State {
        scalar: [0; 768],
        constants: [[0; 4]; 512],
        known: [0; 40],
    };
    let values = [[0; 4]; 256];
    for bank in [0, 256] {
        for first in 0..256 {
            for count in 1..=256 - first {
                state.clear();
                let offset = bank + first;
                assert!(state.vectors(offset, &values[..count], true));
                assert!(state.vectors(offset, &values[..count], false));
                assert_eq!(state.dirty(offset, &values[..count]), count..count);
                if first > 0 {
                    assert!(!state.vectors(offset - 1, &values[..count + 1], false));
                }
                if first + count < 256 {
                    assert!(!state.vectors(offset, &values[..count + 1], false));
                }
                assert!(!state.vectors(256 - bank + first, &values[..count], false));
                assert!(!state.scalar(767, 0, false));
            }
        }
        state.clear();
        assert!(state.vectors(bank, &values[..95], true));
        assert!(state.vectors(bank + 96, &values[..160], true));
        assert_eq!(state.dirty(bank, &values), 95..96);
        assert!(!state.vectors(bank, &values, false));
    }
}

#[test]
fn partial_uploads() {
    let mut s = State {
        scalar: [0; 768],
        constants: [[0; 4]; 512],
        known: [0; 40],
    };
    let mut values = [[0; 4]; 96];
    for base in [0, 256] {
        values.fill([0; 4]);
        assert_eq!(s.dirty(base, &values), 0..96);
        assert!(s.vectors(base, &values, true));
        assert!(s.dirty(base, &values).is_empty());
        values[31][0] = 0x80000000;
        assert_eq!(s.dirty(base, &values), 31..32);
        values[65][3] = 1;
        assert_eq!(s.dirty(base, &values), 31..66);
        assert!(s.vectors(base + 31, &values[31..66], true));
        assert!(s.dirty(base, &values).is_empty());
        s.clear();
        assert_eq!(s.dirty(base, &values), 0..96);
    }
}

// Split at most once. Both edges must already have been accepted by the
// device so a short constant bank cannot turn an invalid call into a partial write.
impl State {
    pub fn uploads(&self, offset: usize, data: &[[u32; 4]]) -> [std::ops::Range<usize>; 2] {
        let span = self.dirty(offset, data);
        if span.len() < 34
            || offset >= 512
            || data.len() > 256 - offset % 256
            || !self.vectors_known(offset + span.start, offset + span.end)
        {
            return [span, 0..0];
        }
        let mut gap = 0..0;
        let mut start = span.start;
        for i in span.clone() {
            if self.constants[offset + i] != data[i] {
                if i - start > gap.len() {
                    gap = start..i;
                }
                start = i + 1;
            }
        }
        // Avoid a second driver call unless it saves at least 512 bytes.
        if gap.len() < 32 {
            return [span, 0..0];
        }
        [span.start..gap.start, gap.end..span.end]
    }
}
#[test]
fn split_known_sparse_constants() {
    let mut s = State {
        scalar: [0; 768],
        constants: [[0; 4]; 512],
        known: [0; 40],
    };
    for offset in [0, 256] {
        let mut src = [[0; 4]; 128];
        assert_eq!(s.uploads(offset, &src), [0..128, 0..0]);
        s.vectors(offset, &src, true);
        src[2][2] = 1;
        src[119][0] = 0x80000000;
        assert_eq!(s.uploads(offset, &src), [2..3, 119..120]);
        for i in 0..128 {
            src[(i * 53) % 128][1] = i as u32;
            for part in s.uploads(offset, &src) {
                if !part.is_empty() {
                    s.vectors(offset + part.start, &src[part], true);
                }
            }
            assert!(s.vectors(offset, &src, false));
        }
    }
}

// Independent vertex/pixel banks for int4 and BOOL.
#[repr(C)]
pub struct Discrete {
    banks: [u32; 160],
    known: [u32; 5],
}
impl Discrete {
    pub fn update(&mut self, base: usize, data: &[u32], commit: bool) -> bool {
        if base >= 160 || data.is_empty() || data.len() > 160 - base {
            return false;
        }
        let target = &mut self.banks[base..base + data.len()];
        if commit {
            target.copy_from_slice(data);
            for i in base..base + data.len() {
                self.known[i / 32] |= 1 << (i % 32);
            }
            return true;
        }
        target == data
            && (base..base + data.len()).all(|i| self.known[i / 32] & (1 << (i % 32)) != 0)
    }
}
#[test]
fn integer_and_bool_banks() {
    let mut s = Discrete {
        banks: [0; 160],
        known: [0; 5],
    };
    for i in [0, 64, 128, 144] {
        assert!(!s.update(i, &[0; 16], false));
        assert!(s.update(i, &[0; 16], true));
        assert!(s.update(i, &[0; 16], false));
        assert!(s.update(i + 4, &[1], true));
        assert!(!s.update(i, &[0; 16], false));
    }
    assert!(!s.update(159, &[1, 2], true));
}

// World, view, projection, eight texture transforms and one material.
// Numeric storage only. No D3D object survives a bind.
#[repr(C)]
pub struct Fixed {
    data: [[u32; 17]; 12],
    valid: u32,
}
impl Fixed {
    pub fn submit(&mut self, key: usize, bits: &[u32], commit: bool) -> bool {
        if key >= 12 || bits.len() != if key == 11 { 17 } else { 16 } {
            return false;
        }
        let dst = &mut self.data[key][..bits.len()];
        if commit {
            dst.copy_from_slice(bits);
            self.valid |= 1 << key;
            return true;
        }
        self.valid & (1 << key) != 0 && dst == bits
    }
}
#[test]
fn independent_fixed_transforms() {
    let mut state = Fixed {
        data: [[0; 17]; 12],
        valid: 0,
    };
    for key in 0..11 {
        assert!(!state.submit(key, &[0; 16], false));
        assert!(state.submit(key, &[0; 16], true));
        assert!(state.submit(key, &[0; 16], false));
        assert!(!state.submit(key, &[0x80000000; 16], false));
    }
    assert!(state.submit(11, &[0; 17], true));
    assert!(!state.submit(11, &[0; 16], true));
}

// A target change implicitly resets viewport and scissor. Cache only the
// individually accepted numeric fields, never the render target itself.
#[repr(C)]
pub struct Raster {
    fields: [u32; 10],
    valid: u32,
}
impl Raster {
    pub fn update(&mut self, rect: bool, words: &[u32], commit: bool) -> bool {
        let slot = if rect { 6..10 } else { 0..6 };
        let flag = 1 << u32::from(rect);
        if slot.len() != words.len() {
            return false;
        }
        if commit {
            self.fields[slot].copy_from_slice(words);
            self.valid |= flag;
            true
        } else {
            self.valid & flag != 0 && self.fields[slot] == *words
        }
    }
}
#[test]
fn viewport_and_scissor_are_independent() {
    let mut state = Raster {
        fields: [0; 10],
        valid: 0,
    };
    assert!(state.update(true, &[1; 4], true));
    assert!(!state.update(false, &[1; 6], false));
    assert!(state.update(false, &[1; 6], true));
    assert!(state.update(true, &[1; 4], false));
    state.valid = 0;
    assert!(!state.update(false, &[1; 6], false));
}
