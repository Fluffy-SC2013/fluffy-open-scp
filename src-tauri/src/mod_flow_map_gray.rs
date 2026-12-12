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
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Coast {
    // Water level at import, before the optional world offset.
    pub datum: f64,
    pub relief: f64,
    pub threshold: f64,
}

impl View {
    pub fn valid(self) -> bool {
        (1.0..=64.).contains(&self.zoom)
            && [self.x, self.y].iter().all(|x| (0.0..=100.).contains(x))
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
        self.sea() + RAW_PER_METER * if z <= self.threshold { -4. } else { z.max(2.) }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_tracks_png_orientation_and_preserves_values() {
        let mut t = Terrain {
            side: 4,
            side_meters: 8192.,
            sea_level: -870.,
            heights: (0..16).collect(),
        };
        View {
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
            zoom: 1.,
            x: 50.,
            y: 50.,
            coast: Some(Coast {
                datum: -870.,
                relief: 454.,
                threshold: 0.2,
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
