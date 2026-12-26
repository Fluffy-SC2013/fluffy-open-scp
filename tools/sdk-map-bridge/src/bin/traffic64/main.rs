//! Windows x64 private worker (offline pipe or EA37 anonymous section). No game access, polling or rendering.
#[cfg(all(windows, target_arch = "x86_64"))]
mod audit;
#[cfg(all(windows, target_arch = "x86_64"))]
mod batch;
#[cfg(all(windows, target_arch = "x86_64"))]
mod lanes;
#[cfg(all(windows, target_arch = "x86_64"))]
mod live;
#[cfg(all(windows, target_arch = "x86_64"))]
mod owner;
#[cfg(all(windows, target_arch = "x86_64"))]
mod route;
#[cfg(all(windows, target_arch = "x86_64"))]
mod schedule;
#[cfg(all(windows, target_arch = "x86_64"))]
mod service;
#[cfg(all(windows, target_arch = "x86_64"))]
mod storage;
#[cfg(all(windows, target_arch = "x86_64"))]
mod vehicle;
#[cfg(all(windows, target_arch = "x86_64"))]
mod vehicle_resident;
#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    std::process::exit(64)
}
#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> std::io::Result<()> {
    use std::io::{ErrorKind, Read, Write};
    if std::env::args().nth(1).as_deref() == Some("--ea37") {
        return live::run(37);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea39") {
        return live::run(39);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea40") {
        return live::run(40);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea49") {
        return live::run(49);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea48") {
        return live::run(48);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea47") {
        return live::run(47);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea46") {
        return live::run(46);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea45") {
        return live::run(45);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea44") {
        return live::run(44);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea43") {
        return live::run(43);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea42") {
        return live::run(42);
    }
    if std::env::args().nth(1).as_deref() == Some("--ea41") {
        return live::run(41);
    }
    let mut input = std::io::stdin().lock();
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    let mut state = service::Service::default();
    loop {
        let mut header = [0; 28];
        if input.read(&mut header[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut header[1..])?;
        let mut r = service::Reader(&header[4..]);
        let op = r.word().unwrap();
        let epoch = r.wide().unwrap();
        let seq = r.wide().unwrap();
        let bytes = r.n().unwrap();
        if &header[..4] != b"RT64" || bytes > 64 << 20 || !bytes.is_multiple_of(4) {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut payload = vec![0; bytes];
        input.read_exact(&mut payload)?;
        let response = state.apply(op, epoch, seq, &payload);
        let status = if response.is_some() { 0u32 } else { 1u32 };
        let words = response.unwrap_or_default();
        header[4..8].copy_from_slice(&status.to_le_bytes());
        header[24..28].copy_from_slice(&((words.len() * 4) as u32).to_le_bytes());
        output.write_all(&header)?;
        for word in words {
            output.write_all(&word.to_le_bytes())?
        }
        output.flush()?;
    }
}
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests;
