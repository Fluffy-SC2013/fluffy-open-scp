//! External presentation for a windowed SimCity session.
#[cfg(windows)]
#[path = "lens/mod.rs"]
mod lens;
#[cfg(windows)]
fn main() {
    if let Err(e) = lens::run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only");
}
