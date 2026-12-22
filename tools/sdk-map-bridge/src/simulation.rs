use openscp_sdk::resource::simulation;
use std::ffi::c_void;
#[unsafe(no_mangle)]
extern "C" fn sdk_sim_frame(
    n: u32,
    ctx: *mut c_void,
    step: extern "C" fn(*mut c_void, u32, bool) -> bool,
) -> bool {
    simulation::schedule(n, |i, last| step(ctx, i, last))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_sim_bins(
    out: *mut u32,
    count: u32,
    bins: *const u8,
    n: u32,
    global: bool,
) -> bool {
    let dst = unsafe { std::slice::from_raw_parts_mut(out, count as usize) };
    simulation::accumulate(
        dst,
        n as usize,
        |i| unsafe {
            let p = bins.add(i * 12);
            (
                p.cast::<i16>().read_unaligned(),
                p.add(4).cast::<u32>().read_unaligned(),
            )
        },
        global,
    )
}
