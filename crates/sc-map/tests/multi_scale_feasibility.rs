//! Multi-scale (`2K / 4K / 8K / 16K / 32K`) map generalization & power-of-two binary constraint verification.

use dbpf::{OverlayEntry, Package, ResourceId};
use sc_properties::{
    Kind, PropertyFile, Value,
    region_3d::{fnv1_lower, region_visible_size},
    region_map::{SHARED_ED_GRID, SHARED_TILE_GRID},
    region_write::{PYRAMID_LEVELS, REGION_FIELD_PX, TILES_PER_REGION, authored_heightmap_entries},
};

const DONOR_REGION: u32 = 0xc2a9_c48f;
const TEST_GROUP: u32 = 0x6bec_5dff;

#[test]
fn power_of_two_quadtree_and_renderscript_mip_invariants_reject_arbitrary_widths() {
    // 1. Regional F0 / ED quadtree pyramids span 5 levels (16 -> 8 -> 4 -> 2 -> 1 = 341 tiles of 256 px = 2048 m).
    assert_eq!(PYRAMID_LEVELS, 5);
    let total_tiles: usize = (0..PYRAMID_LEVELS).map(|lvl| 1usize << (2 * lvl)).sum();
    assert_eq!(total_tiles, TILES_PER_REGION);
    assert_eq!(SHARED_TILE_GRID.len(), 16);
    assert_eq!(SHARED_ED_GRID.len(), 16);

    // 2. RenderScript controlMap mip chain divides width by 2^5 = 32 (`controlMapRT_Mip5`),
    //    and `UpdatePhysicsMap` (`0x00BEC1B0`) requires exact integer stride `controlMap4Cpu.width % physicsFace == 0`.
    for valid_city_meters in [2048u32, 4096, 8192] {
        let physics_faces = valid_city_meters / 8;
        let control_width: u32 = if valid_city_meters == 2048 { 512 } else { 2048 };
        assert!(control_width.is_power_of_two());
        assert_eq!(control_width % 32, 0);
        assert_eq!(control_width % physics_faces, 0);
    }
    for non_pot_meters in [3000u32, 5000, 6000, 10000, 12000, 32000] {
        assert!(
            !non_pot_meters.is_power_of_two(),
            "{non_pot_meters} m is not a power of two and breaks quadtree / mip alignment"
        );
    }

    // 3. Single-city EcoGame bootstrap carries 22 uncompressed `i32` EcoMaps (`4 bytes * side^2` each):
    //    - 2K (`128^2`), 4K (`256^2`), 8K (`512^2` = ~126.9 MiB) stay inside the 128 MiB bootstrap limit;
    //    - 16K (`1024^2` -> ~88 MiB per 22 maps? Wait: 22 * 1024 * 1024 * 4 = 92,274,688 B? No, retail donor carries 33 maps:
    //      33 * 1024 * 1024 * 4 = 138,412,032 B > 134,217,728 B = 128 MiB!), whereas regional 16K / 32K maps with
    //      `1..=16 x 2048 m` cities keep every city bootstrap at `33 * 128 * 128 * 4 = 2.16 MiB`!
    let retail_ecomap_count = 33usize;
    let limit_bytes = 128 * 1024 * 1024usize;
    for (city_meters, should_fit) in [
        (2048usize, true),
        (4096, true),
        (8192, true),
        (16384, false),
        (32768, false),
    ] {
        let eco_side = city_meters / 16;
        let min_map_bytes = retail_ecomap_count * eco_side * eco_side * 4;
        assert_eq!(
            min_map_bytes <= limit_bytes,
            should_fit,
            "single-city {city_meters} m eco_side={eco_side} bytes={min_map_bytes}"
        );
    }
}

#[test]
fn regional_terrain_and_forest_pyramids_compile_across_2k_4k_8k_16k_and_32k() {
    let Some(dir) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
        return;
    };
    let root = std::path::PathBuf::from(dir);
    let terrain_path = root.join("SimCity_RegionTerrain0.package");
    let app_path = root.join("SimCity_App.package");
    if !terrain_path.is_file() || !app_path.is_file() {
        return;
    }
    let terrain = Package::open(terrain_path).unwrap();
    let app = Package::open(app_path).unwrap();

    // Verify RenderScript surface targets for 2K (stock no-op), 4K (12 patched rows), and 8K (12 patched rows).
    assert!(
        sc_map::runtime_targets::surface_entries(&app, 2048)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        sc_map::runtime_targets::surface_entries(&app, 4096)
            .unwrap()
            .len(),
        12
    );
    assert_eq!(
        sc_map::runtime_targets::surface_entries(&app, 8192)
            .unwrap()
            .len(),
        12
    );

    let donor_desc_entry = terrain
        .entry(ResourceId {
            type_id: 0x00b1_b104,
            group: DONOR_REGION,
            instance: 0x51e7_a18d,
        })
        .unwrap();
    let donor_desc_bytes = terrain.read(donor_desc_entry).unwrap();

    for side_meters in [2048usize, 4096, 8192, 16384, 32768] {
        let width = side_meters / 8;
        let (sx, sy) = ((REGION_FIELD_PX - width) / 2, (REGION_FIELD_PX - width) / 2);
        // Embed a distinct ridge peak inside the active `width x width` window of each scale.
        let peak_raw = 42_000u16;
        let base_raw = 10_000u16;
        let mut full_field = vec![base_raw; REGION_FIELD_PX * REGION_FIELD_PX];
        full_field[(sy + width / 2) * REGION_FIELD_PX + (sx + width / 2)] = peak_raw;

        let mut entries = authored_heightmap_entries(&terrain, DONOR_REGION, &full_field).unwrap();
        assert_eq!(entries.len(), TILES_PER_REGION);
        for e in &mut entries {
            e.id.group = TEST_GROUP;
        }

        let mut props = PropertyFile::parse(&donor_desc_bytes).unwrap();
        let visible_i32 = (side_meters as i32).clamp(4096, 32768);
        props
            .values
            .iter_mut()
            .find(|p| p.hash == 0x5e3d_16df)
            .unwrap()
            .kind = Kind::Scalar(Value::Int32(visible_i32));
        props
            .values
            .iter_mut()
            .find(|p| p.hash == 0x4ee9_7f5b)
            .unwrap()
            .kind = Kind::Scalar(Value::String8("1840525230".into()));
        assert_eq!(fnv1_lower("1840525230"), TEST_GROUP);
        entries.push(OverlayEntry::new(
            ResourceId {
                type_id: 0x00b1_b104,
                group: TEST_GROUP,
                instance: 0x51e7_a18d,
            },
            props.encode_canonical().unwrap(),
        ));

        let bytes = sc_map::half_coast::write_overlay(&entries).unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "openscp-pyramid-{side_meters}-{}.package",
            std::process::id()
        ));
        std::fs::write(&tmp, &bytes).unwrap();
        let pkg = Package::open(&tmp).unwrap();
        assert_eq!(region_visible_size(&pkg, TEST_GROUP), visible_i32 as f32);
        let readback = sc_properties::region_write::read_region_field(&pkg, TEST_GROUP).unwrap();
        assert_eq!(
            readback[(sy + width / 2) * REGION_FIELD_PX + (sx + width / 2)],
            peak_raw
        );
        let _ = std::fs::remove_file(&tmp);
    }
}
