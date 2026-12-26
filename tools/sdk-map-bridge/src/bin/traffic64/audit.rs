//! EA40 mailbox accounting. The owner publishes once per slot and cannot
//! repost until the previous completion. Only this worker writes the log.
use openscp_sdk::display::{AuditPipe, TaskTotals};
use std::{
    io::{self, Write},
    sync::atomic::{
        AtomicU32,
        Ordering::{Acquire, Relaxed},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
pub const COUNT: usize = 212;
// EA42 owner ledger: seqlock, padding, 96 cumulative numeric words.
// An overlapping publish yields an unknown sample, never a partial stage.
pub fn load_words(version: u32) -> usize {
    match version {
        42 => 2 + 96 * 2,
        43 => 2 + 192 * 2,
        _ => 0,
    }
}
fn load_frame(memory: &[AtomicU32], version: u32) -> Option<[u64; 192]> {
    let size = load_words(version);
    if size == 0 || memory.len() < size {
        return None;
    }
    let buf = &memory[memory.len() - size..];
    let seq = buf[0].load(Acquire);
    if seq == 0 || seq & 1 != 0 {
        return None;
    }
    let mut data = [0; 192];
    for (i, word) in data[..(size - 2) / 2].iter_mut().enumerate() {
        *word = u64::from(buf[2 + 2 * i].load(Relaxed))
            | (u64::from(buf[3 + 2 * i].load(Relaxed)) << 32);
    }
    std::sync::atomic::fence(Acquire);
    (seq == buf[0].load(Relaxed) && data[0] != 0).then_some(data)
}
const GROUPS: [(&str, usize, usize); 5] = [
    ("upload", 4, 1032),
    ("page", 32, 72),
    ("junction", 128, 64),
    ("lane", 32, 160),
    ("route", 16, super::batch::SLOT),
];
fn clock() -> u64 {
    let mut t = 0;
    // SAFETY: writable local output.
    unsafe { QueryPerformanceCounter(&mut t) };
    t as u64
}
#[derive(Clone, Copy, Default)]
struct Row {
    totals: TaskTotals,
    queued: [u64; 2],
    bad_shape: u64,
    last_rejected: Option<usize>,
    ack: u64,
    replaced: u64,
    ack_pops: u64,
    ready: u64,
}
impl Row {
    fn settle(&mut self, units: u32, state: u32) {
        match state {
            4 => {
                self.ack += 1;
                self.ack_pops += u64::from(units);
            }
            0 | 2 => self.replaced += 1,
            _ => self.ready += 1,
        }
    }
}
// x86 publishes only completed frontier debits. A read overlapping a
// dispatch is incomplete. The final stop has a quiescent producer.
#[derive(Clone, Copy, Default)]
struct Ledger {
    ordinal: u32,
    active: u32,
    local: u64,
    opaque: u64,
    calls: u64,
    valid: bool,
}
impl Ledger {
    fn read(memory: &[AtomicU32], before: u32) -> Self {
        let pair = |i: usize| {
            u64::from(memory[i].load(Relaxed)) | (u64::from(memory[i + 1].load(Relaxed)) << 32)
        };
        let mut row = Self {
            ordinal: memory[6].load(Relaxed),
            active: memory[7].load(Relaxed),
            local: pair(8),
            opaque: pair(10),
            calls: pair(12),
            valid: memory[14].load(Relaxed) == 1,
        };
        std::sync::atomic::fence(Acquire);
        row.valid &= row.ordinal != 0 && before & 1 == 0 && before == memory[15].load(Relaxed);
        row
    }
}
#[derive(Clone, Copy)]
struct Frame {
    version: u32,
    ledger: Ledger,
    load: Option<[u64; 192]>,
    owner: u32,
    run: u64,
    replay: bool,
    rows: [Row; 5],
    seq: u64,
    start: u64,
    end: u64,
    hz: u64,
    reason: &'static str,
}
impl Frame {
    fn encode(&self, out: &mut Vec<u8>, id: &str, skipped: u64, errors: u64) -> io::Result<()> {
        write!(
            out,
            r#"{{"v":1,"ea":{},"play":"{}-{}","replay":{},"session":"{id}","seq":{},"reason":"{}","start_qpc":{},"end_qpc":{},"hz":{},"skipped":{skipped},"io_errors":{errors},"tasks":{{"#,
            self.version,
            self.owner,
            self.run,
            self.replay,
            self.seq,
            self.reason,
            self.start,
            self.end,
            self.hz
        )?;
        for (i, r) in self.rows.iter().enumerate() {
            let t = &r.totals;
            let pending = r.queued.iter().map(|m| m.count_ones() as u64).sum::<u64>();
            let taken = t.completed.saturating_add(t.rejected);
            if i > 0 {
                out.push(b',');
            }
            write!(
                out,
                concat!(
                    r#""{}":{{"posted":{},"taken":{},"completed":{},"rejected":{},"invalid_size":{},"invalid_input":{},"last_reject_slot":{},"#,
                    r#""pending":{},"pending_mask":"{:016x}{:016x}","timed":{},"queue_ticks":{},"compute_ticks":{},"max_queue_ticks":{},"max_compute_ticks":{},"overflow":{}"#
                ),
                GROUPS[i].0,
                taken.saturating_add(pending),
                taken,
                t.completed,
                t.rejected,
                r.bad_shape,
                t.rejected.saturating_sub(r.bad_shape),
                r.last_rejected.map_or("null".into(), |v| v.to_string()),
                pending,
                r.queued[1],
                r.queued[0],
                t.timed,
                t.wait_ticks,
                t.work_ticks,
                t.max_wait_ticks,
                t.max_work_ticks,
                t.overflow
            )?;
            if matches!(i, 2 | 4) {
                write!(
                    out,
                    r#","accepted":{},"replaced":{},"awaiting_ack":{}"#,
                    r.ack, r.replaced, r.ready
                )?;
            }
            if i == 4 {
                write!(
                    out,
                    r#","computed_pops":{},"accepted_pops":{}"#,
                    t.units, r.ack_pops
                )?;
            }
            if i == 4 && self.version >= 41 {
                let l = self.ledger;
                write!(
                    out,
                    r#","ordinal":{},"ledger_valid":{},"active_calls":{},"frontier_calls":{},"local_pops":{},"stock_fallbacks":{}"#,
                    l.ordinal, l.valid, l.active, l.calls, l.local, l.opaque
                )?;
            }
            out.push(b'}');
        }
        out.push(b'}');
        if self.version >= 42 {
            if let Some(words) = &self.load {
                write!(out, r#","load42":{:?}"#, &words[..96])?;
                if self.version == 43 {
                    write!(out, r#","load43":{:?}"#, &words[96..])?;
                }
            } else {
                out.extend_from_slice(br#","load42":null"#);
            }
        }
        out.extend_from_slice(b"}\n");
        Ok(())
    }
}

fn write_session(version: u32, frames: impl Iterator<Item = (u64, Frame)>) {
    let Some(root) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let root = std::path::PathBuf::from(root)
        .join("OpenSCP")
        .join(format!("Audit{version}"));
    let id = format!(
        "{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        std::process::id()
    );
    let mut file = None;
    let mut data = Vec::with_capacity(4096);
    let mut errors = 0;
    let mut bytes = 0;
    let mut segment = 0u64;
    for (skipped, s) in frames {
        data.clear();
        if s.encode(&mut data, &id, skipped, errors).is_err() {
            continue;
        }
        let result = (|| -> io::Result<()> {
            if file.is_none() || bytes >= 8 * 1024 * 1024 {
                std::fs::create_dir_all(&root)?;
                segment += 1;
                file = Some(std::fs::File::create_new(
                    root.join(format!("{id}-{segment:05}.ndjson")),
                )?);
                bytes = 0;
            }
            let out = file.as_mut().unwrap();
            out.write_all(&data)?;
            bytes += data.len();
            out.flush()
        })();
        if result.is_err() {
            file = None;
            errors += 1;
        }
    }
}

pub struct Audit<'a> {
    memory: &'a [AtomicU32],
    stamps: &'a [AtomicU32],
    current: Frame,
    open: [Option<u32>; COUNT],
    pipe: AuditPipe<Frame>,
    done: std::sync::mpsc::Receiver<()>,
}
impl<'a> Audit<'a> {
    pub fn new(memory: &'a [AtomicU32], stamps: &'a [AtomicU32], version: u32) -> Option<Self> {
        if stamps.len() != COUNT * 3 {
            return None;
        }
        let mut hz = 0;
        // SAFETY: writable local output.
        if unsafe { QueryPerformanceFrequency(&mut hz) } == 0 || hz <= 0 {
            return None;
        }
        let start = clock();
        let (pipe, stream) = AuditPipe::bounded(8.try_into().unwrap());
        let (tx, done) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("traffic-log".into())
            .spawn(move || {
                write_session(version, stream);
                let _ = tx.send(());
            })
            .ok()?;
        let mut audit = Self {
            memory,
            stamps,
            current: Frame {
                version,
                load: None,
                ledger: Ledger {
                    ordinal: memory[6].load(Relaxed),
                    ..Default::default()
                },
                owner: memory[2].load(Relaxed),
                run: memory[3].load(Relaxed) as u64 | ((memory[4].load(Relaxed) as u64) << 32),
                replay: memory[5].load(Relaxed) != 0,
                rows: [Row::default(); 5],
                seq: 0,
                start,
                end: start,
                hz: hz as u64,
                reason: "start",
            },
            open: [None; COUNT],
            pipe,
            done,
        };
        audit.pipe.publish(audit.current);
        Some(audit)
    }
    fn stamp(&self, id: usize) -> (u64, u32) {
        let s = &self.stamps[id * 3..];
        (
            s[0].load(Relaxed) as u64 | ((s[1].load(Relaxed) as u64) << 32),
            s[2].load(Relaxed),
        )
    }
    fn snapshot(&self, end: u64, reason: &'static str) -> Frame {
        let before = self.memory[15].load(Acquire);
        let mut snap = self.current;
        snap.end = end;
        snap.reason = reason;
        snap.seq += 1;
        let mut off = 16;
        let mut id = 0;
        for (i, (_, count, width)) in GROUPS.iter().copied().enumerate() {
            let r = &mut snap.rows[i];
            for n in 0..count {
                let state = self.memory[off].load(Acquire);
                if state == 1 {
                    r.queued[n / 64] |= 1 << (n % 64);
                }
                if let Some(units) = self.open[id] {
                    match state {
                        1 => r.settle(units, self.stamp(id).1),
                        0 | 4 => r.settle(units, state),
                        _ => r.ready += 1,
                    }
                }
                off += width;
                id += 1;
            }
        }
        if snap.version >= 42 {
            snap.load = load_frame(self.memory, snap.version);
        }
        if snap.version >= 41 {
            snap.ledger = Ledger::read(self.memory, before);
        }
        snap
    }
    pub fn checkpoint(&mut self) {
        let now = clock();
        if now.saturating_sub(self.current.end) >= self.current.hz {
            self.pipe.publish(self.snapshot(now, "interval"));
            self.current.seq += 1;
            self.current.end = now;
        }
    }
    pub fn finish(self, reason: &'static str) {
        let tail = self.snapshot(clock(), reason);
        self.pipe.finish(tail);
        let _ = self.done.recv_timeout(Duration::from_millis(750));
    }
}

pub struct Task<'a, 'b> {
    audit: Option<&'a mut Audit<'b>>,
    group: usize,
    index: usize,
    start: u64,
}
impl<'a, 'b> Task<'a, 'b> {
    pub fn begin(audit: Option<&'a mut Audit<'b>>, group: usize, index: usize) -> Self {
        let start = if audit.is_some() { clock() } else { 0 };
        Self {
            audit,
            group,
            index,
            start,
        }
    }
    // Called while ownership is still with the worker, before release.
    pub fn end(self, result: Option<u32>, invalid_size: bool) {
        let Some(a) = self.audit else { return };
        let end = clock();
        let id = [0, 4, 36, 164, 196][self.group] + self.index;
        let (sent, prior) = a.stamp(id);
        let row = &mut a.current.rows[self.group];
        if let Some(units) = a.open[id].take() {
            row.settle(units, prior);
        }
        if matches!(self.group, 2 | 4) {
            a.open[id] = result;
        }
        let timing = if sent > 0 && self.start >= sent && end >= self.start {
            Some((self.start - sent, end - self.start))
        } else {
            None
        };
        row.totals.record(result.map(u64::from), timing);
        if result.is_none() {
            row.last_rejected = Some(self.index);
            row.bad_shape += u64::from(invalid_size);
        }
    }
}

#[cfg(test)]
mod ledger_tests {
    use super::*;
    #[test]
    fn load_receipt_requires_a_complete_publication() {
        const LOAD_WORDS: usize = 386;
        let m = [const { AtomicU32::new(0) }; LOAD_WORDS];
        assert!(load_frame(&m[..LOAD_WORDS - 1], 43).is_none());
        m[2].store(9, Relaxed);
        m[3].store(4, Relaxed);
        assert!(load_frame(&m, 43).is_none());
        m[0].store(1, Relaxed);
        assert!(load_frame(&m, 43).is_none());
        m[0].store(2, Relaxed);
        m[385].store(3, Relaxed);
        assert_eq!(load_frame(&m, 43).unwrap()[191], 3u64 << 32);
        assert_eq!(load_frame(&m[..194], 42).unwrap()[191], 0);
        assert_eq!(load_frame(&m, 43).unwrap()[0], (4u64 << 32) | 9);
    }

    #[test]
    fn cross_word_and_interrupted_dispatch() {
        let m = [const { AtomicU32::new(0) }; 16];
        for (i, v) in [(6, 1), (8, 19), (9, 2), (10, 3), (14, 1), (15, 4)] {
            m[i].store(v, Relaxed);
        }
        let v = Ledger::read(&m, 4);
        assert!(v.valid);
        assert_eq!(v.local, (2u64 << 32) + 19);
        assert_eq!(v.opaque, 3);
        assert!(!Ledger::read(&m, 2).valid);
        m[15].store(5, Relaxed);
        assert!(!Ledger::read(&m, 5).valid);
        m[14].store(2, Relaxed);
        m[15].store(6, Relaxed);
        assert!(!Ledger::read(&m, 6).valid);
    }
}
