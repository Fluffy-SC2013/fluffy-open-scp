//! World coordinates are metres from the region centre. Grid rows run south to north.
use super::*;
use sc_map::{
    EcologyKind, EcologyLayer,
    authored_environment::Biome,
    multi_city::{CitySpec, MAX_RETAIL_CITIES, RETAIL_CITY_METERS},
    terrain::Terrain,
    transport::{HIGHWAY_GROUND, Route},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const SEA: f32 = -870.0;
const HALF_CITY: f32 = RETAIL_CITY_METERS as f32 / 2.;
pub(super) fn schema() -> ToolSchema {
    let xy = || int(-8192, 8191);
    let radius = || int(16, 16384);
    let terrain = object([
        ("baseMeters", int(-100, 500)),
        ("reliefMeters", int(0, 150)),
        ("frequency", int(1, 32)),
        (
            "brushes",
            list(
                object([
                    ("x", xy()),
                    ("y", xy()),
                    ("radius", radius()),
                    ("deltaMeters", int(-500, 500)),
                ]),
                32,
            ),
        ),
    ]);
    let stamp = object([
        ("kind", choice(&["forest", "coal", "ore", "oil", "water"])),
        ("x", xy()),
        ("y", xy()),
        ("radius", radius()),
        ("value", int(0, 65534)),
    ]);
    let city = object([("name", string(96)), ("x", xy()), ("y", xy())]);
    optional(
        object([
            ("mapKey", string(96)),
            ("name", string(96)),
            ("description", string(512)),
            ("sideMeters", int(4096, 16384)),
            ("seed", word()),
            (
                "biome",
                choice(&["temperate", "coastal", "tropical", "desert", "delta"]),
            ),
            ("terrain", terrain),
            ("resources", list(stamp, 64)),
            ("cities", array(city, 1, MAX_RETAIL_CITIES)),
        ]),
        &["mapKey", "description", "sideMeters", "biome"],
    )
}

pub(super) struct Draft {
    pub side: u32,
    pub cities: Vec<CitySpec>,
    pub terrain: Terrain,
    pub layers: BTreeMap<u32, Vec<i32>>,
    pub routes: Vec<Route>,
    pub biome: Biome,
    pub labels: [String; 4],
}
fn label(s: &str) -> Result<String, ToolError> {
    if s.trim().is_empty() || s.chars().any(char::is_control) {
        return Err(fail("map.invalid_label"));
    }
    Ok(s.trim().into())
}
fn xy(v: &Value) -> [f64; 2] {
    [v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap()]
}

fn layout(input: &Value, half: f32) -> Result<Vec<CitySpec>, ToolError> {
    let mut cities: Vec<CitySpec> = vec![];
    for c in input.as_array().unwrap() {
        let [x, y] = xy(c).map(|x| x as f32);
        if x.abs() + HALF_CITY > half || y.abs() + HALF_CITY > half {
            return Err(fail("map.city_out_of_bounds"));
        }
        if cities
            .iter()
            .any(|p| (p.x - x).abs() < 2. * HALF_CITY && (p.y - y).abs() < 2. * HALF_CITY)
        {
            return Err(fail("map.city_overlap"));
        }
        let name = label(str_at(c, "name"))?;
        cities.push(CitySpec {
            uid: 1026 + cities.len() as u32,
            x,
            y,
            name_zh: name.clone(),
            name_en: name,
            wind_angle_deg: None,
        });
    }
    Ok(cities)
}

// Connect each distinct city row to a western spine. Sharing its vertices
// preserves the native path graph even if several cities use a single road.
fn highways(t: &Terrain, cities: &[CitySpec]) -> Vec<Route> {
    let half = t.side_meters as i32 / 2;
    let point = |x: i32, y: i32| {
        let at = |v: i32| ((v + half) as usize / 8).min(t.side - 1);
        let z = f32::from(t.heights[at(y) * t.side + at(x)]) / 32. - 1024.;
        [x as f32, y as f32, z.max(SEA + 2.5)]
    };
    let rows: BTreeSet<_> = cities.iter().map(|c| c.y as i32).collect();
    let mut routes = Vec::new();
    let west = -half + 64;
    // EcoPathSet permits junctions at route endpoints only.
    for (&a, &b) in rows.iter().zip(rows.iter().skip(1)) {
        let mut vertices: Vec<_> = (a..b).step_by(128).map(|y| point(west, y)).collect();
        vertices.push(point(west, b));
        routes.push(Route {
            entry_id: HIGHWAY_GROUND,
            vertices,
        });
    }
    for y in rows {
        let vertices = (west..=half - 64)
            .step_by(128)
            .map(|x| point(x, y))
            .collect();
        routes.push(Route {
            entry_id: HIGHWAY_GROUND,
            vertices,
        });
    }
    routes
}

impl Draft {
    pub fn parse(a: &Value, ctx: &ToolContext<'_>) -> Result<Self, ToolError> {
        let side = a["sideMeters"].as_u64().unwrap_or(8192) as u32;
        if !matches!(side, 4096 | 8192 | 16384) {
            return Err(fail("map.invalid_side"));
        }
        let name = label(str_at(a, "name"))?;
        let desc = label(a["description"].as_str().unwrap_or(&name))?;
        let half = side as f64 / 2.;
        let cities = layout(&a["cities"], half as f32)?;
        let labels = [name, desc.clone(), cities[0].name_en.clone(), desc];
        let biome =
            Biome::parse(a["biome"].as_str().unwrap_or("temperate")).map_err(|e| fail(&e))?;
        let cfg = &a["terrain"];
        let base = cfg["baseMeters"].as_f64().unwrap();
        let relief = cfg["reliefMeters"].as_f64().unwrap();
        let width = side as usize / 8;
        let mut terrain = if relief == 0. {
            Terrain {
                side: width,
                side_meters: side.into(),
                sea_level: SEA.into(),
                heights: vec![((SEA + 1024.) * 32.) as u16; width * width],
            }
        } else {
            Terrain::noise(
                width,
                side.into(),
                SEA.into(),
                uint(a, "seed"),
                relief,
                cfg["frequency"].as_f64().unwrap(),
            )
            .map_err(|e| fail(&e))?
        };
        for h in &mut terrain.heights {
            *h = (f64::from(*h) + base * 32.).clamp(0., 65535.) as u16;
        }
        for brush in cfg["brushes"].as_array().unwrap() {
            ctx.checkpoint()?;
            terrain
                .brush(
                    xy(brush),
                    uint(brush, "radius").into(),
                    brush["deltaMeters"].as_f64().unwrap(),
                )
                .map_err(|_| fail("map.invalid_terrain_brush"))?;
        }
        let mut layers = BTreeMap::new();
        let eco = width / 2;
        for stamp in a["resources"].as_array().unwrap() {
            ctx.checkpoint()?;
            let kind: EcologyKind = serde_json::from_value(stamp["kind"].clone())
                .map_err(|_| ToolError::InvalidMessage)?;
            let id = kind.native_id().ok_or(ToolError::InvalidMessage)?;
            // Deposits only survive in the 128x128 city crops. Match the
            // compiler's rounded crop origin and test the nearest cell centre.
            let center = xy(stamp);
            let radius = f64::from(uint(stamp, "radius"));
            if kind != EcologyKind::Forest
                && !cities.iter().any(|city| {
                    let delta = |value: f64, origin: f32| {
                        let first =
                            ((f64::from(origin) - 1024. + half) / 16.).round() * 16. - half + 8.;
                        let nearest = ((value - first) / 16.).round().clamp(0., 127.);
                        value - (first + 16. * nearest)
                    };
                    delta(center[0], city.x).hypot(delta(center[1], city.y)) <= radius
                })
            {
                return Err(fail("map.resource_outside_cities"));
            }
            let layer = layers.entry(id).or_insert_with(|| EcologyLayer {
                kind,
                side: eco,
                values: vec![0; eco * eco],
            });
            layer
                .paint(
                    [-half, -half, half, half],
                    center,
                    radius,
                    uint(stamp, "value") as i32,
                )
                .map_err(|_| fail("map.invalid_resource_brush"))?;
        }
        let layers = layers.into_iter().map(|(k, v)| (k, v.values)).collect();
        let routes = highways(&terrain, &cities);
        Ok(Self {
            side,
            cities,
            terrain,
            layers,
            routes,
            biome,
            labels,
        })
    }
}
