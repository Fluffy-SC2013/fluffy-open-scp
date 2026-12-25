//! Anonymous, inherited EA37 work slots. Only value data crosses the process boundary.
use super::{batch, lanes::Traffic, route, service::Reader};
use openscp_sdk::resource::city;
use std::{
    io,
    sync::atomic::{
        AtomicU32,
        Ordering::{Acquire, Relaxed, Release},
    },
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{Memory::*, Threading::WaitForMultipleObjects},
};

const WORDS: usize = 16 + 4 * 1032 + 32 * 72 + 128 * 64 + 32 * 160;
const READY: u32 = 0x37365452;
#[derive(Default)]
struct Network {
    epoch: u32,
    count: usize,
    links: Vec<[u32; 2]>,
    rings: Vec<[u32; 4]>,
}
impl Network {
    fn accept(&mut self, slot: &mut [u32]) -> bool {
        let epoch = slot[1];
        let count = slot[2] as usize;
        let start = slot[3] as usize;
        if !(512..=262144).contains(&count) || start >= count {
            return false;
        }
        if start == 0 {
            self.count = count;
            self.epoch = epoch;
            self.links = Vec::with_capacity(count);
            self.rings = Vec::new();
        }
        if self.epoch != epoch || self.count != count || start != self.links.len() {
            return false;
        }
        let n = 512.min(count - start);
        for pair in slot[8..8 + 2 * n].as_chunks::<2>().0 {
            self.links.push([pair[0], pair[1]])
        }
        if self.links.len() == count {
            self.rings = (0..2 * count as u32)
                .map(|e| city::exits(e, &self.links))
                .collect();
            self.links = Vec::new();
        }
        true
    }
    fn page(&self, slot: &mut [u32]) -> bool {
        let start = slot[3] as usize;
        if self.epoch != slot[1] || self.count != slot[2] as usize || start >= self.rings.len() {
            return false;
        }
        for (pair, ring) in slot[8..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&self.rings[start..])
        {
            pair.copy_from_slice(ring)
        }
        true
    }
}
fn lanes(slot: &mut [u32]) -> bool {
    let n = slot[3] as usize;
    if !(6..=148).contains(&n) {
        return false;
    }
    let mut bytes = [0u8; 148 * 4];
    for (v, out) in slot[8..8 + n]
        .iter()
        .zip(bytes.as_chunks_mut::<4>().0.iter_mut())
    {
        out.copy_from_slice(&v.to_le_bytes())
    }
    let mut reader = Reader(&bytes[..n * 4]);
    let Some(row) = Traffic::load(&mut reader, 524288).and_then(|t| t.spaces(slot[2])) else {
        return false;
    };
    if reader.remaining() != 0 {
        return false;
    }
    slot[156..160].copy_from_slice(&row.map(f32::to_bits));
    true
}
// The producer owns idle/done slots. After release-publishing queued it
// cannot touch any field until we release the result or reject the job.
fn drain<const N: usize>(memory: &[AtomicU32], mut compute: impl FnMut(&mut [u32]) -> bool) {
    for slot in memory.as_chunks::<N>().0 {
        if slot[0].load(Acquire) != 1 {
            continue;
        }
        let mut job = [0u32; N];
        for (dst, src) in job.iter_mut().zip(slot) {
            *dst = src.load(Relaxed)
        }
        let ok = compute(&mut job);
        if ok {
            let result = match N {
                64 => 32..56,
                72 => 8..72,
                160 => 156..160,
                _ => 0..0,
            };
            for (dst, &src) in slot[result.clone()].iter().zip(&job[result]) {
                dst.store(src, Relaxed)
            }
        }
        slot[0].store(if ok { 2 } else { 3 }, Release);
    }
}
fn serve(memory: &[AtomicU32], handles: [HANDLE; 2]) -> io::Result<()> {
    let mut graph = Network::default();
    // Bound scratch memory independently of save size. Each request
    // replaces all inputs, including when two pool IDs alias a slot.
    let mut work: Vec<_> = (0..128).map(|_| route::PendingPool::default()).collect();
    let (memory, batches) = memory.split_at(WORDS);
    let mut batch = batch::Batch::default();
    let (header, data) = memory.split_at(16);
    let (upload, data) = data.split_at(4 * 1032);
    let (pages, data) = data.split_at(32 * 72);
    let (pools, traffic) = data.split_at(128 * 64);
    header[0].store(
        if batches.is_empty() {
            READY
        } else {
            batch::READY
        },
        Release,
    );
    loop {
        // SAFETY: inherited handles owned by this executable until exit.
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) } {
            0 => return Ok(()),
            1 => {}
            _ => return Err(io::Error::last_os_error()),
        }
        if header[1].load(Acquire) != 0 {
            return Ok(());
        }
        batch.drain(batches);
        drain::<64>(pools, |job| work[job[4] as usize % 128].solve(job));
        drain::<160>(traffic, lanes);
        drain::<1032>(upload, |buf| graph.accept(buf));
        drain::<72>(pages, |buf| graph.page(buf));
    }
}
pub fn run(extended: bool) -> io::Result<()> {
    let words = WORDS + if extended { batch::WORDS } else { 0 };
    let args: Vec<_> = std::env::args()
        .skip(2)
        .map(|v| v.parse::<u32>().unwrap_or(0))
        .collect();
    if args.len() != 3 || args.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: Map exactly the expected protocol size. No local addresses,
    // file names or executable memory in the shared data.
    unsafe {
        let view = MapViewOfFile(args[0] as HANDLE, FILE_MAP_WRITE, 0, 0, words * 4);
        if view.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = serve(
            std::slice::from_raw_parts(view.Value.cast(), words),
            [args[1] as HANDLE, args[2] as HANDLE],
        );
        UnmapViewOfFile(view);
        result
    }
}
