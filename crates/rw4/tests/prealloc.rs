//! 预分配回归防护：用计数全局分配器记录单次最大分配请求。
//!
//! macOS / Linux 会 overcommit，按伪造计数预分配的巨大 `Vec` 不一定立即失败，
//! 仅断言 `Err` 无法发现回归；此处同时断言最大单次分配远小于 1 MiB。
//! 全部场景放在同一个 `#[test]` 内顺序执行，避免并行测试互相污染峰值。

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use rw4::{Error, Rw4File, SectionType, build_file, writer_section};

struct PeakAlloc;

static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: 全部委托给 `System`，仅额外记录请求大小。
unsafe impl GlobalAlloc for PeakAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        PEAK.fetch_max(new_size, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: PeakAlloc = PeakAlloc;

const LIMIT: usize = 1 << 20;

/// 运行 `f` 并返回其结果与期间最大单次分配字节数。
fn peak_during<T>(f: impl FnOnce() -> T) -> (T, usize) {
    PEAK.store(0, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst))
}

fn patch_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

/// 0x98 之后首个 `marker` 头部块的字节偏移。
fn header_block_offset(data: &[u8], marker: u32) -> usize {
    assert!(data.len() >= 0x9c);
    (0x98..=data.len() - 4)
        .step_by(4)
        .find(|&i| read_u32(data, i) == marker)
        .expect("header block marker present")
}

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// VertexFormat → VertexArray → Blob(顶点) → Blob(三角形) → TriangleArray → Mesh。
fn mesh_file(vertex_count: u32) -> Vec<u8> {
    // 0 个组件、stride 0 的 VertexFormat（stride 以 BE 存储，0 不受影响）
    let vertex_format = vec![0u8; 24];
    let vertex_array = le(&[0, 0, 0, vertex_count, 8, 0, 2]);
    let triangle_blob = [0u16, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    let triangle_array = le(&[0, 0, 3, 8, 101, 4, 3]);
    let mesh = le(&[40, 4, 4, 1, 1, 0, 3, 0, vertex_count, 1]);
    let specs = vec![
        writer_section(SectionType::VERTEX_FORMAT, vertex_format),
        writer_section(SectionType::VERTEX_ARRAY, vertex_array),
        writer_section(SectionType::BLOB, Vec::new()),
        writer_section(SectionType::BLOB, triangle_blob),
        writer_section(SectionType::TRIANGLE_ARRAY, triangle_array),
        writer_section(SectionType::MESH, mesh),
    ];
    build_file(1, &specs, &[])
}

#[test]
fn malformed_counts_never_trigger_large_allocations() {
    let valid = mesh_file(0);
    let file = Rw4File::parse(&valid).expect("baseline parses");
    let begin = file.section_index_begin();

    // ---- 巨大 section_type_count ----
    let count_at = header_block_offset(&valid, 0x10_005) + 4;
    for huge in [u32::MAX, 0x1000_0000] {
        let mut data = valid.clone();
        patch_u32(&mut data, count_at, huge);
        let (result, peak) = peak_during(|| Rw4File::parse(&data).map(drop));
        assert!(
            matches!(result, Err(Error::Truncated { .. })),
            "type count {huge:#x}: {result:?}"
        );
        assert!(peak < LIMIT, "type count {huge:#x}: peak alloc {peak} B");
    }

    // ---- 巨大 section_count（H173/H174 同步修补，走到 section 循环）----
    let block = header_block_offset(&valid, 0x10_007);
    let fixups = read_u32(&valid, block + 4);
    let huge: u32 = 0x0100_0000;
    let mut data = valid.clone();
    patch_u32(&mut data, 32, huge);
    patch_u32(&mut data, 36, huge);
    patch_u32(&mut data, block + 16, begin + 24 * huge + 8 * fixups);
    patch_u32(&mut data, block + 20, begin + 24 * huge);
    let (result, peak) = peak_during(|| Rw4File::parse(&data).map(drop));
    assert!(result.is_err(), "section count {huge:#x}: {result:?}");
    assert!(peak < LIMIT, "section count {huge:#x}: peak alloc {peak} B");

    // ---- 零 stride + 巨大 vertex_count ----
    for vertex_count in [10_000_000u32, u32::MAX] {
        let data = mesh_file(vertex_count);
        let file = Rw4File::parse(&data).expect("crafted mesh parses");
        let (result, peak) = peak_during(|| file.decode_mesh(&data, 5).map(drop));
        assert!(
            matches!(result, Err(Error::UnexpectedValue { check: "VA103", .. })),
            "vertex count {vertex_count:#x}: {result:?}"
        );
        assert!(
            peak < LIMIT,
            "vertex count {vertex_count:#x}: peak alloc {peak} B"
        );
    }
}
