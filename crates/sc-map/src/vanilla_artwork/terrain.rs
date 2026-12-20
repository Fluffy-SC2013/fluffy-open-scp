//! Ground materials, surface lighting and cut-face stratigraphy.
use super::*;

/// Biome-aware colour palette for land, water and cut soil.
#[derive(Debug, Clone, Copy)]
pub(super) struct Palette {
    pub(super) grass: [f32; 3],
    pub(super) forest: [f32; 3],
    pub(super) sand: [f32; 3],
    pub(super) rock: [f32; 3],
    peak: [f32; 3],
    water_shallow: [f32; 3],
    water_deep: [f32; 3],
    pub(super) foam: [f32; 3],
    soil_left: [f32; 3],
    soil_right: [f32; 3],
    strata: [f32; 3],
}

impl Palette {
    /// Return the Vanilla artwork palette for a regional biome.
    pub(super) fn for_biome(biome: Biome) -> Self {
        match biome {
            Biome::Temperate => Self {
                grass: [122.0, 170.0, 58.0],
                forest: [64.0, 118.0, 46.0],
                sand: [237.0, 206.0, 138.0],
                rock: [160.0, 152.0, 138.0],
                peak: [224.0, 218.0, 204.0],
                water_shallow: [110.0, 164.0, 200.0],
                water_deep: [42.0, 88.0, 130.0],
                foam: [214.0, 228.0, 236.0],
                soil_left: [102.0, 81.0, 51.0],
                soil_right: [140.0, 114.0, 75.0],
                strata: [74.0, 57.0, 37.0],
            },
            Biome::Coastal => Self {
                grass: [112.0, 164.0, 62.0],
                forest: [50.0, 104.0, 46.0],
                sand: [236.0, 208.0, 146.0],
                rock: [150.0, 147.0, 136.0],
                peak: [202.0, 198.0, 186.0],
                water_shallow: [120.0, 174.0, 204.0],
                water_deep: [44.0, 98.0, 142.0],
                foam: [216.0, 230.0, 236.0],
                soil_left: [102.0, 84.0, 56.0],
                soil_right: [138.0, 116.0, 80.0],
                strata: [82.0, 66.0, 44.0],
            },
            Biome::Tropical => Self {
                grass: [96.0, 166.0, 58.0],
                forest: [40.0, 108.0, 46.0],
                sand: [243.0, 220.0, 160.0],
                rock: [158.0, 146.0, 120.0],
                peak: [212.0, 200.0, 178.0],
                water_shallow: [92.0, 190.0, 196.0],
                water_deep: [32.0, 112.0, 142.0],
                foam: [222.0, 238.0, 236.0],
                soil_left: [112.0, 84.0, 50.0],
                soil_right: [150.0, 116.0, 72.0],
                strata: [88.0, 64.0, 38.0],
            },
            Biome::Desert => Self {
                grass: [148.0, 152.0, 74.0],
                forest: [96.0, 112.0, 52.0],
                sand: [226.0, 188.0, 120.0],
                rock: [168.0, 132.0, 96.0],
                peak: [214.0, 190.0, 156.0],
                water_shallow: [100.0, 162.0, 184.0],
                water_deep: [42.0, 96.0, 124.0],
                foam: [224.0, 230.0, 226.0],
                soil_left: [122.0, 86.0, 52.0],
                soil_right: [158.0, 112.0, 68.0],
                strata: [98.0, 66.0, 38.0],
            },
            Biome::Delta => Self {
                grass: [122.0, 152.0, 66.0],
                forest: [62.0, 106.0, 50.0],
                sand: [228.0, 202.0, 142.0],
                rock: [152.0, 144.0, 132.0],
                peak: [206.0, 198.0, 184.0],
                water_shallow: [112.0, 164.0, 190.0],
                water_deep: [46.0, 96.0, 132.0],
                foam: [214.0, 226.0, 232.0],
                soil_left: [104.0, 82.0, 54.0],
                soil_right: [138.0, 112.0, 76.0],
                strata: [82.0, 62.0, 42.0],
            },
        }
    }
}

