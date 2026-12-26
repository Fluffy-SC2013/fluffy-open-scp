//! Read-only, direct Vulkan inspection of the authored 8192 m city profile.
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
fn focus(centers: impl Iterator<Item = [f32; 3]>) -> Option<[f32; 3]> {
    let mut blocks = BTreeMap::<_, (usize, [f64; 3])>::new();
    for p in centers {
        if p.iter().any(|v| !v.is_finite()) || p[..2].iter().any(|v| v.abs() > 4096.) {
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
    let (n, sum) = blocks
        .into_values()
        .max_by_key(|(n, sum)| (sum[..2].iter().all(|v| v.abs() < 3100. * *n as f64), *n))?;
    Some(sum.map(|v| (v / n as f64) as f32))
}

fn cameras([x, y, z]: [f32; 3], top: f32) -> [Camera; 3] {
    let pose = |eye, target, vertical_fov_degrees| Camera {
        eye,
        target,
        vertical_fov_degrees,
        roll_degrees: 0.,
    };
    [
        pose([0., -100., top + 4600.], [0., 0., top], 90.),
        pose([x + 610., y - 900., z + 690.], [x, y, z], 32.),
        pose([x - 175., y - 260., z + 146.], [x, y, z], 25.),
    ]
}

pub fn bookmarks(view: &Overview, sea: f32) -> Result<[Camera; 3]> {
    if view.terrain.len() != 1024 * 1024 || view.indices.len() != 6 * 1023 * 1023 {
        return Err("incomplete 8K terrain mesh".into());
    }
    let top = view.terrain.iter().map(|p| p[2]).fold(sea, f32::max);
    let units = view.batches.iter().flat_map(|b| &b.instances);
    let center = focus(
        units
            .clone()
            .filter(|i| i.key >> 32 != 0 && i.bounds.extent[2] > 2.)
            .map(|i| i.bounds.center),
    )
    .or_else(|| focus(units.map(|i| i.bounds.center)))
    .ok_or("no in-bounds model")?;
    eprintln!(
        "profile_m=8192 grid=1024x1024 vertices={} triangles={} focus={center:?} top={top}",
        view.terrain.len(),
        view.indices.len() / 3
    );
    Ok(cameras(center, top))
}

/// Render the same FXAA output as the viewer without showing a window.
pub fn export_frame(
    device: &Device,
    queue: &Queue,
    [width, height]: [u32; 2],
    dir: &Path,
    index: usize,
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
        format: TextureFormat::Rgba8UnormSrgb,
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
    let file = fs::File::create_new(dir.join(format!("{index}.png")))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    png.set_color(png::ColorType::Rgba);
    png.set_compression(png::Compression::Fast);
    let mut writer = png.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
                .into_iter()
            ),
            Some([180., -2750., -180.])
        );
    }
    #[test]
    fn overview_contains_entire_height_envelope() {
        let m = cameras([0.; 3], 1024.)[0]
            .reversed_matrix(1., 1., 50000.)
            .unwrap();
        for x in [-4096., 4096.] {
            for y in [-4096., 4096.] {
                for z in [-1024., 1024.] {
                    let p = |i: usize| x * m[i] + y * m[i + 4] + z * m[i + 8] + m[i + 12];
                    assert!(p(0).abs() < p(3) && p(1).abs() < p(3) && p(2) > 0. && p(2) < p(3));
                }
            }
        }
    }
}
