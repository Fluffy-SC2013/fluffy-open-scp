//! Cutout foliage only. Stock alpha tests at 0.5. Filter in linear light,
//! weighting each texel by opacity so padding cannot dye a branch edge.
fn linear(c: u8) -> f32 {
    let v = c as f32 / 255.;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}
fn encode(v: f32) -> u8 {
    let c = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (c * 255.).round() as u8
}

// Choose a cutoff as close as possible to the source coverage. Prefer
// the unmodified cutoff for ties and bound the correction for tiny mips.
fn coverage(level: &mut [u8], fraction: f64) {
    let mut hist = [0i64; 256];
    for p in level.chunks_exact(4) {
        hist[p[3] as usize] += 1;
    }
    let target = (fraction * (level.len() / 4) as f64).round() as i64;
    let mut visible = 0i64;
    let mut best = (i64::MAX, 128usize, 128usize);
    for alpha in (64..=255usize).rev() {
        visible += hist[alpha];
        if alpha <= 192 {
            best = best.min(((target - visible).abs(), alpha.abs_diff(128), alpha));
        }
    }
    if best.2 != 128 {
        for p in level.chunks_exact_mut(4) {
            p[3] = (p[3] as usize * 128 / best.2).min(255) as u8;
        }
    }
}

pub(super) fn mips(data: &[u8], mut w: usize, mut h: usize) -> (u32, Vec<u8>) {
    let fraction = data.chunks_exact(4).filter(|p| p[3] >= 128).count() as f64 / (w * h) as f64;
    let lut: [f32; 256] = std::array::from_fn(|i| linear(i as u8));
    let mut pixels = Vec::with_capacity(data.len() + data.len() / 2);
    pixels.extend_from_slice(data);
    let mut start = 0;
    let mut levels = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let next = pixels.len();
        for y in 0..nh {
            for x in 0..nw {
                let mut rgb = [0.; 3];
                let (mut a, mut count) = (0u32, 0u32);
                // Partition the whole image, including the last odd row/column.
                for j in y * h / nh..(y + 1) * h / nh {
                    for i in x * w / nw..(x + 1) * w / nw {
                        let pos = start + 4 * (j * w + i);
                        let opacity = pixels[pos + 3];
                        a += opacity as u32;
                        count += 1;
                        for k in 0..3 {
                            rgb[k] += lut[pixels[pos + k] as usize] * opacity as f32;
                        }
                    }
                }
                pixels.extend(rgb.map(|c| encode(c / a.max(1) as f32)));
                pixels.push(((a + count / 2) / count) as u8);
            }
        }
        // Never feed the coverage adjustment into another downsample.
        if start != 0 {
            coverage(&mut pixels[start..next], fraction);
        }
        start = next;
        levels += 1;
        (w, h) = (nw, nh);
    }
    if start != 0 {
        coverage(&mut pixels[start..], fraction);
    }
    (levels, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_padding_cannot_tint_leaves() {
        let input = [255, 0, 255, 0, 0, 160, 0, 255, 0, 160, 0, 255];
        let (count, data) = mips(&input, 3, 1);
        assert_eq!(count, 2);
        assert_eq!(data[..12], input);
        assert_eq!(data[12..], [0, 160, 0, 170]);
        assert_eq!(mips(&input[..4], 1, 1).1, input[..4]);
    }
    #[test]
    fn filter_in_linear_light_and_keep_coverage() {
        let (_, data) = mips(&[0, 0, 0, 255, 255, 255, 255, 255], 1, 2);
        assert_eq!(data[8..], [188, 188, 188, 255]);
        let mut level = [0, 0, 0, 105, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 255];
        coverage(&mut level, 0.5);
        assert_eq!(level.chunks_exact(4).filter(|p| p[3] >= 128).count(), 2);
        assert_eq!(level[11], 0);
    }
}
