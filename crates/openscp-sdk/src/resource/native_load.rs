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

// A second, content-addressed tier survives terrain teardown. Material groups
// are comparison data only. Never copy native bindings to another owner.
#[derive(Default)]
pub struct ReloadCache {
    entries: std::collections::HashMap<Box<[u8]>, ReloadMesh>,
    used: usize,
}
struct ReloadMesh {
    epoch: u64,
    vertices: Box<[u8]>,
    indices: Box<[u8]>,
}
impl ReloadCache {
    pub fn insert(&mut self, epoch: u64, key: &[u8], v: &[u8], i: &[u8]) -> bool {
        let size = key.len() + v.len() + i.len();
        if key.is_empty()
            || v.is_empty()
            || i.is_empty()
            || v.len() % 56 != 0
            || i.len() % 2 != 0
            || size > 2 << 20
            || i.chunks_exact(2)
                .any(|p| usize::from(u16::from_le_bytes([p[0], p[1]])) >= v.len() / 56)
        {
            return false;
        }
        if let Some(old) = self.entries.remove(key) {
            self.used -= key.len() + old.vertices.len() + old.indices.len();
        }
        if self.used + size > 16 << 20 || self.entries.len() >= 4096 {
            self.entries.retain(|k, m| {
                if m.epoch == epoch {
                    return true;
                }
                self.used -= k.len() + m.vertices.len() + m.indices.len();
                false
            });
            if self.used + size > 16 << 20 || self.entries.len() >= 4096 {
                return false;
            }
        }
        self.entries.insert(
            key.into(),
            ReloadMesh {
                epoch,
                vertices: v.into(),
                indices: i.into(),
            },
        );
        self.used += size;
        true
    }
    pub fn get(&self, epoch: u64, key: &[u8]) -> Option<(&[u8], &[u8])> {
        let entry = self.entries.get(key)?;
        (entry.epoch != epoch).then_some((&entry.vertices, &entry.indices))
    }
}
#[test]
fn reload_identity_and_index_bounds() {
    let mut c = ReloadCache::default();
    assert!(!c.insert(1, b"path", &[1; 56], &[1, 0]));
    assert!(c.insert(1, b"path", &[1; 56], &[0, 0]));
    assert!(c.get(1, b"path").is_none());
    assert!(c.get(2, b"junction").is_none());
    assert_eq!(c.get(2, b"path").unwrap().0, &[1; 56]);
    assert!(c.insert(2, b"path", &[2; 56], &[0, 0]));
    assert_eq!(c.get(3, b"path").unwrap().0, &[2; 56]);
    assert_eq!(c.used, 62);
}
