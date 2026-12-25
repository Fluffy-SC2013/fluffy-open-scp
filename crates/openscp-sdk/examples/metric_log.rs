//! Independent synthetic workload. Stdout is NDJSON, stderr is the microbenchmark.
use openscp_sdk::display::{Evidence, MetricLog, MetricWindow, Stage, WorkBatch, WorkCounters};
use std::{hint::black_box, io, time::Instant};

fn main() -> io::Result<()> {
    let mut log = MetricLog::new(9.try_into().unwrap());
    let mut timings = [0u64; 9];
    const N: u64 = 1_000_000;
    for (index, duration) in timings.iter_mut().enumerate() {
        let mut counters = WorkCounters::default();
        let start = Instant::now();
        for i in 0..N {
            counters.record(black_box(WorkBatch {
                adopted: Some(3),
                local: Some(1),
                rejected: 0,
                fallback: false,
                elapsed_ns: Some(i % 5000),
            }));
        }
        black_box(&counters);
        *duration = start.elapsed().as_nanos() as u64;
        assert_eq!(counters.adoption(), Some(0.75));
        assert!(log.push(MetricWindow {
            session: 1,
            producer: 0,
            sequence: index as u64,
            stage: Stage::RoutePop,
            evidence: Evidence::Synthetic,
            duration_ns: *duration,
            counters,
        }));
    }
    timings.sort_unstable();
    eprintln!(
        "synthetic median {:.2} ns/batch including input generation",
        timings[4] as f64 / N as f64
    );
    log.drain_to(&mut io::stdout().lock())
}
