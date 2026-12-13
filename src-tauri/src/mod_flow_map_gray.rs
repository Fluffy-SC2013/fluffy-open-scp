//! Geographic framing is independent of vertical calibration and never changes authored world coordinates.
use super::map_editor::Draft;
use sc_map::{
    native_height::{BIAS, RAW_PER_METER},
    terrain::Terrain,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coast: Option<Coast>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lake: Option<Lake>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lake {
    pub relief: f64,
    pub threshold: f64,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Coast {
    // Water level at import, before the optional world offset.
    pub datum: f64,
    pub relief: f64,
    pub threshold: f64,
    // Older authored cutoffs classified water without shifting the vertical origin.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub relative: bool,
}

impl View {
    pub fn valid(self) -> bool {
        (1.0..=64.).contains(&self.zoom)
            && [self.x, self.y].iter().all(|x| (0.0..=100.).contains(x))
            && self.lake.is_none_or(|l| {
                (1.0..=10000.).contains(&l.relief) && (0.0..l.relief).contains(&l.threshold)
            })
            && self.coast.is_none_or(|c| {
                (-1024.0..1024.).contains(&c.datum)
                    && (1.0..=10000.).contains(&c.relief)
                    && (0.0..c.relief).contains(&c.threshold)
            })
    }
    pub fn crop(self, source: &mut Terrain) {
        let n = source.side;
        if n < 2 {
            return;
        }
        let size = ((n as f64 / self.zoom).round() as usize).clamp(2, n);
        if size == n {
            return;
        }
        let margin = n - size;
        let start = |pos: f64| (margin as f64 * pos / 100.).round() as usize;
        let x = start(self.x);
        // PNG rows start at the north edge; native height rows start in the south.
        let y = margin - start(self.y);
        for row in 0..size {
            let i = (row + y) * n + x;
            source.heights.copy_within(i..i + size, row * size);
        }
        source.heights.truncate(size * size);
        source.side = size;
    }
}

pub fn coast(d: &Draft) -> Option<Coast> {
    d.generation
        .gray_view
        .filter(|_| d.generation.native_heights && d.generation.mode == "grayscale")?
        .coast
}
impl Coast {
    fn sea(self) -> f64 {
        (self.datum - BIAS) * RAW_PER_METER
    }
    pub fn map(self, raw: f64) -> f64 {
        // A black ocean carries no bathymetry. Supply shallow water, then let
        // the existing distance-to-shore pass deepen it. Preserve mountain relief.
        let z = raw * self.relief / 65535.;
        let above = if self.relative { z - self.threshold } else { z };
        self.sea()
            + RAW_PER_METER
                * if z <= self.threshold {
                    -4.
                } else {
                    above.max(2.)
                }
    }
    pub fn mask(self, h: &[u16]) -> Vec<bool> {
        let sea = self.sea();
        h.iter().map(|&v| f64::from(v) > sea).collect()
    }
    pub fn restore(self, h: &mut [u16], land: &[bool]) {
        let dry = (self.sea() + 2. * RAW_PER_METER).round().clamp(0., 65535.) as u16;
        let wet = (self.sea() - 2. * RAW_PER_METER).round().clamp(0., 65535.) as u16;
        for (z, &is_land) in h.iter_mut().zip(land) {
            *z = if is_land {
                (*z).max(dry)
            } else {
                (*z).min(wet)
            };
        }
    }
}

/// Infer a normalized shoreline once, before framing. A crop may contain only land.
/// Sample at most 512² points, so scratch space does not scale with PNG resolution.
pub(super) fn lake_cutoff(t: &Terrain) -> Option<f64> {
    let n = t.side.min(512);
    if n < 16 {
        return None;
    }
    let mut bins = [0usize; 1024];
    let mut grid = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let v = usize::from(t.heights[(y * t.side / n) * t.side + x * t.side / n]);
            bins[v / 64] += 1;
            grid.push(v);
        }
    }
    // Require a sharp, near-bottom shelf and enough higher ground. Reject flat
    // images, mid-elevation plateaus and isolated pixels with a common value.
    let peak = (0..256).max_by_key(|&i| bins[i])?;
    let area = grid.len();
    if bins[peak] * 20 < area
        || bins[..peak.saturating_sub(2)].iter().sum::<usize>() * 50 > area
        || bins[peak + 16..].iter().sum::<usize>() * 10 < area
    {
        return None;
    }
    let mut shelf: Vec<_> = grid.iter().map(|&v| (v / 64).abs_diff(peak) <= 1).collect();
    let mut stack = Vec::new();
    let mut largest = 0;
    for i in 0..area {
        if !std::mem::take(&mut shelf[i]) {
            continue;
        }
        stack.push(i);
        let mut size = 0;
        while let Some(j) = stack.pop() {
            size += 1;
            let mut visit = |k: usize| {
                if std::mem::take(&mut shelf[k]) {
                    stack.push(k)
                }
            };
            if j % n > 0 {
                visit(j - 1)
            }
            if j % n + 1 < n {
                visit(j + 1)
            }
            if j >= n {
                visit(j - n)
            }
            if j + n < area {
                visit(j + n)
            }
        }
        largest = largest.max(size);
    }
    if largest * 25 < area {
        return None;
    }
    let floor = (peak + 2) as f64 / 1024.;
    // A second, broad shallow-water population can sit above the flat lake bed.
    // Use the trough between it and upland only with significant support on both sides.
    let mut broad = [0usize; 128];
    for (i, &count) in bins.iter().enumerate().skip(peak + 2) {
        broad[i / 8] += count;
    }
    let mut smooth = [0usize; 128];
    for (i, w) in broad.windows(5).enumerate() {
        smooth[i + 2] = w[0] + 2 * w[1] + 3 * w[2] + 2 * w[3] + w[4];
    }
    let start = peak / 8 + 3;
    let shoulder = (start..start + 8).max_by_key(|&i| smooth[i])?;
    let valley = (shoulder + 3..=shoulder + 18).min_by_key(|&i| smooth[i])?;
    let high = *smooth[valley + 1..=valley + 18].iter().max()?;
    if shoulder > start
        && smooth[shoulder] > smooth[start]
        && smooth[shoulder] > smooth[valley] * 2
        && high > smooth[valley] * 2
        && broad[start..valley].iter().sum::<usize>() * 20 >= area
        && smooth[valley] > 0
    {
        return Some((valley as f64 + 0.5) / 128.);
    }
    Some(floor)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lake_requires_connected_low_shelf_and_preserves_shore_height() {
        let mut t = Terrain {
            side: 64,
            side_meters: 8192.,
            sea_level: -870.,
            heights: vec![1700; 4096],
        };
        assert_eq!(lake_cutoff(&t), None);
        t.heights[2048..].fill(30000);
        let level = lake_cutoff(&t).unwrap();
        assert!(level > 1700. / 65535. && level < 0.03);
        for (i, h) in t.heights.iter_mut().enumerate() {
            *h = if i % 2 == 0 { 1700 } else { 30000 };
        }
        assert_eq!(lake_cutoff(&t), None);
        let c = Coast {
            datum: -870.,
            threshold: 74.,
            relief: 462.,
            relative: true,
        };
        for (z, want) in [(73., -874.), (75., -868.), (104., -840.)] {
            assert!(
                (sc_map::native_height::world(c.map(z * 65535. / 462.).round() as u16) - want)
                    .abs()
                    < 0.03
            );
        }
    }

    #[test]
    #[ignore = "requires Toronto 462m PNG and isolated OPENSCP_LAKE_ROOT"]
    fn toronto_lake_import() {
        use super::super::{
            map_editor::{defaults, import_height},
            map_editor_terrain::{apply_coastal_freeboard, height_field},
        };
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_LAKE_ROOT").unwrap());
        let a = import_height(
            &root,
            &serde_json::json!({"path":std::env::var("OPENSCP_LAKE_SOURCE").unwrap()}),
        )
        .unwrap();
        assert_eq!(a["blackCoast"], false);
        let threshold = (a["lakeCutoff"].as_f64().unwrap() * 4620.).round() / 10.;
        println!("Toronto cutoff {threshold} m");
        assert!((60.0..80.).contains(&threshold));
        let mut d = defaults(523);
        let g = &mut d.generation;
        g.mode = "grayscale".into();
        g.asset = a["asset"].as_str().unwrap().into();
        g.native_heights = true;
        g.processing = Some(Default::default());
        g.gray_view = Some(View {
            lake: Some(Lake {
                relief: 462.,
                threshold,
            }),
            zoom: 7.,
            x: 46.,
            y: 38.,
            coast: Some(Coast {
                datum: -870.,
                relief: 462.,
                threshold,
                relative: true,
            }),
        });
        let saved = serde_json::to_vec(&d).unwrap();
        let restored: Draft = serde_json::from_slice(&saved).unwrap();
        let mut h = height_field(&root, &restored).unwrap();
        apply_coastal_freeboard(&restored, &mut h).unwrap();
        let dry = |z| sc_map::native_height::world(z) > d.sea_level;
        let count = h.iter().filter(|&&v| dry(v)).count();
        println!("Toronto dry {count} of {}", h.len());
        let max_wet = h.iter().copied().filter(|&v| !dry(v)).max().unwrap();
        let depth = d.sea_level - sc_map::native_height::world(max_wet);
        println!("Shallowest Toronto water sample {depth} m");
        assert!(depth >= 10.);
        assert!((350000..620000).contains(&count));
        assert!(dry(h[900 * 1024 + 512]));
        assert!(!dry(h[100 * 1024 + 512]));
        assert!(restored.generation.gray_view == d.generation.gray_view);
    }

    #[test]
    fn crop_tracks_png_orientation_and_preserves_values() {
        let mut t = Terrain {
            side: 4,
            side_meters: 8192.,
            sea_level: -870.,
            heights: (0..16).collect(),
        };
        View {
            lake: None,
            zoom: 2.,
            x: 100.,
            y: 0.,
            coast: None,
        }
        .crop(&mut t);
        assert_eq!(t.heights, [10, 11, 14, 15]);
    }
    #[test]
    fn coastline_survives_filtering_without_stretching_mountains() {
        let c = Coast {
            datum: -870.,
            relief: 454.,
            threshold: 0.2,
            relative: false,
        };
        let mut h = [0., 15., 80., 65535.].map(|x| c.map(x).round() as u16);
        let mask = c.mask(&h);
        assert_eq!(mask, [false, false, true, true]);
        h.swap(1, 2);
        c.restore(&mut h, &mask);
        assert_eq!(c.mask(&h), mask);
        assert!((sc_map::native_height::world(h[3]) + 416.).abs() < 0.03);
    }
    #[test]
    #[ignore = "requires original 8192 m NYC fixture in OPENSCP_GRAY_PROJECT"]
    fn saved_new_york_lowland_import() {
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_GRAY_PROJECT").unwrap());
        let m = serde_json::from_slice(&std::fs::read(root.join("package.json")).unwrap()).unwrap();
        let mut d = super::super::map_editor::load(&root, &m, 523).unwrap();
        let field = super::super::map_editor_terrain::height_field;
        let dry = |h: &[u16]| {
            h.iter()
                .filter(|&&z| sc_map::native_height::world(z) > -870.)
                .count()
        };
        let old = field(&root, &d).unwrap();
        d.generation.offset = 0.;
        d.generation.max_elevation = None;
        d.generation.gray_view = Some(View {
            lake: None,
            zoom: 1.,
            x: 50.,
            y: 50.,
            coast: Some(Coast {
                datum: -870.,
                relief: 454.,
                threshold: 0.2,
                relative: false,
            }),
        });
        let new = field(&root, &d).unwrap();
        println!(
            "land samples {} -> {} of {}",
            dry(&old),
            dry(&new),
            new.len()
        );
        assert!(dry(&new) > dry(&old));
        let v = d.generation.gray_view.as_mut().unwrap();
        v.zoom = 6.;
        v.x = 54.;
        v.y = 44.;
        v.coast.as_mut().unwrap().threshold = 1.;
        let zoomed = field(&root, &d).unwrap();
        // Cross the Hudson, Manhattan and the East River from west to east.
        let is_land =
            |x: usize| sc_map::native_height::world(zoomed[(1023 - 690) * 1024 + x]) > d.sea_level;
        assert_eq!(
            [350, 480, 600, 690].map(is_land),
            [false, true, false, true]
        );
        let saved = serde_json::to_vec(&d).unwrap();
        let restored: Draft = serde_json::from_slice(&saved).unwrap();
        assert!(restored.generation.gray_view == d.generation.gray_view);
    }
}
