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

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_frame_reconcile(
    out: *mut u32,
    size: u32,
    old: *const simulation::Contribution,
    n: u32,
    live: *const simulation::Contribution,
    m: u32,
) -> bool {
    if size == 0 || size > 32768 || n > 1048576 || m > 1048576 {
        return false;
    }
    unsafe {
        let before = if n == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(old, n as usize)
        };
        let now = if m == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(live, m as usize)
        };
        simulation::reconcile(
            std::slice::from_raw_parts_mut(out, size as usize),
            before,
            now,
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_clock_frame(
    input: &simulation::FrameInput,
    out: *mut simulation::FrameProgram,
) -> bool {
    let Some(program) = simulation::frame(*input) else {
        return false;
    };
    unsafe {
        out.write(program);
    }
    true
}
