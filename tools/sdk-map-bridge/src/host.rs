//! Fixed-size C ABI for the x86 host. The host owns all slices, provides
//! aligned valid pointers and keeps output ranges disjoint from inputs.
use openscp_sdk::{
    resource::{
        clip,
        curve::{CurveCache, CurveInput, CurveSamples},
    },
    save::DecodedWindow,
};
use std::{
    cell::RefCell,
    slice,
    sync::atomic::{AtomicU32, Ordering},
};

static CURVE_EPOCH: AtomicU32 = AtomicU32::new(1);

pub(super) fn bump_curve_epoch() {
    CURVE_EPOCH.fetch_add(1, Ordering::Relaxed);
}

thread_local! {
    static CURVES:RefCell<(u32, CurveCache)>=RefCell::new((0, CurveCache::bounded()));
    static SLICES:RefCell<openscp_sdk::launch::CompletionSlices>=RefCell::new(Default::default());
}

#[unsafe(no_mangle)]
extern "C" fn sdk_completion_budget(phase: u32, budget: u32) -> u32 {
    SLICES
        .try_with(|s| s.borrow_mut().next(phase, budget))
        .unwrap_or(budget)
}
#[unsafe(no_mangle)]
extern "C" fn sdk_completion_finish(ms: u32) {
    let _ = SLICES.try_with(|s| {
        s.borrow_mut()
            .finish(std::time::Duration::from_millis(ms as u64))
    });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_curve8(
    key: *const [u32; 15],
    values: *mut [f32; 16],
    store: bool,
) -> bool {
    let k = unsafe { &*key };
    let input = CurveInput {
        controls: k[..12].try_into().unwrap(),
        length: k[12],
        offset: k[13],
        fp_mode: k[14],
    };
    let out = unsafe { &mut *values };
    let epoch = CURVE_EPOCH.load(Ordering::Relaxed);
    CURVES
        .try_with(|cache| {
            let mut guard = cache.borrow_mut();
            if guard.0 != epoch {
                guard.1 = CurveCache::bounded();
                guard.0 = epoch;
            }
            if store {
                guard.1.insert(
                    input,
                    CurveSamples {
                        distance: out[..8].try_into().unwrap(),
                        curvature: out[8..].try_into().unwrap(),
                    },
                );
                true
            } else if let Some(hit) = guard.1.get(&input) {
                out[..8].copy_from_slice(&hit.distance);
                out[8..].copy_from_slice(&hit.curvature);
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_clip_xy(
    a: *const [f32; 2],
    b: *const [f32; 2],
    points: *const [f32; 2],
    n: u32,
    lo: *mut f32,
    hi: *mut f32,
    edge: *mut u32,
) -> bool {
    let poly = unsafe { slice::from_raw_parts(points, n as usize) };
    let start = unsafe { *a };
    if b.is_null() {
        return clip::contains_xy(poly, start);
    }
    let (ok, x, y, e) = clip::segment_xy(start, unsafe { *b }, poly);
    unsafe {
        *lo = x;
        *hi = y;
        if let Some(i) = e {
            *edge = i as u32;
        }
    }
    ok
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_take_decoded(window: *mut DecodedWindow, out: *mut u8, n: u32) -> u32 {
    let w = unsafe { &mut *window };
    let bytes = w.take(n as usize);
    // The caller can supply uninitialized output storage.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    bytes.len() as u32
}

// Return zero to stop, one for drain only, two to pump before draining.
// The host owns the four slots, clock, manager locks and object lifetimes.
#[unsafe(no_mangle)]
extern "C" fn sdk_load_round(phase: u32, round: u32, ms: u32, stalled: u32) -> u32 {
    use openscp_sdk::launch::LoadBurst;
    if !LoadBurst::allowed(phase, round, std::time::Duration::from_millis(ms as u64)) {
        return 0;
    }
    if LoadBurst::pump_due(stalled) { 2 } else { 1 }
}
#[unsafe(no_mangle)]
extern "C" fn sdk_load_budget(phase: u32, ms: u32) -> u32 {
    openscp_sdk::launch::completion_budget_ms(phase, ms)
}
