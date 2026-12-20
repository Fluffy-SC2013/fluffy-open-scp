//! Projection, palette and route regression tests.
use super::raster::route_style;
use super::*;
use crate::{interchange::CITY_ROAD, transport::is_highway_entry};
mod retail;
use crate::native_height::RAW_PER_METER;
use crate::transport::{HIGHWAY_GROUND, RAIL_GROUND, SHIPPING_MAIN};
use std::path::PathBuf;

const TAU: f64 = std::f64::consts::TAU;
const SAMPLE_SIDE: usize = 256;
const SAMPLE_METERS: f32 = 8192.0;
const SAMPLE_SEA: f32 = -870.0;

/// Deterministic synthetic CapeTrinity-like field used by previews and tests.
struct Sample {
    heights: Vec<u16>,
    forest: Vec<u8>,
    soil: Vec<u8>,
    cities: Vec<ArtworkCity>,
    routes: Vec<Route>,
}

impl Sample {
    /// Borrow the sample as a renderer field.
    fn field(&self) -> ArtworkField<'_> {
        ArtworkField {
            heights: &self.heights,
            side: SAMPLE_SIDE,
            side_meters: SAMPLE_METERS,
            sea_level: SAMPLE_SEA,
            raw_per_meter: RAW_PER_METER as f32,
            biome: Biome::Temperate,
            forest: Some(&self.forest),
            soil: Some(&self.soil),
            routes: &self.routes,
            cities: &self.cities,
        }
    }
}

/// Gaussian bump in normalized field coordinates.
fn gauss(x: f64, y: f64, cx: f64, cy: f64, sigma: f64, height: f64) -> f64 {
    let dx = (x - cx) / sigma;
    let dy = (y - cy) / sigma;
    height * (-0.5 * (dx * dx + dy * dy)).exp()
}

/// Convert a normalized (east, north) point to a route vertex in region metres.
fn at(e: f64, n: f64) -> [f32; 3] {
    [
        ((e - 0.5) * f64::from(SAMPLE_METERS)) as f32,
        ((n - 0.5) * f64::from(SAMPLE_METERS)) as f32,
        0.0,
    ]
}

