//! Native host policies. No file handles, object pointers or renderer ABI here.
pub const FILE_WINDOW: u32 = 256 * 1024;
pub const TEXTURE_SLOTS: u32 = 16;

/// Offset within a read-only window, including the legal end position.
pub fn cursor(start: u32, size: u32, at: u32) -> Option<u32> {
    let offset = at.checked_sub(start)?;
    (size <= FILE_WINDOW && offset <= size).then_some(offset)
}

/// Only cached data from the same live mesh owner may be reused. The key
/// contains all stable inputs supplied by the host, including phase and city.
/// Values are numeric arrays, never allocator state or serialized objects.
#[derive(Default)]
pub struct GeometryCache {
    entries: std::collections::HashMap<(usize, bool), Mesh>,
    used: usize,
    epoch: u64,
}
struct Mesh {
    key: Box<[u8]>,
    vertices: Box<[u8]>,
    indices: Box<[u8]>,
    groups: Box<[u8]>,
}
impl Mesh {
    fn size(&self) -> usize {
        self.key.len() + self.vertices.len() + self.indices.len() + self.groups.len()
    }
}
impl GeometryCache {
    pub fn reset(&mut self, epoch: u64) {
        if epoch != self.epoch {
            self.entries.clear();
            self.used = 0;
            self.epoch = epoch;
        }
    }
    pub fn insert(&mut self, id: (usize, bool), key: &[u8], v: &[u8], i: &[u8], g: &[u8]) -> bool {
        if let Some(old) = self.entries.remove(&id) {
            self.used -= old.size();
        }
        let bytes = key.len() + v.len() + i.len() + g.len();
        if v.is_empty()
            || i.is_empty()
            || g.is_empty()
            || v.len() % 56 != 0
            || i.len() % 2 != 0
            || g.len() % 88 != 0
            || g.len() > 440
            || bytes > 8 << 20
            || self.used + bytes > 48 << 20
            || self.entries.len() >= 8192
        {
            return false;
        }
        self.entries.insert(
            id,
            Mesh {
                key: key.into(),
                vertices: v.into(),
                indices: i.into(),
                groups: g.into(),
            },
        );
        self.used += bytes;
        true
    }
    pub fn get(&self, id: (usize, bool), key: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
        let m = self.entries.get(&id)?;
        (m.key.as_ref() == key).then_some((&m.vertices, &m.indices, &m.groups))
    }
}
#[test]
fn spans_and_mesh_identity() {
    assert_eq!(cursor(10, 20, 30), Some(20));
    assert_eq!(cursor(10, 20, 9), None);
    let mut c = GeometryCache::default();
    for kind in [true, false] {
        assert!(c.insert((1, kind), b"k", &[1; 168], &[2; 6], &[3; 88]));
        let (v, i, g) = c.get((1, kind), b"k").unwrap();
        assert_eq!((v.len(), i.len(), g.len()), (168, 6, 88));
        assert!(c.get((1, kind), b"changed").is_none());
    }
    c.reset(5);
    assert!(c.get((1, true), b"k").is_none());
    assert!(!c.insert((1, false), b"k", &[1; 55], &[2; 6], &[3; 88]));
}
