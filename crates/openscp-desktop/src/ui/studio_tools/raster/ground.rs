//! Standalone Lot / lotAtlas.ts + paintPreview.ts. The 2D editor uses the
//! generic_lot diffuse sheet and authored channel heights, independently of
//! the 3D scene's normal atlas. Missing sheets use plain material colors.
use super::*;
use image::{Frame, RgbaImage};
use serde_json::Value;
use std::collections::BTreeSet;

pub struct Sheet {
    pub(super) atlas: Option<Arc<crate::lot_preview::Atlas>>,
    pixels: RgbaImage,
    cell: [u32; 2],
    preview: [Bitmap; 16],
}
impl Sheet {
    fn decode(pixels: RgbaImage) -> Option<Self> {
        let cell = [pixels.width() / 4, pixels.height() / 4];
        if cell.contains(&0) {
            return None;
        }
        let preview = std::array::from_fn(|i| {
            let x = i as u32 % 4 * cell[0];
            let y = i as u32 / 4 * cell[1];
            let crop = image::imageops::crop_imm(&pixels, x, y, cell[0], cell[1]);
            let mut icon = image::imageops::resize(
                &crop.to_image(),
                48,
                48,
                image::imageops::FilterType::Triangle,
            );
            for pixel in icon.pixels_mut() {
                pixel.0.swap(0, 2);
                pixel[3] = 255
            }
            Arc::new(RenderImage::new(vec![Frame::new(icon)]))
        });
        Some(Self {
            atlas: None,
            pixels,
            cell,
            preview,
        })
    }
    pub fn load(app: &Services) -> Option<Self> {
        let data = app
            .block_on(service::raster_catalog::read_lot_preview_atlases(
                &app.state,
            ))
            .ok()??;
        let json = serde_json::to_value(data).ok()?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(json["lotSurfacePng"].as_str()?)
            .ok()?;
        let mut sheet = Self::decode(
            image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                .ok()?
                .into_rgba8(),
        )?;
        let normal = json["lotNormalAtlasPng"]
            .as_str()
            .and_then(|v| base64::engine::general_purpose::STANDARD.decode(v).ok())
            .and_then(|v| image::load_from_memory_with_format(&v, image::ImageFormat::Png).ok())
            .map(|v| v.into_rgba8());
        sheet.atlas =
            crate::lot_preview::Atlas::scene(Some(sheet.pixels.clone()), normal).map(Arc::new);
        Some(sheet)
    }
    fn sample(&self, tile: u8, x: usize, y: usize, period: [f64; 2], tint: [u8; 3]) -> [u8; 3] {
        let axis = |i: usize, coord: usize| {
            ((coord as f64 % period[i]) / period[i] * self.cell[i] as f64)
                .floor()
                .min(self.cell[i] as f64 - 1.) as u32
        };
        let texel = self.pixels.get_pixel(
            tile as u32 % 4 * self.cell[0] + axis(0, x),
            tile as u32 / 4 * self.cell[1] + axis(1, y),
        );
        std::array::from_fn(|i| ((texel[i] as u32 * tint[i] as u32 + 64) / 128).min(255) as u8)
    }
}

