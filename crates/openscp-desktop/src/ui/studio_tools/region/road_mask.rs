//! map-fields.ts roadPreviewMask. Classify the entire connected area before
//! map-vegetation.ts expands a path by two cells. Dry parcels aren't roads.
use image::RgbaImage;

pub(super) fn road_mask(eco: &RgbaImage) -> Vec<u8> {
    let stride = eco.width() as usize;
    // 0 = non-candidate or already visited, 2 = waiting, 1 = road.
    let mut mask: Vec<u8> = eco
        .pixels()
        .map(|p| if p[1] == 0 && p[2] == 0 { 2 } else { 0 })
        .collect();
    let count = mask.len();
    let mut cells = Vec::new();
    for start in 0..count {
        if mask[start] != 2 {
            continue;
        }
        mask[start] = 0;
        cells.clear();
        cells.push(start);
        let (mut left, mut right) = (start % stride, start % stride);
        let (mut top, mut bottom) = (start / stride, start / stride);
        let mut head = 0;
        while head < cells.len() {
            let i = cells[head];
            head += 1;
            let (x, y) = (i % stride, i / stride);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            let mut visit = |j: usize| {
                if mask[j] == 2 {
                    cells.push(j);
                    mask[j] = 0;
                }
            };
            if x > 0 {
                visit(i - 1)
            }
            if x + 1 < stride {
                visit(i + 1)
            }
            if i >= stride {
                visit(i - stride)
            }
            if i + stride < count {
                visit(i + stride)
            }
        }
        let (width, height) = (right - left + 1, bottom - top + 1);
        // Original thresholds: aspect >= 1.6, area <= 35% of the ECO grid.
        if width.max(height) * 5 >= width.min(height) * 8 && cells.len() * 20 <= count * 7 {
            for &i in &cells {
                mask[i] = 1
            }
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::road_mask;
    use image::{Rgba, RgbaImage};

    fn control(w: u32, h: u32) -> usize {
        let field = RgbaImage::from_fn(20, 20, |x, y| {
            if x < w && y < h {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 1, 0])
            }
        });
        road_mask(&field).into_iter().map(usize::from).sum()
    }

    #[test]
    fn classify_dry_fields_and_keep_the_full_width_of_connected_roads() {
        assert_eq!(control(20, 20), 0);
        assert_eq!(control(7, 5), 0);
        assert_eq!(control(8, 5), 40);
        assert_eq!(control(7, 20), 140);
        assert_eq!(control(20, 8), 0);
    }

    #[test]
    fn no_diagonal_or_row_end_connections() {
        let mut grid = RgbaImage::from_pixel(8, 8, Rgba([0, 1, 0, 255]));
        for (x, y) in [(7, 1), (0, 2), (1, 3), (2, 4), (3, 4), (4, 4)] {
            grid.put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        let mask = road_mask(&grid);
        let hits: Vec<_> = mask
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v == 1).then_some(i))
            .collect();
        assert_eq!(hits, vec![34, 35, 36]);
    }
}
