use super::{Driveway, Error, Input, Plan, Site, Tuning, frame::Frame, layout, quick};

fn lot(seed: usize) -> Input {
    Input {
        size: [320, 512],
        meters: [80., 128.],
        green: 26,
        parking: 18,
        seed,
        locked: None,
        base: 8,
    }
}

fn footprint(input: Input) -> Vec<u8> {
    let [w, h] = input.size.map(|v| v as usize);
    let mut image = vec![0; 4 * w * h];
    for y in 8..114 {
        for x in 23..74 {
            if y < 42 || x >= 47 {
                for row in y * 4..y * 4 + 4 {
                    for col in x * 4..x * 4 + 4 {
                        image[((h - 1 - row) * w + col) * 4 + 3] = 255;
                    }
                }
            }
        }
    }
    image
}

fn tile(p: &Plan, i: usize) -> u8 {
    let v = &p.pixels[4 * i..4 * i + 4];
    assert!(v.iter().filter(|&&v| v != 0).count() <= 1);
    v.iter()
        .position(|&v| v == 255)
        .map_or(p.base, |n| p.slots[n].unwrap()[3])
}

#[test]
fn l_court_preserves_footprint_and_provides_garden_or_pool() {
    let image = footprint(lot(0));
    let mut variants = vec![];
    for seed in 0..4 {
        let p = layout(lot(seed), 0, Some(&image), Driveway::Auto).unwrap();
        assert!(p.stalls > 0 && p.drive > 0. && p.green > 0.);
        let mut pocket = [0; 16];
        for y in 0..512 {
            for x in 0..320 {
                let t = tile(&p, y * 320 + x);
                if image[((511 - y) * 320 + x) * 4 + 3] != 0 {
                    assert_eq!(t, p.slots[0].unwrap()[3], "decoration over building");
                }
                if (23 * 4..47 * 4).contains(&x) && (42 * 4..114 * 4).contains(&y) {
                    assert!(!matches!(t, 4 | 7));
                    pocket[t as usize] += 1;
                }
            }
        }
        let trim = if p.slots.iter().flatten().any(|s| s[3] == 10) {
            9 // Full palette, shared with the parking stripes.
        } else {
            p.slots[3].unwrap()[3] as usize
        };
        assert!(pocket[8] + pocket[12..=15].iter().sum::<usize>() > 200 && pocket[trim] > 100, "{seed}: {pocket:?}");
        assert_eq!(pocket[10] > 1000, seed % 2 == 1);
        assert!(!variants.contains(&p.pixels));
        variants.push(p.pixels);
    }
}

#[test]
fn driveway_choices_keep_one_six_metre_opening_connected_to_aisle() {
    let image = footprint(lot(0));
    let mut openings = vec![];
    for side in [Driveway::Left, Driveway::Center, Driveway::Right] {
        let p = layout(lot(0), 0, Some(&image), side).unwrap();
        let asphalt = |x, y| matches!(tile(&p, (4 * y + 2) * 320 + 4 * x + 2), 4 | 7);
        let exit = (0..80).filter(|&x| asphalt(x, 127)).collect::<Vec<_>>();
        assert_eq!(exit.len(), 6);
        let x = exit[0];
        openings.push(x);
        assert_eq!(exit, (x..x + 6).collect::<Vec<_>>());
        // Flood 6 x 6 m squares. A touching corner or a one-pixel connection
        // must not count as a viable route.
        let mut seen = vec![false; 80 * 128];
        let mut todo = vec![122 * 80 + x];
        while let Some(i) = todo.pop() {
            if seen[i] {
                continue;
            }
            let (x, y) = (i % 80, i / 80);
            if x + 6 > 80 || y + 6 > 128 || !(y..y + 6).all(|v| (x..x + 6).all(|u| asphalt(u, v))) {
                continue;
            }
            seen[i] = true;
            todo.extend(super::neighbors(i, 80, 80 * 128));
        }
        assert!(seen[60 * 80..61 * 80].iter().any(|&v| v));
    }
    assert!(
        openings[0] < openings[1] && openings[1] < openings[2],
        "{openings:?}"
    );
}

