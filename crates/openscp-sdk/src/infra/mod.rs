//! Owner-local work accounting. No global recorder, clock, filesystem or worker.
use std::collections::VecDeque;
use std::io::{self, Write};

/// The unit is fixed by stage. Never combine units across stages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    /// Decompressed output bytes.
    SaveDecode,
    /// Particle updates.
    ParticleUpdate,
    /// Processed vertices.
    VertexProcess,
    /// Actual frontier pops contributing to the selected result.
    RoutePop,
}

/// Provenance must be explicit even for zero-work windows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Evidence {
    ExistingReceipt,
    OfflineReplay,
    Synthetic,
}

/// One completed batch. Unknown and measured zero have distinct meanings.
/// Rejected speculative work never enters the denominator.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkBatch {
    pub adopted: Option<u64>,
    /// Includes all actual fallback work, exactly once.
    pub local: Option<u64>,
    pub rejected: u64,
    pub fallback: bool,
    /// End-to-end time provided by the caller, in nanoseconds.
    pub elapsed_ns: Option<u64>,
}

/// One owner per accumulator. Rotate using std::mem::take at a batch boundary.
#[derive(Clone, Debug, Default)]
pub struct WorkCounters {
    batches: u64,
    adopted: u64,
    local: u64,
    rejected: u64,
    fallbacks: u64,
    incomplete: u64,
    elapsed_ns: u64,
    // Bucket 0 is zero, i>0 covers [2^(i-1), 2^i) ns.
    latency: [u64; 32],
    slow: u64,
    overflow: bool,
}

impl WorkCounters {
    /// No allocation, locks, timestamp reads, formatting or I/O.
    #[inline]
    pub fn record(&mut self, batch: WorkBatch) {
        let mut add = |target: &mut u64, value: u64| {
            let (sum, overflow) = target.overflowing_add(value);
            self.overflow |= overflow;
            *target = if overflow { u64::MAX } else { sum };
        };
        add(&mut self.batches, 1);
        add(&mut self.adopted, batch.adopted.unwrap_or_default());
        add(&mut self.local, batch.local.unwrap_or_default());
        add(
            &mut self.incomplete,
            u64::from(batch.adopted.is_none() || batch.local.is_none()),
        );
        add(&mut self.rejected, batch.rejected);
        add(&mut self.fallbacks, u64::from(batch.fallback));
        if let Some(ns) = batch.elapsed_ns {
            add(&mut self.elapsed_ns, ns);
            let bucket = (u64::BITS - ns.leading_zeros()) as usize;
            add(self.latency.get_mut(bucket).unwrap_or(&mut self.slow), 1);
        }
    }

    /// Fraction of completed work adopted within this window, never extrapolated.
    pub fn adoption(&self) -> Option<f64> {
        let total = u128::from(self.adopted) + u128::from(self.local);
        (self.incomplete == 0 && !self.overflow && total != 0)
            .then(|| self.adopted as f64 / total as f64)
    }
}

/// Sequence numbers increase per (session, producer, stage, evidence).
#[derive(Clone, Debug)]
pub struct MetricWindow {
    pub session: u64,
    pub producer: u32,
    pub sequence: u64,
    pub stage: Stage,
    pub evidence: Evidence,
    pub duration_ns: u64,
    pub counters: WorkCounters,
}

impl MetricWindow {
    fn encode(&self, out: &mut Vec<u8>, lost: u64) -> io::Result<()> {
        let c = &self.counters;
        writeln!(
            out,
            concat!(
                r#"{{"v":1,"session":"{}","producer":{},"sequence":{},"stage":"{:?}","evidence":"{:?}","#,
                r#""duration_ns":{},"batches":{},"adopted":{},"local":{},"rejected":{},"fallback_batches":{},"#,
                r#""incomplete":{},"overflow":{},"elapsed_ns":{},"ns_buckets":{:?},"ns_ge_2p31":{},"lost_before":{}}}"#
            ),
            self.session,
            self.producer,
            self.sequence,
            self.stage,
            self.evidence,
            self.duration_ns,
            c.batches,
            c.adopted,
            c.local,
            c.rejected,
            c.fallbacks,
            c.incomplete,
            c.overflow,
            c.elapsed_ns,
            c.latency,
            c.slow,
            lost
        )
    }
}

/// Single-owner FIFO. Allocate once before use. Hosts can swap two buffers and
/// drain the inactive buffer outside latency-sensitive work.
pub struct MetricLog {
    pending: VecDeque<MetricWindow>,
    limit: usize,
    lost: u64,
    line: Vec<u8>,
}

impl MetricLog {
    pub fn new(limit: std::num::NonZeroUsize) -> Self {
        Self {
            pending: VecDeque::with_capacity(limit.get()),
            limit: limit.get(),
            lost: 0,
            line: Vec::with_capacity(1536),
        }
    }

    /// Returns false if the oldest window was evicted.
    #[must_use]
    pub fn push(&mut self, window: MetricWindow) -> bool {
        let full = self.pending.len() == self.limit;
        if full {
            self.pending.pop_front();
            self.lost = self.lost.saturating_add(1);
        }
        self.pending.push_back(window);
        !full
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub fn unreported_losses(&self) -> u64 {
        self.lost
    }

    /// Cold path. Retain the entire batch on error. Retry in a fresh segment
    /// and deduplicate by window identity after a partial write or flush error.
    pub fn drain_to(&mut self, writer: &mut impl Write) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        for (i, window) in self.pending.iter().enumerate() {
            self.line.clear();
            window.encode(&mut self.line, if i == 0 { self.lost } else { 0 })?;
            writer.write_all(&self.line)?;
        }
        writer.flush()?;
        self.pending.clear();
        self.lost = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

mod tandem;
pub use tandem::Tandem;

mod audit;
pub use audit::{AuditPipe, TaskTotals};

mod receipt;
pub use receipt::{ReceiptBounds, ReceiptPoint, ReceiptWindow};
