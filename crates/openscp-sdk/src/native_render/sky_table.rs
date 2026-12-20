//! cSunSky::CalcThetaGammaTables, FillTables and Calc*FromZH.
//! The stock compressed table has four rows per term and shared RGB ranges.
use super::*;
type Triple = [f64; 3];
type Row = [Triple; 64];
type Bands = [Triple; 7];

fn legendre(x: f64) -> [f64; 7] {
    let mut p = [1.; 7];
    p[1] = x;
    for l in 2..7 {
        let k = l as f64;
        p[l] = ((2. * k - 1.) * x * p[l - 1] - (k - 1.) * p[l - 2]) / k;
    }
    p
}
fn coordinate(i: usize, theta: bool) -> f64 {
    let u = i as f64 / 63.;
    if theta { 2. * u - 1. } else { 1. - 2. * u * u }
}
fn project(row: &Row, theta: bool) -> Bands {
    let mut bands = [[0.; 3]; 7];
    for (i, &[x, y, z]) in row.iter().enumerate() {
        // Theta chromaticity is weighted by luminance. Gamma uses
        // the Jacobian of the quadratic sun-angle coordinate.
        let values = if theta {
            [x * (1. + z), y * (1. + z), 1. + z]
        } else {
            [x, y, z]
        };
        let weight = if theta { 1. } else { 2. * i as f64 / 63. };
        for (l, p) in legendre(coordinate(i, theta)).into_iter().enumerate() {
            let factor = (2 * l + 1) as f64 * weight * p / 64.;
            for k in 0..3 {
                bands[l][k] += factor * values[k];
            }
        }
    }
    bands
}
// Integral of saturated cos^n against P_l, normalized by the DC term.
// Equivalent to SP::CalcCosPowerSatZH7 with the ZH basis factors canceled.
fn kernel(n: f64) -> [f64; 7] {
    let mut w = [1.; 7];
    w[1] = (n + 1.) / (n + 2.);
    for l in 2..7 {
        let k = l as f64;
        w[l] = w[l - 2] * (n - k + 2.) / (n + k + 1.);
    }
    w
}
fn convolve(bands: &Bands, theta: bool, n: f64) -> Row {
    let mut w = kernel(n);
    for (l, weight) in w.iter_mut().enumerate() {
        let k = (l * (l + 1)) as f64;
        *weight /= 1. + k * k * if theta { 0.01 } else { 0.002 };
    }
    std::array::from_fn(|i| {
        let mut v = [0.; 3];
        for (l, p) in legendre(coordinate(i, theta)).into_iter().enumerate() {
            for k in 0..3 {
                v[k] += bands[l][k] * p * w[l];
            }
        }
        if theta {
            let den = v[2].max(0.01);
            [v[0] / den, v[1] / den, v[2] - 1.]
        } else {
            v
        }
    })
}
fn terms(t: f64) -> [Row; 8] {
    let a = [
        -0.01925 * t - 0.25922,
        -0.01669 * t - 0.26078,
        0.17872 * t - 1.46303,
    ];
    let b = [
        0.00081 - 0.06651 * t,
        0.00921 - 0.09495 * t,
        0.42749 - 0.3554 * t,
    ];
    let c = [
        0.21247 - 0.00041 * t,
        0.21023 - 0.00792 * t,
        5.32505 - 0.02266 * t,
    ];
    let d = [
        -0.06409 * t - 0.89887,
        -0.04405 * t - 1.65369,
        0.12064 * t - 2.57705,
    ];
    let e = [
        0.04517 - 0.00325 * t,
        0.05291 - 0.01092 * t,
        0.37027 - 0.06696 * t,
    ];
    let half: Row = std::array::from_fn(|i| {
        std::array::from_fn(|k| a[k] * (b[k] * 64. / (i + 1) as f64).exp())
    });
    let mut rows = [[[0.; 3]; 64]; 8];
    for i in 0..64 {
        let g = 1. - 2. * (((i + 1) as f64) / 64.).powi(2);
        rows[4][i] = std::array::from_fn(|k| c[k] * (d[k] * g.acos()).exp() + e[k] * g * g);
        rows[0][i] = if i < 32 {
            [0., 0., -0.999]
        } else {
            half[(i - 32) * 2]
        };
    }
    let theta = project(&rows[0], true);
    let gamma = project(&rows[4], false);
    // The unfiltered hemisphere is reflected below the horizon only
    // after projection. It is not the input to the convolution.
    for i in 0..32 {
        let [x, y, z] = half[63 - i * 2];
        rows[0][i] = [x, y, (z + 1.) * ((i as f64 + 0.5) / 32.).sqrt() - 1.];
    }
    for (j, n) in [128., 16., 1.].into_iter().enumerate() {
        rows[1 + j] = convolve(&theta, true, n);
        rows[5 + j] = convolve(&gamma, false, n);
    }
    rows
}
fn pack(rows: &[Row; 8]) -> ([[f32; 4]; 4], Vec<u8>) {
    let mut scales = [[0.; 4]; 4];
    let mut pixels = Vec::with_capacity(64 * 8 * 4);
    for (i, group) in rows.chunks_exact(4).enumerate() {
        for k in 0..3 {
            let values = group.iter().flatten().map(|v| v[k] as f32);
            scales[i * 2][k] = values.clone().fold(f32::INFINITY, f32::min);
            scales[i * 2 + 1][k] = values.fold(f32::NEG_INFINITY, f32::max);
        }
        for v in group.iter().flatten() {
            for k in 0..3 {
                let lo = scales[i * 2][k];
                let span = scales[i * 2 + 1][k] - lo;
                pixels.push(
                    ((v[k] as f32 - lo) * 255. / span.max(f32::MIN_POSITIVE)).round_ties_even()
                        as u8,
                );
            }
            pixels.push(255);
        }
    }
    (scales, pixels)
}
pub(super) struct SkyTable(TextureView, Sampler, Buffer);
impl SkyTable {
    pub(super) fn new(device: &Device, queue: &Queue, t: f32) -> Self {
        let (scales, data) = pack(&terms(t as f64));
        let tex = device.create_texture_with_data(
            queue,
            &TextureDescriptor {
                label: Some("sky theta and gamma"),
                size: Extent3d {
                    width: 64,
                    height: 8,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            util::TextureDataOrder::LayerMajor,
            &data,
        );
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let buf = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("sky radiance ranges"),
            contents: bytemuck::bytes_of(&scales),
            usage: BufferUsages::UNIFORM,
        });
        Self(tex.create_view(&Default::default()), sampler, buf)
    }
    pub(super) fn entries(&self) -> [BindGroupEntry<'_>; 3] {
        [
            BindGroupEntry {
                binding: 7,
                resource: BindingResource::TextureView(&self.0),
            },
            BindGroupEntry {
                binding: 8,
                resource: BindingResource::Sampler(&self.1),
            },
            BindGroupEntry {
                binding: 9,
                resource: self.2.as_entire_binding(),
            },
        ]
    }
}
#[test]
fn cosine_lobe_and_compression() {
    let w = kernel(1.);
    for (x, y) in w
        .into_iter()
        .zip([1., 2. / 3., 0.25, 0., -1. / 24., 0., 1. / 64.])
    {
        assert!((x - y).abs() < 1e-10);
    }
    for t in [2., 2.5, 12.253308, 12.5] {
        let rows = terms(t);
        let (ranges, data) = pack(&rows);
        assert_eq!(data.len(), 2048);
        for (i, v) in rows.iter().flatten().enumerate() {
            let j = i / 256 * 2;
            for k in 0..3 {
                let lo = ranges[j][k];
                let span = ranges[j + 1][k] - lo;
                let decoded = lo + span * data[i * 4 + k] as f32 / 255.;
                assert!((decoded - v[k] as f32).abs() <= span / 510. + 1e-5);
            }
        }
        assert_ne!(rows[1], rows[3]);
    }
}