/// Decoded, graded RGBA texture sampled with tiling bilinear filtering.
pub(super) struct DetailTexture {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

impl DetailTexture {
    /// Decode an encoded PNG, resample it to `size` square and optionally grade
    /// its mean RGB to `target`; invalid or empty inputs return `None`.
    pub(super) fn decode(png: &[u8], size: usize, target: Option<[f32; 3]>) -> Option<Self> {
        let image = image::load_from_memory(png).ok()?.to_rgba8();
        let (source_w, source_h) = image.dimensions();
        if source_w == 0 || source_h == 0 || size == 0 {
            return None;
        }
        let resized = if (source_w as usize, source_h as usize) == (size, size) {
            image
        } else {
            image::imageops::resize(
                &image,
                size as u32,
                size as u32,
                image::imageops::FilterType::Triangle,
            )
        };
        let mut pixels: Vec<[f32; 4]> = resized
            .pixels()
            .map(|p| {
                [
                    f32::from(p[0]),
                    f32::from(p[1]),
                    f32::from(p[2]),
                    f32::from(p[3]),
                ]
            })
            .collect();
        if let Some(target) = target {
            let n = pixels.len() as f32;
            let mut mean = [0.0f32; 3];
            for p in &pixels {
                for (slot, value) in mean.iter_mut().zip(p.iter()) {
                    *slot += *value;
                }
            }
            for value in &mut mean {
                *value /= n;
            }
            for p in &mut pixels {
                for c in 0..3 {
                    let gain = if mean[c] > 1.0 {
                        target[c] / mean[c]
                    } else {
                        1.0
                    };
                    p[c] = (p[c] * gain).clamp(0.0, 255.0);
                }
            }
        }
        Some(Self {
            width: size,
            height: size,
            pixels,
        })
    }

    /// Bilinear sample with wrap-around tiling; `(u, v)` are in tile units.
    pub(super) fn sample(&self, u: f64, v: f64) -> [f32; 4] {
        let w = self.width as f64;
        let h = self.height as f64;
        let x = u.rem_euclid(1.0) * w - 0.5;
        let y = v.rem_euclid(1.0) * h - 0.5;
        let x0 = x.floor() as i64;
        let y0 = y.floor() as i64;
        let fx = (x - x0 as f64) as f32;
        let fy = (y - y0 as f64) as f32;
        let at = |px: i64, py: i64| -> [f32; 4] {
            let ix = px.rem_euclid(self.width as i64) as usize;
            let iy = py.rem_euclid(self.height as i64) as usize;
            self.pixels[iy * self.width + ix]
        };
        let p00 = at(x0, y0);
        let p10 = at(x0 + 1, y0);
        let p01 = at(x0, y0 + 1);
        let p11 = at(x0 + 1, y0 + 1);
        let mut out = [0.0f32; 4];
        for c in 0..4 {
            let top = p00[c] + (p10[c] - p00[c]) * fx;
            let bottom = p01[c] + (p11[c] - p01[c]) * fx;
            out[c] = top + (bottom - top) * fy;
        }
        out
    }
}

/// Four graded native ground detail textures in slot order grass, dirt, cliff, sand.
pub(super) struct NativeTerrain {
    slots: [DetailTexture; 4],
    means: [[f32; 3]; 4],
}

impl NativeTerrain {
    /// Decode the four native detail PNGs, or return `None` if any slot is invalid.
    pub(super) fn decode(assets: &ArtworkAssets, size: usize, biome: Biome) -> Option<Self> {
        let pngs = assets.terrain.as_ref()?;
        let palette = Palette::for_biome(biome);
        let targets = if biome == Biome::Temperate {
            TEXTURE_TARGETS
        } else {
            [
                palette.grass,
                mix(palette.soil_left, palette.soil_right, 0.5),
                palette.rock,
                scale(palette.sand, 0.86),
            ]
        };
        let [grass, dirt, cliff, sand] = std::array::from_fn::<_, 4, _>(|i| {
            DetailTexture::decode(&pngs[i], size, Some(targets[i]))
        });
        Some(Self {
            means: targets,
            slots: [grass?, dirt?, cliff?, sand?],
        })
    }

