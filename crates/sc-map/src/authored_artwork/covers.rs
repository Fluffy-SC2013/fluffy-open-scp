//! SimCity_App PNGs and the Launcher controls which consume them.
//! The PNG dimensions are not necessarily the drawable's dimensions.
use super::{BROWSE_SHELL_SLOT, LOADING_BACKDROP_SLOT, THUMB_SLOT};
use image::{DynamicImage, ImageFormat, ImageReader, imageops::FilterType};
use std::io::Cursor;

pub const SAVE_SIZE: (u32, u32) = (312, 400);
pub const SELECTION_SIZE: (u32, u32) = (300, 135);
pub const LOADING_SIZE: (u32, u32) = (1280, 720);

#[derive(Clone, Copy)]
pub struct CoverSpec {
    pub kind: &'static str,
    pub slot: &'static str,
    pub stem: &'static str,
    pub size: (u32, u32),
    pub display: (u32, u32),
}

pub const COVERS: [CoverSpec; 3] = [
    // 0xC1806B34, control 236791249. Title and last-played occupy the first 42 px.
    CoverSpec {
        kind: "browseSellSheet",
        slot: BROWSE_SHELL_SLOT,
        stem: "browse-sell-sheet",
        size: SAVE_SIZE,
        display: (180, 215),
    },
    // 0x32A27FA1, control 238102358. A 160 x 145 mask clips this at x = 80.
    CoverSpec {
        kind: "thumb",
        slot: THUMB_SLOT,
        stem: "region-thumb",
        size: SELECTION_SIZE,
        display: (322, 145),
    },
    CoverSpec {
        kind: "loadingBackdrop",
        slot: LOADING_BACKDROP_SLOT,
        stem: "loading-backdrop",
        size: LOADING_SIZE,
        display: LOADING_SIZE,
    },
];

pub fn cover(kind: &str) -> Option<CoverSpec> {
    COVERS.into_iter().find(|s| s.kind == kind)
}

pub fn image_size(kind: &str) -> Option<(u32, u32)> {
    cover(kind).map(|s| s.size)
}

pub fn display_size(kind: &str) -> Option<(u32, u32)> {
    cover(kind).map(|s| s.display)
}

pub(super) fn artwork_id(name: &str) -> dbpf::ResourceId {
    dbpf::ResourceId {
        type_id: 0x2f7d_0004,
        group: 0,
        instance: sc_properties::region_3d::fnv1_lower(name),
    }
}

impl CoverSpec {
    /// An editor crop already encodes the display aspect into the PNG. Do
    /// not crop it a second time. Older projects retain the original asset
    /// on disk and receive a centred fit only in the generated package.
    pub fn encode(self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return Err("Map image must be 1..=4096 px per side".into());
        }
        let mut image = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
        if (w, h) != self.size {
            let (dw, dh) = self.display;
            let cw = ((h * dw + dh / 2) / dh).clamp(1, w);
            let ch = ((w * dh + dw / 2) / dw).clamp(1, h);
            image = image
                .crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch)
                .resize_exact(self.size.0, self.size.1, FilterType::Lanczos3);
        }
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image.into_rgba8())
            .write_to(&mut out, ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }

    /// Verify the final template-specific resource after namespace relocation.
    pub fn verify(self, rows: &[dbpf::OverlayEntry], template: &str) -> Result<(), String> {
        let id = artwork_id(&self.slot.replace("OpenSCPHalfCoast", template));
        let mut entries = rows.iter().filter(|row| row.id == id);
        let row = entries.next().ok_or("Missing authored map artwork")?;
        let size = ImageReader::with_format(Cursor::new(&row.data), ImageFormat::Png)
            .into_dimensions()
            .map_err(|e| e.to_string())?;
        if size != self.size || entries.next().is_some() {
            return Err(format!("Invalid map artwork for {}", self.kind));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ISOMETRIC_SLOT, replace};
    use super::*;
    use dbpf::OverlayEntry;
    use image::{Rgba, RgbaImage};
    use std::collections::BTreeMap;

    fn png(image: RgbaImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn legacy_wide_save_cover_uses_the_controls_center_without_double_cropping() {
        let spec = cover("browseSellSheet").unwrap();
        let source = RgbaImage::from_fn(1280, 720, |x, _| {
            let color = if (340..940).contains(&x) { 255 } else { 0 };
            Rgba([color, 64, 200, 255])
        });
        let out = spec.encode(&png(source)).unwrap();
        let saved = image::load_from_memory(&out).unwrap().into_rgba8();
        assert_eq!(saved.dimensions(), (312, 400));
        assert!(saved.get_pixel(4, 0)[0] > 250);
        assert_eq!(spec.encode(&out).unwrap(), out);
    }

    #[test]
    fn read_back_three_distinct_covers_and_independent_isometric() {
        let mut rows = Vec::new();
        let mut uploads = BTreeMap::new();
        let iso = png(RgbaImage::from_pixel(4, 4, Rgba([17, 0, 0, 255])));
        rows.push(OverlayEntry::new(artwork_id(ISOMETRIC_SLOT), Vec::new()));
        uploads.insert(ISOMETRIC_SLOT.to_owned(), iso.clone());
        for (kind, w, h, red) in [
            ("browseSellSheet", 1280, 720, 65),
            ("thumb", 640, 400, 123),
            ("loadingBackdrop", 1280, 720, 220),
        ] {
            let spec = cover(kind).unwrap();
            rows.push(OverlayEntry::new(artwork_id(spec.slot), Vec::new()));
            uploads.insert(
                spec.slot.to_owned(),
                png(RgbaImage::from_pixel(w, h, Rgba([red, 0, 0, 255]))),
            );
        }
        let map = dbpf::write_uncompressed_overlay(&rows).unwrap();
        let built = replace(&map, &[6000; 4], 2, -870., 32., &uploads).unwrap();
        let entries = dbpf::memory::entries(&built).unwrap();
        let find = |name| {
            &entries
                .iter()
                .find(|r| r.id == artwork_id(name))
                .unwrap()
                .data
        };
        assert_eq!(find(ISOMETRIC_SLOT), &iso);
        for (slot, w, h, red) in [
            ("BrowseSellSheet_OpenSCPHalfCoast", 312, 400, 65),
            ("thumb-OpenSCPHalfCoast", 300, 135, 123),
            ("OpenSCPHalfCoast_LoadingBackDrop", 1280, 720, 220),
        ] {
            let image = image::load_from_memory(find(slot)).unwrap().into_rgba8();
            assert_eq!(image.dimensions(), (w, h));
            assert_eq!(image.get_pixel(0, 0)[0], red);
        }
        for spec in COVERS {
            spec.verify(&entries, "OpenSCPHalfCoast").unwrap();
            assert!(spec.verify(&entries, "Missing").is_err());
        }
    }
}
