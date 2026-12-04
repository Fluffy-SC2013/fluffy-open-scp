//! Deterministic resource-grid exports. No game, filesystem or image generation service.
use crate::{Error, Snapshot, inspection::ResourceGrid};
use serde::Serialize;

pub const IMAGE_SIDE: usize = 512;

#[derive(Debug, Clone, Copy)]
pub enum OutputMode {
    Parameters,
    Png,
    Both,
}

/// Explicit linear display scale in raw cell units; does not alter parameters.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ImageScale {
    pub minimum: i32,
    pub maximum: i32,
}
impl Default for ImageScale {
    fn default() -> Self {
        Self {
            minimum: 0,
            maximum: 65_535,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ResourceParameters {
    pub snapshot_ticks: u32,
    pub grid: ResourceGrid,
    /// Exact signed cells in source row-major order (index = y * side + x).
    pub values: Vec<i32>,
    pub image_width: usize,
    pub image_height: usize,
    pub image_scale: ImageScale,
    /// Rows and columns are preserved without geographic rotation or flipping.
    pub image_sampling: &'static str,
    /// Low and high endpoint colors; values outside the range are clamped.
    pub low_rgba: [u8; 4],
    pub high_rgba: [u8; 4],
    /// Negative values are diagnostic magenta, retained exactly in values.
    pub negative_rgba: [u8; 4],
}

pub struct ResourceOutput {
    pub parameters: Option<ResourceParameters>,
    pub png: Option<Vec<u8>>,
}

impl Snapshot<'_> {
    /// Export one known resource layer from this exact snapshot. Missing layers
    /// return None. Parameters, PNG or both are available without parsing twice.
    /// PNG is always 512x512 RGBA; it is a grid visualization, not a terrain render.
    pub fn resource_output(
        &self,
        map_id: u32,
        mode: OutputMode,
        scale: ImageScale,
    ) -> Result<Option<ResourceOutput>, Error> {
        let Some(grid) = self
            .resource_grids()
            .into_iter()
            .find(|g| g.map_id == map_id)
        else {
            return Ok(None);
        };
        if scale.minimum < 0 || scale.maximum <= scale.minimum {
            return Err(Error::Invalid("invalid resource image scale"));
        }
        let map = self
            .maps
            .iter()
            .find(|m| m.id == map_id)
            .ok_or(Error::Invalid("resource map missing"))?;
        let high = match grid.kind {
            "coal" => [210, 210, 210, 255],
            "rawOre" => [232, 165, 55, 255],
            "crudeOil" => [180, 115, 220, 255],
            "groundPollution" => [156, 62, 190, 255],
            "radiation" => [58, 190, 88, 255],
            _ => [55, 175, 245, 255],
        };
        let low = [16, 20, 26, 255];
        let negative = [255, 0, 255, 255];
        let png = if matches!(mode, OutputMode::Png | OutputMode::Both) {
            let mut rgba = vec![0u8; IMAGE_SIDE * IMAGE_SIDE * 4];
            for y in 0..IMAGE_SIDE {
                for x in 0..IMAGE_SIDE {
                    let index = (y * map.side / IMAGE_SIDE) * map.side + x * map.side / IMAGE_SIDE;
                    let value = i32::from_be_bytes(
                        map.raw_cells()[index * 4..index * 4 + 4]
                            .try_into()
                            .unwrap(),
                    );
                    let color = if value < 0 {
                        negative
                    } else {
                        let numerator = i64::from(value.clamp(scale.minimum, scale.maximum))
                            - i64::from(scale.minimum);
                        let denominator = i64::from(scale.maximum) - i64::from(scale.minimum);
                        std::array::from_fn(|i| {
                            (i64::from(low[i])
                                + (i64::from(high[i]) - i64::from(low[i])) * numerator
                                    / denominator) as u8
                        })
                    };
                    rgba[(y * IMAGE_SIDE + x) * 4..(y * IMAGE_SIDE + x) * 4 + 4]
                        .copy_from_slice(&color);
                }
            }
            let mut bytes = Vec::new();
            {
                let mut encoder =
                    png::Encoder::new(&mut bytes, IMAGE_SIDE as u32, IMAGE_SIDE as u32);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder
                    .write_header()
                    .map_err(|_| Error::Invalid("PNG header encoding"))?;
                writer
                    .write_image_data(&rgba)
                    .map_err(|_| Error::Invalid("PNG image encoding"))?;
                writer
                    .finish()
                    .map_err(|_| Error::Invalid("PNG finish encoding"))?;
            }
            Some(bytes)
        } else {
            None
        };
        let parameters = matches!(mode, OutputMode::Parameters | OutputMode::Both).then(|| ResourceParameters {
            snapshot_ticks: self.header.ticks, grid, values: map.values().collect(),
            image_width: IMAGE_SIDE, image_height: IMAGE_SIDE, image_scale: scale,
            image_sampling: "nearest: source(x,y)=floor(output(x,y)*source_side/512); row-major; no flip",
            low_rgba: low, high_rgba: high, negative_rgba: negative,
        });
        Ok(Some(ResourceOutput { parameters, png }))
    }
}
