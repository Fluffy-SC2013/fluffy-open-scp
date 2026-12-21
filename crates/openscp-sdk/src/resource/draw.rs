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
            for i in offset..end {
                self.mark(768 + i);
            }
        }
        self.constants[offset..end] == *data && (offset..end).all(|i| self.valid(768 + i))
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
