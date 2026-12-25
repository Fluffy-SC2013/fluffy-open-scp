use super::*;

fn window(sequence: u64) -> MetricWindow {
    MetricWindow {
        session: u64::MAX,
        producer: 3,
        sequence,
        stage: Stage::RoutePop,
        evidence: Evidence::OfflineReplay,
        duration_ns: 1_000_000,
        counters: WorkCounters::default(),
    }
}

#[test]
fn only_final_work_counts() {
    let mut c = WorkCounters::default();
    assert_eq!(c.adoption(), None);
    c.record(WorkBatch {
        adopted: Some(0),
        local: Some(0),
        ..Default::default()
    });
    assert_eq!(c.adoption(), None);
    c.record(WorkBatch {
        adopted: Some(9),
        local: Some(0),
        ..Default::default()
    });
    assert_eq!(c.adoption(), Some(1.0));
    c.record(WorkBatch {
        adopted: Some(0),
        local: Some(3),
        rejected: 7,
        fallback: true,
        elapsed_ns: None,
    });
    assert_eq!(c.adoption(), Some(0.75));
    c.record(WorkBatch {
        adopted: Some(2303),
        local: None,
        ..Default::default()
    });
    assert_eq!(c.adoption(), None);
    assert_eq!(c.incomplete, 1);
}

#[test]
fn overflow_invalidates_ratio() {
    let mut c = WorkCounters::default();
    let batch = WorkBatch {
        adopted: Some(u64::MAX),
        local: Some(u64::MAX),
        ..Default::default()
    };
    c.record(batch);
    assert_eq!(c.adoption(), Some(0.5));
    c.record(batch);
    assert_eq!(c.adoption(), None);
    assert!(c.overflow);
}

#[test]
fn loss_partial_write_retry_and_schema() {
    let mut log = MetricLog::new(2.try_into().unwrap());
    assert!(log.push(window(0)));
    assert!(log.push(window(1)));
    assert!(!log.push(window(2)));
    let mut short = [0u8; 9];
    assert!(log.drain_to(&mut short.as_mut_slice()).is_err());
    assert_eq!((log.pending(), log.unreported_losses()), (2, 1));
    let mut bytes = Vec::new();
    log.drain_to(&mut bytes).unwrap();
    assert_eq!((log.pending(), log.unreported_losses()), (0, 0));
    let rows: Vec<serde_json::Value> = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["session"], u64::MAX.to_string());
    assert_eq!(rows[0]["sequence"], 1);
    assert_eq!(rows[0]["v"], 1);
    assert_eq!(rows[0]["stage"], "RoutePop");
    assert_eq!(rows[0]["evidence"], "OfflineReplay");
    assert_eq!(rows[0]["lost_before"], 1);
    assert_eq!(rows[1]["lost_before"], 0);
    assert_eq!(rows[1]["sequence"], 2);
}

#[test]
fn duration_boundaries_and_missing_time() {
    let mut c = WorkCounters::default();
    for elapsed_ns in [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(3),
        Some(1 << 30),
        Some(1 << 31),
    ] {
        c.record(WorkBatch {
            elapsed_ns,
            ..Default::default()
        });
    }
    assert_eq!(&c.latency[..3], &[1, 1, 2]);
    assert_eq!(c.latency[31], 1);
    assert_eq!(c.slow, 1);
    assert_eq!(c.batches, 7);
}

#[test]
fn failed_flush_retains_batch() {
    struct Fail;
    impl Write for Fail {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush"))
        }
    }
    let mut log = MetricLog::new(1.try_into().unwrap());
    assert!(log.push(window(3)));
    assert!(log.drain_to(&mut Fail).is_err());
    assert_eq!(log.pending(), 1);
}
