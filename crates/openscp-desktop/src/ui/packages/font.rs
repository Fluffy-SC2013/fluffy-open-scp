//! Draw the selected face in a private canvas. Registering package fonts
//! globally would leak them between tabs and shadow the application's font.
use super::*;
use ttf_parser::{Face, OutlineBuilder};
pub(super) struct Specimen {
    data: Arc<Vec<u8>>,
    name: String,
    glyphs: u16,
}
struct Outline {
    path: PathBuilder,
    x: f32,
    y: f32,
    scale: f32,
}
impl Outline {
    fn pt(&self, x: f32, y: f32) -> Point<Pixels> {
        point(px(self.x + x * self.scale), px(self.y - y * self.scale))
    }
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.pt(x, y))
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.pt(x, y))
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.curve_to(self.pt(x, y), self.pt(x1, y1))
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path
            .cubic_bezier_to(self.pt(x, y), self.pt(x1, y1), self.pt(x2, y2))
    }
    fn close(&mut self) {
        self.path.close()
    }
}
impl Specimen {
    pub(super) fn read(data: &[u8]) -> Result<Self, CommandError> {
        let face = Face::parse(data, 0).map_err(support::invalid)?;
        let name = face
            .names()
            .into_iter()
            .filter(|v| v.name_id == ttf_parser::name_id::FULL_NAME)
            .find_map(|n| n.to_string())
            .unwrap_or_else(|| "TrueType".into());
        Ok(Self {
            data: Arc::new(data.to_vec()),
            name,
            glyphs: face.number_of_glyphs(),
        })
    }
    pub(super) fn display(&self, p: Palette) -> Div {
        // FontPreview.vue: two sizes of the same alphabet. The final CJK
        // sample is intentionally drawn with the application fallback face.
        const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789";
        let l = p.language;
        let Ok(face) = Face::parse(&self.data, 0) else {
            return stack().child(muted(
                p,
                l.t(
                    "字体加载失败，无法渲染字形",
                    "Font failed to load; glyphs cannot be rendered",
                ),
            ));
        };
        let metadata = format!(
            "{} · {} {}",
            self.name,
            workspace::number(self.glyphs as usize),
            l.t("个字形", "glyphs")
        );
        let header = row()
            .id("font-preview-header")
            .flex_none()
            .min_h(px(28.))
            .px(px(9.))
            .py(px(5.))
            .gap(px(7.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(3.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("T"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .flex_1()
                    .child(l.t("字体预览", "Font preview")),
            )
            .child(muted(
                p,
                format!("{} B", workspace::number(self.data.len())),
            ))
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(metadata.clone()).rounded(crate::ui::control_radius()).build(w, cx)
            });
        let samples = stack()
            .min_h(px(220.))
            .flex_none()
            .justify_center()
            .gap(px(12.))
            .p(px(24.))
            .overflow_hidden()
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(3.))
            .child(sample(&face, "SimCity 2013", 24., 30., p.ink))
            .child(sample(&face, ALPHABET, 14., 22.4, p.ink))
            .child(sample(&face, ALPHABET, 12., 19.2, p.muted))
            .child(muted(p, "城市模拟 建造道路 电力供水 幸福度").line_height(px(19.2)));
        stack().flex_1().child(
            scroll("package-type-samples")
                .p(px(8.))
                .gap(px(8.))
                .child(header)
                .child(samples),
        )
    }
}

// Give the flex layout the glyph advances instead of reserving a fixed-height
// canvas. Wrapping now contributes to the scroll extent of narrow panes.
fn sample(face: &Face<'_>, text: &str, font_size: f32, height: f32, color: u32) -> Div {
    let scale = font_size / f32::from(face.units_per_em());
    let y = (height + (f32::from(face.ascender()) + f32::from(face.descender())) * scale) * 0.5;
    div()
        .flex()
        .w_full()
        .flex_none()
        .flex_wrap()
        .children(text.chars().map(|ch| {
            let Some(id) = face.glyph_index(ch) else {
                return div()
                    .text_color(rgb(color))
                    .text_size(px(font_size))
                    .line_height(px(height))
                    .child(ch.to_string())
                    .into_any_element();
            };
            let advance =
                f32::from(face.glyph_hor_advance(id).unwrap_or(face.units_per_em())) * scale;
            let mut glyph = Outline {
                path: PathBuilder::fill(),
                x: 0.,
                y,
                scale,
            };
            let outline = face.outline_glyph(id, &mut glyph);
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    if outline.is_some() {
                        glyph.path.translate(bounds.origin);
                        if let Ok(path) = glyph.path.build() {
                            w.paint_path(path, rgb(color))
                        }
                    }
                },
            )
            .w(px(advance))
            .h(px(height))
            .flex_none()
            .into_any_element()
        }))
}
#[cfg(test)]
mod tests {
    #[test]
    fn malformed_fonts_do_not_install_or_render() {
        assert!(super::Specimen::read(b"not a font").is_err());
    }
}