/// Build the deterministic sample field: eastern coastline/bay, western hills,
/// forest patches and a highway loop plus rail and local routes around the centre.
fn sample_field() -> Sample {
    let side = SAMPLE_SIDE;
    let mut heights = vec![0u16; side * side];
    let mut forest = vec![0u8; side * side];
    let mut soil = vec![0u8; side * side];
    for row in 0..side {
        let n = row as f64 / (side - 1) as f64;
        for col in 0..side {
            let e = col as f64 / (side - 1) as f64;
            let coast =
                0.86 - 0.30 * smoothstep(0.55, 0.92, n) - 0.28 * (1.0 - smoothstep(0.10, 0.45, n))
                    + 0.025 * (TAU * 3.0 * n + 0.4).sin();
            let land = smoothstep(-0.035, 0.045, coast - e);
            let depth = ((e - coast) / 0.22).clamp(0.0, 1.0);
            let hill = gauss(e, n, 0.36, 0.47, 0.065, 350.0)
                + gauss(e, n, 0.47, 0.37, 0.070, 250.0)
                + gauss(e, n, 0.29, 0.57, 0.060, 160.0)
                + gauss(e, n, 0.56, 0.55, 0.050, 70.0);
            let rise = 22.0 * ((coast - e) / 0.32).clamp(0.0, 1.0);
            let ridge = 1.0 - (2.0 * fbm(e * 9.0 + 5.3, n * 9.0 + 2.1, 0x51a1) - 1.0).abs();
            let ridged = (30.0 * (fbm(e * 7.0 + 3.1, n * 7.0 - 1.7, 0x51a0) - 0.5)
                + 48.0 * (ridge - 0.60))
                * land;
            let z = f64::from(SAMPLE_SEA) + land * (12.0 + rise + hill + ridged)
                - (1.0 - land) * (8.0 + 55.0 * depth);
            heights[row * side + col] = (((z + 1024.0) / 2048.0 * 65535.0)
                .round()
                .clamp(0.0, 65535.0)) as u16;
            let rel = (z - f64::from(SAMPLE_SEA)).max(0.0);
            let mott = fbm(e * 9.0 + 1.4, n * 9.0 + 7.2, 0x51b1);
            let cover = (smoothstep(12.0, 55.0, rel)
                * (0.80 + 0.45 * mott)
                * (0.55 + 0.45 * (1.0 - smoothstep(0.56, 0.70, e))))
            .clamp(0.0, 1.0);
            soil[row * side + col] = (cover * 255.0).round() as u8;
            let patch = fbm(e * 4.4 + 2.2, n * 4.4 - 0.8, 0x51c2);
            let planted = gauss(e, n, 0.575, 0.80, 0.055, 1.0)
                + gauss(e, n, 0.580, 0.69, 0.045, 0.85)
                + gauss(e, n, 0.600, 0.86, 0.040, 0.70)
                + gauss(e, n, 0.27, 0.68, 0.080, 0.9)
                + gauss(e, n, 0.22, 0.28, 0.075, 0.8);
            let trees = (land
                * (smoothstep(0.50, 0.72, patch) * 0.55 + planted.min(1.0))
                * (1.0 - smoothstep(190.0, 380.0, rel)))
            .clamp(0.0, 1.0);
            forest[row * side + col] = (trees * 255.0).round() as u8;
        }
    }
    let cities = vec![
        ArtworkCity {
            uid: "1026".into(),
            x: 1434.0,
            y: 2007.0,
            width_meters: 2048.0,
            height_meters: 2048.0,
        },
        ArtworkCity {
            uid: "1027".into(),
            x: -1600.0,
            y: 1200.0,
            width_meters: 2048.0,
            height_meters: 2048.0,
        },
    ];
    let routes = vec![
        Route {
            entry_id: HIGHWAY_GROUND,
            vertices: vec![
                at(0.22, 0.22),
                at(0.32, 0.34),
                at(0.42, 0.47),
                at(0.54, 0.52),
                at(0.66, 0.52),
                at(0.73, 0.44),
                at(0.72, 0.34),
                at(0.62, 0.24),
                at(0.54, 0.14),
                at(0.40, 0.12),
                at(0.28, 0.16),
            ],
        },
        Route {
            entry_id: RAIL_GROUND,
            vertices: vec![
                at(0.14, 0.60),
                at(0.28, 0.64),
                at(0.42, 0.60),
                at(0.50, 0.68),
                at(0.55, 0.82),
            ],
        },
        Route {
            entry_id: CITY_ROAD,
            vertices: vec![
                at(0.16, 0.38),
                at(0.28, 0.42),
                at(0.40, 0.40),
                at(0.52, 0.34),
                at(0.58, 0.28),
            ],
        },
    ];
    Sample {
        heights,
        forest,
        soil,
        cities,
        routes,
    }
}

/// Native raw value for a world height in metres.
fn raw(z: f32) -> u16 {
    (((z + 1024.0) / 2048.0 * 65535.0)
        .round()
        .clamp(0.0, 65535.0)) as u16
}

/// Build a uniform flat field without layers or routes.
fn flat_field(heights: &[u16], side: usize, sea: f32) -> ArtworkField<'_> {
    ArtworkField {
        heights,
        side,
        side_meters: 8192.0,
        sea_level: sea,
        raw_per_meter: RAW_PER_METER as f32,
        biome: Biome::Temperate,
        forest: None,
        soil: None,
        routes: &[],
        cities: &[],
    }
}

/// Decode PNG bytes and assert the expected dimensions.
fn decode(png: &[u8], w: u32, h: u32) -> RgbaImage {
    let image = image::load_from_memory(png).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (w, h));
    image
}

/// Bounding box of pixels whose alpha is strictly greater than `min`.
fn alpha_bbox(image: &RgbaImage, min: u8) -> (u32, u32, u32, u32) {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in image.enumerate_pixels() {
        if p[3] > min {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    (x0, y0, x1, y1)
}

/// Mean RGB of a square patch centered at `(cx, cy)`.
fn patch_mean(image: &RgbaImage, cx: u32, cy: u32, radius: u32) -> [f32; 3] {
    let mut sum = [0.0f32; 3];
    let mut n = 0.0f32;
    for y in cy - radius..=cy + radius {
        for x in cx - radius..=cx + radius {
            let p = image.get_pixel(x, y);
            assert_eq!(p[3], 255, "patch ({x},{y}) must be opaque");
            for channel in 0..3 {
                sum[channel] += f32::from(p[channel]);
            }
            n += 1.0;
        }
    }
    sum.map(|v| v / n)
}

/// Output directory for generated preview PNGs (workspace `tmp`).
fn sample_dir() -> PathBuf {
    std::env::var_os("VANILLA_ARTWORK_SAMPLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/vanilla-isometric-20261219")
        })
}