#[test]
fn layout_rotates_with_street_on_non_square_lot() {
    let input = lot(1);
    let mask = footprint(input);
    let original = layout(input, 0, Some(&mask), Driveway::Auto).unwrap();
    for facing in 1..4 {
        let mut input = input;
        if facing != 2 {
            input.meters.reverse();
            input.size.reverse();
        }
        let [w, h] = input.size.map(|n| n as usize);
        let turn = |x, y| match facing {
            1 => (w - 1 - y, x),
            2 => (w - 1 - x, h - 1 - y),
            _ => (y, h - 1 - x),
        };
        let mut rotated = vec![0; mask.len()];
        let mut expected = vec![0; mask.len()];
        for y in 0..512 {
            for x in 0..320 {
                let (u, v) = turn(x, y);
                rotated[4 * ((h - 1 - v) * w + u) + 3] = mask[4 * ((511 - y) * 320 + x) + 3];
                let (a, b) = (4 * (v * w + u), 4 * (y * 320 + x));
                expected[a..a + 4].copy_from_slice(&original.pixels[b..b + 4]);
            }
        }
        let result = layout(input, facing, Some(&rotated), Driveway::Auto).unwrap();
        assert!(expected == *result.pixels);
        assert_eq!(result.slots, original.slots);
        assert_eq!(result.stalls, original.stalls);
    }
}

#[test]
fn paving_only_tiny_and_locked_lots_respect_the_palette() {
    let mut input = lot(0);
    input.parking = 0;
    input.green = 0;
    let diamond = layout(input, 0, None, Driveway::Auto).unwrap();
    input.seed = 1;
    let square = layout(input, 0, None, Driveway::Auto).unwrap();
    assert!(diamond.pixels != square.pixels);
    for p in [diamond, square] {
        assert_eq!((p.stalls, p.green, p.parking, p.drive), (0, 0., 0., 0.));
        assert_ne!(p.slots[0].unwrap()[3], p.slots[1].unwrap()[3]);
    }
    input = lot(1);
    input.locked = Some(quick(input, 0, None).unwrap().slots);
    let locked = layout(input, 0, None, Driveway::Right).unwrap();
    assert_eq!(Some(locked.slots), input.locked);
    assert!(locked.pixels == quick(input, 0, None).unwrap().pixels);
    input.locked = Some([None; 4]);
    assert!(matches!(
        layout(input, 0, None, Driveway::Left),
        Err(Error::Slots)
    ));
    input = lot(1);
    input.size = [8, 8];
    input.meters = [4., 4.];
    let small = layout(input, 0, None, Driveway::Auto).unwrap();
    assert_eq!(small.stalls, 0);
    assert!(small.pixels.chunks_exact(4).all(|v| v == [255, 0, 0, 0]));
}

fn mask(input: Input, occupied: impl Fn(usize, usize) -> bool) -> Vec<u8> {
    let [w, h] = input.size.map(|n| n as usize);
    let mut data = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            if occupied(x, y) {
                data[((h - 1 - y) * w + x) * 4 + 3] = 255;
            }
        }
    }
    data
}

fn check_mask(input: Input, data: &[u8], plan: &Plan) {
    let [w, h] = input.size.map(|n| n as usize);
    assert_eq!(plan.pixels.len(), data.len());
    for i in 0..w * h {
        let t = tile(plan, i);
        if data[((h - 1 - i / w) * w + i % w) * 4 + 3] != 0 {
            assert_eq!(
                t,
                plan.slots[0].unwrap()[3],
                "covered building at {} x {}",
                i % w,
                i / w
            );
        }
    }
}

