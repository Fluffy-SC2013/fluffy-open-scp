//! Synchronous Win32 calls. The adapter checks layouts and exclusivity before
//! lending the SDK the active elements. No engine pointer survives a call.
use super::simulation::{self, LocalResourcePlan, MapLayer, MoodInterval, PipeTimers};
use std::slice;

#[repr(C)]
struct Column {
    data: *mut i32,
    capacity: i32,
    input: i32,
    output: i32,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_rule_cells(
    columns: *const Column,
    n: usize,
    cells: usize,
    totals: *mut [i64; 4],
) -> bool {
    if !matches!(n, 1 | 2 | 4) {
        return false;
    }
    let mut layers = std::array::from_fn::<_, 4, _>(|i| {
        if i >= n {
            return MapLayer {
                values: &mut [],
                sum: 0,
                modifications: 0,
                capacity: 0,
                input: 0,
                output: 0,
            };
        }
        // All used columns have disjoint, aligned buffers of exactly cells elements.
        let c = unsafe { &*columns.add(i) };
        MapLayer {
            values: unsafe { slice::from_raw_parts_mut(c.data, cells) },
            sum: 0,
            modifications: 0,
            capacity: c.capacity,
            input: c.input,
            output: c.output,
        }
    });
    let Some(changes) = simulation::apply_cell_rule_wide(&mut layers[..n]) else {
        return false;
    };
    unsafe {
        *totals = changes;
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_rule_index(
    entries: *const [u32; 2],
    count: usize,
    id: u32,
    hint: *mut usize,
) -> i32 {
    if count == 0 {
        return -1;
    }
    unsafe {
        LocalResourcePlan::resolve_sorted(slice::from_raw_parts(entries, count), id, &mut *hint)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_rule_mood(flags: *const u32, count: usize, position: f32) -> u32 {
    // Read just the three fields of interest in each 24-byte segment flag.
    simulation::path_mood_iter(
        (0..count).map(|i| unsafe {
            let f = flags.add(i * 6);
            MoodInterval {
                id: *f.add(1),
                start: f32::from_bits(*f.add(2)),
                end: f32::from_bits(*f.add(3)),
            }
        }),
        position,
    )
}

#[repr(C)]
struct Timer {
    pool: i32,
    time: f32,
}

#[repr(C)]
struct Span {
    start: *mut Timer,
    len: usize,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_rule_timers(active: *const Span, count: usize, elapsed: f32) {
    // One span per non-empty point in slot order. Never coalesce steps.
    for s in unsafe { slice::from_raw_parts(active, count) } {
        let timers = unsafe { slice::from_raw_parts_mut(s.start, s.len) };
        PipeTimers::advance_span(timers.iter_mut().map(|t| &mut t.time), elapsed);
    }
}
