use openscp_sdk::resource::city::{self, Particle};
use openscp_sdk::resource::instance_lod::Policy;
#[path = "instance_lod.rs"]
mod instance_lod;

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_instance_lod(
    policy: &Policy,
    points: *const [f32; 4],
    out: *mut u8,
    count: u32,
) -> bool {
    if count == 0 || count > 262144 || points.is_null() || out.is_null() {
        return false;
    }
    unsafe {
        instance_lod::classify(
            policy,
            std::slice::from_raw_parts(points, count as usize),
            std::slice::from_raw_parts_mut(out, count as usize),
        )
    }
}

#[unsafe(no_mangle)]
extern "C" fn sdk_shadow_period(size: u32) -> u32 {
    city::shadow_period(size)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_group_vehicle_exits(
    incoming: *const u32,
    count: u32,
    directed: u32,
    scratch: *mut u32,
    keys: *mut u32,
) -> u32 {
    if count == 0
        || directed == 0
        || incoming.is_null()
        || keys.is_null()
        || scratch.is_null()
        || count as usize > isize::MAX as usize / 4
    {
        return 0;
    }
    // Owner supplies three disjoint numeric slices. The scratch bitmap
    // needs ceil(directed / 32) words and at most min(count, directed)
    // keys can be emitted. Never retain pointers to the owner's buffers.
    unsafe {
        city::group_vehicle_exits(
            std::slice::from_raw_parts(incoming, count as usize),
            directed,
            std::slice::from_raw_parts_mut(scratch, directed.div_ceil(32) as usize),
            std::slice::from_raw_parts_mut(keys, count.min(directed) as usize),
        )
        .unwrap_or(0) as u32
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_route_snapshot(links: *const [u32; 2], out: *mut [u32; 4], n: u32) {
    let links = unsafe { std::slice::from_raw_parts(links, n as usize) };
    for i in 0..2 * n {
        unsafe {
            out.add(i as usize).write(city::exits(i, links));
        }
    }
}
#[repr(C)]
struct Node {
    cost: f32,
    rank: i32,
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_route_sift(base: *mut *mut Node, n: u32, pos: u32, node: *mut Node) {
    if pos >= n || n > 1 << 24 {
        return;
    }
    unsafe {
        let end = city::sift(
            pos as usize,
            n as usize,
            (*node).cost,
            |i| (**base.add(i)).cost,
            |from, to| {
                let p = *base.add(from);
                *base.add(to) = p;
                (*p).rank = to as i32;
            },
        );
        *base.add(end) = node;
        (*node).rank = end as i32;
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_particle_expand(
    input: *mut Particle,
    ids: *const i32,
    out: *mut [u32; 36],
    n: u32,
) -> u32 {
    if n == 0 || n > 2048 {
        return 0;
    }
    unsafe {
        // Locked vertex buffers can be write-only, uninitialized memory.
        city::emit(
            &mut *input,
            |bit| ids.add(bit).read(),
            n as usize,
            |i, q| out.add(i).write(q),
        ) as u32
    }
}

#[unsafe(no_mangle)]
extern "C" fn sdk_agent_bucket(cache: &mut city::Divisor, id: u32, count: u32) -> u32 {
    cache.split(id, count).1
}
#[unsafe(no_mangle)]
extern "C" fn sdk_agent_share(
    cache: &mut city::Divisor,
    index: i32,
    count: i32,
    total: i32,
) -> i32 {
    cache.share(index, count, total)
}

// Consume a group in submission order. Stop exactly on the quad that
// filled the destination, even when it cleared the final mask bit.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_particle_group(
    input: *mut Particle,
    count: u32,
    ids: *const i32,
    out: *mut [u32; 36],
    capacity: u32,
) -> u32 {
    if count > 32 || capacity > 2046 || capacity == 0 {
        return 0;
    }
    let mut used = 0;
    for i in 0..count {
        unsafe {
            let particle = &mut *input.add(i as usize);
            used += city::emit(
                particle,
                |bit| ids.add(bit).read(),
                capacity as usize - used,
                |j, q| out.add(used + j).write(q),
            );
        }
        if used == capacity as usize {
            return (i << 16) | capacity;
        }
    }
    (count << 16) | used as u32
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ParticleSpan {
    base: *mut [u32; 36],
    count: u32,
}

// Spans describe already locked buffers in draw order. They need not be
// adjacent or share an allocation. Borrow only until this call returns.
// The caller validates the job once and passes the remaining suffix.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_particle_spans(
    input: *mut Particle,
    count: u32,
    ids: *const i32,
    spans: *const ParticleSpan,
    len: u32,
    first_offset: u32,
) -> u32 {
    if count > 32 || !(1..=1024).contains(&len) {
        return 0;
    }
    let mut next = 0;
    let mut offset = first_offset;
    let mut used = 0;
    for i in 0..count {
        let particle = unsafe { &mut *input.add(i as usize) };
        while particle.mask != 0 {
            if next == len {
                return (i << 16) | used;
            }
            let span = unsafe { spans.add(next as usize).read() };
            if span.count > 2046 || offset > span.count || span.base.is_null() {
                return (i << 16) | used;
            }
            let n = city::emit(
                particle,
                |bit| unsafe { ids.add(bit).read() },
                (span.count - offset) as usize,
                |j, q| unsafe { span.base.add(offset as usize + j).write(q) },
            ) as u32;
            used += n;
            offset += n;
            if offset == span.count {
                next += 1;
                offset = 0;
                // Preserve the native resume position even on an exact fit.
                if next == len {
                    return (i << 16) | used;
                }
            }
        }
    }
    (count << 16) | used
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_capture_links(
    roads: *const [u32; 7],
    out: *mut [u32; 2],
    start: u32,
    count: u32,
) -> u32 {
    city::capture_links(start as usize, count as usize, |i| unsafe {
        let links = roads.add(i).cast::<u32>().add(4).cast::<[u32; 2]>();
        out.add(i).write(links.read_unaligned());
    }) as u32
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_route_relax(
    arcs: *const city::Arc,
    count: u32,
    base: f32,
    current: f32,
    demand: i32,
    result: *mut city::Relaxed,
) {
    if count <= 4 {
        unsafe {
            result.write(city::relax(
                std::slice::from_raw_parts(arcs, count as usize),
                base,
                current,
                demand,
            ));
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_junction(
    rows: *const city::Approach,
    n: u32,
    reverse: bool,
    out: *mut city::Relaxed,
) -> bool {
    if !(1..=4).contains(&n) {
        return false;
    }
    unsafe {
        city::junction(
            std::slice::from_raw_parts(rows, n as usize),
            reverse,
            std::slice::from_raw_parts_mut(out, n as usize),
        )
    }
}

// Signed quotient and remainder retain the retail comparison for negative flows.
#[unsafe(no_mangle)]
extern "C" fn sdk_distribution(
    div: &mut city::Divisor,
    count: i32,
    total: i32,
    q: &mut i32,
    r: &mut i32,
) {
    (*q, *r) = div.distribution(count, total);
}