    /// Sample a slot at world-space tiling coordinates, offset per slot so the
    /// four detail faces do not correlate. Returns RGB in 0..=255.
    pub(super) fn sample(&self, slot: usize, u: f64, v: f64) -> [f32; 3] {
        let offsets = [(0.0, 0.0), (0.37, 0.61), (0.13, 0.47), (0.52, 0.29)];
        let (du, dv) = offsets[slot];
        let p = self.slots[slot].sample(u + du, v + dv);
        [p[0], p[1], p[2]]
    }
}

/// Sampled terrain state at one top-face point.
pub(super) struct Surface {
    pub(super) z: f64,
    pub(super) forest: f64,
    soil: Option<f64>,
    slope_x: f64,
    slope_y: f64,
    /// Local curvature in -1.5..=1.5 (positive = ridge, negative = valley).
    relief: f64,
    wx: f64,
    wy: f64,
}

/// Paints top faces and cut sides for one field and block geometry.
pub(super) struct Painter<'f, 'a> {
    pub(super) field: &'f ArtworkField<'a>,
    pub(super) palette: Palette,
    pub(super) block: IsoBlock,
    /// Native detail textures; `None` uses the procedural palette fallback.
    pub(super) native: Option<NativeTerrain>,
    /// Native foam texture (alpha = coverage); `None` uses procedural foam.
    pub(super) foam: Option<DetailTexture>,
    /// World metres covered by one full detail texture tile.
    pub(super) tile_m: f64,
    /// World metres covered by one full foam texture tile.
    pub(super) foam_tile_m: f64,
}

impl Painter<'_, '_> {
    /// Bilinear height at normalized field coordinates, in world metres.
    pub(super) fn height(&self, east: f64, north: f64) -> f64 {
        let side = self.field.side;
        let raw = bilinear(
            |row, col| f64::from(self.field.heights[row * side + col]),
            side,
            east,
            north,
        );
        raw / f64::from(self.field.raw_per_meter) - 1024.0
    }

    /// Vertical displacement in output pixels. Fade at the cut perimeter
    /// to preserve the stock frame and compress peaks in small viewports.
    pub(super) fn lift(&self, z: f64, u: f64, v: f64) -> f64 {
        // The peak slope of smoothstep is 1.5. A fade wider than 1.5 times
        // the maximum lift keeps all displaced points inside the diamond.
        let inset = smoothstep(0.0, 0.22, 1.0 - u.abs() - v.abs());
        let height = (z - f64::from(self.field.sea_level) - 25.0).max(0.0);
        let limit = f64::from(self.block.half_h) * 0.14;
        inset * limit * (1.0 - (-height / 260.0).exp())
    }

    /// Sample height, layers and terrain slope at normalized field coordinates.
    pub(super) fn surface(&self, east: f64, north: f64) -> Surface {
        let east = east.clamp(0.0, 1.0);
        let north = north.clamp(0.0, 1.0);
        let field = self.field;
        let d = (1.0 / field.side as f64)
            .max(
                self.tile_m * 8.0 / f64::from(field.side_meters) * 0.45
                    / f64::from(self.block.half_w),
            )
            .min(1.0);
        let cell = f64::from(field.side_meters) * d;
        let z = self.height(east, north);
        let z_e0 = self.height(east - d, north);
        let z_e1 = self.height(east + d, north);
        let z_n0 = self.height(east, north - d);
        let z_n1 = self.height(east, north + d);
        let slope_x = ((z_e1 - z_e0) / (2.0 * cell)).clamp(-64.0, 64.0);
        let slope_y = ((z_n1 - z_n0) / (2.0 * cell)).clamp(-64.0, 64.0);
        let relief = ((z - 0.25 * (z_e0 + z_e1 + z_n0 + z_n1)) / (cell * 0.35)).clamp(-1.5, 1.5);
        Surface {
            z,
            forest: layer_at(field.forest, field.side, east, north).unwrap_or(0.0),
            soil: layer_at(field.soil, field.side, east, north),
            slope_x,
            slope_y,
            relief,
            wx: (east - 0.5) * f64::from(field.side_meters),
            wy: (north - 0.5) * f64::from(field.side_meters),
        }
    }

