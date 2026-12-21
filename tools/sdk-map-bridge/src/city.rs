use openscp_sdk::resource::city::{self, Particle};
#[unsafe(no_mangle)]
extern "C" fn sdk_shadow_period(size: u32) -> u32 {
    city::shadow_period(size)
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
