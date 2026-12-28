//! Read-only Vulkan inspection of stock 2048 m and authored 8192 m cities.
use openscp_sdk::{
    native_render::{PerspectiveCamera as Camera, wgpu::*},
    restoration::Overview,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn snapshot(path: &Path) -> Result<PathBuf> {
    if !path.is_dir() {
        return Ok(path.to_owned());
    }
    let mut candidates = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let file = entry.path();
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("egb"))
            && entry.file_type()?.is_file()
        {
            candidates.push((entry.metadata()?.modified()?, file));
        }
    }
    Ok(candidates
        .into_iter()
        .max()
        .ok_or("no .egb in city directory")?
        .1)
}

// Pick a built-up block rather than the geographic center, which can be open water.
fn focus(centers: impl Iterator<Item = [f32; 3]>, half: f32) -> Option<[f32; 3]> {
    let mut blocks = BTreeMap::<_, (usize, [f64; 3])>::new();
    for p in centers {
        if p.iter().any(|v| !v.is_finite()) || p[..2].iter().any(|v| v.abs() > half) {
            continue;
        }
        let key = [p[0], p[1]].map(|v| (v / 320.).floor() as i32);
        let (count, sum) = blocks.entry(key).or_default();
        *count += 1;
        for i in 0..3 {
            sum[i] += f64::from(p[i]);
        }
    }
    // A 32-degree city view spans multiple blocks. Prefer a fully framed
    // district, but keep waterfront saves that only occupy the outer ring.
    let margin = if half == 1024. { 512. } else { 3100. };
    let (n, sum) = blocks
        .into_values()
        .max_by_key(|(n, sum)| (sum[..2].iter().all(|v| v.abs() < margin * *n as f64), *n))?;
    Some(sum.map(|v| (v / n as f64) as f32))
}

fn cameras([x, y, z]: [f32; 3], top: f32, half: f32) -> [Camera; 3] {
    let pose = |eye, target, vertical_fov_degrees| Camera {
        eye,
        target,
        vertical_fov_degrees,
        roll_degrees: 0.,
    };
    [
        pose(
            [0., -100. * (half / 4096.), top + 4600. * (half / 4096.)],
            [0., 0., top],
            90.,
        ),
        pose([x + 610., y - 900., z + 690.], [x, y, z], 32.),
        pose([x - 175., y - 260., z + 146.], [x, y, z], 25.),
    ]
}

pub fn bookmarks(view: &Overview, sea: f32, stock: bool) -> Result<[Camera; 3]> {
    let (n, half) = if stock {
        (openscp_sdk::visual::city::STOCK_GROUND_SIDE, 1024.)
    } else {
        (1024, 4096.)
    };
    if view.terrain.len() != n * n || view.indices.len() != 6 * (n - 1) * (n - 1) {
        return Err("incomplete terrain mesh for selected city profile".into());
    }
    let top = view.terrain.iter().map(|p| p[2]).fold(sea, f32::max);
    let units = view.batches.iter().flat_map(|b| &b.instances);
    let center = focus(
        units
            .clone()
            .filter(|i| i.key >> 32 != 0 && i.bounds.extent[2] > 2.)
            .map(|i| i.bounds.center),
        half,
    )
    .or_else(|| focus(units.map(|i| i.bounds.center), half))
    .ok_or("no in-bounds model")?;
    eprintln!(
        "profile_m={} grid={n}x{n} vertices={} triangles={} focus={center:?} top={top}",
        half * 2.,
        view.terrain.len(),
        view.indices.len() / 3
    );
    Ok(cameras(center, top, half))
}