/// A tall ridge near the rear cut must carry its road within the diamond.
#[test]
fn ridge_and_road_share_the_frame() {
    let heights = [raw(-370.0); 16];
    let routes = [Route {
        entry_id: CITY_ROAD,
        vertices: vec![[3600., 3970., 0.], [3970., 3600., 0.]],
    }];
    let field = ArtworkField {
        routes: &routes,
        side_meters: 8192.,
        ..flat_field(&heights, 4, -870.)
    };
    let img = decode(
        &render_region_png(&field, &ArtworkAssets::default()).unwrap(),
        1280,
        720,
    );
    assert!(
        img.rows()
            .take(206)
            .flatten()
            .any(|p| p.0[..3] == ROAD_COLOR)
    );
    assert!(img.rows().take(191).flatten().all(|p| p[3] < 128));
}

/// Shallows reveal sediment before deep water does and retain distinct strata.
#[test]
fn cut_follows_depth_and_exposes_layers() {
    let heights = [raw(-871.0), raw(-971.0), raw(-871.0), raw(-971.0)];
    let field = flat_field(&heights, 2, -870.);
    let img = decode(
        &render_region_png(&field, &ArtworkAssets::default()).unwrap(),
        1280,
        720,
    );
    let shallow = img.get_pixel(513, 416);
    let deep = img.get_pixel(767, 416);
    assert!(shallow[0] > shallow[2] && deep[0] < deep[2]);
    assert!(img.get_pixel(513, 414)[0] + 10 < img.get_pixel(513, 424)[0]);
}

/// Verify that transparent background and block frame match vanilla.
#[test]
fn transparent_background_and_block_frame_match_vanilla() {
    let heights = vec![raw(-800.0); 16 * 16];
    let field = flat_field(&heights, 16, -870.0);
    let png = render_region_png(&field, &ArtworkAssets::default()).unwrap();
    let image = decode(&png, 1280, 720);
    assert_eq!(image.get_pixel(0, 0).0, [0, 0, 0, 0]);
    assert_eq!(image.get_pixel(1279, 719).0, [0, 0, 0, 0]);
    let transparent = image.pixels().filter(|p| p[3] == 0).count();
    assert!(transparent > 600_000, "background must stay transparent");
    let (x0, y0, x1, y1) = alpha_bbox(&image, 128);
    assert!((382..=390).contains(&x0), "top-face left edge at {x0}");
    assert!((890..=898).contains(&x1), "top-face right edge at {x1}");
    assert!((188..=196).contains(&y0), "top-face top edge at {y0}");
    assert!((548..=564).contains(&y1), "side bottom edge at {y1}");
    assert_eq!(image.get_pixel(640, 337)[3], 255, "top centre opaque");
    let (_, _, _, solid_bottom) = alpha_bbox(&image, 200);
    assert!(
        (548..=564).contains(&solid_bottom),
        "solid block bottom at {solid_bottom}"
    );
    let (sx0, _, sx1, sy1) = alpha_bbox(&image, 8);
    assert!(
        sx0 < 380 && sx1 > 900 && (570..600).contains(&sy1),
        "soft shadow bounds {sx0}..{sx1}, {sy1}"
    );
}