    /// Paint one top-face sample: native detail textures blended by terrain class,
    /// or the procedural palette when native assets are absent.
    pub(super) fn top_color(&self, s: &Surface) -> [u8; 3] {
        let p = &self.palette;
        let sea = f64::from(self.field.sea_level);
        let rel = s.z - sea;
        if rel < 0.0 {
            return self.water_color(-rel, s.wx, s.wy);
        }
        let slope = s.slope_x.hypot(s.slope_y);
        let rock_k = smoothstep(0.32, 0.80, slope).max(smoothstep(145.0, 360.0, rel) * 0.95);
        let beach_range = if self.block.gain > 1.1 { 27.0 } else { 25.0 };
        let beach_k = 1.0 - smoothstep(0.5, beach_range, rel);
        let grain = value_noise(s.wx / 12.0 + 1.7, s.wy / 12.0 - 3.1, 0x0d44);
        let fine = value_noise(s.wx / 5.5 + 2.0, s.wy / 5.5 - 4.0, 0x0d99);
        let mottle = fbm(s.wx / 105.0 + 8.2, s.wy / 88.0 + 1.3, 0x0e55);
        let grass_src = match s.soil {
            Some(v) => (v * 1.28).clamp(0.0, 1.0),
            None => {
                let g = smoothstep(1.5, 8.0, rel) * (1.0 - smoothstep(240.0, 640.0, rel));
                (g * (0.72 + 0.5 * mottle)).clamp(0.0, 1.0)
            }
        };
        let len = (s.slope_x * s.slope_x + s.slope_y * s.slope_y + 1.0).sqrt();
        let ndl = (-s.slope_x * LIGHT[0] - s.slope_y * LIGHT[1] + LIGHT[2]) / len;
        let shade_grass = (1.0 + 0.64 * (ndl - LIGHT[2]) + 0.12 * s.relief).clamp(0.80, 1.38);
        let shade_rock = (1.0 + 0.80 * (ndl - LIGHT[2]) + 0.08 * s.relief).clamp(0.61, 1.31);
        let shade = (shade_grass * (1.0 - rock_k) + shade_rock * rock_k) as f32;
        let clump = fbm(s.wx / 52.0 + 2.4, s.wy / 44.0 - 6.3, 0x0f66);
        let floor_w =
            (s.forest * (0.50 + 0.35 * clump) * (1.0 - rock_k * 0.7)).clamp(0.0, 0.75) as f32;
        let c = if let Some(native) = &self.native {
            // Class weights for grass, dirt, cliff and sand.
            let grass_w = (grass_src * (1.0 - beach_k) * (1.0 - rock_k)).clamp(0.0, 1.0);
            let sand_w = ((beach_k * 0.98 + (1.0 - grass_src) * 0.70 * (1.0 - rock_k))
                * (1.0 - rock_k * 0.80))
                .clamp(0.0, 1.0);
            let cliff_w = (rock_k * 1.15).clamp(0.0, 1.0);
            let dirt_w = (1.0 - grass_w - sand_w - cliff_w).max(0.0);
            // Retain distinct materials while softening mixed soil boundaries.
            let raw_weights = [grass_w, dirt_w, cliff_w, sand_w];
            let sharp = raw_weights.map(|w| w.max(0.0).powf(1.65));
            let total = sharp.iter().sum::<f64>().max(1e-6) as f32;
            let u = s.wx / self.tile_m;
            let v = s.wy / self.tile_m;
            let mut blended = [0.0f32; 3];
            for (slot, weight) in sharp.into_iter().enumerate() {
                let w = weight as f32 / total;
                if w <= 0.002 {
                    continue;
                }
                let detail = native.sample(slot, u, v);
                let mut tex = mix(
                    native.means[slot],
                    detail,
                    if slot == 2 { 0.38 } else { 0.24 },
                );
                if self.block.gain > 1.1 {
                    // Zoom palette: warmer grass, pinker sand, lighter dirt.
                    let tint = [
                        [1.05, 0.97, 1.03],
                        [1.04, 1.00, 1.02],
                        [1.00, 1.00, 1.00],
                        [0.99, 1.00, 1.08],
                    ][slot];
                    tex = [tex[0] * tint[0], tex[1] * tint[1], tex[2] * tint[2]];
                }
                for k in 0..3 {
                    blended[k] += tex[k] * w;
                }
            }
            let mut c = saturate(blended, 1.12);
            // Wet sand darkening and subtle ripple right at the waterline.
            let wet = (1.0 - smoothstep(0.2, 1.8, rel)) * (1.0 - rock_k);
            c = mix(c, scale(c, 0.78), (wet * 0.60) as f32);
            // Rock crevices: darken fine cliff folds for readable rock relief.
            let crevice =
                (1.0 - smoothstep(
                    0.25,
                    0.65,
                    value_noise(s.wx / 26.0 + 5.0, s.wy / 22.0 - 2.0, 0x0d77),
                )) * rock_k;
            c = scale(c, (1.0 - 0.06 * crevice) as f32);
            c = mix(c, p.forest, floor_w * 0.68);
            c = mix(
                c,
                p.peak,
                (smoothstep(220.0, 650.0, rel) * rock_k * 0.45) as f32,
            );
            let tone = (0.95 + 0.04 * grain + 0.03 * fine + 0.07 * mottle) as f32;
            scale(c, tone * shade * self.block.gain)
        } else {
            let grass_k =
                (grass_src * (1.0 - beach_k) * (1.0 - rock_k * 0.85) * (0.92 + 0.16 * grain))
                    .clamp(0.0, 1.0);
            let mut c = mix(p.sand, p.grass, grass_k as f32);
            let rock_col = mix(p.rock, p.peak, smoothstep(260.0, 700.0, rel) as f32);
            c = mix(c, rock_col, (rock_k * 0.90) as f32);
            c = mix(c, p.forest, floor_w * 0.85);
            let tone = (0.92 + 0.08 * grain + 0.05 * fine + 0.07 * mottle) as f32;
            scale(c, tone * shade)
        };
        to_rgb(c)
    }

