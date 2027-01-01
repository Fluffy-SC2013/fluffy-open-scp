use super::{Design, Mask, Recipe};

pub(super) fn paint(a: &mut Mask, d: Design, r: &Recipe) {
    if r.mode == 15 {
        wordmark(a, d, &r.sub, false);
        return;
    }
    let mut icon = Mask::new(128, 128);
    match r.mode {
        12 => mascot(&mut icon, d),
        13 => monogram(&mut icon, d),
        _ => burger(&mut icon, d),
    }
    if d.flip {
        icon.reflect()
    }
    if r.sub.is_empty() {
        *a = icon;
        return;
    }
    if r.mode == 13 {
        a.stamp(&icon, 0, 0);
        let lines = r.title();
        let rows = lines.split_whitespace().collect::<Vec<_>>();
        let pitch = 115 / rows.len() as i32;
        for (i, s) in rows.iter().enumerate() {
            let h = (pitch - 7).min(55);
            let y = 129 + i as i32 * pitch + (pitch - h) / 2;
            let w = (s.len() as i32 * (h + 6)).min(116);
            a.txt(
                s,
                (128 - w) / 2,
                y,
                w,
                h,
                if i + 1 == rows.len() { 4 } else { 3 },
                5,
                0,
            )
        }
        a.rect(9, 248, 110, 3, 2);
        return;
    }
    let (x, b) = if d.flip { (128, 0) } else { (0, 111) };
    let cut = 8 + d.draw(3, 10);
    let c = if r.mode == 14 { 2 } else { 3 };
    match d.variant() {
        1 => {
            a.plate(b + 1, 21, 143, 41, cut, c);
            a.plate(b + 6, 62, 132, 45, cut, 1);
            a.rect(b + 9, 103, 123, 3, 2);
        }
        2 => {
            a.oval(b + 72, 63, 72, 57, 2);
            a.oval(b + 72, 63, 68, 53, 1);
            a.plate(b + 2, 35, 141, 57, 10, 1);
            if d.detail > 0 {
                for i in 0..5 {
                    a.disc(b + 40 + 16 * i, 22, 3, c, 3, 1);
                    a.disc(b + 40 + 16 * i, 104, 3, c, 3, 1)
                }
            }
        }
        _ => {
            a.plate(b + 2, 19, 141, 90, cut, c);
            a.plate(b + 6, 23, 133, 82, cut - 2, 1);
        }
    }
    if d.detail > 0 && d.variant() != 2 {
        for i in 0..2 + d.detail {
            let y = 14 - i * 4;
            let w = 110 - 16 * i - d.draw(8 + i, 10);
            a.rect(b + (144 - w) / 2, y, w, 2, 2);
            a.rect(b + (144 - w) / 2, 127 - y, w, 2, 3);
        }
    }
    let left = if d.flip { 10 } else { 128 };
    if !r.word.is_empty() {
        a.txt(
            &r.word,
            left + 4,
            32,
            109,
            21,
            if d.variant() == 1 { 1 } else { c },
            3,
            0,
        );
        a.rect(left + 6, 59, 104, 2, c);
    }
    let y = if r.word.is_empty() && d.variant() != 1 {
        47
    } else {
        68
    };
    a.txt(&r.sub, left, y, 114, 29, 4, 5, 2);
    a.stamp(&icon, x, 0);
}

