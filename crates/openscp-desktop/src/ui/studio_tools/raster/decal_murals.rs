use super::{Design, Mask};

pub(super) fn paint(a: &mut Mask, d: Design, mode: usize) {
    match mode {
        20 => wave(a, d),
        21 => ridge(a, d),
        _ => bloom(a, d),
    }
}
fn gulls(a: &mut Mask, d: Design, x: i32, y: i32) {
    for i in 0..1 + 2 * d.detail {
        let u = x + 12 * i;
        let v = y + d.draw(62 + i, 12) - 6;
        let s = 3 + d.draw(54 + i, 5);
        a.path(
            &[
                u - s,
                v - s / 2,
                u - 2,
                v - 1,
                u,
                v + 1,
                u + 3,
                v - 2,
                u + s,
                v - 3,
            ],
            1,
            2,
        );
    }
}
fn wave(a: &mut Mask, d: Design) {
    let x = 160 + d.draw(4, 39);
    let y = 45 + d.draw(11, 12);
    let r = 27 + d.draw(31, 12);
    a.disc(x, y, r, 2, r, 1);
    for j in 0..4 {
        a.rect(x - r, y + 3 + j * 6, 2 * r + 1, 2, 0)
    }
    gulls(a, d, 157, 24);
    // Curled breaker, with the trough defined by the inner spiral.
    let peak = 10 + d.draw(12, 13);
    a.poly(
        &[
            (3, 110),
            (29, 88),
            (53, 46),
            (80, peak + 6),
            (103, peak),
            (128, peak + 6),
            (146, peak + 20),
            (152, peak + 32),
            (129, peak + 26),
            (115, peak + 33),
            (110, 65),
            (122, 85),
            (149, 95),
            (194, 89),
            (250, 70),
            (236, 104),
            (205, 116),
            (67, 123),
        ],
        1,
    );
    a.poly(
        &[
            (12, 106),
            (44, 77),
            (65, 42),
            (87, peak + 9),
            (119, peak + 6),
            (135, peak + 19),
            (112, peak + 24),
            (99, 62),
            (107, 84),
            (139, 100),
            (178, 101),
            (229, 83),
            (207, 107),
            (136, 114),
            (50, 116),
        ],
        3,
    );
    for i in 0..3 + d.detail {
        let x = 12 + 14 * i;
        a.poly(
            &[
                (x, 110),
                (x + 24, 85),
                (x + 41, 54 + i * 4),
                (x + 27, 91),
                (x + 8, 107),
            ],
            if i % 2 == 0 { 4 } else { 1 },
        );
    }
    a.poly(
        &[
            (34, 78),
            (52, 41),
            (77, peak + 3),
            (98, peak - 4),
            (128, peak + 1),
            (151, peak + 20),
            (152, peak + 39),
            (140, peak + 24),
            (137, peak + 35),
            (125, peak + 21),
            (119, peak + 34),
            (111, peak + 20),
            (96, peak + 51),
            (96, peak + 29),
            (81, peak + 48),
            (84, peak + 24),
            (68, peak + 40),
            (67, peak + 27),
        ],
        4,
    );
    for i in 0..11 + 14 * d.detail {
        let t = d.draw(80 + i, 101) as f64 * 0.026 + 3.55;
        let (s, c) = t.sin_cos();
        let r = 2 + d.draw(170 + i, 5);
        let x = 100 + (52. * c) as i32;
        let y = peak + 43 + (43. * s) as i32 + d.draw(130 + i, 15) - 8;
        a.disc(x, y, r, 4, r, 1)
    }
    for j in 0..3 {
        let y = 80 + j * 12;
        a.poly(
            &[
                (145, y + 19),
                (189, y + 11),
                (239, y - 8),
                (252, y - 6),
                (215, y + 6),
                (193, y + 14),
            ],
            if j == 1 { 3 } else { 4 },
        );
    }
    if d.detail > 0 {
        a.poly(&[(174, 81), (211, 81), (202, 88), (182, 88)], 1);
        a.poly(&[(191, 54), (191, 79), (176, 79)], 4);
        a.poly(&[(194, 58), (206, 79), (194, 79)], 1);
    }
}
fn pine(a: &mut Mask, x: i32, y: i32, h: i32, c: u8) {
    a.rect(x - 1, y - h, 3, h, c);
    for i in 0..5 {
        let w = h * (4 + 2 * i) / 48;
        let j = y - h + i * h / 7;
        a.poly(
            &[
                (x, j),
                (x - w, j + h / 3),
                (x, j + h / 4),
                (x + w, j + h / 3),
            ],
            c,
        )
    }
}
fn ridge(a: &mut Mask, d: Design) {
    let x = 128 + d.draw(3, 65);
    let y = 45 + d.draw(4, 9);
    a.disc(x, y, 40, 2, 40, 1);
    gulls(a, d, x - 24, 28);
    for j in 0..3 {
        let v = 38 + j * 10;
        a.rect(x - 61 + j * 4, v, 122, 3, 0);
    }
    let u = 61 + d.draw(8, 48);
    let h = 15 + d.draw(6, 23);
    a.poly(
        &[
            (4, 93),
            (43, 46),
            (59, 53),
            (u, h),
            (146, 67),
            (179, 51),
            (199, 66),
            (229, 47),
            (251, 85),
            (220, 106),
            (43, 114),
        ],
        3,
    );
    a.poly(
        &[
            (20, 99),
            (u, h),
            (u - 3, h + 29),
            (u + 13, h + 22),
            (u + 5, h + 44),
            (144, 94),
            (87, 115),
        ],
        1,
    );
    a.poly(
        &[
            (u - 35, h + 35),
            (u, h),
            (u + 36, h + 31),
            (u + 12, h + 20),
            (u + 15, h + 29),
            (u - 2, h + 17),
            (u - 19, h + 39),
            (u - 14, h + 24),
        ],
        4,
    );
    a.poly(
        &[
            (109, 100),
            (175, 75),
            (205, 79),
            (241, 68),
            (253, 91),
            (241, 112),
            (142, 118),
            (62, 111),
        ],
        1,
    );
    a.poly(
        &[
            (170, 81),
            (203, 81),
            (135, 93),
            (188, 96),
            (108, 117),
            (73, 114),
            (155, 99),
            (110, 94),
        ],
        4,
    );
    for i in 0..10 + d.detail * 6 {
        let x = 8 + d.draw(60 + i, 72);
        let h = 16 + d.draw(90 + i, 41);
        pine(a, x, 100 + x / 5, h, 1);
        pine(a, 252 - x, 110, 11 + d.draw(135 + i, 38), 1);
    }
    for i in 0..d.detail + 1 {
        let y = 107 + i * 5;
        a.rect(61 + d.draw(312 + i, 52), y, 11 + d.draw(300 + i, 43), 2, 2);
    }
}
fn bloom(a: &mut Mask, d: Design) {
    a.scatter(d, 15, 2);
    for i in 0..7 {
        let angle = i as f64 * 0.88 + d.draw(i + 6, 12) as f64 * 0.02;
        let (s, c) = angle.sin_cos();
        let end = (63 + (59. * c) as i32, 63 + (58. * s) as i32);
        let b = (
            63 + (38. * c - 12. * s) as i32,
            63 + (38. * s + 12. * c) as i32,
        );
        let e = (
            63 + (30. * c + 14. * s) as i32,
            63 + (30. * s - 14. * c) as i32,
        );
        a.poly(&[(63, 63), b, end, e], 3);
        a.path(&[63, 63, end.0, end.1], 1, 2)
    }
    let n = 5 + d.draw(11, 4);
    let phase = d.draw(3, 100) as f64 / 41.;
    for i in 0..n {
        let (s, c) = (phase + i as f64 * std::f64::consts::TAU / n as f64).sin_cos();
        let x = 64 + (28. * c) as i32;
        let y = 64 + (28. * s) as i32;
        let r = 14 + d.draw(i + 14, 6);
        a.disc(x, y, r + 2, 1, r + 2, 1);
        a.disc(x, y, r, 2, r, 1);
        if d.detail > 0 {
            a.oval(x + (c * 8.) as i32, y + (s * 8.) as i32, 5, 4, 4)
        }
        a.path(&[x, y, 64, 64], 1, 2)
    }
    a.disc(64, 64, 22, 1, 22, 1);
    a.disc(64, 64, 17, 4, 17, 1);
    a.disc(64, 64, 11, 1, 11, 1);
    for i in 0..8 {
        let (s, c) = (i as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
        a.disc(64 + (6. * c) as i32, 64 + (6. * s) as i32, 2, 2, 2, 1);
    }
}
