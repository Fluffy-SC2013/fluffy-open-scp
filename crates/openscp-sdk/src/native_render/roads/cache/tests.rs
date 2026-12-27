use super::*;
use crate::native_render::LotLayer;
use crate::package::{self, OverlayEntry, Package, ResourceId, write_uncompressed_overlay};
use crate::properties::map_assets::road_assets;
use std::time::SystemTime;

fn directory() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = PathBuf::from(std::env::var_os("TMP").unwrap_or_else(|| "../../tmp".into()));
    let path = root.join(format!("road-cache-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    path
}

fn compare(a: &RoadLayer, b: &RoadLayer) {
    assert_eq!(
        (
            a.covered,
            a.junctions,
            a.model_copies,
            a.with_sweeps,
            a.unmatched_nodes
        ),
        (
            b.covered,
            b.junctions,
            b.model_copies,
            b.with_sweeps,
            b.unmatched_nodes
        )
    );
    assert_eq!(a.missing, b.missing);
    assert_eq!(a.model_only, b.model_only);
    assert_eq!(a.missing_models, b.missing_models);
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&a.portals),
        bytemuck::cast_slice::<_, u8>(&b.portals)
    );
    assert_eq!(a.batches.len(), b.batches.len());
    for (key, x) in &a.batches {
        let y = &b.batches[key];
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&x.vertices),
            bytemuck::cast_slice::<_, u8>(&y.vertices)
        );
        assert_eq!(x.indices, y.indices);
        assert_eq!(x.trees, y.trees);
        assert_eq!(x.size, y.size);
        assert_eq!(x.pixels, y.pixels);
    }
    let mask = |layer| {
        let mut grid: Vec<_> = (0..81)
            .map(|i| [(i % 9) as f32 * 4. - 16., (i / 9) as f32 * 4. - 16., 2.])
            .collect();
        let counts = LotLayer::default()
            .mask_terrain(&mut grid, Some(layer))
            .unwrap();
        (grid, counts)
    };
    assert_eq!(mask(a), mask(b));
}