/// Verify that water land soil and forest are distinct.
#[test]
fn water_land_soil_and_forest_are_distinct() {
    let side = 16;
    let mut heights = vec![0u16; side * side];
    let mut soil = vec![0u8; side * side];
    let mut forest = vec![0u8; side * side];
    for row in 0..side {
        for col in 0..side {
            heights[row * side + col] = if col < 6 { raw(-920.0) } else { raw(-820.0) };
            soil[row * side + col] = if col >= 8 { 255 } else { 0 };
            forest[row * side + col] = if col >= 11 { 220 } else { 0 };
        }
    }
    let field = ArtworkField {
        heights: &heights,
        side,
        side_meters: 8192.0,
        sea_level: -870.0,
        raw_per_meter: RAW_PER_METER as f32,
        biome: Biome::Temperate,
        forest: Some(&forest),
        soil: Some(&soil),
        routes: &[],
        cities: &[],
    };
    let image = decode(
        &render_region_png(&field, &ArtworkAssets::default()).unwrap(),
        1280,
        720,
    );
    // Vanilla-oriented screen points inside cells: water (e=.18,n=.45),
    // sand (.45,.5), grass (.65,.5) and forest (.82,.5).
    let water = patch_mean(&image, 571, 391, 3);
    assert!(
        water[2] > water[0] + 15.0 && water[2] > water[1],
        "water {water:?}"
    );
    let sand = patch_mean(&image, 627, 344, 3);
    assert!(sand[0] > sand[1] && sand[1] > sand[2], "sand {sand:?}");
    let grass = patch_mean(&image, 678, 315, 3);
    assert!(
        grass[1] > grass[0] + 10.0 && grass[1] > grass[2] + 20.0,
        "grass {grass:?}"
    );
    let trees = patch_mean(&image, 721, 291, 3);
    assert!(trees[1] > trees[0], "forest must stay green {trees:?}");
    let lum = |c: [f32; 3]| c[0] + c[1] + c[2];
    assert!(
        lum(trees) + 25.0 < lum(grass),
        "forest darker than grass: {trees:?} vs {grass:?}"
    );
}

/// Verify that roads are yellow and rail is white.
#[test]
fn roads_are_yellow_and_rail_is_white() {
    let side = 16;
    let heights = vec![raw(-810.0); side * side];
    let soil = vec![255u8; side * side];
    let route = |entry_id, y: f32| Route {
        entry_id,
        vertices: vec![[-3000.0, y, 0.0], [0.0, y + 120.0, 0.0], [3000.0, y, 0.0]],
    };
    let routes = vec![route(HIGHWAY_GROUND, 0.0), route(RAIL_GROUND, 1500.0)];
    let field = ArtworkField {
        heights: &heights,
        side,
        side_meters: 8192.0,
        sea_level: -870.0,
        raw_per_meter: RAW_PER_METER as f32,
        biome: Biome::Temperate,
        forest: None,
        soil: Some(&soil),
        routes: &routes,
        cities: &[],
    };
    let image = decode(
        &render_region_png(&field, &ArtworkAssets::default()).unwrap(),
        1280,
        720,
    );
    let yellow = image
        .pixels()
        .filter(|p| p[0] > 240 && p[1] > 210 && p[2] < 70)
        .count();
    let white = image
        .pixels()
        .filter(|p| p[0] > 235 && p[1] > 235 && p[2] > 235)
        .count();
    assert!(yellow > 150, "yellow highway pixels: {yellow}");
    assert!(white > 100, "white rail pixels: {white}");
    assert_eq!(route_style(HIGHWAY_GROUND).unwrap().0, ROAD_COLOR);
    assert_eq!(route_style(RAIL_GROUND).unwrap().0, RAIL_COLOR);
    assert_eq!(route_style(CITY_ROAD).unwrap().0, ROAD_COLOR);
    assert_eq!(route_color(crate::interchange::INTERNAL), Some(ROAD_COLOR));
    assert!(route_style(SHIPPING_MAIN).is_none());
}

