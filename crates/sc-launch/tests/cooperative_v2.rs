//! Second independent executable, using interface v2.
const VERSION: u32 = 2;
fn original(x: u64) -> u64 {
    x * 3 + 1
}
#[path = "support/cooperating.rs"]
mod cooperating;
