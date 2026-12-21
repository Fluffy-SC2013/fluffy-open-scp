//! One ordered stream for an installed package or a Simoder memory overlay.
use crate::package::{self, IndexEntry, MemoryPackage, Package};
use sc_launch::{LoadQueue, LoadState};
use std::{
    borrow::Cow,
    collections::VecDeque,
    time::{Duration, Instant},
};

/// The host admits one immutable revision and chooses its place in mount order.
pub trait PackageSource {
    fn entries(&self) -> &[IndexEntry];
    fn stored(&self, entry: &IndexEntry) -> package::Result<&[u8]>;
}

impl PackageSource for Package {
    fn entries(&self) -> &[IndexEntry] {
        self.entries()
    }
    fn stored(&self, entry: &IndexEntry) -> package::Result<&[u8]> {
        self.read_raw(entry)
    }
}
impl PackageSource for MemoryPackage<'_> {
    fn entries(&self) -> &[IndexEntry] {
        self.entries()
    }
    fn stored(&self, entry: &IndexEntry) -> package::Result<&[u8]> {
        self.read_raw(entry)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError<E> {
    #[error("entry {index} exceeds the decoded queue budget of {limit} bytes")]
    Limit { index: usize, limit: usize },
    #[error("entry {index}: {source}")]
    Decode {
        index: usize,
        source: package::Error,
    },
    #[error("publication of entry {index} failed: {source}")]
    Publish { index: usize, source: E },
    #[error("entry {index} decoded to {actual} bytes, expected {expected}")]
    Size {
        index: usize,
        actual: usize,
        expected: usize,
    },
    #[error("queue stopped after an earlier error")]
    Stopped,
}

/// Ordered, byte-bounded publication. Duplicate TGIs remain distinct by ordinal.
/// Stored payloads borrow the source, compressed payloads own one RefPack result.
/// Drop the queue on revision changes. No decoded data survives across mounts.
pub struct ResourceQueue<'a, F> {
    source: &'a dyn PackageSource,
    publish: F,
    phase: u32,
    next: usize,
    ready: VecDeque<Cow<'a, [u8]>>,
    bytes: usize,
    limit: usize,
    slots: usize,
    stopped: bool,
}

impl<'a, F> ResourceQueue<'a, F> {
    pub fn new(source: &'a dyn PackageSource, phase: u32, limit: usize, publish: F) -> Self {
        Self {
            source,
            publish,
            phase,
            next: 0,
            ready: VecDeque::new(),
            bytes: 0,
            limit,
            slots: 16,
            stopped: false,
        }
    }

    pub fn with_slots(mut self, slots: usize) -> Self {
        self.slots = slots.clamp(4, 64);
        self
    }

    pub fn set_phase(&mut self, phase: u32) {
        self.phase = phase;
    }

    pub fn published(&self) -> usize {
        self.next - self.ready.len()
    }
}

impl<E, F: FnMut(usize, &IndexEntry, &[u8]) -> Result<(), E>> LoadQueue for ResourceQueue<'_, F> {
    type Error = LoadError<E>;

    fn state(&self) -> LoadState {
        LoadState {
            phase: self.phase,
            pending: !self.stopped && self.published() < self.source.entries().len(),
            generation: self.next as u64 + self.published() as u64,
        }
    }

    fn update(&mut self, budget: Duration) -> Result<(), Self::Error> {
        self.pump(budget)?;
        self.drain()
    }

    fn pump(&mut self, budget: Duration) -> Result<(), Self::Error> {
        if self.stopped {
            return Err(LoadError::Stopped);
        }
        let start = Instant::now();
        while self.ready.len() < self.slots && start.elapsed() < budget {
            let index = self.next;
            let Some(entry) = self.source.entries().get(index) else {
                break;
            };
            let size = entry.decompressed_size as usize;
            if size > self.limit - self.bytes {
                if !self.ready.is_empty() {
                    break;
                }
                self.stopped = true;
                return Err(LoadError::Limit {
                    index,
                    limit: self.limit,
                });
            }
            self.stopped = true;
            let decode = |source| LoadError::Decode { index, source };
            let raw = self.source.stored(entry).map_err(decode)?;
            let data = if entry.compressed {
                Cow::Owned(package::refpack_decompress(raw, size).map_err(decode)?)
            } else {
                Cow::Borrowed(raw)
            };
            if data.len() != size {
                return Err(LoadError::Size {
                    index,
                    actual: data.len(),
                    expected: size,
                });
            }
            self.ready.push_back(data);
            self.bytes += size;
            self.next += 1;
            self.stopped = false;
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Self::Error> {
        if self.stopped {
            return Err(LoadError::Stopped);
        }
        while let Some(data) = self.ready.front() {
            let index = self.published();
            self.stopped = true;
            (self.publish)(index, &self.source.entries()[index], data)
                .map_err(|source| LoadError::Publish { index, source })?;
            self.bytes -= data.len();
            self.ready.pop_front();
            self.stopped = false;
        }
        Ok(())
    }
}
