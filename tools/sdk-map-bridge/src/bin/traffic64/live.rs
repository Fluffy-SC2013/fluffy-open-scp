//! Anonymous, inherited EA37 work slots. Only value data crosses the process boundary.
use super::{
    audit::{self, Audit, COUNT, Task},
    batch,
    lanes::Traffic,
    route,
    service::Reader,
};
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
const MXCSR_BASE: u32 = 0x1f80;
const MXCSR_FTZ: u32 = 0x8000;

// Match the caller's exact SSE FTZ bit (0x1f80 default or 0x9f80 live EA)
// while keeping RN-even, masked exceptions and DAZ=0, then restore on drop.
pub(super) struct MxcsrScope(u32);
impl MxcsrScope {
    pub(super) fn enter(ftz: u32) -> Option<Self> {
        if ftz != 0 && ftz != MXCSR_FTZ {
            return None;
        }
        let mut prior = 0u32;
        let next = MXCSR_BASE | ftz;
        // SAFETY: x86_64 always supports SSE stmxcsr/ldmxcsr on this thread.
        unsafe {
            std::arch::asm!(
                "stmxcsr [{prior}]",
                "ldmxcsr [{next}]",
                prior = in(reg) &mut prior,
                next = in(reg) &next,
                options(nostack, preserves_flags)
            );
        }
        Some(Self(prior))
    }
}
impl Drop for MxcsrScope {
    fn drop(&mut self) {
        let prior = self.0;
        // SAFETY: restores the thread's prior MXCSR value.
        unsafe {
            std::arch::asm!(
                "ldmxcsr [{prior}]",
                prior = in(reg) &prior,
                options(nostack, preserves_flags)
            );
        }
    }
}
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
    let Some(_fp) = MxcsrScope::enter(slot[7]) else {
        return false;
    };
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
    let Some(row) = Traffic::scores(&mut reader, slot[2]) else {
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
fn drain<const N: usize>(
    memory: &[AtomicU32],
    mut audit: Option<&mut Audit>,
    group: usize,
    mut compute: impl FnMut(&mut [u32]) -> bool,
) {
    for (idx, slot) in memory.as_chunks::<N>().0.iter().enumerate() {
        if slot[0].load(Acquire) != 1 {
            continue;
        }
        let task = Task::begin(audit.as_deref_mut(), group, idx);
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
        task.end(ok.then_some(0), false);
        slot[0].store(if ok { 2 } else { 3 }, Release);
    }
}
fn serve(memory: &[AtomicU32], handles: [HANDLE; 2], done: HANDLE, version: u32) -> io::Result<()> {
    let mut graph = Network::default();
    // Bound scratch memory independently of save size. Each request
    // replaces all inputs, including when two pool IDs alias a slot.
    let mut work: Vec<_> = (0..128).map(|_| route::PendingPool::default()).collect();
    let (memory, stamps) = memory.split_at(if version >= 40 {
        memory.len() - COUNT * 3
    } else {
        memory.len()
    });
    let mut audit = Audit::new(memory, stamps, version);
    let mut planner = super::schedule::Planner::default();
    let load = &memory[memory.len() - audit::load_words(version)..];
    let memory = if version >= 42 {
        &memory[..memory.len() - audit::load_words(version)]
    } else {
        memory
    };
    let (memory, tail) = memory.split_at(WORDS);
    let (batches, arena) = tail.split_at(if version >= 39 { batch::WORDS } else { 0 });
    let (arena, vehicles) = if version >= 48 {
        arena.split_at(super::owner::WORDS - 24)
    } else {
        (arena, &[][..])
    };
    let mut motion = super::vehicle_resident::Resident::default();
    if version >= 48 {
        motion.prepare();
    }
    let mut owner = super::owner::Resident::default();
    let mut batch = batch::Batch::default();
    let (header, data) = memory.split_at(16);
    let (upload, data) = data.split_at(4 * 1032);
    let (pages, data) = data.split_at(32 * 72);
    let (pools, traffic) = data.split_at(128 * 64);
    header[0].store(
        if version == 49 {
            0x49365452
        } else if version == 48 {
            0x48365452
        } else if version == 47 {
            0x47365452
        } else if version == 46 {
            0x46365452
        } else if version == 45 {
            0x45365452
        } else if version == 44 {
            0x44365452
        } else if version == 43 {
            0x43365452
        } else if version == 42 {
            0x42365452
        } else if version == 41 {
            0x41365452
        } else if version == 40 {
            0x40365452
        } else if batches.is_empty() {
            READY
        } else {
            batch::READY
        },
        Release,
    );
    let mut hot_spins: u32 = 0;
    let owner_slot_state = if version >= 46 && batches.len() > 14 * batch::SLOT {
        Some(&batches[14 * batch::SLOT])
    } else {
        None
    };
    let motion_state = if version >= 48 && !vehicles.is_empty() {
        Some(&vehicles[0])
    } else {
        None
    };
    loop {
        let mut signal = 1u32;
        if hot_spins > 0 {
            // Brief user-space poll across back-to-back simulation turns
            // (~150 us) avoids kernel WaitForMultipleObjects wake latency.
            let mut ready = false;
            for _ in 0..hot_spins {
                if header[1].load(Acquire) != 0
                    || owner_slot_state.is_some_and(|s| s.load(Acquire) == 1)
                    || motion_state.is_some_and(|s| s.load(Acquire) == 1)
                {
                    ready = true;
                    break;
                }
                std::hint::spin_loop();
            }
            hot_spins = 0;
            if !ready {
                let timeout = if audit.is_some() { 1000 } else { u32::MAX };
                signal = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout) };
            }
        } else {
            // SAFETY: inherited handles owned by this executable until exit.
            let timeout = if audit.is_some() { 1000 } else { u32::MAX };
            signal = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout) };
        }
        match signal {
            0 => {
                if let Some(a) = audit {
                    a.finish("parent_exit")
                }
                return Ok(());
            }
            1 | 258 => {}
            _ => {
                let err = io::Error::last_os_error();
                if let Some(a) = audit {
                    a.finish("wait_error")
                }
                return Err(err);
            }
        }
        if header[1].load(Acquire) != 0 {
            if let Some(a) = audit {
                a.finish("stop")
            }
            return Ok(());
        }
        if version >= 48 && motion.dispatch(vehicles) {
            // SAFETY: same inherited completion event as route turns. Each
            // operation must acquire its own slot state before using output.
            unsafe { windows_sys::Win32::System::Threading::SetEvent(done) };
            hot_spins = 2048;
        }
        if version >= 46 && owner.dispatch(arena, batches, audit.as_mut()) {
            // SAFETY: the paired owner inherited this event exclusively for
            // whole turns. Release of the slot is the result, not the wake.
            unsafe { windows_sys::Win32::System::Threading::SetEvent(done) };
            hot_spins = 2048;
        }
        if version >= 45 {
            planner.update(load);
        }
        if let Some(a) = audit.as_mut() {
            a.checkpoint()
        }
        if signal == 258 {
            continue;
        }
        batch.drain(batches, audit.as_mut());
        drain::<64>(pools, audit.as_mut(), 2, |job| {
            let Some(_fp) = MxcsrScope::enter(job[7]) else {
                return false;
            };
            work[job[4] as usize % 128].solve(job)
        });
        drain::<160>(traffic, audit.as_mut(), 3, lanes);
        drain::<1032>(upload, audit.as_mut(), 0, |buf| graph.accept(buf));
        drain::<72>(pages, audit.as_mut(), 1, |buf| graph.page(buf));
    }
}
pub fn run(version: u32) -> io::Result<()> {
    let words = WORDS
        + if version >= 39 { batch::WORDS } else { 0 }
        + if version >= 40 { COUNT * 3 } else { 0 }
        + audit::load_words(version)
        + audit::profile_words(version)
        + if version >= 48 {
            super::vehicle_resident::WORDS
        } else {
            0
        }
        + if version >= 46 {
            super::owner::WORDS
        } else {
            0
        };
    let args: Vec<_> = std::env::args()
        .skip(2)
        .map(|v| v.parse::<u32>().unwrap_or(0))
        .collect();
    if args.len() != 3 + usize::from(version >= 46) || args.contains(&0) {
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
            args.get(3).copied().unwrap_or(0) as HANDLE,
            version,
        );
        UnmapViewOfFile(view);
        result
    }
}
