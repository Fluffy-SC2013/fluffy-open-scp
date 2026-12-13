#![no_std]
#[path = "../../../crates/openscp-sdk/src/display/present.rs"]
mod present;

// The x86 host exclusively owns a zero-initialized Window during the call.
#[unsafe(no_mangle)]
pub extern "C" fn openscp_record(
    w: &mut present::Window,
    previous: u64,
    begin: u64,
    end: u64,
    hz: u64,
) -> u32 {
    w.record(previous, begin, end, hz) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn openscp_parts(
    parts: &mut present::Breakdown,
    previous: u64,
    begin: u64,
    scene: u64,
    last_cpu: u64,
    cpu: u64,
) {
    parts.record(
        previous,
        begin,
        (scene != 0).then_some(scene),
        (last_cpu != u64::MAX && cpu != u64::MAX).then_some((last_cpu, cpu)),
    );
}