pub struct Materials<'a> {
    sheet: Option<&'a Sheet>,
    colors: [[u8; 3]; 4],
    pattern: [u8; 4],
    base: u8,
    borders: [[u8; 3]; 4],
    widths: [f64; 4],
    height: [f32; 4],
    curb: [f32; 4],
    period: [f64; 2],
    halo: usize,
}
impl<'a> Materials<'a> {
    pub fn new(art: &Art, sheet: Option<&'a Sheet>) -> Self {
        let v = &art.style.meta["lot"];
        let tile =
            |value: &Value, default: u8| value.as_u64().map(|i| i.min(15) as u8).unwrap_or(default);
        let colors = art.style.colors.map(|c| {
            let [_, r, g, b] = c.to_be_bytes();
            [r, g, b]
        });
        let pattern = std::array::from_fn(|i| tile(&v["colors"][i][3], 0));
        let base = tile(&v["baseTile"], 8);
        let widths: [f64; 4] = std::array::from_fn(|i| v["borderWidths"][i].as_f64().unwrap_or(0.));
        let borders = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                v["borderColors"][i][j]
                    .as_u64()
                    .map(|n| n as u8)
                    .unwrap_or(colors[i][j])
            })
        });
        let mpp = art.style.meta["sampling"]["metersPerPixel"]
            .as_f64()
            .unwrap_or(0.75);
        let period =
            std::array::from_fn(|i| (v["tilePeriod"][i].as_f64().unwrap_or(8.) / mpp).max(1.));
        let heights = |key: &str| std::array::from_fn(|i| v[key][i].as_f64().unwrap_or(0.) as f32);
        let height: [f32; 4] = heights("colorHeights");
        let curb: [f32; 4] = heights("borderHeights");
        let relief = height.iter().chain(&curb).any(|&f| f != 0.);
        let outline = (0..4).any(|i| widths[i] > 0. && v["outlineSlots"][i] == true);
        Self {
            sheet,
            colors,
            pattern,
            base,
            borders,
            widths,
            height,
            curb,
            period,
            halo: if outline { 9 } else { relief as usize },
        }
    }
    pub fn expand(&self, art: &Art, damage: &mut BTreeSet<usize>) {
        if self.halo == 0 || damage.len() == art.tile_count() {
            return;
        }
        let cols = (art.size[0] as usize).div_ceil(paint::TILE);
        let rows = (art.size[1] as usize).div_ceil(paint::TILE);
        for id in damage.clone() {
            let x = id % cols;
            let y = id / cols;
            for j in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(cols - 1) {
                    damage.insert(j * cols + i);
                }
            }
        }
    }
    fn region(&self, px: &[u8]) -> u8 {
        for i in (0..4).rev() {
            let weight = px[i] as f64 / 255.;
            if weight > 0.5 - self.widths[i] {
                return 2 * i as u8 + u8::from(weight <= 0.5 + self.widths[i]);
            }
        }
        8
    }
    fn relief(&self, region: u8) -> f32 {
        match region {
            8 => 0.,
            v if v % 2 == 0 => self.height[v as usize / 2],
            v => self.curb[v as usize / 2],
        }
    }
    fn shade(&self, region: u8, x: usize, y: usize, slope: i32) -> [u8; 4] {
        let color = match region {
            8 => self
                .sheet
                .map(|s| s.sample(self.base, x, y, self.period, [128; 3]))
                .unwrap_or([90; 3]),
            n if n % 2 != 0 => self.borders[n as usize / 2],
            n => {
                let slot = n as usize / 2;
                let tint = self.colors[slot];
                self.sheet
                    .map(|s| s.sample(self.pattern[slot], x, y, self.period, tint))
                    .unwrap_or(tint)
            }
        };
        let [r, g, b] = color.map(|c| {
            let (target, opacity) = match slope {
                -2 => (0, 85),
                -1 => (0, 43),
                1 => (255, 51),
                2 => (255, 102),
                _ => return c,
            };
            ((c as i32 * (255 - opacity) + target * opacity + 127) / 255) as u8
        });
        [b, g, r, 255]
    }
    pub fn tile(&self, art: &Art, [x, y, w, h]: [usize; 4]) -> Vec<[u8; 4]> {
        let [width, height] = art.size.map(|v| v as usize);
        let left = x.saturating_sub(self.halo);
        let top = y.saturating_sub(self.halo);
        let right = (x + w + self.halo).min(width);
        let bottom = (y + h + self.halo).min(height);
        let stride = right - left;
        let mut rgba = Vec::with_capacity(stride * (bottom - top) * 4);
        for row in top..bottom {
            for col in left..right {
                rgba.extend_from_slice(&art.sample(row * width + col))
            }
        }
        if self.halo > 1 {
            rgba = openscp_project::lot::edges(&rgba, stride, &art.style.meta["lot"])
        }
        let labels = rgba
            .chunks_exact(4)
            .map(|p| self.region(p))
            .collect::<Vec<_>>();
        let z = |n: usize| self.relief(labels[n]);
        let mut out = Vec::with_capacity(w * h);
        for row in y..y + h {
            for col in x..x + w {
                let i = (row - top) * stride + col - left;
                let slope =
                    if self.halo > 0 && row > 0 && row + 1 < height && col > 0 && col + 1 < width {
                        let g = z(i + 1) - z(i - 1) + z(i - stride) - z(i + stride);
                        ((g * 3.).clamp(-2., 2.) + 0.5).floor() as i32
                    } else {
                        0
                    };
                out.push(self.shade(labels[i], col, row, slope))
            }
        }
        out
    }
}

