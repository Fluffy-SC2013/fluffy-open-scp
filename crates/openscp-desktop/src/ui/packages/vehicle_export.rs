//! Vehicles store six image slots. In particular, slot 0 is a paint mask,
//! not a building4 float parameter table. Hold the preview's resolved images
//! across the save dialog, even if the sibling package closes meanwhile.
use crate::{
    document::{Content, Document},
    ui::shell::packages::sections,
};
use anyhow::{Result, ensure};
use image::{ImageFormat, Rgba, RgbaImage};
use openscp_app::package_service::native_render::Vehicle;
use serde_json::json;
use std::{io::Cursor, path::Path, sync::Arc};

#[derive(Clone)]
pub(in crate::ui::shell::packages) struct Slots(Arc<[Arc<Vehicle>]>);

fn images(v: &Vehicle) -> Option<[&RgbaImage; 6]> {
    Some([
        &v.diffuse,
        v.normal.as_deref()?,
        v.specular.as_deref()?,
        v.control.as_deref()?,
        v.cabin.as_deref()?,
        v.palette.as_deref()?,
    ])
}

fn png(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

impl Slots {
    pub(in crate::ui::shell::packages) fn from_doc(doc: &Document) -> Option<Self> {
        let Content::Mesh(mesh) = &doc.content else {
            return None;
        };
        let mut materials = vec![];
        // Resolver interns one Arc per source material section. Preserve the
        // first mesh order and reject mixed models or incomplete slot lists.
        for part in &mesh.parts {
            let vehicle = part.texture.as_ref()?.vehicle.as_ref()?;
            images(vehicle)?;
            if !materials.iter().any(|v| Arc::ptr_eq(v, vehicle)) {
                materials.push(vehicle.clone());
            }
        }
        (!materials.is_empty()).then(|| Self(materials.into()))
    }

    pub(in crate::ui::shell::packages) fn single_material(&self) -> bool {
        self.0.len() == 1
    }

    // Bake only the view-independent base color in vehicle_pixel. Cabin and
    // sky reflections depend on the eye direction and are not part of albedo.
    pub(in crate::ui::shell::packages) fn base_color_png(&self) -> Result<Vec<u8>> {
        ensure!(self.single_material(), "model.materials");
        let [diffuse, _, _, control, _, palette] =
            images(&self.0[0]).ok_or_else(|| anyhow::anyhow!("model.slots"))?;
        let swatch = palette.get_pixel(0, 0);
        let mut paint = [0.92, 0.92, 0.9];
        if swatch[3] > 0 {
            for i in 0..3 {
                paint[i] = linear(swatch[i]);
            }
        }
        let (w, h) = diffuse.dimensions();
        let output = RgbaImage::from_fn(w, h, |x, y| {
            let d = diffuse.get_pixel(x, y);
            let mask = control.get_pixel(
                (2 * x + 1) * control.width() / (2 * w),
                (2 * y + 1) * control.height() / (2 * h),
            );
            let tint = (1. - f32::from(d[3]) / 255.) * f32::from(mask[2]) / 255.;
            let mut out = Rgba([255; 4]);
            for i in 0..3 {
                out[i] = srgb(linear(d[i]) * (1. - tint) + paint[i] * tint);
            }
            out
        });
        png(&output)
    }

    pub(in crate::ui::shell::packages) fn save(&self, dir: &Path, name: &str) -> Result<()> {
        let mut manifest = vec![];
        let mut files = vec![];
        for (i, v) in self.0.iter().enumerate() {
            for (slot, image) in images(v)
                .ok_or_else(|| anyhow::anyhow!("model.slots"))?
                .into_iter()
                .enumerate()
            {
                let file = format!("{name}-mat{:02}-slot{slot}.png", i + 1);
                manifest.push(
                    json!({"material":i,"slot":slot,"file":file,"format":"png","available":true}),
                );
                files.push((dir.join(file), image));
            }
        }
        let path = dir.join(format!("{name}-texture-slots.json"));
        ensure!(
            !path.exists() && files.iter().all(|(file, _)| !file.exists()),
            "export.exists"
        );
        let metadata = serde_json::to_vec_pretty(&json!({"version":1,"slots":manifest}))?;
        for (file, image) in files {
            sections::save_new(&file, &png(image)?)?;
        }
        sections::save_new(&path, &metadata)?;
        Ok(())
    }
}

fn linear(channel: u8) -> f32 {
    let v = f32::from(channel) / 255.;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(v: f32) -> u8 {
    let c = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (c * 255.).round() as u8
}
