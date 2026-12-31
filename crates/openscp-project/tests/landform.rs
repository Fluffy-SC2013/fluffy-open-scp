use openscp_project::{LandformPreview, MapProject};
use sc_map::procedural::landform::{Landform, Style};
use serde_json::{Value, json};
use std::fs;
mod support;

#[test]
fn landform_roundtrip_and_processed_coverage() {
    let root = std::env::temp_dir().join(format!("landform-{}", std::process::id()));
    support::fixture(&root);
    let schema = root.join("schemas/map/original.json");
    let mut d: Value = serde_json::from_slice(&fs::read(&schema).unwrap()).unwrap();
    d["generation"]["realistic"] = json!(true);
    d["generation"]["seed"] = json!(523);
    d["generation"]["amplitude"] = json!(140.);
    d["generation"]["processing"] = json!({"coast":100,"leveling":0,"erosion":40});
    d["sideMeters"] = json!(8192.);
    d["cities"][0]["size"] = json!(8192.);
    for style in Style::PRESETS {
        d["generation"]["landform"] = json!(Landform {
            style,
            ..Default::default()
        });
        let quick = LandformPreview::thumbnail(d.clone()).unwrap();
        assert_eq!(quick.side, 256);
        let t = std::time::Instant::now();
        let data = LandformPreview::generate(d.clone()).unwrap();
        eprintln!(
            "{style:?}: water {:.1}%, flat {:.1}%, range {:?}, {:?}",
            data.water,
            data.flat,
            data.range,
            t.elapsed()
        );
        assert!((quick.water - data.water).abs() < 8.);
        assert!(data.water > 1. && data.water < 85. && data.flat > 8.);
        if style == Style::Plains {
            assert!(data.flat > 55.);
        }
        if style == Style::Delta {
            fs::write(&schema, d.to_string()).unwrap();
            let (mut project, h) = MapProject::open(&root).unwrap();
            assert!(data.heights == h);
            project.save(&h).unwrap();
            assert!(MapProject::open(&root).unwrap().1 == h);
        }
    }
    d["generation"]["landform"]["water"] = json!(101);
    assert!(LandformPreview::generate(d.clone()).is_err());
    d["generation"]["landform"] = json!(Landform::default());
    d["generation"]["mode"] = json!("grayscale");
    assert!(LandformPreview::generate(d).is_err());
}

#[test]
fn archipelago_keeps_separate_islands_after_processing() {
    for seed in [523, 524, 525] {
        let draft = json!({"version":1,"sideMeters":8192.,"seaLevel":-870.,
            "cities":[{"uid":"1026","x":0.,"y":0.,"size":8192.,"nameZh":"城","nameEn":"City"}],
            "strokes":[],"routes":[],"generation":{"mode":"noise","seed":seed,"frequency":4.,"asset":"",
            "amplitude":140.,"base":-870.,"nativeHeights":true,"realistic":true,
            "processing":{"coast":100,"leveling":0,"erosion":40},"landform":{"style":"islands"}}});
        let data = LandformPreview::generate(draft).unwrap();
        let n = data.side;
        let mut dry = data
            .heights
            .iter()
            .map(|&z| sc_map::native_height::world(z) > data.sea_level)
            .collect::<Vec<_>>();
        let mut islands = 0;
        for i in 0..dry.len() {
            if !dry[i] {
                continue;
            }
            let mut stack = vec![i];
            dry[i] = false;
            let mut count = 0;
            while let Some(j) = stack.pop() {
                count += 1;
                let (x, y) = (j % n, j / n);
                for ny in y.saturating_sub(1)..=(y + 1).min(n - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                        let k = ny * n + nx;
                        if std::mem::take(&mut dry[k]) {
                            stack.push(k);
                        }
                    }
                }
            }
            if count >= n * n / 100 {
                islands += 1;
            }
        }
        eprintln!("Islands at seed {seed}: {islands} over 1% of map");
        assert!(islands >= 3);
    }
}