pub(super) fn toggle_relief(style: &mut paint::Style, i: usize, raised: bool) {
    let lot = &mut style.meta["lot"];
    for (key, default, value) in [
        (
            "outlineSlots",
            json!([false, false, false, false]),
            json!(true),
        ),
        (
            "borderWidths",
            json!([0, 0, 0, 0]),
            json!(if raised { 0.015 } else { 0. }),
        ),
        (
            "colorHeights",
            json!([0, 0, 0, 0]),
            json!(if raised { 0.5 } else { 0. }),
        ),
        (
            "borderHeights",
            json!([0, 0, 0, 0]),
            json!(if raised { 0.8 } else { 0. }),
        ),
    ] {
        if !lot[key].is_array() {
            lot[key] = default
        }
        lot[key][i] = value
    }
}
impl Studio {
    pub(super) fn raster_materials(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.tools.raster.desk;
        let s = d.style();
        let l = self.language;
        let slot = d.brush.slot;
        let lot = &s.meta["lot"];
        let raised = lot["borderWidths"][slot].as_f64().unwrap_or(0.) > 0.
            || lot["colorHeights"][slot].as_f64().unwrap_or(0.) > 0.;
        let target = lot["target"].is_object();
        let mut panel = stack().gap_2().flex_none();
        if !target {
            panel = panel.child(
                Switch::new("raster-curb")
                    .checked(raised)
                    .label(l.t("凸起边缘", "Raised edges"))
                    .on_click(cx.listener(move |s, value: &bool, _, cx| {
                        s.shell
                            .tools
                            .raster
                            .desk
                            .change_style(|style| toggle_relief(style, slot, *value));
                        cx.notify()
                    })),
            )
        }
        let pattern = lot["colors"][slot][3].as_u64().unwrap_or(0) as usize;
        let base = lot["baseTile"].as_u64().unwrap_or(8) as usize;
        panel = panel.child(
            row().children(
                [l.t("材质图案", "Material"), l.t("底图", "Base tile")]
                    .into_iter()
                    .enumerate()
                    .map(|(i, title)| {
                        ctl(
                            ("lot-pattern-group", i),
                            format!("{} {}", title, if i == 0 { pattern } else { base }),
                            d.pattern_base == (i == 1),
                            cx,
                            move |s, _, cx| {
                                s.shell.tools.raster.desk.pattern_base = i == 1;
                                cx.notify()
                            },
                        )
                    }),
            ),
        );
        let selected = if d.pattern_base { base } else { pattern };
        if d.sheet.is_none() {
            panel = panel.child(muted(
                p,
                l.t(
                    "未载入地面图集，画布显示材质平色。",
                    "Surface atlas unavailable. The canvas uses plain material colors.",
                ),
            ))
        }
        for y in 0..4 {
            panel = panel.child(row().gap_1().children((0..4).map(|x| {
                let i: usize = 4 * y + x;
                row()
                    .id(("raster-cell", i))
                    .debug_selector(move || format!("raster-cell-{i}"))
                    .h(px(46.))
                    .gap_0()
                    .flex_1()
                    .justify_center()
                    .rounded(px(4.))
                    .border_2()
                    .border_color(rgb(if selected == i { p.primary } else { p.line }))
                    .cursor_pointer().map(crate::ui::pressable)
                    .hover(move |d| d.border_color(rgb(p.brand)))
                    .when_some(d.sheet.as_ref(), |v, sheet| {
                        v.child(
                            img(sheet.preview[i].clone())
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .when(d.sheet.is_none(), |v| v.child(i.to_string()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let d = &mut s.shell.tools.raster.desk;
                        let base = d.pattern_base;
                        d.change_style(|style| {
                            let lot = &mut style.meta["lot"];
                            if base {
                                lot["baseTile"] = json!(i)
                            } else {
                                if !lot["colors"].is_array() {
                                    lot["colors"] = json!(style.colors.map(|c| {
                                        let [_, r, g, b] = c.to_be_bytes();
                                        [r, g, b, 0]
                                    }))
                                }
                                lot["colors"][slot][3] = json!(i)
                            }
                        });
                        cx.notify()
                    }))
            })))
        }
        panel
    }
}
#[cfg(test)]
mod tests {
    use super::{Art, Materials, Sheet, toggle_relief};
    use serde_json::json;
    #[test]
    fn raster_sheet_tiles_tint_and_channel_priority() {
        let mut image = image::RgbaImage::new(8, 8);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = image::Rgba([x as u8 * 20, y as u8 * 20, 128, 255])
        }
        let sheet = Sheet::decode(image).unwrap();
        let mut art = Art::new(0, [3, 1], vec![0, 0, 0, 0, 255, 0, 0, 255, 0, 255, 0, 0]);
        art.style.meta = json!({"lot":{"baseTile":8,"colors":[[128,128,128,0],[128,128,128,6],[128,128,128,0],[128,128,128,15]],"tilePeriod":[1.5,1.5]}});
        art.style.colors = [0x808080, 0x408080, 0x808080, 0x808080];
        let materials = Materials::new(&art, Some(&sheet));
        let result = materials.tile(&art, [0, 0, 3, 1]);
        assert_eq!(
            result,
            [[128, 80, 0, 255], [128, 120, 140, 255], [128, 40, 40, 255]]
        );
    }
    #[test]
    fn raster_relief_stitches_across_dirty_tile_edges() {
        let mut art = Art::new(0, [129, 6], vec![0; 129 * 6 * 4]);
        toggle_relief(&mut art.style, 0, true);
        for y in 0..6 {
            for x in 0..65 {
                art.pixels[(129 * y + x) * 4] = 255
            }
        }
        let material = Materials::new(&art, None);
        let entire = material.tile(&art, [0, 0, 129, 6]);
        for id in 0..art.tile_count() {
            let [x, y, w, h] = art.tile(id);
            let pixels = material.tile(&art, [x, y, w, h]);
            for j in 0..h {
                assert_eq!(
                    pixels[j * w..(j + 1) * w],
                    entire[(y + j) * 129 + x..(y + j) * 129 + x + w]
                )
            }
        }
    }
}

#[cfg(test)]
mod sample {
    use super::{Art, Materials, Services, Sheet, scope, service};
    #[test]
    #[ignore = "requires the read-only OPENSCP_DESKTOP_GRAPHICS fixture and adjacent packages"]
    fn raster_real_lot_atlas() {
        let path = std::path::PathBuf::from(
            std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").expect("OPENSCP_DESKTOP_GRAPHICS"),
        );
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/raster-tests")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(root.join("managed")).unwrap();
        let root = root.canonicalize().unwrap();
        let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
        store
            .set_workspace_config(&root.join("managed").to_string_lossy())
            .unwrap();
        drop(store);
        let svc = Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root,
        })
        .unwrap();
        let sheet = scope::acquire(
            &svc,
            path.parent().unwrap().display().to_string(),
            false,
            |_| Ok(Sheet::load(&svc)),
        )
        .unwrap()
        .expect("generic_lot diffuse 0xA0DA9E6C");
        let mut art = Art::new(0, [64, 64], [255, 0, 0, 0].repeat(4096));
        art.style.colors = [0x808080; 4];
        let rendered = Materials::new(&art, Some(&sheet)).tile(&art, [0, 0, 64, 64]);
        let distinct = rendered
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len();
        eprintln!(
            "generic_lot sheet {:?}, {} colors in tile 0",
            sheet.pixels.dimensions(),
            distinct
        );
        assert!(distinct > 1);
        let [r, g, b, _] = sheet.pixels.get_pixel(0, 0).0;
        assert_eq!(rendered[0], [b, g, r, 255]);
    }
}
