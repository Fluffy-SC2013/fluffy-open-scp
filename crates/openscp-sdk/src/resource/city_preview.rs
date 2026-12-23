//! Read-only map previews. No opaque simulation tail or game pointer is retained.
use crate::save::{Limits, Save, read_save_bytes};
use std::{collections::VecDeque, io::Read};

/// The host must change revision whenever the source bytes change.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub region: u64,
    pub city: u32,
    pub revision: u64,
    pub scripts: u32,
    pub map: u32,
}
pub struct Preview {
    key: Key,
    pub side: usize,
    pub ticks: u32,
    cells: Vec<u8>,
}
impl Preview {
    pub fn cells_be(&self) -> &[u8] {
        &self.cells
    }
}
pub struct Previews {
    entries: VecDeque<Preview>,
    bytes: usize,
    slots: usize,
}
impl Previews {
    pub fn new(slots: usize, bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            slots,
            bytes,
        }
    }
    pub fn get(&self, key: Key) -> Option<&Preview> {
        self.entries.iter().find(|v| v.key == key)
    }
    /// Refresh from a bounded raw or gzip reader. None always means use
    /// normal loading. A preview cannot declare the city interactive.
    pub fn refresh(&mut self, key: Key, source: impl Read, limits: Limits) -> Option<&Preview> {
        self.entries
            .retain(|v| (v.key.region, v.key.city) != (key.region, key.city));
        if self.slots == 0 || self.bytes == 0 {
            return None;
        }
        let bytes = read_save_bytes(source, limits.max_input_bytes).ok()?;
        let save = Save::parse_owned(bytes, limits).ok()?;
        let snap = save.inspect().ok()?;
        if snap.header.game_id != key.city || snap.header.scripts_version != key.scripts {
            return None;
        }
        let mut matches = snap.maps.iter().filter(|m| m.id == key.map);
        let map = matches.next()?;
        if matches.next().is_some() || map.raw_cells().len() > self.bytes {
            return None;
        }
        let mut cells = Vec::new();
        cells.try_reserve_exact(map.raw_cells().len()).ok()?;
        if cells.capacity() > self.bytes {
            return None;
        }
        cells.extend_from_slice(map.raw_cells());
        self.entries.try_reserve(1).ok()?;
        let mut used = self
            .entries
            .iter()
            .map(|v| v.cells.capacity())
            .sum::<usize>();
        while self.entries.len() >= self.slots || used > self.bytes - cells.capacity() {
            used -= self.entries.pop_front()?.cells.capacity();
        }
        self.entries.push_back(Preview {
            key,
            side: map.side,
            ticks: snap.header.ticks,
            cells,
        });
        self.entries.back()
    }
}

#[test]
fn preview_switch_version_checksum_and_pressure() {
    let key = Key {
        region: 1,
        city: 2,
        revision: 3,
        scripts: 4,
        map: 9,
    };
    let data = |city| {
        [20u32, city, 4, 0, 5, 0, 11, 12, 1, 4, 9, 1, 7, 0, 7]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>()
    };
    let mut cache = Previews::new(2, 4);
    let limits = Limits::default();
    let bytes = data(2);
    assert_eq!(
        cache.refresh(key, &bytes[..], limits).unwrap().cells_be(),
        7u32.to_be_bytes()
    );
    assert!(cache.get(Key { revision: 4, ..key }).is_none());
    let other = Key { city: 7, ..key };
    assert!(cache.refresh(other, &data(7)[..], limits).is_some());
    assert!(cache.get(key).is_none());
    for i in [3, 7, 11, 59] {
        let mut bad = bytes.clone();
        bad[i] ^= 1;
        assert!(cache.refresh(key, &bad[..], limits).is_none());
    }
    assert!(
        Previews::new(1, 3)
            .refresh(key, &bytes[..], limits)
            .is_none()
    );
    assert!(cache.refresh(other, &bytes[..10], limits).is_none() && cache.get(other).is_none());
}