// Resolve all timestamps once, outside the frame loop. A camera cut
// resets history, so report that frame separately from steady TAA.
pub fn report_timings(
    device: &Device,
    queue: &Queue,
    queries: &QuerySet,
    per_view: usize,
    stride: u32,
) -> Result<()> {
    let count = 3 * stride * per_view as u32;
    let size = u64::from(count) * 8;
    let buffer = |usage| {
        device.create_buffer(&BufferDescriptor {
            label: Some("Vulkan timings"),
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolve = buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC);
    let staging = buffer(BufferUsages::COPY_DST | BufferUsages::MAP_READ);
    let mut enc = device.create_command_encoder(&Default::default());
    enc.resolve_query_set(queries, 0..count, &resolve, 0);
    enc.copy_buffer_to_buffer(&resolve, 0, &staging, 0, size);
    let submission = queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    staging.slice(..).map_async(MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(PollType::Wait {
        submission_index: Some(submission),
        timeout: Some(Duration::from_secs(10)),
    })?;
    rx.recv_timeout(Duration::from_secs(2))??;
    let data = staging.slice(..).get_mapped_range();
    for (view, row) in ["overview", "district", "close"]
        .into_iter()
        .zip(data.chunks_exact(per_view * stride as usize * 8))
    {
        let pairs = |a: usize, b: usize| {
            row.chunks_exact(stride as usize * 8)
                .flat_map(|r| {
                    r[8 * a..8 * a + 8]
                        .iter()
                        .chain(&r[8 * b..8 * b + 8])
                        .copied()
                })
                .collect::<Vec<_>>()
        };
        let period = queue.get_timestamp_period();
        if stride > 2 {
            for (i, label) in openscp_sdk::native_render::VulkanScene::GPU_STAGES
                .iter()
                .enumerate()
            {
                let (cut, median) =
                    frame_times(&pairs(i, i + 1), period).ok_or("invalid stage timestamp")?;
                eprintln!("stage={label} view={view} cut_ms={cut:.4} median_ms={median:.4}");
            }
        }
        let totals = pairs(0, stride as usize - 1);
        let (cut, median) = frame_times(&totals, period).ok_or("invalid Vulkan timestamps")?;
        let peak = totals[16..]
            .chunks_exact(16)
            .map(|v| {
                (u64::from_le_bytes(v[8..].try_into().unwrap())
                    - u64::from_le_bytes(v[..8].try_into().unwrap())) as f64
                    * period as f64
                    / 1e6
            })
            .fold(0., f64::max);
        eprintln!(
            "view={view} cut_gpu_ms={cut:.3} median_gpu_ms={median:.3} peak_gpu_ms={peak:.3} samples={}",
            per_view - 1
        );
    }
    drop(data);
    staging.unmap();
    Ok(())
}

fn frame_times(row: &[u8], period: f32) -> Option<(f64, f64)> {
    if !period.is_finite() || period <= 0. || row.len() < 32 || row.len() % 16 != 0 {
        return None;
    }
    let mut ms = Vec::with_capacity(row.len() / 16);
    for pair in row.chunks_exact(16) {
        let start = u64::from_le_bytes(pair[..8].try_into().ok()?);
        let end = u64::from_le_bytes(pair[8..].try_into().ok()?);
        if end < start {
            return None;
        }
        if start == 0 && end == 0 {
            return None;
        }
        ms.push((end - start) as f64 * period as f64 / 1e6);
    }
    let (cut, rest) = ms.split_first_mut()?;
    rest.sort_unstable_by(f64::total_cmp);
    Some((
        *cut,
        (rest[(rest.len() - 1) / 2] + rest[rest.len() / 2]) * 0.5,
    ))
}

// Expand the 10-bit full-range codes to big-endian 16-bit PNG samples.
// Compute content levels in nits after inverse PQ, never by averaging codes.
fn hdr_pixels(pixels: &[u8]) -> (Vec<u8>, [u8; 8]) {
    let nits: [f64; 1024] = std::array::from_fn(|i| {
        let x = (i as f64 / 1023.).powf(32. / 2523.);
        10000.
            * ((x - 3424. / 4096.).max(0.) / (2413. / 128. - 2392. / 128. * x)).powf(16384. / 2610.)
    });
    let mut rgb = Vec::with_capacity(pixels.len() / 4 * 6);
    let mut peak = 0f64;
    let mut sum = 0.;
    for p in pixels.chunks_exact(4) {
        let v = u32::from_le_bytes(p.try_into().unwrap());
        let [r, g, b] = [0, 10, 20].map(|shift| {
            let code = (v >> shift) & 1023u32;
            rgb.extend_from_slice(&(((code * 65535 + 511) / 1023) as u16).to_be_bytes());
            nits[code as usize]
        });
        peak = peak.max(r.max(g).max(b));
        sum += 0.2627 * r + 0.6780 * g + 0.0593 * b;
    }
    let average = sum / (pixels.len() / 4).max(1) as f64;
    let units = |value: f64| ((value * 10000.).round() as u32).to_be_bytes();
    let mut levels = [0; 8];
    levels[..4].copy_from_slice(&units(peak));
    levels[4..].copy_from_slice(&units(average));
    (rgb, levels)
}

/// Read back the viewer's SDR output or the independent PQ resolve.
pub fn export_frame(
    device: &Device,
    queue: &Queue,
    [width, height]: [u32; 2],
    dir: &Path,
    index: usize,
    hdr: bool,
    encode: impl FnOnce(&mut CommandEncoder, &TextureView) -> Result<()>,
) -> Result<()> {
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: if hdr {
            TextureFormat::Rgb10a2Unorm
        } else {
            TextureFormat::Rgba8UnormSrgb
        },
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let stride = (width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(stride) * u64::from(height),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    encode(&mut enc, &texture.create_view(&Default::default()))?;
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                bytes_per_row: Some(stride),
                ..Default::default()
            },
        },
        size,
    );
    let submission = queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(PollType::Wait {
        submission_index: Some(submission),
        timeout: Some(Duration::from_secs(30)),
    })?;
    rx.recv_timeout(Duration::from_secs(2))??;
    let bytes = buffer.slice(..).get_mapped_range();
    let pixels: Vec<_> = bytes
        .chunks_exact(stride as usize)
        .flat_map(|row| &row[..width as usize * 4])
        .copied()
        .collect();
    drop(bytes);
    buffer.unmap();
    fs::create_dir_all(dir)?;
    let suffix = if hdr { ".pq.png" } else { ".png" };
    let file = fs::File::create_new(dir.join(format!("{index}{suffix}")))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    if hdr {
        png.set_color(png::ColorType::Rgb);
        png.set_depth(png::BitDepth::Sixteen);
    } else {
        png.set_color(png::ColorType::Rgba);
    }
    png.set_compression(png::Compression::Fast);
    let mut writer = png.write_header()?;
    if hdr {
        let (rgb, levels) = hdr_pixels(&pixels);
        writer.write_chunk(png::chunk::ChunkType(*b"cICP"), &[9, 16, 0, 1])?;
        writer.write_chunk(png::chunk::ChunkType(*b"cLLI"), &levels)?;
        writer.write_image_data(&rgb)?;
    } else {
        writer.write_image_data(&pixels)?;
    }
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_separate_history_reset_and_convert_period() {
        let bytes: Vec<_> = [40u64, 4, 2, 9, 1]
            .into_iter()
            .flat_map(|t| [123, 123 + t * 500000])
            .flat_map(u64::to_le_bytes)
            .collect();
        assert_eq!(frame_times(&bytes, 2.), Some((40., 3.)));
        assert!(frame_times(&bytes[..16], 2.).is_none());
        assert!(frame_times(&[0; 32], 2.).is_none());
        assert!(frame_times(&bytes, 0.).is_none());
    }
    #[test]
    fn pq_export_preserves_range_channel_order_and_linear_average() {
        let (rgb, levels) = hdr_pixels(&[0, 0, 0, 192, 255, 3, 0, 192]);
        assert_eq!(rgb, [0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0]);
        assert_eq!(
            u32::from_be_bytes(levels[..4].try_into().unwrap()),
            100_000_000
        );
        assert_eq!(
            u32::from_be_bytes(levels[4..].try_into().unwrap()),
            13_135_000
        );
    }
    #[test]
    fn dense_waterfront_beats_empty_center() {
        assert_eq!(
            focus(
                [
                    [10., 20., 0.],
                    [160., -2700., -200.],
                    [200., -2800., -160.],
                    [f32::NAN; 3],
                    [9999.; 3]
                ]
                .into_iter(),
                4096.,
            ),
            Some([180., -2750., -180.])
        );
    }
    #[test]
    fn stock_focus_ignores_regional_models_and_prefers_inner_blocks() {
        let center = [-155., 125., 8.];
        let edge = [900., 900., 10.];
        let outside = [1400., 100., 12.];
        assert_eq!(
            focus(
                [edge, edge, center, outside, outside, outside].into_iter(),
                1024.
            ),
            Some(center)
        );
        assert_eq!(focus([outside, edge].into_iter(), 1024.), Some(edge));
        assert_eq!(focus([outside].into_iter(), 1024.), None);
    }
    #[test]
    fn overview_contains_entire_height_envelope() {
        for half in [1024., 4096.] {
            let m = cameras([0.; 3], 1024., half)[0]
                .reversed_matrix(1., 1., 50000.)
                .unwrap();
            for x in [-half, half] {
                for y in [-half, half] {
                    for z in [-1024., 1024.] {
                        let p = |i: usize| x * m[i] + y * m[i + 4] + z * m[i + 8] + m[i + 12];
                        assert!(p(0).abs() < p(3) && p(1).abs() < p(3) && p(2) > 0. && p(2) < p(3));
                    }
                }
            }
        }
    }
}