/// Verify that city zoom is 350x245 centered and omits routes.
#[test]
fn city_zoom_is_350x245_centered_and_omits_routes() {
    let sample = sample_field();
    let field = sample.field();
    let png = render_city_zoom_png(&field, 0, &ArtworkAssets::default()).unwrap();
    let image = decode(&png, 350, 245);
    assert_eq!(image.get_pixel(0, 0).0, [0, 0, 0, 0]);
    let (x0, y0, x1, y1) = alpha_bbox(&image, 128);
    assert!((14..=24).contains(&x0), "zoom left edge at {x0}");
    assert!((326..=336).contains(&x1), "zoom right edge at {x1}");
    assert!((8..=16).contains(&y0), "zoom top edge at {y0}");
    assert!((208..=222).contains(&y1), "zoom side bottom at {y1}");
    let centre_x = (x0 + x1) as f32 * 0.5;
    assert!(
        (centre_x - 174.0).abs() <= 6.0,
        "city zoom centred at {centre_x}"
    );
    let (_, _, _, all_bottom) = alpha_bbox(&image, 8);
    assert!(
        (230..=244).contains(&all_bottom),
        "zoom shadow bottom at {all_bottom}"
    );
    // Roads are ignored by the city zoom: identical when routes are removed.
    let mut no_routes = sample_field();
    no_routes.routes.clear();
    let field_without = no_routes.field();
    assert_eq!(
        render_city_zoom_png(&field_without, 0, &ArtworkAssets::default()).unwrap(),
        png
    );
    // Different cities sample different terrain.
    assert_ne!(
        render_city_zoom_png(&field, 1, &ArtworkAssets::default()).unwrap(),
        png
    );
    assert!(render_city_zoom_png(&field, 2, &ArtworkAssets::default()).is_err());
    // No yellow highway paint leaks into the zoom.
    assert_eq!(
        image
            .pixels()
            .filter(|p| p[0] > 240 && p[1] > 210 && p[2] < 70)
            .count(),
        0
    );
}

/// Verify that forest and biome change the zoom palette.
#[test]
fn forest_and_biome_change_the_zoom_palette() {
    let sample = sample_field();
    let field = sample.field();
    let forested = decode(
        &render_city_zoom_png(&field, 0, &ArtworkAssets::default()).unwrap(),
        350,
        245,
    );
    let mut bare = sample_field();
    bare.forest.fill(0);
    let bare_field = bare.field();
    let bare_png = render_city_zoom_png(&bare_field, 0, &ArtworkAssets::default()).unwrap();
    let cleared = decode(&bare_png, 350, 245);
    let dark = |image: &RgbaImage| {
        image
            .pixels()
            .filter(|p| {
                p[3] == 255 && p[1] > p[0] && i32::from(p[1]) > i32::from(p[2]) + 20 && p[0] < 110
            })
            .count()
    };
    assert!(
        dark(&forested) > dark(&cleared) + 500,
        "forest patch must darken greens: {} vs {}",
        dark(&forested),
        dark(&cleared)
    );
    let desert_city = ArtworkCity {
        uid: "1026".into(),
        x: 1434.0,
        y: 2007.0,
        width_meters: 2048.0,
        height_meters: 2048.0,
    };
    let desert_field = ArtworkField {
        biome: Biome::Desert,
        cities: std::slice::from_ref(&desert_city),
        ..bare_field
    };
    assert_ne!(
        render_city_zoom_png(&desert_field, 0, &ArtworkAssets::default()).unwrap(),
        bare_png
    );
}

