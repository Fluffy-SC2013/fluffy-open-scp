//! Build on a true 32-cell grid. Detail changes do not alter the pixel pitch.
use super::{Design, Mask};
pub(super) fn paint(a: &mut Mask, d: Design, mode: usize) {
    let mut g = Mask::new(a.w / 4, a.h / 4);
    match mode {
        16 => cat(&mut g, d),
        17 => rocket(&mut g, d),
        18 => noodles(&mut g, d),
        _ => harbor(&mut g, d),
    }
    for (i, &c) in g.pixels.iter().enumerate() {
        a.rect(i as i32 % g.w * 4, i as i32 / g.w * 4, 4, 4, c)
    }
}
fn cat(g: &mut Mask, d: Design) {
    let fur = if d.draw(12, 2) == 1 { 2 } else { 3 };
    let band = 5 - fur;
    g.oval(15, 14, 12, 12, 1);
    g.oval(15, 14, 11, 11, band);
    g.oval(15, 14, 10, 10, 1);
    g.rect(5, 13, 21, 11, 1);
    g.rect(7, 10, 17, 15, fur);
    for dir in [-1, 1] {
        let x = 15 + dir * 9;
        g.poly(&[(x - dir * 9, 11), (x, 3), (x + dir, 4), (x + dir, 15)], 1);
        g.poly(&[(x - dir * 7, 12), (x, 5), (x, 14)], fur);
        g.poly(&[(x - dir * 4, 11), (x - dir, 8), (x - dir, 11)], 4);
        let u = 15 + dir * 4;
        g.rect(u - 2, 14, 4, 5, 1);
        g.rect(u - 1 + d.draw(5, 2), 14, 2, 2, 4);
        g.rect(u - 1, 18, 2, 1, band);
        g.rect(15 + dir * 7 - 1, 19, 3, 1, 4);
        let b = 15 + dir * 12;
        g.plate(b - 3, 13, 7, 11, 2, 1);
        g.rect(b - 2, 15, 5, 7, band);
        g.rect(b + dir, 16, 1, 4, 4);
        g.rect(15 + dir * 5 - 3, 24, 7, 3, 1);
    }
    if d.variant() == 1 {
        g.rect(7, 14, 17, 2, 1);
        for x in [8, 16] {
            g.plate(x, 14, 7, 5, 1, 1);
            g.path(&[x + 1, 17, x + 3, 15], 4, 1);
        }
    } else if d.variant() == 2 {
        for x in [11, 19] {
            g.rect(x - 3, 14, 6, 5, fur);
            g.path(&[x - 2, 17, x, 15, x + 2, 17], 1, 2);
        }
    }
    g.rect(9, 22, 13, 4, 4);
    g.rect(11, 20, 9, 3, 4);
    g.path(&[12, 22, 13, 23, 15, 21, 17, 23, 18, 22], 1, 1);
    g.rect(14, 20, 3, 1, 1);
    g.rect(10, 26, 11, 2, 1);
    for i in 0..3 {
        g.rect(12 + 3 * i, 10, 2, 1 + d.draw(32 + i, 3), 1)
    }
    if d.detail > 0 {
        g.path(&[26, 22, 26, 26, 24, 28, 18, 28], 1, 2);
        g.rect(17, 27, 5, 3, band)
    }
    if d.detail > 1 {
        g.sparkle(4, 7, 4, 4);
        g.sparkle(28, 5, 3, 4)
    }
}
fn rocket(g: &mut Mask, d: Design) {
    let color = if d.draw(7, 2) == 1 { 2 } else { 3 };
    if d.variant() == 1 {
        g.disc(13, 16, 13, 3, 13, 1);
        for y in [12, 16, 20, 24] {
            g.rect(0, y, 27, 1, 0)
        }
    } else if d.variant() == 2 {
        g.path(&[5, 24, 23, 6], 2, 7);
        g.path(&[1, 23, 18, 6], 3, 1);
        g.path(&[8, 30, 26, 12], 3, 1);
    }
    for i in 0..6 * d.detail {
        let (x, y) = (2 + d.draw(i + 20, 28), 2 + d.draw(i + 40, 28));
        if i % 3 == 0 {
            g.sparkle(x, y, 3, 4)
        } else {
            g.dot(x, y, 3)
        }
    }
    for i in 0..4 {
        let u = 3 + d.draw(i + 8, 5);
        let x = 1 + i * 2;
        g.path(
            &[x, 29 - i, x + u, 29 - i - u],
            if i % 2 == 1 { 2 } else { 4 },
            2,
        )
    }
    g.poly(
        &[
            (6, 20),
            (6, 11),
            (10, 8),
            (20, 8),
            (23, 21),
            (21, 26),
            (12, 26),
        ],
        1,
    );
    g.poly(&[(7, 17), (7, 12), (11, 9), (17, 9)], color);
    g.poly(&[(14, 25), (22, 16), (22, 21), (20, 25)], color);
    g.poly(
        &[
            (7, 17),
            (18, 6),
            (24, 3),
            (30, 2),
            (29, 9),
            (26, 15),
            (15, 25),
        ],
        1,
    );
    g.poly(
        &[
            (9, 17),
            (19, 7),
            (24, 4),
            (29, 3),
            (28, 9),
            (25, 14),
            (15, 23),
        ],
        4,
    );
    g.poly(&[(21, 6), (29, 3), (27, 12)], color);
    g.path(&[9, 16, 15, 22], 1, 2);
    g.path(&[10, 21, 14, 17], 2, 2);
    g.disc(19, 13, 4, 1, 4, 1);
    g.disc(19, 13, 3, 5 - color, 3, 1);
    g.rect(18, 11, 2, 2, 4);
    if d.detail > 0 {
        g.path(&[2, 18, 4, 16], 4, 1);
        g.path(&[16, 30, 19, 27], 4, 1)
    }
}
fn noodles(g: &mut Mask, d: Design) {
    let tilt = d.draw(1, 4);
    for i in 0..3 {
        let u = 6 + 5 * i;
        let y = 4 + d.draw(i + 4, 5);
        g.path(&[u, 12, u + 1, 10, u - 1, y + 1, u, y - 2], 4, 1);
    }
    for i in 0..2 {
        g.path(&[14 + 5 * i, 16, 23 + i * 5 + tilt, 2 + i], 2, 2)
    }
    g.oval(15, 15, 14, 6, 1);
    g.oval(15, 15, 12, 4, 2);
    g.oval(11, 14, 5, 3, 4);
    g.disc(11, 14, 2, 2, 2, 1);
    for i in 0..4 + 2 * d.detail {
        g.rect(
            17 + d.draw(12 + i, 8),
            13 + d.draw(24 + i, 5),
            2,
            1,
            if i % 2 == 1 { 4 } else { 3 },
        )
    }
    g.poly(
        &[(1, 16), (30, 16), (28, 22), (21, 29), (10, 29), (3, 22)],
        1,
    );
    g.poly(
        &[(3, 17), (28, 17), (26, 22), (20, 27), (11, 27), (5, 22)],
        3,
    );
    if d.variant() == 1 {
        g.plate(4, 17, 23, 8, 3, 2);
        g.rect(12, 18, 8, 7, 4);
    } else if d.variant() == 2 {
        for i in 0..4 {
            g.path(&[6 + i * 5, 17, 10 + i * 4, 24], 2, 2)
        }
    }
    g.rect(4, 18, 23, 2, 4);
    g.rect(9, 28, 13, 2, 1);
    g.rect(11, 28, 9, 1, 2);
    for i in 0..4 {
        let x = 8 + i * 4;
        g.path(&[x, 21, x + 2, 23, x + 4, 21], 1, 1)
    }
    if d.detail > 1 {
        g.sparkle(4, 7, 3, 2);
        g.sparkle(29, 10, 3, 4)
    }
}
fn harbor(g: &mut Mask, d: Design) {
    let sun = 15 + d.draw(10, 34);
    g.disc(sun, 13, 11, 2, 11, 1);
    for y in [9, 12, 15, 18] {
        g.rect(sun - 11, y, 23, 1, 0)
    }
    for i in 0..12 * d.detail {
        g.dot(2 + d.draw(i + 400, 60), 2 + d.draw(i + 430, 11), 4)
    }
    for layer in 0..2 {
        let mut x = 2;
        while x < 60 {
            let k = x + layer * 94;
            let w = 3 + d.draw(k + 10, 5);
            let top = 6 + layer * 4 + d.draw(k + 13, 10);
            let c = if layer == 0 { 3 } else { 1 };
            g.rect(x, top, w, 23 - top, c);
            if w > 4 {
                g.rect(x + 1, top - 2, w - 2, 3, c);
                g.rect(x + 2, top - 5, 1, 4, c)
            }
            for u in (x + 1..x + w - 1).step_by(2) {
                for y in (top + 2..21).step_by(3) {
                    if d.draw(u + y * 31, 4) > 0 {
                        g.rect(
                            u,
                            y,
                            1,
                            2,
                            if layer == 0 {
                                1
                            } else if (x + y) % 3 == 0 {
                                2
                            } else {
                                4
                            },
                        )
                    }
                }
            }
            x += w + layer;
        }
    }
    g.rect(1, 22, 62, 2, 1);
    for i in 0..26 + 14 * d.detail {
        let y = 24 + d.draw(i + 180, 6);
        let x = 3 + d.draw(i + 240, 54);
        g.rect(
            x,
            y,
            1 + d.draw(i + 330, 6),
            1,
            if (sun - x).abs() < 8 {
                2
            } else if i % 3 == 0 {
                1
            } else {
                3
            },
        )
    }
}
