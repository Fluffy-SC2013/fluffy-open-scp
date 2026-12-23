//! Bounded, opt-in reuse across read-only DBPF mounts. The original index
//! and payload bounds are checked by PackageSource before every lookup.
use crate::package;
use std::collections::VecDeque;

struct Block {
    bytes: Vec<u8>,
    split: usize,
}
pub struct DecodedCache {
    blocks: VecDeque<Block>,
    budget: usize,
    used: usize,
    hits: u64,
}
impl DecodedCache {
    pub fn new(bytes: usize) -> Self {
        Self {
            blocks: VecDeque::new(),
            budget: bytes,
            used: 0,
            hits: 0,
        }
    }
    pub fn hits(&self) -> u64 {
        self.hits
    }
    pub(super) fn decode(&mut self, raw: &[u8], size: usize) -> package::Result<Vec<u8>> {
        for block in self.blocks.iter().rev() {
            let (encoded, decoded) = block.bytes.split_at(block.split);
            if decoded.len() == size && encoded == raw {
                self.hits = self.hits.saturating_add(1);
                return Ok(decoded.to_vec());
            }
        }
        let output = package::refpack_decompress(raw, size)?;
        if output.len() != size || size > self.budget || raw.len() > self.budget - size {
            return Ok(output);
        }
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(raw.len() + size).is_err()
            || bytes.capacity() > self.budget
            || self.blocks.try_reserve(1).is_err()
        {
            return Ok(output);
        }
        bytes.extend_from_slice(raw);
        bytes.extend_from_slice(&output);
        while self.blocks.len() >= 64 || self.used > self.budget - bytes.capacity() {
            self.used -= self.blocks.pop_front().unwrap().bytes.capacity();
        }
        self.used += bytes.capacity();
        self.blocks.push_back(Block {
            bytes,
            split: raw.len(),
        });
        Ok(output)
    }
}

#[test]
fn revisions_check_payload_before_reuse() {
    use crate::{ResourceId, resource::ResourceQueue};
    use sc_launch::LoadQueue;
    use std::time::Duration;
    let id = ResourceId {
        type_id: 1,
        group: 2,
        instance: 3,
    };
    let mut bytes = package::write_uncompressed_overlay(&[
        package::OverlayEntry::new(id, vec![0x10, 0xfb, 0, 0, 4, 0xe0, 1, 2, 3, 4, 0xfc]),
        package::OverlayEntry::new(ResourceId { instance: 4, ..id }, vec![5, 6, 7, 8]),
    ])
    .unwrap();
    let first = 104;
    bytes[first + 20..first + 24].copy_from_slice(&4u32.to_le_bytes());
    bytes[first + 24..first + 26].copy_from_slice(&(-1i16).to_le_bytes());
    let offset = package::MemoryPackage::parse(&bytes).unwrap().entries()[0].offset as usize;
    let mut cache = DecodedCache::new(15);
    let run = |data: &[u8], cache: &mut DecodedCache| {
        let source = package::MemoryPackage::parse(data).ok()?;
        let mut result = vec![];
        let mut q = ResourceQueue::new(&source, 6, 8, |_, _: &package::IndexEntry, buf: &[u8]| {
            result.extend_from_slice(buf);
            Ok::<_, ()>(())
        })
        .with_cache(cache);
        q.update(Duration::from_secs(1)).ok()?;
        Some(result)
    };
    for value in [1, 1, 9, 1] {
        bytes[offset + 6] = value;
        assert_eq!(
            run(&bytes, &mut cache).unwrap(),
            [value, 2, 3, 4, 5, 6, 7, 8]
        );
    }
    assert_eq!(cache.hits(), 1);
    let mut bad = bytes.clone();
    bad[first + 12..first + 16].fill(255);
    assert!(run(&bad, &mut cache).is_none());
    bytes[offset] = 0;
    assert!(run(&bytes, &mut cache).is_none());
}
