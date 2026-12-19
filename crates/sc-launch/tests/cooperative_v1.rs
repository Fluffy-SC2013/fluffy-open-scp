//! A separate compiled consumer with a different interface and calculation.
const VERSION: u32 = 1;
fn original(x: u64) -> u64 {
    x * 2
}
#[path = "support/cooperating.rs"]
mod cooperating;