#[test]
fn snapshot_replays_all_atlases_and_rebuilds_on_corruption() {
    let root = directory();
    let cache = RoadCache::new(&root);
    let key = [7; 32];
    let build = || {
        let mut layer = RoadLayer {
            covered: 1,
            junctions: 1,
            unmatched_nodes: 2,
            model_copies: 3,
            with_sweeps: 1,
            ..Default::default()
        };
        layer.missing.insert(8, 3);
        layer.model_only.insert(8, 2);
        layer.missing_models.insert(9, 4);
        let tri = [
            [-3., -3., 0., 0., 0.],
            [4., -3., 0., 1., 0.],
            [0., 5., 0., 0., 1.],
        ];
        layer.portals.push(tri);
        for atlas in [
            Atlas::Ribbon(7),
            Atlas::Skirt(7),
            Atlas::Part(7),
            Atlas::Model(7),
            Atlas::Tree(7),
        ] {
            let trees = if matches!(atlas, Atlas::Tree(_)) {
                vec![[1.; 16], [2.; 16]]
            } else {
                vec![]
            };
            layer.batches.insert(
                atlas,
                Batch {
                    trees,
                    vertices: tri.to_vec(),
                    indices: vec![0, 1, 2],
                    pixels: vec![1, 2, 3, 255],
                    size: [1, 1],
                    material: None,
                },
            );
        }
        Ok(layer)
    };
    let (cold, status) = cache.resolve(key, 6, build).unwrap();
    assert_eq!((cold.triangles(), cold.roadside_trees()), (6, 2));
    assert_eq!(status, CacheOutcome::Rebuilt);
    let (hot, status) = cache
        .resolve(key, 6, || panic!("unexpected rebuild"))
        .unwrap();
    assert_eq!(status, CacheOutcome::Hit);
    compare(&cold, &hot);
    assert_eq!(
        cache.resolve(key, 5, || Err("road budget")).err(),
        Some("road budget")
    );
    let path = root.join(format!("{}.road", "07".repeat(32)));
    let original = fs::read(&path).unwrap();
    for index in [0, 8, 60, original.len() - 1] {
        let mut bytes = original.clone();
        bytes[index] ^= 1;
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            cache.resolve(key, 6, build).unwrap().1,
            CacheOutcome::Rebuilt
        );
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    fs::write(&path, &original[..41]).unwrap();
    assert_eq!(
        cache.resolve(key, 6, build).unwrap().1,
        CacheOutcome::Rebuilt
    );
    let blocked = RoadCache::new(&path);
    assert_eq!(
        blocked.resolve(key, 6, build).unwrap().1,
        CacheOutcome::Uncached
    );
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn keys_follow_revision_curve_terrain_package_and_material() {
    let bytes = |x| {
        write_uncompressed_overlay(&[OverlayEntry::new(
            ResourceId {
                type_id: 1,
                group: 2,
                instance: 3,
            },
            vec![x],
        )])
        .unwrap()
    };
    let (a, b) = (bytes(1), bytes(2));
    let (p, q) = (
        package::MemoryPackage::parse(&a).unwrap(),
        package::MemoryPackage::parse(&b).unwrap(),
    );
    let mut assets = RoadAssets::default();
    let mut curves = [StateCurve {
        entry_id: 5,
        path: 0,
        controls: [[0.; 3]; 4],
    }];
    let key = fingerprint(&curves, &assets, &[], &p, b"city").unwrap();
    assert_ne!(Some(key), fingerprint(&curves, &assets, &[], &p, b"city2"));
    assert_ne!(Some(key), fingerprint(&curves, &assets, &[], &q, b"city"));
    assert_ne!(
        Some(key),
        fingerprint(&curves, &assets, &[[1.; 3]], &p, b"city")
    );
    curves[0].controls[0][0] = -0.;
    assert_ne!(Some(key), fingerprint(&curves, &assets, &[], &p, b"city"));
    curves[0].controls[0][0] = 0.;
    assets.textures.insert(8, "new".into());
    assert_ne!(Some(key), fingerprint(&curves, &assets, &[], &p, b"city"));
}

#[test]
#[ignore = "requires local SimCityData package fixtures"]
fn offline_four_way_junction() {
    let data = PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
    let game = Package::open(data.join("SimCity_Game.package")).unwrap();
    let graphics = Package::open(data.join("SimCity_Graphics.package")).unwrap();
    let terrain = [
        [-128., -128., 0.],
        [128., -128., 0.],
        [-128., 128., 0.],
        [128., 128., 0.],
    ];
    for entry in game
        .entries()
        .iter()
        .filter(|e| e.id.group == 0x40e1c400 && e.id.type_id == 0xb1b104)
    {
        let id = entry.id.instance;
        let assets = road_assets(&game, &[&graphics], &[id]);
        if assets.ribbons.is_empty() {
            continue;
        }
        let curves: Vec<_> = [[1., 0.], [0., 1.], [-1., 0.], [0., -1.]]
            .into_iter()
            .enumerate()
            .map(|(path, [x, y])| StateCurve {
                entry_id: id,
                path,
                controls: [0., 32., 64., 96.].map(|s| [x * s + 0., y * s + 0., 0.]),
            })
            .collect();
        let Ok(reference) = RoadLayer::with_junctions(&curves, &assets, &terrain, &game, 100_000)
        else {
            continue;
        };
        if reference.junctions == 0 {
            continue;
        }
        let root = directory();
        let cache = RoadCache::new(&root);
        for expect in [CacheOutcome::Rebuilt, CacheOutcome::Hit] {
            let (layer, status) = cache
                .load(&curves, &assets, &terrain, &game, b"four-way", 100_000)
                .unwrap();
            assert_eq!(status, expect);
            compare(&reference, &layer);
        }
        eprintln!(
            "entry={id:08x} triangles={} junctions={}",
            reference.triangles(),
            reference.junctions
        );
        let path = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
        return;
    }
    panic!("no matching four-way junction");
}
