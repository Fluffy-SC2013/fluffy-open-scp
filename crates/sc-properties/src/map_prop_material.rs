//! RW4 38869BDA is used by both vehicle props and instanced bridge geometry.
//! Embedded textures on these meshes can be white 2x2 compatibility images.
//! The authoritative maps are the external slots of the bound material.
use image::RgbaImage;
use std::sync::Arc;

#[derive(Debug)]
pub struct PropMaterial {
    pub diffuse: Arc<RgbaImage>,
    pub normal: Option<Arc<RgbaImage>>,
    pub specular: Option<Arc<RgbaImage>>,
    pub control: Option<Arc<RgbaImage>>,
    pub cabin: Option<Arc<RgbaImage>>,
    pub palette: Option<Arc<RgbaImage>>,
}

impl PropMaterial {
    pub const SHADER_DEF: u32 = 0x3886_9BDA;

    pub fn load(mut pixels: impl FnMut(usize) -> Option<Arc<RgbaImage>>) -> Option<Self> {
        Some(Self {
            diffuse: pixels(0)?,
            normal: pixels(1),
            specular: pixels(2),
            control: pixels(3),
            cabin: pixels(4),
            palette: pixels(5),
        })
    }

    pub fn auxiliary_bytes(&self) -> usize {
        [
            &self.normal,
            &self.specular,
            &self.control,
            &self.cabin,
            &self.palette,
        ]
        .into_iter()
        .flatten()
        .map(|t| t.len())
        .sum()
    }
}
