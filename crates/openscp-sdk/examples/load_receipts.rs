//! Read an existing EA41 Infra log only. No game or worker is started.
//! Input: one complete non-rotated session and, optionally, a road cache directory.
use openscp_sdk::display::{ReceiptPoint, ReceiptWindow};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    time::UNIX_EPOCH,
};

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;
const GROUPS: [&str; 5] = ["upload", "page", "lane", "junction", "route"];
const LABELS: [&str; 10] = [
    "uploads",
    "pages",
    "lanes",
    "junctions",
    "routes",
    "worker_ticks",
    "frontier_calls",
    "local_pops",
    "adopted_pops",
    "taken",
];

fn n(v: &Value, k: &str) -> ResultOf<u64> {
    v[k].as_u64()
        .ok_or_else(|| format!("missing or invalid {k}").into())
}

fn point(v: &Value) -> ResultOf<ReceiptPoint<10>> {
    let tasks = &v["tasks"];
    let mut counters = [None; 10];
    let (mut time, mut total) = (0u64, 0u64);
    for (i, name) in GROUPS.iter().enumerate() {
        let t = &tasks[*name];
        let taken = n(t, "taken")?;
        let posts = n(t, "posted")?;
        if t["overflow"] != false
            || n(t, "timed")? != taken
            || taken.checked_add(n(t, "pending")?) != Some(posts)
            || n(t, "completed")?.checked_add(n(t, "rejected")?) != Some(taken)
        {
            return Err("inconsistent task ledger".into());
        }
        counters[i] = Some(posts);
        time = time
            .checked_add(n(t, "compute_ticks")?)
            .ok_or("timing overflow")?;
        total = total.checked_add(taken).ok_or("count overflow")?;
    }
    let route = &tasks["route"];
    if n(route, "ordinal")? != 1 {
        return Err("expected first worker".into());
    }
    if route["ledger_valid"] == true {
        counters[6] = Some(n(route, "frontier_calls")?);
        counters[7] = Some(n(route, "local_pops")?);
    }
    counters[5] = Some(time);
    counters[8] = Some(n(route, "accepted_pops")?);
    counters[9] = Some(total);
    Ok(ReceiptPoint {
        tick: n(v, "end_qpc")?,
        counters,
    })
}

// Separate wall-clock evidence. A surviving mesh is neither a count of all
// builds nor proof that this save owned it. No comparison with QPC timestamps.
fn mesh_evidence(dir: &Path, anchor: u128) -> ResultOf<Value> {
    let mut times = vec![];
    let (mut size, mut invalid) = (0u64, 0u64);
    for file in fs::read_dir(dir)? {
        let file = file?;
        if !file.file_type()?.is_file() || file.path().extension().is_none_or(|s| s != "mesh") {
            continue;
        }
        let meta = file.metadata()?;
        let wall = meta.modified()?.duration_since(UNIX_EPOCH)?.as_nanos();
        let Some(offset) = wall.checked_sub(anchor) else {
            continue;
        };
        if offset > 10_000_000_000 {
            continue;
        }
        if !(68..=65536).contains(&meta.len()) {
            invalid += 1;
            continue;
        }
        let buf = fs::read(file.path())?;
        if buf.len() as u64 != meta.len()
            || Sha256::digest(&buf[..buf.len() - 32])[..] != buf[buf.len() - 32..]
        {
            invalid += 1;
            continue;
        }
        times.push(offset as u64);
        size += meta.len();
    }
    Ok(
        json!({"source":"mtime relative to logger wall clock, not tied to save or QPC",
        "surviving_files":times.len(),"bytes":size,"first_ns":times.iter().min(),
        "last_ns":times.iter().max(),"invalid":invalid}),
    )
}

fn analyze(path: &Path, cache: Option<&Path>) -> ResultOf<Value> {
    let mut lines = BufReader::new(fs::File::open(path)?).lines();
    let first: Value = serde_json::from_str(&lines.next().ok_or("empty log")??)?;
    let hz = n(&first, "hz")?;
    let zero = n(&first, "start_qpc")?;
    let target = hz
        .checked_mul(10)
        .and_then(|x| zero.checked_add(x))
        .ok_or("invalid clock")?;
    if hz == 0 || first["reason"] != "start" || first["end_qpc"] != zero {
        return Err("no start".into());
    }
    let wall = first["session"]
        .as_str()
        .and_then(|v| v.split_once('-'))
        .ok_or("session")?
        .0
        .parse::<u128>()?;
    // The SDK stamps this once per owner process before creating the
    // first worker. It can predate this session. Never call it save selection.
    let owner_origin = first["play"]
        .as_str()
        .and_then(|s| s.split_once('-'))
        .ok_or("missing owner origin")?
        .1
        .parse::<u64>()?;
    let lead = zero
        .checked_sub(owner_origin)
        .ok_or("invalid owner clock")?;
    let mut window = ReceiptWindow::new(target);
    let mut frames = vec![];
    let mut stopped = false;
    let mut count = 0;
    let mut first_lane = None;
    let mut prev = zero;
    for row in std::iter::once(Ok(first.clone()))
        .chain(lines.map(|s| -> ResultOf<Value> { Ok(serde_json::from_str(&s?)?) }))
    {
        let v = row?;
        if stopped
            || v["v"] != 1
            || v["ea"] != 41
            || v["replay"] != false
            || v["play"] != first["play"]
            || v["session"] != first["session"]
            || v["start_qpc"] != zero
            || v["hz"] != hz
            || n(&v, "seq")? != count
            || n(&v, "skipped")? != 0
            || n(&v, "io_errors")? != 0
        {
            return Err("incomplete, mixed or non-game recording".into());
        }
        let p = point(&v)?;
        stopped = v["reason"] == "stop";
        if first_lane.is_none() && p.counters[2].is_some_and(|n| n > 0) {
            first_lane = Some([
                prev - zero,
                p.tick.checked_sub(zero).ok_or("time reversal")?,
            ]);
        }
        let include = window.bounds().is_none();
        window.push(p)?;
        if include {
            frames.push(json!({"at_ticks":p.tick-zero,"cumulative":p.counters,
                "active_calls":v["tasks"]["route"]["active_calls"]}));
        }
        if stopped
            && (v["tasks"]["route"]["ledger_valid"] != true
                || v["tasks"]["route"]["active_calls"] != 0)
        {
            return Err("unsettled owner".into());
        }
        count += 1;
        prev = p.tick;
    }
    if !stopped {
        return Err("missing clean stop".into());
    }
    let b = window
        .bounds()
        .ok_or("recording does not bracket ten seconds")?;
    let mesh = cache.map(|dir| mesh_evidence(dir, wall)).transpose()?;
    Ok(
        json!({"origin":"worker audit start, not save selection","hz":hz,"records":count,
        "owner_origin_lead_ticks":lead,
        "columns":LABELS,"samples":frames,"first_lane_interval_ticks":first_lane,
        "ten_second_bounds":{"at_ticks":[b.before.tick-zero,b.after.tick-zero],
            "lower":b.before.counters,"upper":b.after.counters},
        "mesh_wall_evidence":mesh,"selection_to_interactive_ms":null}),
    )
}

fn main() -> ResultOf<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !(1..=2).contains(&args.len()) {
        return Err("load_receipts Audit41.ndjson [road-cache-dir]".into());
    }
    let report = analyze(Path::new(&args[0]), args.get(1).map(Path::new))?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