/// Verify that extreme heights and invalid fields fail safely.
#[test]
fn extreme_heights_and_invalid_fields_fail_safely() {
    let mut pixels = 0usize;
    for value in [0u16, 1, 32768, u16::MAX] {
        let heights = vec![value; 4 * 4];
        let field = flat_field(&heights, 4, -870.0);
        let image = decode(
            &render_region_png(&field, &ArtworkAssets::default()).unwrap(),
            1280,
            720,
        );
        pixels += image.pixels().filter(|p| p[3] == 255).count();
    }
    assert!(pixels > 100_000, "extreme height renders must stay opaque");
    let tiny = flat_field(&[u16::MAX; 4], 2, 0.0);
    let png = render_region_png(&tiny, &ArtworkAssets::default()).unwrap();
    assert_eq!(decode(&png, 1280, 720).get_pixel(640, 337)[3], 255);
    // Malformed native assets fall back to the procedural renderer.
    let bad_assets = ArtworkAssets {
        terrain: Some([vec![1, 2, 3], vec![], vec![9], vec![4, 5]]),
        water_foam: Some(b"not a png".to_vec()),
        forest_models: vec![],
    };
    let fallback = decode(&render_region_png(&tiny, &bad_assets).unwrap(), 1280, 720);
    assert_eq!(fallback.get_pixel(640, 337)[3], 255);
    let extreme_city = ArtworkCity {
        uid: "1".into(),
        x: 1.0e30,
        y: -1.0e30,
        width_meters: 2048.0,
        height_meters: 2048.0,
    };
    let extreme = ArtworkField {
        heights: &[u16::MAX; 4],
        side: 2,
        side_meters: f32::MIN_POSITIVE,
        sea_level: 1.0e30,
        raw_per_meter: f32::MIN_POSITIVE,
        biome: Biome::Desert,
        forest: Some(&[255, 255, 255, 255]),
        soil: Some(&[255, 255, 255, 255]),
        routes: &[],
        cities: std::slice::from_ref(&extreme_city),
    };
    assert!(render_region_png(&extreme, &ArtworkAssets::default()).is_ok());
    assert!(render_city_zoom_png(&extreme, 0, &ArtworkAssets::default()).is_ok());

    let heights = vec![raw(-800.0); 16 * 16];
    let base = flat_field(&heights, 16, -870.0);
    let default = ArtworkAssets::default();
    let bad_heights = vec![0u16; 15];
    assert!(
        render_region_png(
            &ArtworkField {
                heights: &bad_heights,
                ..base
            },
            &default
        )
        .is_err()
    );
    assert!(
        render_region_png(
            &ArtworkField {
                side_meters: 0.0,
                ..base
            },
            &default
        )
        .is_err()
    );
    assert!(
        render_region_png(
            &ArtworkField {
                raw_per_meter: f32::NAN,
                ..base
            },
            &default
        )
        .is_err()
    );
    assert!(
        render_region_png(
            &ArtworkField {
                sea_level: f32::INFINITY,
                ..base
            },
            &default
        )
        .is_err()
    );
    let bad_forest = vec![0u8; 3];
    assert!(
        render_region_png(
            &ArtworkField {
                forest: Some(&bad_forest),
                ..base
            },
            &default
        )
        .is_err()
    );
    let bad_routes = vec![Route {
        entry_id: HIGHWAY_GROUND,
        vertices: vec![[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]],
    }];
    assert!(
        render_region_png(
            &ArtworkField {
                routes: &bad_routes,
                ..base
            },
            &default
        )
        .is_err()
    );
    let bad_cities = vec![ArtworkCity {
        uid: "x".into(),
        x: 0.0,
        y: 0.0,
        width_meters: 0.0,
        height_meters: 2048.0,
    }];
    assert!(
        render_region_png(
            &ArtworkField {
                cities: &bad_cities,
                ..base
            },
            &default
        )
        .is_err()
    );
    assert!(render_city_zoom_png(&base, 0, &default).is_err());
}

/// Verify that sample previews write to tmp and are deterministic.
#[test]
fn sample_previews_write_to_tmp_and_are_deterministic() {
    let sample = sample_field();
    let field = sample.field();
    let assets = ArtworkAssets::default();
    let region = render_region_png(&field, &assets).unwrap();
    assert_eq!(
        region,
        render_region_png(&field, &assets).unwrap(),
        "region render is deterministic"
    );
    let zoom_a = render_city_zoom_png(&field, 0, &assets).unwrap();
    let zoom_b = render_city_zoom_png(&field, 1, &assets).unwrap();
    assert_eq!(zoom_a, render_city_zoom_png(&field, 0, &assets).unwrap());
    let dir = sample_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("region-1280x720.png"), &region).unwrap();
    std::fs::write(dir.join("city-zoom-1026-350x245.png"), &zoom_a).unwrap();
    std::fs::write(dir.join("city-zoom-1027-350x245.png"), &zoom_b).unwrap();
    let region_image = decode(&region, 1280, 720);
    let water = region_image
        .pixels()
        .filter(|p| p[3] == 255 && i32::from(p[2]) > i32::from(p[0]) + 25 && p[2] > p[1])
        .count();
    let green = region_image
        .pixels()
        .filter(|p| {
            p[3] == 255
                && i32::from(p[1]) > i32::from(p[0]) + 15
                && i32::from(p[1]) > i32::from(p[2]) + 20
        })
        .count();
    let yellow = region_image
        .pixels()
        .filter(|p| p[0] > 240 && p[1] > 210 && p[2] < 70)
        .count();
    let white = region_image
        .pixels()
        .filter(|p| p[0] > 235 && p[1] > 235 && p[2] > 235)
        .count();
    assert!(water > 8_000, "sample water pixels: {water}");
    assert!(green > 5_000, "sample green pixels: {green}");
    assert!(yellow > 200, "sample yellow pixels: {yellow}");
    assert!(white > 100, "sample white pixels: {white}");
}
