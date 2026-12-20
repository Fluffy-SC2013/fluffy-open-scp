//! Native region comparison using installed data packages.
use super::*;

/// Render the real CapeTrinity region and city 1026 zoom with native retail
/// assets when a local SimCityData directory is present; skipped otherwise.
#[test]
#[ignore = "requires local SimCityData; run with --ignored for native previews"]
fn real_vanilla_region_preview() {
    let Some(game_dir) = std::env::var_os("OPENSCP_SIMCITY_DATA").map(PathBuf::from) else {
        return;
    };
    if !game_dir.join("SimCity_App.package").is_file() {
        eprintln!(
            "skipping real vanilla preview: {} missing",
            game_dir.display()
        );
        return;
    }
    let biome = Biome::Temperate;
    let assets = load_native_assets_from_game_dir(&game_dir, biome).expect("native assets");
    assert!(assets.terrain.is_some(), "terrain detail faces");
    assert!(assets.water_foam.is_some(), "native beach foam");
    assert!(!assets.forest_models.is_empty(), "native forest models");
    let group = 0xC2A9_C48F_u32;
    let mut loaded = None;
    for name in [
        "SimCity_RegionTerrain0.package",
        "SimCity_RegionTerrain1.package",
    ] {
        let Ok(pkg) = dbpf::Package::open(game_dir.join(name)) else {
            continue;
        };
        if let (Some(hgt), Some(ed)) = (
            sc_properties::region_3d::assembled_height(&pkg, group),
            sc_properties::region_3d::assembled_ed(&pkg, group),
        ) {
            loaded = Some((pkg, hgt, ed));
            break;
        }
    }
    let Some((pkg, hgt, (b0, b1, b2))) = loaded else {
        eprintln!("skipping real vanilla preview: region group not found");
        return;
    };
    let visible = sc_properties::region_3d::region_visible_size(&pkg, group);
    let sea_raw = sc_properties::region_map::region_water_level(&pkg, group)
        .unwrap_or(sc_properties::region_map::WATER_LEVEL);
    let sea = sea_raw as f32 / 32.0 - 1024.0;
    let start = ((16384.0 - visible * 0.5) / 8.0).max(0.0) as usize;
    let side = (visible / 8.0) as usize;
    let ed_start = ((16384.0 - visible * 0.5) / 16.0).max(0.0) as usize;
    let ed_side = ((visible / 16.0) as usize).max(1);
    let mut heights = Vec::with_capacity(side * side);
    for y in 0..side {
        let row = (start + y).min(4095) * 4096;
        heights.extend_from_slice(&hgt[row + start..row + start + side]);
    }
    let mut forest = vec![0u8; side * side];
    let mut soil = vec![0u8; side * side];
    for y in 0..side {
        let ey = ed_start + (y / 2).min(ed_side - 1);
        for x in 0..side {
            let ex = ed_start + (x / 2).min(ed_side - 1);
            let k = ey * 2048 + ex;
            forest[y * side + x] = b1[k];
            soil[y * side + x] = ((f64::from(b2[k]) * f64::from(b0[k])).sqrt())
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
    let (uids, pos, _) = sc_properties::region_3d::plot_table(&pkg, group).unwrap_or_default();
    // Map-editor city boxes are 2048 m; expanded 8k single-city regions pass 8192 m.
    let city_size = 2048.0;
    let cities: Vec<ArtworkCity> = uids
        .iter()
        .zip(pos.iter())
        .map(|(uid, &(x, y))| ArtworkCity {
            uid: uid.clone(),
            x,
            y,
            width_meters: city_size,
            height_meters: city_size,
        })
        .collect();
    eprintln!(
        "real region: visible={visible} sea={sea} cities={:?}",
        cities
            .iter()
            .map(|c| (c.uid.as_str(), c.x, c.y))
            .collect::<Vec<_>>()
    );
    let ep1 = dbpf::Package::open(game_dir.join("SimCityDataEP1.package")).unwrap();
    let mut layers = sc_properties::region_bootstrap::load(&pkg, &ep1, group).unwrap();
    let game = dbpf::Package::open(game_dir.join("SimCity_Game.package")).unwrap();
    let region = layers.sources.iter_mut().find(|s| s.site == "0").unwrap();
    for unit in &layers.regional_units {
        region
            .curves
            .extend(sc_properties::map_assets::junction_curves(&game, unit));
    }
    let mut routes = Vec::new();
    for source in layers.sources {
        for curve in source.curves {
            if route_style(curve.entry_id).is_none() {
                continue;
            }
            let [a, b, c, d] = curve.controls;
            let vertices: Vec<[f32; 3]> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    let mut point = std::array::from_fn(|k| {
                        u * u * u * a[k]
                            + 3.0 * u * u * t * b[k]
                            + 3.0 * u * t * t * c[k]
                            + t * t * t * d[k]
                    });
                    point[0] += source.origin[0];
                    point[1] += source.origin[1];
                    point
                })
                .collect();
            // Static junctions can share intermediate vertices. Each sampled
            // segment ends at an admissible branch point in EcoPathSet.
            routes.extend(vertices.windows(2).filter(|v| v[0] != v[1]).map(|v| Route {
                entry_id: curve.entry_id,
                vertices: v.to_vec(),
            }));
        }
    }
    assert!(routes.iter().any(|r| is_rail_entry(r.entry_id)));
    assert!(routes.iter().any(|r| is_highway_entry(r.entry_id)));
    let field = ArtworkField {
        heights: &heights,
        side,
        side_meters: visible,
        sea_level: sea,
        raw_per_meter: RAW_PER_METER as f32,
        biome,
        forest: Some(&forest),
        soil: Some(&soil),
        routes: &routes,
        cities: &cities,
    };
    let region = render_region_png(&field, &assets).unwrap();
    let zoom_index = cities.iter().position(|c| c.uid == "1026").unwrap_or(0);
    let zoom = render_city_zoom_png(&field, zoom_index, &assets).unwrap();
    let zoom_1027 = cities
        .iter()
        .position(|c| c.uid == "1027")
        .map(|index| render_city_zoom_png(&field, index, &assets).unwrap());
    let dir = sample_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cape-trinity-1280x720.png"), &region).unwrap();
    std::fs::write(dir.join("cape-trinity-zoom-350x245.png"), &zoom).unwrap();
    if let Some(zoom_1027) = &zoom_1027 {
        std::fs::write(dir.join("cape-trinity-zoom-1027-350x245.png"), zoom_1027).unwrap();
    }
    // Synthetic sample rendered with the same native assets for known-composition checks.
    let synthetic = sample_field();
    let synthetic_field = synthetic.field();
    let synthetic_region = render_region_png(&synthetic_field, &assets).unwrap();
    let synthetic_zoom = render_city_zoom_png(&synthetic_field, 0, &assets).unwrap();
    std::fs::write(dir.join("region-synthetic-native.png"), &synthetic_region).unwrap();
    std::fs::write(
        dir.join("cape-trinity-zoom-synthetic-native.png"),
        &synthetic_zoom,
    )
    .unwrap();
    let region_image = decode(&region, 1280, 720);
    // The two embedded junctions join the eastern bend to the highway.
    for (x, y) in [(703, 329), (703, 355)] {
        assert!((y - 1..=y + 1).any(|row| region_image.get_pixel(x, row).0[..3] == ROAD_COLOR));
    }
    assert!(region_image.pixels().any(|p| p.0[..3] == RAIL_COLOR));
    let water = region_image
        .pixels()
        .filter(|p| p[3] == 255 && i32::from(p[2]) > i32::from(p[0]) + 15)
        .count();
    assert!(water > 4_000, "real region water pixels: {water}");
    eprintln!("wrote native previews to {}", dir.display());
}
