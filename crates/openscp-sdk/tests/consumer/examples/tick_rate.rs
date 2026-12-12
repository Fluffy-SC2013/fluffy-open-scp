//! Read monotonic elapsed nanoseconds and simulated tick pairs from stdin.
use openscp_sdk::visual::timeline::{Snapshot, Timeline};
use std::{
    io::{self, BufRead},
    time::Duration,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut timeline: Option<Timeline<()>> = None;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let (ns, tick) = line.split_once(',').ok_or("expected elapsed_ns,tick")?;
        let sample = Snapshot {
            at: Duration::from_nanos(ns.parse()?),
            tick: tick.parse()?,
            value: (),
        };
        match &mut timeline {
            Some(t) => t.publish(sample)?,
            None => timeline = Some(Timeline::new(sample)),
        }
    }
    let rate = timeline
        .and_then(|t| t.ticks_per_second())
        .ok_or("need at least two samples")?;
    println!("{rate:.3} simulation ticks/s");
    Ok(())
}