    /// Paint water from depth in metres: turquoise shallow rim, richer deep blue,
    /// directional wave streaks, specular crests, native/procedural foam and a
    /// bright shoreline foam ring.
    fn water_color(&self, depth: f64, wx: f64, wy: f64) -> [u8; 3] {
        let p = &self.palette;
        let deep = smoothstep(1.5, 22.0, depth);
        let shallow = [150.0, 190.0, 216.0];
        let mid = [100.0, 144.0, 174.0];
        let abyss = [45.0, 88.0, 117.0];
        let mut c = mix(shallow, mid, smoothstep(0.0, 0.55, deep) as f32);
        c = mix(c, abyss, smoothstep(0.50, 1.0, deep) as f32);
        // Bright turquoise rim over the first few metres of water.
        let rim = 1.0 - smoothstep(0.0, 7.0, depth);
        c = mix(c, [98.0, 178.0, 194.0], (rim * 0.26) as f32);
        // Anisotropic wave bands and finer ripple noise.
        let long = fbm(wx / 170.0 + wy / 1500.0 + 3.0, wy / 26.0 - 1.5, 0x0a44);
        let long2 = fbm(wx / 130.0 + 4.3, wy / 62.0 - 2.1, 0x0a11);
        let fine = value_noise(wx / 30.0 + 9.7, wy / 16.0 + 5.5, 0x0b22);
        let streak = smoothstep(0.58, 0.84, long);
        c = mix(
            c,
            [146.0, 194.0, 216.0],
            (streak * 0.13 * (1.0 - 0.40 * deep)) as f32,
        );
        // Broad sky reflection lifts the deep water mean toward the Vanilla tone.
        let reflect = fbm(wx / 260.0 + 1.0, wy / 200.0 - 3.0, 0x0a55);
        c = mix(
            c,
            [152.0, 190.0, 214.0],
            (reflect * 0.21 * (1.0 - 0.35 * deep)) as f32,
        );
        let lace = self
            .foam
            .as_ref()
            .map(|t| {
                let sample = t.sample(wx / self.foam_tile_m, wy / self.foam_tile_m);
                f64::from(sample[3]) / 255.0
            })
            .unwrap_or_else(|| {
                (fbm(wx / 70.0 + 2.3, wy / 38.0 - 5.1, 0x0f11) * 0.65 + fine * 0.35).clamp(0.0, 1.0)
            });
        let crest = smoothstep(0.66, 0.90, fine * 0.5 + long2 * 0.5);
        let sparkle = (crest * (0.25 + 0.95 * lace) * (0.35 + 0.55 * (1.0 - deep))).min(0.80);
        c = mix(c, p.foam, (sparkle * 0.72) as f32);
        // Shoreline foam fringe where the water is only a few metres deep.
        let ring = (1.0 - smoothstep(0.2, 1.1, depth)) * (0.35 + 0.65 * lace);
        c = mix(c, [236.0, 244.0, 248.0], (ring * 0.21).min(0.90) as f32);
        let trough = (long2 * 0.6 + fine * 0.4) as f32;
        c = scale(c, 0.92 + 0.14 * trough + 0.08 * (1.0 - deep as f32));
        // Transmitted bottom colour fades with the optical path. Sky and
        // sun reflections are strongest toward the far face of the region.
        let bed = mix(p.sand, p.rock, smoothstep(0.0, 15.0, depth) as f32);
        c = mix(c, bed, (0.78 * (-depth / 4.0).exp()) as f32);
        let east = wx / f64::from(self.field.side_meters);
        let north = wy / f64::from(self.field.side_meters);
        let sky = smoothstep(0.06, 0.69, east + north);
        let glint = smoothstep(0.23, 0.51, -north + 0.16 * (long - 0.5))
            * (1.0 - smoothstep(0.0, 0.44, (east - 0.40).abs()));
        c = mix(c, [161.0, 211.0, 250.0], (sky * 0.84) as f32);
        c = mix(
            c,
            [255.0, 251.0, 244.0],
            (glint * (0.45 + 0.63 * long2)) as f32,
        );
        // Zoom water is a little bluer/less green than the region artwork.
        if self.block.gain > 1.1 {
            c = [c[0] * 0.86, c[1] * 0.88, c[2] * 0.99];
        }
        to_rgb(c)
    }

