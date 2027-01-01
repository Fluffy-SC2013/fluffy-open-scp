use super::{Driveway, Error, Input, Plan, layout, quick};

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
        .map_or(8, |n| p.slots[n].unwrap()[3])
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
                    assert_eq!(t, 3, "decoration over building");
                }
                if (23 * 4..47 * 4).contains(&x) && (42 * 4..114 * 4).contains(&y) {
                    assert_ne!(t, 7);
                    pocket[t as usize] += 1;
                }
            }
        }
        assert!(pocket[8] > 200 && pocket[9] > 100);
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
        let asphalt = |x, y| tile(&p, (4 * y + 2) * 320 + 4 * x + 2) == 7;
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
        assert!(p.slots.iter().flatten().any(|m| m[3] == 1));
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
