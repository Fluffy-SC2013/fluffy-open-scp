use openscp_sdk::resource::native_load::{self, GeometryCache};
use std::{
    slice,
    sync::{LazyLock, Mutex},
};
#[unsafe(no_mangle)]
extern "C" fn sdk_texture_slots() -> u32 {
    native_load::TEXTURE_SLOTS
}
#[unsafe(no_mangle)]
extern "C" fn sdk_file_window() -> u32 {
    native_load::FILE_WINDOW
}
#[unsafe(no_mangle)]
extern "C" fn sdk_file_offset(start: u32, size: u32, at: u32) -> u32 {
    native_load::cursor(start, size, at).unwrap_or(u32::MAX)
}
// The high word of the existing geometry epoch identifies the save binding.
// Keep a read guard through the final copy, including the disk fallback.
pub(super) static SOURCE: std::sync::RwLock<u32> = std::sync::RwLock::new(0);
#[unsafe(no_mangle)]
extern "C" fn sdk_mesh_revision() -> u32 {
    SOURCE.read().map(|v| *v).unwrap_or(u32::MAX)
}
pub(super) fn forget_source() {
    sdk_mesh_clear();
    if let Ok(mut cache) = RELOAD.lock() {
        *cache = Default::default();
    }
}
static MESH: LazyLock<Mutex<GeometryCache>> = LazyLock::new(Default::default);
#[unsafe(no_mangle)]
extern "C" fn sdk_mesh_clear() {
    if let Ok(mut cache) = MESH.lock() {
        *cache = GeometryCache::default();
    }
}
#[repr(C)]
struct Span {
    ptr: *mut u8,
    len: u32,
}
#[repr(C)]
struct Geometry {
    epoch: u64,
    object: usize,
    kind: u32,
    key: Span,
    parts: [Span; 3],
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_mesh_io(raw: *mut Geometry, store: bool) -> bool {
    unsafe { sdk_mesh_bound(raw, store, 0) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_mesh_bound(raw: *mut Geometry, store: bool, bound: u32) -> bool {
    let m = unsafe { &mut *raw };
    let Ok(scope) = SOURCE.try_read() else {
        return false;
    };
    if m.epoch >> 32 != u64::from(*scope) {
        return false;
    }
    if m.parts
        .iter()
        .chain([&m.key])
        .any(|x| x.ptr.is_null() || x.len > 8 << 20)
    {
        return false;
    }
    let bytes = |s: &Span| unsafe { slice::from_raw_parts(s.ptr, s.len as usize) };
    let id = (m.object, m.kind != 0);
    {
        let Ok(mut cache) = MESH.try_lock() else {
            return false;
        };
        cache.reset(m.epoch);
        let key = bytes(&m.key);
        if store {
            return cache.insert(
                id,
                key,
                bytes(&m.parts[0]),
                bytes(&m.parts[1]),
                bytes(&m.parts[2]),
            );
        }
        let Some((v, i, g)) = cache.get(id, key) else {
            return false;
        };
        // The group span reports capacity. Compare only initialized bindings,
        // before touching any destination, including vertices and indices.
        if bound != 0
            && (bound > m.parts[2].len
                || bound as usize != g.len()
                || unsafe { slice::from_raw_parts(m.parts[2].ptr, bound as usize) } != g)
        {
            return false;
        }
        let parts = [v, i, g];
        if m.parts
            .iter()
            .zip(parts)
            .any(|(p, data)| data.len() > p.len as usize)
        {
            return false;
        }
        for (p, data) in m.parts.iter_mut().zip(parts) {
            unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), p.ptr, data.len()) };
            p.len = data.len() as u32;
        }
        true
    }
}

static RELOAD: LazyLock<Mutex<native_load::ReloadCache>> = LazyLock::new(Default::default);
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_mesh_reload(raw: *mut Geometry, store: bool) -> bool {
    let m = unsafe { &mut *raw };
    let Ok(scope) = SOURCE.try_read() else {
        return false;
    };
    if m.epoch >> 32 != u64::from(*scope) {
        return false;
    }
    if m.parts[..2]
        .iter()
        .chain([&m.key])
        .any(|x| x.ptr.is_null() || x.len > 8 << 20)
    {
        return false;
    }
    let Ok(mut cache) = RELOAD.try_lock() else {
        return false;
    };
    let bytes = |s: &Span| unsafe { slice::from_raw_parts(s.ptr, s.len as usize) };
    let key = bytes(&m.key);
    if store {
        let (v, i) = (bytes(&m.parts[0]), bytes(&m.parts[1]));
        let inserted = cache.insert(m.epoch, key, v, i);
        drop(cache);
        if inserted {
            crate::mesh_disk::store(key, v, i);
        }
        return inserted;
    }
    let record;
    let (v, i) = if let Some(pair) = cache.get(m.epoch, key) {
        pair
    } else {
        drop(cache);
        let Some((data, split)) = crate::mesh_disk::load(key) else {
            return false;
        };
        record = data;
        (&record[36..split], &record[split..])
    };
    if v.len() > m.parts[0].len as usize || i.len() > m.parts[1].len as usize {
        return false;
    }
    for (p, data) in m.parts.iter_mut().zip([v, i]) {
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), p.ptr, data.len()) };
        p.len = data.len() as u32;
    }
    true
}