    /// Follow the height field down to the submerged bed. Compress very deep
    /// trenches into the stock water band so the rock base stays visible.
    pub(super) fn side_color(&self, left: bool, along: f64, depth: f64, elevation: f64) -> [u8; 3] {
        let p = &self.palette;
        let band = f64::from(self.block.water_band_px);
        let bed = band * (1.0 - (elevation.min(0.0) / 23.0).exp());
        let base = if left {
            self.block.side_left
        } else {
            self.block.side_right
        };
        let unit = f64::from(self.block.strata_px);
        // Keep both faces continuous at the front corner. Deeper layers
        // progressively lose the imprint of the surface.
        let warp = value_noise(along / 37.0, 0.3, 0x21bb) - 0.5;
        let folds = value_noise(along / 13.0, 0.7, 0x20bb) - 0.5;
        let soil = (depth - bed) / unit;
        let horizon = soil
            + 0.60 * warp
            + 0.23 * folds
            + 0.24 * smoothstep(0.0, 100.0, elevation)
            + 0.20 * soil * warp;
        let mut c = mix(base, p.strata, 0.58);
        for (limit, gain) in [(0.62, 1.10), (1.42, 0.96), (2.12, 1.03), (2.85, 1.0)] {
            let blend = smoothstep(limit - 0.04, limit + 0.04, horizon);
            c = mix(c, scale(base, gain), blend as f32);
        }
        let light = 1.08 - 0.10 * depth / f64::from(self.block.side_px) + 0.035 * warp;
        c = scale(c, light as f32);
        if depth < bed {
            let fade = (depth / band) as f32;
            let water = mix(p.water_shallow, p.water_deep, 0.12 + 0.72 * fade);
            let transmission = (0.32 * ((depth - bed) / 2.5).exp()) as f32;
            c = mix(
                scale(water, if left { 0.81 } else { 1.13 }),
                c,
                transmission,
            );
        }
        to_rgb(c)
    }
}