#[test]
fn diagonal_walls_distinguish_real_courts_from_triangular_setbacks() {
    let input = Input {
        size: [84, 128],
        meters: [84., 128.],
        ..lot(1)
    };
    for angle in [12f64, 27., 45., 68., -27.] {
        let (s, c) = angle.to_radians().sin_cos();
        for wing in [false, true] {
            let local = |x: usize, y: usize| {
                let (dx, dy) = (x as f64 - 41.5, y as f64 - 59.5);
                (dx * c + dy * s, dy * c - dx * s)
            };
            let data = mask(input, |x, y| {
                let (u, v) = local(x, y);
                u.abs() < 23. && v.abs() < 28. && (!wing || v < -8. || u > 4.)
            });
            let cells = data
                .chunks_exact(84 * 4)
                .rev()
                .flat_map(|row| row.chunks_exact(4).map(|p| u8::from(p[3] > 0)))
                .collect();
            let mut site = Site::new(84, 128, 26, 18, cells);
            let frame = Frame::detect(&site).expect("strong wall axis");
            frame.recesses(&mut site);
            let deep = site
                .recess
                .iter()
                .zip(&site.dist)
                .filter(|(v, d)| **v && **d >= 5.)
                .count();
            if wing {
                assert!(deep > 400, "{angle} degrees, missed L recess {deep}");
            } else {
                assert!(deep < 20, "{angle} degrees, false recess {deep}");
            }
            for facing in 0..4 {
                let p = layout(input, facing, Some(&data), Driveway::Auto).unwrap();
                check_mask(input, &data, &p);
                assert!(p.stalls > 0 && p.drive > 0. && p.green > 0.);
                if wing {
                    let inside = (0..84 * 128)
                        .filter(|&i| {
                            let (u, v) = local(i % 84, i / 84);
                            (-23.0..4.).contains(&u)
                                && (-8.0..28.).contains(&v)
                                && tile(&p, i) == 10
                        })
                        .count();
                    assert!(inside > 8, "{angle} degrees, facing {facing}, no pool in L");
                }
            }
        }
    }
}

#[test]
fn replay_seed_and_edit_details_without_moving_the_aisle() {
    let data = footprint(lot(0));
    let run = |seed, t| layout(lot(seed), 0, Some(&data), t).unwrap();
    let t = Tuning {
        driveway: Driveway::Right,
        court: Some(3),
        paving: Some(0),
        ..Tuning::default()
    };
    let seed = u32::MAX as usize;
    let a = run(seed, t);
    let other = run(seed - 12, t);
    assert!(a.pixels != other.pixels);
    let b = run(seed, t);
    assert!(a.pixels == b.pixels && a.slots == b.slots);
    let count_water = |p: &Plan| (0..data.len() / 4).filter(|&i| tile(p, i) == 10).count();
    assert!(count_water(&a) > 500);
    for settings in [
        Tuning {
            court_percent: 55,
            ..t
        },
        Tuning {
            spacing_percent: 165,
            ..t
        },
        Tuning {
            paving: Some(1),
            ..t
        },
        Tuning {
            court: Some(2),
            ..t
        },
    ] {
        let b = run(seed, settings);
        assert!(a.pixels != b.pixels, "ignored {settings:?}");
        assert_eq!(
            (a.drive, a.stalls, a.parking),
            (b.drive, b.stalls, b.parking)
        );
        for i in 0..data.len() / 4 {
            let (x, y) = (tile(&a, i), tile(&b, i));
            assert_eq!(matches!(x, 4 | 7), matches!(y, 4 | 7));
            if settings.court == t.court && settings.court_percent == t.court_percent {
                assert_eq!(matches!(x, 8 | 10 | 12..=15), matches!(y, 8 | 10 | 12..=15));
            }
        }
        if settings.court_percent < 100 {
            assert!(count_water(&b) < count_water(&a) / 2);
        }
    }
}

#[test]
fn skinny_clipped_disconnected_enclosed_and_coarse_lots() {
    for [w, h] in [
        [1, 1],
        [2, 55],
        [5, 15],
        [6, 6],
        [9, 61],
        [16, 17],
        [42, 37],
        [49, 80],
        [137, 11],
    ] {
        for kind in 0..6 {
            let input = Input {
                size: [w, h],
                meters: [w as f64, h as f64],
                green: 100,
                parking: 100,
                ..lot(kind)
            };
            let data = mask(input, |x, y| match kind {
                0 => true,
                1 => x == y / 2,
                2 => x < 8 && y < 12 || x > 22 && y > 16,
                3 => (x.abs_diff(20)).max(y.abs_diff(18)) == 15,
                4 => (x + 3 * y) % 19 == 0,
                _ => false,
            });
            for facing in 0..4 {
                let p = layout(input, facing, Some(&data), Driveway::Auto).unwrap();
                check_mask(input, &data, &p);
                if kind == 0 || w.min(h) < 6 {
                    assert_eq!(p.stalls, 0);
                }
                assert!(p.drive + p.green + p.parking <= 100.2);
            }
        }
    }
    let input = Input {
        size: [45, 61],
        meters: [64., 90.],
        ..lot(7)
    };
    let data = mask(input, |_, _| true);
    let p = layout(input, 0, Some(&data), Driveway::Auto).unwrap();
    assert_eq!((p.green, p.parking, p.drive, p.stalls), (0., 0., 0., 0));
    check_mask(input, &data, &p);
}

