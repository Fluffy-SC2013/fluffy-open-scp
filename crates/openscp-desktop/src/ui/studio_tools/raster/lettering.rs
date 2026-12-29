//! Free text uses installed fonts only. Convert outlines straight into the
//! same mask as the brush, without a window, clipboard, or system registration.
use glam::Vec2;
use std::sync::OnceLock;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

fn load(paths: &[&str]) -> Option<Vec<u8>> {
    let windows = std::env::var_os("WINDIR").map(std::path::PathBuf::from);
    paths.iter().find_map(|path| {
        let p = if path.starts_with('/') {
            std::path::PathBuf::from(path)
        } else {
            windows.as_ref()?.join("Fonts").join(path)
        };
        let bytes = std::fs::read(p).ok()?;
        Face::parse(&bytes, 0).ok()?;
        Some(bytes)
    })
}
fn fonts(cjk: bool) -> Vec<Face<'static>> {
    static FIRST: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static SECOND: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let first = FIRST.get_or_init(|| {
        load(&[
            "segoeuib.ttf",
            "arialbd.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        ])
    });
    let mut faces = vec![];
    if let Some(bytes) = first
        && let Ok(face) = Face::parse(bytes, 0)
    {
        faces.push(face)
    }
    if cjk || faces.is_empty() {
        let second = SECOND.get_or_init(|| {
            load(&[
                "msyhbd.ttc",
                "msyh.ttc",
                "simhei.ttf",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/System/Library/Fonts/PingFang.ttc",
            ])
        });
        if let Some(bytes) = second
            && let Ok(face) = Face::parse(bytes, 0)
        {
            faces.push(face)
        }
    }
    faces
}

#[derive(Default)]
struct Outline {
    origin: Vec2,
    scale: Vec2,
    start: Vec2,
    end: Vec2,
    rows: Vec<Vec<(f32, i8)>>,
}
impl Outline {
    fn vertex(&self, x: f32, y: f32) -> Vec2 {
        self.origin + Vec2::new(x, -y) * self.scale
    }
    fn edge(&mut self, b: Vec2) {
        let a = self.end;
        self.end = b;
        if a.y == b.y {
            return;
        }
        let winding = if a.y < b.y { 1 } else { -1 };
        let first = (a.y.min(b.y) - 0.5).ceil().max(0.) as usize;
        let last = ((a.y.max(b.y) - 0.5).ceil().max(0.) as usize).min(self.rows.len());
        for row in first..last {
            let x = a.x + (b.x - a.x) * (row as f32 + 0.5 - a.y) / (b.y - a.y);
            self.rows[row].push((x, winding))
        }
    }
    fn finish(&mut self, mask: &mut [u8], w: usize) {
        for (row, edges) in self.rows.iter_mut().enumerate() {
            if edges.is_empty() {
                continue;
            }
            edges.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            let mut begin = 0;
            for &(x, sign) in edges.iter() {
                let end = (((x - 0.5).ceil().max(0.)) as usize).min(w);
                if winding != 0 && begin < end {
                    mask[row * w + begin..row * w + end].fill(1)
                }
                winding += sign as i32;
                begin = end;
            }
            edges.clear()
        }
    }
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.vertex(x, y);
        self.end = self.start
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.edge(self.vertex(x, y))
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, b, c) = (self.end, self.vertex(cx, cy), self.vertex(x, y));
        let steps = (a - 2. * b + c).length().sqrt().ceil().clamp(1., 128.) as usize;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            self.edge(a.lerp(b, t).lerp(b.lerp(c, t), t))
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (
            self.end,
            self.vertex(x1, y1),
            self.vertex(x2, y2),
            self.vertex(x, y),
        );
        let steps = ((a - 2. * b + c).length() + (b - 2. * c + d).length())
            .sqrt()
            .ceil()
            .clamp(1., 128.) as usize;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let mid = b.lerp(c, t);
            self.edge(a.lerp(b, t).lerp(mid, t).lerp(mid.lerp(c.lerp(d, t), t), t))
        }
    }
    fn close(&mut self) {
        self.edge(self.start)
    }
}
pub fn mask(size: [u32; 2], text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 240 {
        return None;
    }
    let faces = fonts(!text.is_ascii());
    if faces.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c.is_ascii_whitespace())
    {
        return Some(super::sign::lettering(size, text));
    }
    let lookup = |c: char| {
        faces.iter().enumerate().find_map(|(index, face)| {
            let glyph = face.glyph_index(c)?;
            let advance = face.glyph_hor_advance(glyph)? as f32 / face.units_per_em() as f32;
            Some((index, glyph, advance))
        })
    };
    let lines: Vec<Vec<(usize, GlyphId, f32)>> = text
        .lines()
        .map(|line| line.chars().map(lookup).collect::<Option<Vec<_>>>())
        .collect::<Option<Vec<_>>>()?;
    let widths: Vec<f32> = lines
        .iter()
        .map(|line| line.iter().map(|g| g.2).sum())
        .collect();
    let (w, h) = (size[0] as f32, size[1] as f32);
    let longest = widths.iter().copied().fold(0., f32::max).max(0.01);
    let line_count = lines.len() as f32;
    let fit_w = w * 0.86 / longest;
    let font = if lines.len() == 1 {
        (h * 0.45).floor().max(1.)
    } else {
        (h * 0.9 / (1. + (line_count - 1.) * 1.15)).min(fit_w)
    };
    let horizontal = font.min(fit_w);
    let mut mask = vec![0; (size[0] * size[1]) as usize];
    let mut pen = Outline {
        rows: vec![Vec::new(); size[1] as usize],
        ..Outline::default()
    };
    for (n, line) in lines.iter().enumerate() {
        let mut x = (w - widths[n] * horizontal) * 0.5;
        let center = h * 0.5 + (n as f32 - (line_count - 1.) * 0.5) * font * 1.15;
        for &(index, glyph, advance) in line {
            let face = &faces[index];
            let em = face.units_per_em() as f32;
            pen.scale = Vec2::new(horizontal, font) / em;
            pen.origin = Vec2::new(
                x,
                center + (face.ascender() as f32 + face.descender() as f32) * 0.5 * font / em,
            );
            if face.outline_glyph(glyph, &mut pen).is_some() {
                pen.finish(&mut mask, size[0] as usize)
            }
            x += advance * horizontal;
        }
    }
    mask.iter().any(|&n| n != 0).then_some(mask)
}
#[cfg(test)]
mod tests {
    #[test]
    fn raster_free_lettering_respects_line_breaks() {
        let mask = super::mask([256, 128], "ORBIT\nHOTEL").unwrap();
        assert!(mask[..256 * 64].contains(&1));
        assert!(mask[256 * 64..].contains(&1));
        assert!(super::mask([128, 64], "").is_none());
        if super::fonts(true)
            .iter()
            .any(|f| f.glyph_index('酒').is_some() && f.glyph_index('店').is_some())
        {
            assert!(super::mask([128, 64], "酒店").unwrap().contains(&1));
        }
    }
}
