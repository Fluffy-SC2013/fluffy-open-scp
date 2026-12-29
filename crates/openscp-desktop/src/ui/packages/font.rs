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
        let data = self.data.clone();
        let l = p.language;
        stack().flex_1().child(deck::toolbar(p).child(deck::title(p,self.name.clone())).child(muted(p,workspace::size(data.len() as u64))))
            .child(scroll("package-type-samples").px_3().py_2().child(deck::pair(p,l.t("字形","Glyphs"),workspace::number(self.glyphs as usize)))
                .child(canvas(|_,_,_|{},move |b,_,w,_|{
                    let Ok(face)=Face::parse(&data,0)else{return};
                    let left=f32::from(b.origin.x);
                    let right=left+f32::from(b.size.width);
                    let mut y=f32::from(b.origin.y);
                    for (font_size,text) in [(34.,"SimCity 2013"),(19.,"ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789"),(22.,"城市模拟 建造道路 电力供水 幸福度")]{
                        let scale=font_size/f32::from(face.units_per_em());
                        y+=font_size*1.45;
                        let mut x=left;
                        for c in text.chars(){
                            let id=face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
                            let advance=f32::from(face.glyph_hor_advance(id).unwrap_or(face.units_per_em()))*scale;
                            if x>left && x+advance>right{x=left;y+=font_size*1.4;}
                            let mut glyph=Outline{path:PathBuilder::fill(),x,y,scale};
                            if face.outline_glyph(id,&mut glyph).is_some() && let Ok(path)=glyph.path.build(){w.paint_path(path,rgb(p.ink))}
                            x+=advance;
                        }
                        y+=font_size*0.6;
                    }
                }).w_full().h(px(420.)).flex_none()))
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn malformed_fonts_do_not_install_or_render() {
        assert!(super::Specimen::read(b"not a font").is_err());
    }
}