fn mascot(a: &mut Mask, d: Design) {
    let (x, y) = (64, 66);
    a.disc(x, y, 59, 1, 59, 1);
    a.disc(x, y, 59, 3, 4, 1);
    if d.variant() == 1 {
        a.disc(x, y, 49, 2, 49, 1);
    } else {
        a.disc(x, y, 49, 3, 49, 5);
    }
    let n = 12 + 4 * d.draw(4, 4);
    for i in 0..n {
        let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
        a.disc(
            x + (52. * c).round() as i32,
            y + (52. * s).round() as i32,
            2,
            4,
            2,
            1,
        );
    }
    let ears = 14 + d.draw(6, 5);
    for dx in [-32, 32] {
        a.disc(x + dx, 34, ears + 3, 4, ears + 3, 1);
        a.disc(x + dx, 34, ears, 1, ears, 1);
        a.disc(x + dx, 34, ears - 7, 2, ears - 7, 1);
    }
    a.oval(x, 68, 45, 38, 1);
    a.oval(x, 68, 42, 35, 4);
    let gaze = d.draw(7, 6) - 2;
    for dir in [-1, 1] {
        let u = x + dir * 19;
        for j in -5..=5 {
            a.disc(u + j * dir / 2, 66 + j, 10, 1, 10, 1)
        }
        if dir == 1 && d.draw(8, 3) == 0 {
            a.path(&[u - 6, 68, u, 63, u + 6, 68], 4, 3);
        } else {
            a.disc(u + gaze, 64, 4, 3, 4, 1);
            a.disc(u + gaze - 1, 62, 2, 4, 2, 1);
        }
        a.oval(u + dir * 8, 81, 6, 3, 2);
        a.oval(u + dir * 6, 103, 14, 10, 1);
        a.oval(u + dir * 6, 103, 11, 7, 4);
        for i in -1..=1 {
            a.rect(u + dir * 6 + 4 * i, 104, 2, 5, 2)
        }
    }
    a.poly(&[(58, 78), (70, 78), (64, 85)], 1);
    a.path(&[57, 85, 60, 88, 64, 85, 68, 88, 71, 85], 1, 2);
    if d.variant() == 2 {
        a.plate(22, 54, 84, 8, 4, 1);
        for u in [44, 84] {
            a.plate(u - 16, 55, 32, 21, 5, 1);
            a.path(&[u - 8, 70, u + 1, 60], 3, 4);
            a.path(&[u, 70, u + 9, 60], 4, 2);
        }
    }
    if d.detail > 0 && d.variant() != 1 {
        let u = 47 + d.draw(16, 33);
        a.poly(
            &[
                (u - 13, 30),
                (u - 17, 10),
                (u - 6, 18),
                (u, 3),
                (u + 6, 18),
                (u + 17, 10),
                (u + 13, 30),
            ],
            2,
        );
        a.sparkle(u, 20, 6, 4)
    }
    if d.detail > 1 {
        a.sparkle(10, 73, 9, 4);
        a.sparkle(112, 50, 11, 4)
    }
}
fn monogram(a: &mut Mask, d: Design) {
    let bevel = 9 + d.draw(6, 13);
    if d.variant() == 1 {
        a.disc(64, 64, 60, 3, 60, 1);
        a.disc(64, 64, 55, 1, 55, 1);
        for i in 0..3 {
            let y = 26 + i * (18 + d.draw(3, 4));
            a.path(
                &[28, y + 24, 64, y, 100, y + 24],
                if i == 1 { 4 } else { 2 },
                10,
            );
        }
        for i in 0..d.detail {
            a.disc(64, 95 + 9 * i, 3, 4, 3, 1)
        }
        return;
    }
    if d.variant() == 2 {
        a.poly(
            &[(5, 34), (64, 3), (123, 34), (123, 94), (64, 125), (5, 94)],
            3,
        );
        a.poly(
            &[
                (13, 38),
                (64, 11),
                (115, 38),
                (115, 90),
                (64, 117),
                (13, 90),
            ],
            1,
        );
        a.poly(&[(25, 42), (62, 23), (100, 42), (63, 62)], 4);
        a.poly(&[(25, 49), (59, 67), (59, 105), (25, 86)], 2);
        for i in 0..=d.detail {
            let x = 68 + 11 * i;
            a.path(&[x, 66 - 6 * i, x, 101 - 6 * i], 3, 5 + d.draw(8 + i, 4))
        }
        return;
    }
    a.plate(6, 4, 116, 120, bevel, 3);
    a.plate(11, 9, 106, 110, bevel - 3, 1);
    for i in 0..3 {
        let x = 22 + 30 * i;
        let j = 38 + d.draw(3 + i, 34);
        a.path(&[x + 10, 22, x + 10, j, x - 1, j + 12, x - 1, 104], 2, 17);
        a.path(&[x + 10, 22, x + 10, j, x - 1, j + 12, x - 1, 104], 4, 8);
        if d.detail > 0 {
            a.disc(x + 10, 22, 6, 4, 6, 1);
            a.disc(x - 1, 104, 6, 4, 6, 1)
        }
        if d.detail > 1 {
            a.disc(x + 10, 22, 3, 1, 3, 1);
            a.disc(x - 1, 104, 3, 1, 3, 1)
        }
    }
    a.path(&[107, 27, 107, 89, 94, 102], 3, 5);
}
fn burger(a: &mut Mask, d: Design) {
    a.disc(64, 64, 59, 1, 59, 1);
    a.disc(64, 64, 60, 2, 5, 1);
    a.disc(64, 64, 52, 3, 2, 1);
    let h = 24 + d.draw(4, 9);
    a.oval(64, 52, 44, h, 4);
    a.rect(17, 53, 94, 43, 1);
    for i in 0..6 + 4 * d.detail {
        let x = 34 + d.draw(15 + i, 61);
        let y = 32 + d.draw(55 + i, 14) + (x - 64).abs() / 5;
        if y < 50 {
            a.path(&[x, y, x + 3, y - 2], 2, 2)
        }
    }
    a.plate(16, 56, 96, 10, 4, 2);
    a.poly(
        &[(27, 69), (104, 69), (89, 83), (78, 73), (56, 85), (42, 74)],
        4,
    );
    for x in (22..110).step_by(7) {
        a.disc(x, 84 + d.draw(x, 4), 5, 3, 5, 1)
    }
    a.plate(23, 93, 82, 12, 5, 4);
    if d.detail > 0 {
        a.sparkle(14, 43, 9, 4);
        a.sparkle(111, 81, 10, 4)
    }
}
pub(super) fn tag(a: &mut Mask, d: Design, s: &str) {
    wordmark(a, d, s, true)
}
fn wordmark(a: &mut Mask, d: Design, s: &str, spray: bool) {
    let mut ink = Mask::new(256, 128);
    let w = (s.len() as i32 * 47).min(213);
    let slant = 7 + d.draw(4, 10);
    let height = 46 + d.draw(15, 15);
    let left = (256 - w - slant) / 2;
    ink.txt(s, left, (128 - height) / 2, w, height, 4, 9, slant);
    let mut shape = Mask::new(256, 128);
    let dir = if d.flip { -1 } else { 1 };
    let bow = 6 + d.draw(5, 10);
    let mut edge = Vec::new();
    for i in 0..ink.pixels.len() {
        if ink.pixels[i] == 0 {
            continue;
        }
        let x = i as i32 % 256;
        let y = i as i32 / 256
            + dir * (128 - x) / 10
            + if spray {
                ((x as f64 * 0.09).sin() * 4.) as i32
            } else {
                (x - 128).pow(2) * bow / 12000 - 6
            };
        let fill = match d.variant() {
            1 => {
                if (x + y) % 24 < 12 {
                    3
                } else {
                    4
                }
            }
            2 => {
                if (x - 8) / 22 % 2 == 0 {
                    3
                } else {
                    4
                }
            }
            _ => {
                if y < 60 {
                    4
                } else {
                    3
                }
            }
        };
        shape.dot(x, y, fill);
        edge.push((x, y));
    }
    a.scatter(d, 14, 2);
    if spray {
        for i in 0..10 + 8 * d.detail {
            let x = 20 + d.draw(70 + i, 215);
            let y = 26 + d.draw(110 + i, 54);
            let r = 6 + d.draw(160 + i, 16);
            a.disc(x, y, r, 2, r, 1);
            let end = (y + r + d.draw(200 + i, 39)).min(121);
            a.path(&[x, y, x, end], 2, 3);
            a.disc(x, end, 2, 2, 2, 1)
        }
    } else {
        a.poly(
            &[
                (8, 101),
                (246, 83),
                (215, 104),
                (177, 104),
                (189, 113),
                (38, 111),
            ],
            2,
        );
        a.path(&[24, 104, 139, 102, 192, 108], 4, 2);
    }
    for &(x, y) in &edge {
        a.rect(x - 3, y - 2, 13, 15, 1)
    }
    for &(x, y) in &edge {
        a.rect(x - 4, y - 4, 9, 9, 2)
    }
    for &(x, y) in &edge {
        a.rect(x - 2, y - 2, 5, 5, 1)
    }
    a.stamp(&shape, 0, 0);
    if d.detail > 0 {
        a.sparkle(27, 24, 14, 4);
        a.sparkle(227, 88, 12, 4)
    }
}
