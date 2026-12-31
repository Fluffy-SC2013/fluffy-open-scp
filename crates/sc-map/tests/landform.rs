use sc_map::{
    native_height::world,
    procedural::landform::{Landform, Style},
};

fn field(style: Style, seed: u32, water: u8, plains: u8, variation: u8) -> Vec<u16> {
    Landform {
        style,
        water,
        plains,
        variation,
    }
    .generate(seed, 128, -870., 140.)
}

#[test]
fn changing_seed_changes_geography_with_or_without_a_locked_style() {
    for (i, style) in Style::PRESETS.into_iter().enumerate() {
        let seed = 522 + i as u32;
        assert_eq!(Style::Random.resolve(seed), style);
        let a = field(style, seed, 50, 60, 55);
        assert_eq!(a, field(Style::Random, seed, 50, 60, 55));
        let b = field(style, seed + 1, 50, 60, 55);
        let flips = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| (world(**x) <= -870.) != (world(**y) <= -870.))
            .count();
        assert!(
            flips > a.len() / 40,
            "{style:?}: only {flips} water/land changes"
        );
        assert!(a == field(style, seed, 50, 60, 55));
    }
}

#[test]
fn settings_change_water_relief_and_meanders_independently() {
    for style in Style::PRESETS {
        let seed = u32::MAX;
        let dry = field(style, seed, 0, 60, 55);
        let wet = field(style, seed, 100, 60, 55);
        let ocean = |data: &[u16]| data.iter().filter(|&&z| world(z) <= -870.).count();
        assert!(ocean(&wet) > ocean(&dry), "{style:?}");
        let hills = field(style, seed, 50, 0, 55);
        let flat = field(style, seed, 50, 100, 55);
        assert_eq!(ocean(&hills), ocean(&flat));
        assert!(
            hills.iter().zip(&flat).filter(|(a, b)| a > b).count() > flat.len() / 20,
            "{style:?}"
        );
        let winding = field(style, seed, 50, 0, 100);
        assert!(hills != winding);
    }
}