use openscp_sdk::resource::draw::{self, State};
const _: () = assert!(std::mem::size_of::<State>() == 2856 * 4);
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_clear(s: *mut State) {
    unsafe { (*s).clear() }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_scalar(s: *mut State, index: u32, value: u32, commit: bool) -> bool {
    unsafe { (*s).scalar(index as usize, value, commit) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_vectors(
    s: *mut State,
    offset: u32,
    p: *const [u32; 4],
    n: u32,
    commit: bool,
) -> bool {
    unsafe {
        (*s).vectors(
            offset as usize,
            slice::from_raw_parts(p, n as usize),
            commit,
        )
    }
}
#[unsafe(no_mangle)]
extern "C" fn sdk_texture_budget(phase: u32, pending: u32) -> u32 {
    draw::texture_budget(phase, pending)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_dirty(
    s: *const State,
    offset: u32,
    p: *const [u32; 4],
    n: u32,
) -> u32 {
    let range = unsafe { (*s).dirty(offset as usize, slice::from_raw_parts(p, n as usize)) };
    ((range.start as u32) << 16) | range.len() as u32
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_uploads(
    s: *const State,
    offset: u32,
    p: *const [u32; 4],
    n: u32,
) -> u64 {
    let [a, b] = unsafe { (*s).uploads(offset as usize, slice::from_raw_parts(p, n as usize)) };
    let pack = |r: std::ops::Range<usize>| ((r.start as u64) << 16) | r.len() as u64;
    pack(a) | (pack(b) << 32)
}

const _: () = assert!(std::mem::size_of::<draw::Discrete>() == 165 * 4);
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_discrete(
    s: *mut draw::Discrete,
    base: u32,
    data: *const u32,
    n: u32,
    commit: bool,
) -> bool {
    unsafe {
        (*s).update(
            base as usize,
            slice::from_raw_parts(data, n as usize),
            commit,
        )
    }
}

const _: () = assert!(std::mem::size_of::<draw::Fixed>() == 205 * 4);
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_fixed(
    state: *mut draw::Fixed,
    key: u32,
    data: *const u32,
    n: u32,
    commit: bool,
) -> bool {
    unsafe {
        (*state).submit(
            key as usize,
            slice::from_raw_parts(data, n as usize),
            commit,
        )
    }
}

const _: () = assert!(std::mem::size_of::<draw::Raster>() == 44);
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_draw_raster(
    state: *mut draw::Raster,
    rect: bool,
    data: *const u32,
    commit: bool,
) -> bool {
    unsafe {
        (*state).update(
            rect,
            slice::from_raw_parts(data, if rect { 4 } else { 6 }),
            commit,
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_material(
    body: *const u32,
    n: u32,
    out: *mut u32,
    capacity: u32,
) -> u32 {
    unsafe {
        openscp_sdk::resource::material::material(
            slice::from_raw_parts(body, n as usize),
            slice::from_raw_parts_mut(out, capacity as usize),
        ) as u32
    }
}

use openscp_sdk::resource::material::{ShaderCache, material_profile};

#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_ocean_variant(
    body: *const u32, n: u32, out: *mut u32, capacity: u32, compact: bool,
) -> u32 {
    if n != 688 || body.is_null() || out.is_null() || capacity > 2048 {
        return 0;
    }
    unsafe {
        openscp_sdk::resource::material::ocean_variant(
            slice::from_raw_parts(body, n as usize),
            slice::from_raw_parts_mut(out, capacity as usize),
            compact,
        ) as u32
    }
}

#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_swell_variant(
    body: *const u32, n: u32, out: *mut u32, capacity: u32, compact: bool,
) -> u32 {
    if !matches!(n, 353 | 688) || body.is_null() || out.is_null() || capacity > 2048 {
        return 0;
    }
    unsafe {
        openscp_sdk::resource::material::swell_variant(
            slice::from_raw_parts(body, n as usize),
            slice::from_raw_parts_mut(out, capacity as usize),
            compact,
        ) as u32
    }
}

#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_facade_material(body: *const u32, n: u32, out: *mut u32, tier: u32) -> u32 {
    if body.is_null() || out.is_null() || !(1..=1496).contains(&n) || !(1..=3).contains(&tier) {
        return 0;
    }
    // The device adapter provides distinct aligned input and output arrays.
    openscp_sdk::resource::material::facade_material(
        unsafe { slice::from_raw_parts(body, n as usize) },
        unsafe { slice::from_raw_parts_mut(out, 2048) },
        tier as u8,
    ) as u32
}

#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_facade_reference(body: *const u32, n: u32, out: *mut u32) -> u32 {
    if body.is_null() || out.is_null() || !(1..=1496).contains(&n) {
        return 0;
    }
    openscp_sdk::resource::material::facade_reference(
        unsafe { slice::from_raw_parts(body, n as usize) },
        unsafe { slice::from_raw_parts_mut(out, 2048) },
    ) as u32
}

#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_selected_material(body: *const u32, n: u32, mask: u32) -> bool {
    if body.is_null() || !matches!(n, 190 | 353 | 653 | 688) {
        return false;
    }
    openscp_sdk::resource::material::selected_material(
        unsafe { slice::from_raw_parts(body, n as usize) }, mask & 1 != 0, mask & 2 != 0,
    )
}

#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_tree_depth(body: *mut u32, n: u32) -> bool {
    if body.is_null() || n == 0 || n > 440 {
        return false;
    }
    // Caller owns an aligned, bounded shader copy for this device creation.
    openscp_sdk::resource::material::correct_tree_depth(unsafe {
        slice::from_raw_parts_mut(body, n as usize)
    })
}
#[cfg(feature = "skyline-focus")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_focus_variant(
    body: *const u32, n: u32, out: *mut u32, capacity: u32, reference: bool,
) -> u32 {
    if !matches!(n, 40 | 184 | 257 | 84) || body.is_null() || out.is_null() || capacity > 2048 {
        return 0;
    }
    unsafe {
        openscp_sdk::resource::material::focus_variant(
            slice::from_raw_parts(body, n as usize),
            slice::from_raw_parts_mut(out, capacity as usize),
            reference,
        ) as u32
    }
}
#[cfg(feature = "skyline-photo")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_city_bloom(
    body: *const u32, n: u32, out: *mut u32, capacity: u32, focus: bool,
) -> u32 {
    if !matches!(n, 40 | 184) || body.is_null() || out.is_null() || capacity > 896 {
        return 0;
    }
    unsafe {
        openscp_sdk::resource::material::city_bloom(
            slice::from_raw_parts(body, n as usize),
            slice::from_raw_parts_mut(out, capacity as usize),
            focus,
        ) as u32
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_bloom_reference(
    body: *const u32, n: u32, out: *mut u32, capacity: u32,
) -> u32 {
    if !matches!(n, 40 | 184) || body.is_null() || out.is_null() || capacity > 2048 {
        return 0;
    }
    unsafe {
        openscp_sdk::resource::material::bloom_reference(
            slice::from_raw_parts(body, n as usize),
            slice::from_raw_parts_mut(out, capacity as usize),
        ) as u32
    }
}
#[unsafe(no_mangle)]
extern "C" fn sdk_material_candidate(n: u32) -> bool {
    openscp_sdk::resource::material::material_candidate(n as usize)
}
static SHADERS: LazyLock<Mutex<ShaderCache>> = LazyLock::new(Default::default);

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_material_cached(
    body: *const u32, n: u32, out: *mut u32, compact: bool, available_mb: u32,
) -> u32 {
    if n == 0 || n > 1496 { return 0; }
    let body = unsafe { slice::from_raw_parts(body, n as usize) };
    let mut words = [0u32; 2048];
    let size = match SHADERS.try_lock() {
        Ok(mut cache) => cache.compile(body, &mut words, compact, available_mb),
        Err(_) => material_profile(body, &mut words, compact),
    };
    if size != 0 {
        unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out, size) };
    }
    size as u32
}

#[unsafe(no_mangle)]
extern "C" fn sdk_trim_bridge_caches() {
    if let Ok(mut cache) = MESH.try_lock() {
        *cache = GeometryCache::default();
    }
    if let Ok(mut cache) = RELOAD.try_lock() {
        *cache = Default::default();
    }
    if let Ok(mut cache) = SHADERS.try_lock() {
        *cache = ShaderCache::default();
    }
    crate::host::bump_curve_epoch();
}