#[test]
fn clearance_and_invalid_inputs_are_bounded() {
    let input = Input {
        size: [96, 96],
        meters: [96., 96.],
        ..lot(1)
    };
    let data = mask(input, |x, y| (30..66).contains(&x) && (30..66).contains(&y));
    let plan = layout(
        input,
        0,
        Some(&data),
        Tuning {
            clearance: 8,
            ..Tuning::default()
        },
    )
    .unwrap();
    for y in 22..74 {
        for x in 22..74 {
            if (30..66).contains(&x) || (30..66).contains(&y) {
                assert!(!matches!(tile(&plan, y * 96 + x), 4 | 7 | 8 | 10 | 12..=15));
            }
        }
    }
    for invalid in [
        Input {
            size: [u32::MAX, 1],
            ..input
        },
        Input {
            meters: [f64::NAN, 48.],
            ..input
        },
        Input {
            meters: [0., 512.],
            ..input
        },
        Input {
            parking: u32::MAX,
            ..input
        },
    ] {
        assert!(matches!(
            layout(invalid, 0, None, Driveway::Auto),
            Err(Error::Size)
        ));
    }
    assert!(matches!(
        layout(input, 0, Some(&data[4..]), Driveway::Auto),
        Err(Error::Size)
    ));
    assert!(matches!(
        layout(input, 4, None, Driveway::Auto),
        Err(Error::Size)
    ));
}

#[test]
fn fan_shaped_frontage_has_one_gate_and_wall_to_wall_paving() {
    let input = Input {
        size: [976, 488],
        meters: [244., 122.],
        green: 16,
        parking: 73,
        ..lot(1018176765)
    };
    let data = mask(input, |x, y| {
        let (u, v) = (x as f64 / 4. - 122., (487 - y) as f64 / 4.);
        (v > 16. && (u / 19.).powi(2) + ((v - 27.) / 11.).powi(2) < 1.)
            || (v > 22. + 0.00184 * u * u && v < 90. + 0.00195 * u * u && v < 277. - 1.96 * u.abs())
    });
    let mut previous = None;
    for (n, driveway) in [Driveway::Left, Driveway::Center, Driveway::Right]
        .into_iter()
        .enumerate()
    {
        let plan = layout(
            input,
            2,
            Some(&data),
            Tuning {
                driveway,
                paving: Some(n % 2),
                spacing_percent: 95,
                court_percent: 80,
                clearance: 2,
                ..Tuning::default()
            },
        )
        .unwrap();
        check_mask(input, &data, &plan);
        let asphalt = |y: usize| {
            (0..244usize)
                .filter(|x| matches!(tile(&plan, (y * 4 + 2) * 976 + x * 4 + 2), 4 | 7))
                .collect::<Vec<_>>()
        };
        let row = asphalt(5);
        assert!(row.len() >= 18 && row.windows(2).all(|w| w[1] == w[0] + 1));
        let start = row[0] + n * (row.len() - 6) / 2;
        assert_eq!(asphalt(0), (start..start + 6).collect::<Vec<_>>());
        assert_eq!(asphalt(3), asphalt(0));
        if let Some(prior) = previous.replace(row.clone()) {
            assert_eq!(prior, row);
        }
        for x0 in [0, 876] {
            assert!(
                (200..310).any(|y| (x0..x0 + 100).any(|x| tile(&plan, y * 976 + x) == 9)),
                "no paving near {x0}"
            );
        }
    }
}

#[test]
fn seeded_materials_vary_without_reassigning_roles() {
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..12 {
        let mut slots = [None; 4];
        let grass = super::finish_materials(
            seed,
            [Some(0), None, None, Some(1), Some(2), None, Some(3)],
            &mut slots,
        );
        let [floor, road, _, trim] = slots.map(Option::unwrap_or_default);
        assert!(matches!(grass, 8 | 12..=15));
        assert!(matches!(road[3], 4 | 7));
        assert!(floor[3] < 4 && trim[3] < 4 && floor[3] != trim[3]);
        seen.insert((floor[3], trim[3]));
    }
    assert_eq!(seen.len(), 12);
}
