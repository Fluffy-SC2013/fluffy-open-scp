//! On-demand export of the processed client area. No desktop or cursor pixels.
//! Render a single extra pass on request so normal frames need no readback.
use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn sdr_channel(bits: u16, white: f32) -> u8 {
    if bits & 0x8000 != 0 {
        return 0;
    }
    let exponent = (bits >> 10) & 31;
    let mantissa = bits & 1023;
    let linear = match exponent {
        0 => mantissa as f32 / 16777216.,
        31 => 0.,
        e => f32::from_bits(((e as u32 + 112) << 23) | ((mantissa as u32) << 13)),
    } / white;
    let c = if linear <= 0.0031308 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    };
    (c * 255.).round() as u8
}
impl Lens<'_> {
    pub fn save_shot(&self, strength: f32, focus: f32) -> Result<PathBuf> {
        let exe = std::env::current_exe()?;
        let dir = exe
            .parent()
            .and_then(Path::parent)
            .ok_or("Shots")?
            .join("Shots");
        self.export_png(&dir, strength, focus)
    }
    pub fn export_png(&self, dir: &Path, strength: f32, focus: f32) -> Result<PathBuf> {
        let (width, height) = (self.config.width, self.config.height);
        let bpp = if self.hdr() { 8 } else { 4 };
        let pitch = (width * bpp).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes = pitch as u64 * height as u64;
        if bytes > self.device.limits().max_buffer_size {
            return Err("PNG staging limit".into());
        }
        let texture = self.device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: self.config.format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buf = self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: bytes,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.encode(
            &mut enc,
            &texture.create_view(&Default::default()),
            strength,
            focus,
        );
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buf,
                layout: TexelCopyBufferLayout {
                    bytes_per_row: Some(pitch),
                    ..Default::default()
                },
            },
            texture.size(),
        );
        self.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(PollType::wait_indefinitely())?;
        rx.recv()??;
        let data = buf.slice(..).get_mapped_range();
        let bgra = matches!(
            self.config.format,
            TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb
        );
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for row in data.chunks_exact(pitch as usize) {
            for p in row[..(width * bpp) as usize].chunks_exact(bpp as usize) {
                if let Some(h) = self.hdr {
                    for c in p[..6].chunks_exact(2) {
                        rgb.push(sdr_channel(u16::from_le_bytes([c[0], c[1]]), h.white));
                    }
                } else if bgra {
                    rgb.extend([p[2], p[1], p[0]]);
                } else {
                    rgb.extend_from_slice(&p[..3]);
                }
            }
        }
        drop(data);
        fs::create_dir_all(dir)?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let path = dir.join(format!("Skyline-{stamp}.png"));
        let file = fs::File::create_new(&path)?;
        let mut png = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        png.set_color(png::ColorType::Rgb);
        png.set_compression(png::Compression::Fast);
        let mut out = png.write_header()?;
        out.write_image_data(&rgb)?;
        out.finish()?;
        Ok(path)
    }
}

#[test]
fn float_white_and_black() {
    assert_eq!(sdr_channel(0x4000, 2.), 255);
    assert_eq!(sdr_channel(0x3c00, 2.), 188);
    assert_eq!(sdr_channel(0xbc00, 2.), 0);
}
