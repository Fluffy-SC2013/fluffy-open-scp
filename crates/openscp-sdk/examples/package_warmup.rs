//! Offline warm-cache DBPF read experiment. No game launch or writes.
use openscp_sdk::{launch::LoadTrace, package::Package};

use std::{
    error::Error,
    fs::File,
    path::Path,
    time::{Duration, Instant},
};

fn read(
    path: &Path,
    mut trace: Option<&mut LoadTrace>,
) -> Result<(usize, Vec<u8>), Box<dyn Error>> {
    let package = Package::open(path)?;
    let mut payload = Vec::with_capacity(17 << 20);
    let mut bytes = 0;
    let mut count = 0;
    for entry in package
        .entries()
        .iter()
        .filter(|e| e.stored_len() > 0 && e.stored_len() <= 1 << 20)
        .take(4096)
    {
        let raw = package.read_raw(entry)?;
        payload.extend_from_slice(raw);
        if let Some(t) = trace.as_deref_mut() {
            t.record(entry.offset, entry.stored_len())?;
        }
        bytes += entry.stored_len();
        count += 1;
        if bytes >= 16 << 20 {
            break;
        }
    }
    if count == 0 {
        return Err("empty workload".into());
    }
    Ok((count, payload))
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: package_warmup <file.package>")?;
    let path = Path::new(&path);
    let meta = path.metadata()?;
    let revision = format!("{}-{:?}", meta.len(), meta.modified()?);
    let mut traces = Vec::new();
    let mut baseline = None;
    for _ in 0..2 {
        let mut trace = LoadTrace::new(revision.clone(), meta.len())?;
        let result = read(path, Some(&mut trace))?;
        if let Some(ref prior) = baseline {
            assert!(prior == &result);
        } else {
            baseline = Some(result);
        }
        traces.push(LoadTrace::decode(&trace.encode()?)?);
    }
    let plan = LoadTrace::plan(&traces, 2, 4 << 20)?;
    let warm = || -> std::io::Result<_> {
        let file = File::open(path)?;
        let current = file.metadata()?;
        let id = format!("{}-{:?}", current.len(), current.modified()?);
        plan.run(file, &id, 4 << 20, Duration::from_millis(100), || false)
    };
    println!("pair,arm,entries,bytes,warm_bytes,warm_us,total_us");
    for (pair, order) in ["osp", "spo", "pos", "pso", "ops", "sop"]
        .iter()
        .enumerate()
    {
        for arm in order.chars() {
            let start = Instant::now();
            let (result, report) = match arm {
                's' => {
                    let report = warm()?;
                    (read(path, None)?, Some(report))
                }
                'p' => std::thread::scope(|scope| -> Result<_, Box<dyn Error>> {
                    let worker = scope.spawn(warm);
                    let result = read(path, None)?;
                    Ok((result, Some(worker.join().map_err(|_| "worker panic")??)))
                })?,
                _ => (read(path, None)?, None),
            };
            let total = start.elapsed().as_micros();
            assert!(
                Some(&result) == baseline.as_ref(),
                "package contents changed"
            );
            let (bytes, us) = report.map_or((0, 0), |r| (r.bytes, r.elapsed.as_micros()));
            println!(
                "{pair},{arm},{},{},{bytes},{us},{total}",
                result.0,
                result.1.len()
            );
        }
    }
    Ok(())
}
