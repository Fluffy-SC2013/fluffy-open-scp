//! Authored-map settings applied after the frozen Half Coast assembler.
//! Sea property: cTerrainRegion::FillFromProps (dev source line 233309).
//! Biome / ecology properties: cTerrainRegion::FillFromProps (0x00BF7FD0..0x00BFA806),
//! lighting/sky selector (0x006B3810..0x006B3858), and grass/lawn palette (0x00C110F0..0x00C116EE).
use dbpf::OverlayEntry;
use sc_properties::{Key, Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};

// SimCity_Game, Tundra 00B1B104:9B54723D:51E7A18D. World height, independent of sea level.
const SNOW_LEVEL_PROP: u32 = 0x00fe_aab3;
const TUNDRA_SNOW_LEVEL: f32 = 224.0;
pub const SEA_PROPERTY: u32 = 0x0e16_be1a;
pub const DIFFUSE_CUBEMAP_PROP: u32 = 0x2687_c033;
pub const NORMAL_CUBEMAP_PROP: u32 = 0xedb0_e3ae;
pub const LIGHTING_CONFIG_PROP: u32 = 0xe20d_7e34;
pub const TREE_MODELS_PROP: u32 = 0x1018_9300;
pub const TREE_BOUNDS_PROP: u32 = 0x1018_9301;
pub const TREE_EFFECTS_PROP: u32 = 0x1018_9304;

pub const GRASS_DISTANCE_PROP: u32 = 0x0dd3_4ba1;
pub const GRASS_SEASON_COLORS_PROP: u32 = 0xac97_7e83;
pub const ENV_CUSTOM_BIOME_PROP: u32 = 0x0e27_6f5d;

const AUTHORED_REGION_GROUP: u32 = 0x6bec_5dff;
const REGION_DESCRIPTOR_INSTANCE: u32 = 0x51e7_a18d;
const REGION_GRASS_INSTANCE: u32 = 0xfd3d_2ed9;
const REGION_ENV_INSTANCE: u32 = 0x494f_8678;

/// Retail SimCity 2013 regional ecology / biome presets.
/// Every referenced cubemap (`SimCity_App.package`) and tree model (`SimCity_Graphics.package`)
/// ships in the base game installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Biome {
    /// Temperate woodland (`CapeTrinity` / `Confluence` / `Sawyer`) — default Half Coast ecology.
    #[default]
    Temperate,
    /// Temperate coastal bay (`EdgeWaterBay` `0xA0B60DDE`).
    Coastal,
    /// Tropical coastal jungle & golden sand beaches (`SC_Hinsara` `0x936ECB37` / `Caspiar` `0x9E67572A`).
    Tropical,
    /// Arid desert dunes, canyon rock & desert flora (`Oasis` `0x9F735B20` / `SC_Desolation` `0xDD1935B6`).
    Desert,
    /// Autumn river delta & granite cliffs (`CaspianLake` `0x9E9B1FF0`).
    Delta,
    /// Unused retail snow terrain template (Tundra, group 0x9B54723D).
    Tundra,
}

impl Biome {
    pub const ALL: [Self; 6] = [
        Self::Temperate,
        Self::Coastal,
        Self::Tropical,
        Self::Desert,
        Self::Delta,
        Self::Tundra,
    ];

    pub fn parse(id: &str) -> Result<Self, String> {
        match id {
            "" | "temperate" => Ok(Self::Temperate),
            "coastal" => Ok(Self::Coastal),
            "tropical" => Ok(Self::Tropical),
            "desert" => Ok(Self::Desert),
            "delta" => Ok(Self::Delta),
            "tundra" => Ok(Self::Tundra),
            _ => Err("mapEditor.invalidBiome".into()),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Temperate => "temperate",
            Self::Coastal => "coastal",
            Self::Tropical => "tropical",
            Self::Desert => "desert",
            Self::Delta => "delta",
            Self::Tundra => "tundra",
        }
    }

    pub const fn is_desert(self) -> bool {
        matches!(self, Self::Desert)
    }

    /// Diffuse terrain cubemap (`0x2F4E681B:0:<instance>` in `SimCity_App.package`).
    pub const fn diffuse_cubemap(self) -> u32 {
        match self {
            Self::Temperate => 0x176a_607a,
            Self::Coastal => 0xfbcb_184e,
            Self::Tropical => 0x511f_7359,
            Self::Desert => 0x4071_e8af,
            Self::Delta => 0x10ee_5b63,
            Self::Tundra => 0x4ef6_517c,
        }
    }

    /// Normal terrain cubemap (`0x2F4E681B:0:<instance>` in `SimCity_App.package`).
    pub const fn normal_cubemap(self) -> u32 {
        match self {
            Self::Temperate => 0x55af_4890,
            Self::Coastal => 0xbfc3_7acc,
            Self::Tropical => 0x1a95_0f17,
            Self::Desert => 0xbd23_92e1,
            Self::Delta => 0x96ed_ad7d,
            Self::Tundra => 0xee63_16c6,
        }
    }

    /// Regional lighting / sky configuration (`0xE20D7E34`), when overridden from stock `0xBDF863D8`.
    pub const fn lighting_config(self) -> Option<u32> {
        match self {
            Self::Temperate | Self::Coastal | Self::Delta | Self::Tundra => None,
            Self::Tropical => Some(0xacec_da6b),
            Self::Desert => Some(0x5704_db7c),
        }
    }

    /// Regional 3D tree RW4 model instances in `SimCity_Graphics.package`.
    pub const fn tree_model_ids(self) -> [u32; 4] {
        match self {
            Self::Temperate | Self::Coastal | Self::Delta | Self::Tundra => {
                [0x4df4_3690, 0xc2fb_d178, 0x1113_b131, 0x89d6_58df]
            }
            Self::Tropical => [0xef33_fbce, 0x4c6f_ddfb, 0x5043_649c, 0xcb7a_59c9],
            Self::Desert => [0x395b_dbf2, 0xabad_48b2, 0xbf98_0da1, 0xe2c3_95b1],
        }
    }
}

fn key_zero(instance: u32) -> Value {
    Value::Key(Key {
        instance,
        type_id: 0,
        group: 0,
    })
}

fn upsert_scalar(props: &mut PropertyFile, hash: u32, prop_type: PropType, value: Value) {
    if let Some(existing) = props.values.iter_mut().find(|p| p.hash == hash) {
        existing.prop_type = prop_type;
        existing.kind = Kind::Scalar(value);
        if existing.encoding.flags == 0 || (existing.encoding.flags & 0x30) != 0 {
            existing.encoding.flags = 0x8000;
        }
        existing.encoding.array_item_size = None;
    } else {
        props.values.push(Property {
            hash,
            prop_type,
            kind: Kind::Scalar(value),
            encoding: PropertyEncoding {
                flags: 0x8000,
                array_item_size: None,
            },
        });
    }
}

fn upsert_array(props: &mut PropertyFile, hash: u32, prop_type: PropType, values: Vec<Value>) {
    let flags = match prop_type {
        PropType::Text | PropType::BoundingBox => 0x801c,
        _ => 0x809c,
    };
    let array_item_size = sc_properties::legal_declared_stride(prop_type);
    if let Some(existing) = props.values.iter_mut().find(|p| p.hash == hash) {
        existing.prop_type = prop_type;
        existing.kind = Kind::Array(values);
        existing.encoding = PropertyEncoding {
            flags,
            array_item_size,
        };
    } else {
        props.values.push(Property {
            hash,
            prop_type,
            kind: Kind::Array(values),
            encoding: PropertyEncoding {
                flags,
                array_item_size,
            },
        });
    }
}

fn encode_and_verify(props: &mut PropertyFile, context: &str) -> Result<Vec<u8>, String> {
    props.values.sort_by_key(|p| p.hash);
    props
        .validate_declared_strides()
        .map_err(|e| format!("{context} stride validation failed: {e}"))?;
    let bytes = props
        .encode_canonical()
        .map_err(|e| format!("{context} encode failed: {e}"))?;
    let decoded =
        PropertyFile::parse(&bytes).map_err(|e| format!("{context} readback failed: {e}"))?;
    decoded
        .validate_declared_strides()
        .map_err(|e| format!("{context} readback stride validation failed: {e}"))?;
    if decoded.values != props.values {
        return Err(format!("{context} readback values differed"));
    }
    Ok(bytes)
}

fn patch_region_descriptor(props: &mut PropertyFile, biome: Biome) {
    // Clear optional biome overrides before applying the target preset.
    props.values.retain(|p| {
        p.hash != LIGHTING_CONFIG_PROP
            && !(p.hash == SNOW_LEVEL_PROP && p.kind == Kind::Scalar(Value::Float(TUNDRA_SNOW_LEVEL)))
            && !(0x1018_9000..=0x1018_93ff).contains(&p.hash)
    });
    upsert_scalar(
        props,
        DIFFUSE_CUBEMAP_PROP,
        PropType::Key,
        key_zero(biome.diffuse_cubemap()),
    );
    upsert_scalar(
        props,
        NORMAL_CUBEMAP_PROP,
        PropType::Key,
        key_zero(biome.normal_cubemap()),
    );
    if let Some(lighting) = biome.lighting_config() {
        upsert_scalar(props, LIGHTING_CONFIG_PROP, PropType::Key, key_zero(lighting));
    }

    match biome {
        Biome::Temperate | Biome::Coastal | Biome::Delta => {}
        Biome::Tundra => upsert_scalar(
            props,
            SNOW_LEVEL_PROP,
            PropType::Float,
            Value::Float(TUNDRA_SNOW_LEVEL),
        ),
        Biome::Tropical => {
            for (hash, val) in [
                (0x1018_9000, 150.0f32),
                (0x1018_9001, 150.0),
                (0x1018_9004, 250.0),
                (0x1018_9005, 60.0),
                (0x1018_9006, 80.0),
                (0x1018_9101, 30.0),
                (0x1018_9104, 6.6),
                (0x1018_9105, 5.5),
                (0x1018_9106, 4.3),
                (0x1018_9200, 2.0),
                (0x1018_9201, 4.0),
                (0x1018_9202, 0.75),
                (0x1018_9203, 0.025),
                (0x1018_9205, 0.5),
                (0x1018_9206, 1.5),
                (0x1018_9207, -0.6375),
            ] {
                upsert_scalar(props, hash, PropType::Float, Value::Float(val));
            }
            upsert_array(
                props,
                TREE_MODELS_PROP,
                PropType::Key,
                biome.tree_model_ids().into_iter().map(key_zero).collect(),
            );
            upsert_array(
                props,
                TREE_BOUNDS_PROP,
                PropType::BoundingBox,
                vec![
                    Value::BoundingBox {
                        min: [-22.5, -22.5, 0.0],
                        max: [22.5, 22.5, 51.0],
                    },
                    Value::BoundingBox {
                        min: [-25.0, -25.0, 0.0],
                        max: [25.0, 25.0, 55.0],
                    },
                    Value::BoundingBox {
                        min: [-15.0, -15.0, 0.0],
                        max: [15.0, 15.0, 11.0],
                    },
                    Value::BoundingBox {
                        min: [-18.5, -18.5, 0.0],
                        max: [18.5, 18.5, 18.0],
                    },
                ],
            );
            upsert_array(
                props,
                TREE_EFFECTS_PROP,
                PropType::Key,
                [0xc683_c0d5, 0xcbff_65dd, 0x5517_d7f7, 0xda92_8b73]
                    .into_iter()
                    .map(key_zero)
                    .collect(),
            );
        }
        Biome::Desert => {
            for (hash, val) in [
                (0x1018_9000, 250.0f32),
                (0x1018_9001, 250.0),
                (0x1018_9004, 250.0),
                (0x1018_9005, 40.0),
                (0x1018_9006, 80.0),
                (0x1018_9200, 2.0),
                (0x1018_9201, 4.0),
                (0x1018_9202, 0.75),
                (0x1018_9203, 0.015),
                (0x1018_9205, 0.5),
                (0x1018_9206, 1.5),
                (0x1018_9207, -0.7375),
            ] {
                upsert_scalar(props, hash, PropType::Float, Value::Float(val));
            }
            upsert_array(
                props,
                TREE_MODELS_PROP,
                PropType::Key,
                biome.tree_model_ids().into_iter().map(key_zero).collect(),
            );
            upsert_array(
                props,
                TREE_BOUNDS_PROP,
                PropType::BoundingBox,
                vec![
                    Value::BoundingBox {
                        min: [-15.5, -15.5, 0.0],
                        max: [15.5, 15.5, 29.0],
                    },
                    Value::BoundingBox {
                        min: [-10.5, -10.5, 0.0],
                        max: [10.5, 10.5, 33.0],
                    },
                    Value::BoundingBox {
                        min: [-9.5, -9.5, 0.0],
                        max: [9.5, 9.5, 14.0],
                    },
                    Value::BoundingBox {
                        min: [-5.4, -5.5, 0.0],
                        max: [5.5, 5.5, 10.0],
                    },
                ],
            );
            upsert_array(
                props,
                TREE_EFFECTS_PROP,
                PropType::Key,
                [0xbfc2_f36a, 0x4335_2c8c, 0x6403_0073, 0x86cf_d463]
                    .into_iter()
                    .map(key_zero)
                    .collect(),
            );
        }
    }
}

fn patch_grass_palette(props: &mut PropertyFile, biome: Biome) {
    let (distance, seasons, ground_colors): (f32, [[f32; 3]; 4], [(u32, [f32; 3]); 4]) = match biome
    {
        Biome::Temperate => return,
        // 00B1B104:9B54723D:FD3D2ED9. The grass face itself contains snow.
        Biome::Tundra => {
            upsert_scalar(props, 0x2c3b_146f, PropType::Vector3, Value::Vector3([1.; 3]));
            (
                750.0,
                [[1.; 3]; 4],
                [
                    (0x21ba_0f03, [0.35; 3]),
                    (0x794f_d85d, [0.98; 3]),
                    (0xf9e6_39c2, [0.95; 3]),
                    (0xfa1b_3695, [0.25; 3]),
                ],
            )
        }
        Biome::Coastal => (
            750.0,
            [
                [0.5608, 0.7686, 0.2745],
                [0.4196, 0.6431, 0.2549],
                [0.5137, 0.6824, 0.3294],
                [0.4118, 0.5843, 0.2157],
            ],
            [
                (0x21ba_0f03, [0.39, 0.35, 0.35]),
                (0x794f_d85d, [0.48, 0.48, 0.48]),
                (0xf9e6_39c2, [0.35, 0.35, 0.35]),
                (0xfa1b_3695, [0.25, 0.25, 0.25]),
            ],
        ),
        Biome::Tropical => (
            750.0,
            [
                [0.4196, 0.6980, 0.3020],
                [0.3804, 0.6784, 0.3412],
                [0.3412, 0.6549, 0.3804],
                [0.3020, 0.6353, 0.4196],
            ],
            [
                (0x21ba_0f03, [0.40, 0.40, 0.40]),
                (0x794f_d85d, [0.48, 0.58, 0.48]),
                (0xf9e6_39c2, [0.35, 0.65, 0.35]),
                (0xfa1b_3695, [0.25, 0.25, 0.25]),
            ],
        ),
        Biome::Desert => (
            0.0,
            [
                [0.5490, 0.5843, 0.0353],
                [0.4706, 0.4980, 0.0000],
                [0.3373, 0.4745, 0.0706],
                [0.3176, 0.3176, 0.0000],
            ],
            [
                (0x21ba_0f03, [0.40, 0.31, 0.28]),
                (0x794f_d85d, [0.85, 0.85, 0.50]),
                (0xf9e6_39c2, [0.55, 0.65, 0.15]),
                (0xfa1b_3695, [0.25, 0.25, 0.25]),
            ],
        ),
        Biome::Delta => (
            750.0,
            [
                [0.7529, 0.7059, 0.3608],
                [0.3608, 0.7059, 0.3608],
                [0.5137, 0.6824, 0.7216],
                [0.8039, 0.5843, 0.2157],
            ],
            [
                (0x21ba_0f03, [0.40, 0.31, 0.28]),
                (0x794f_d85d, [0.50, 0.50, 0.50]),
                (0xf9e6_39c2, [0.25, 0.75, 0.25]),
                (0xfa1b_3695, [0.25, 0.25, 0.25]),
            ],
        ),
    };
    upsert_scalar(props, GRASS_DISTANCE_PROP, PropType::Float, Value::Float(distance));
    upsert_array(
        props,
        GRASS_SEASON_COLORS_PROP,
        PropType::Vector3,
        seasons.into_iter().map(Value::Vector3).collect(),
    );
    for (hash, rgb) in ground_colors {
        upsert_scalar(props, hash, PropType::Vector3, Value::Vector3(rgb));
    }
}

/// Applies a retail regional ecology / biome preset to an assembled map `.package`.
/// `Biome::Temperate` is a strict byte-identical no-op so untouched Half Coast builds stay frozen.
pub fn apply_biome(map: &[u8], biome: Biome) -> Result<Vec<u8>, String> {
    if biome == Biome::Temperate {
        return Ok(map.to_vec());
    }
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;

    {
        let row = rows
            .iter_mut()
            .find(|r| {
                r.id.type_id == 0x00b1_b104
                    && r.id.group == AUTHORED_REGION_GROUP
                    && r.id.instance == REGION_DESCRIPTOR_INSTANCE
            })
            .ok_or("Authored map region descriptor is missing")?;
        let mut props = PropertyFile::parse(&row.data).map_err(|e| e.to_string())?;
        patch_region_descriptor(&mut props, biome);
        row.data = encode_and_verify(&mut props, "Authored biome descriptor")?;
    }

    if let Some(grass_row) = rows.iter_mut().find(|r| {
        r.id.type_id == 0x00b1_b104
            && r.id.group == AUTHORED_REGION_GROUP
            && r.id.instance == REGION_GRASS_INSTANCE
    }) {
        let mut props = PropertyFile::parse(&grass_row.data).map_err(|e| e.to_string())?;
        patch_grass_palette(&mut props, biome);
        grass_row.data = encode_and_verify(&mut props, "Authored biome grass")?;
    }

    if let Some(env_row) = rows.iter_mut().find(|r| {
        r.id.type_id == 0x00b1_b104
            && r.id.group == AUTHORED_REGION_GROUP
            && r.id.instance == REGION_ENV_INSTANCE
    }) {
        let mut props = PropertyFile::parse(&env_row.data).map_err(|e| e.to_string())?;
        upsert_scalar(&mut props, ENV_CUSTOM_BIOME_PROP, PropType::Bool, Value::Bool(true));
        env_row.data = encode_and_verify(&mut props, "Authored biome environment")?;
    }

    let out = crate::half_coast::write_overlay(
        &rows
            .into_iter()
            .map(|r| OverlayEntry::new(r.id, r.data))
            .collect::<Vec<_>>(),
    )?;
    let check = dbpf::memory::entries(&out).map_err(|e| e.to_string())?;
    let descriptor = check
        .iter()
        .find(|r| {
            r.id.type_id == 0x00b1_b104
                && r.id.group == AUTHORED_REGION_GROUP
                && r.id.instance == REGION_DESCRIPTOR_INSTANCE
        })
        .ok_or("Biome readback descriptor missing")?;
    let parsed = PropertyFile::parse(&descriptor.data).map_err(|e| e.to_string())?;
    parsed
        .validate_declared_strides()
        .map_err(|e| e.to_string())?;
    if parsed.get(DIFFUSE_CUBEMAP_PROP).map(|p| &p.kind)
        != Some(&Kind::Scalar(key_zero(biome.diffuse_cubemap())))
    {
        return Err("Authored map biome cubemap differs from draft".into());
    }
    if biome == Biome::Tundra {
        if parsed.get(NORMAL_CUBEMAP_PROP).map(|p| &p.kind)
            != Some(&Kind::Scalar(key_zero(biome.normal_cubemap())))
            || parsed.get(SNOW_LEVEL_PROP).map(|p| &p.kind)
                != Some(&Kind::Scalar(Value::Float(TUNDRA_SNOW_LEVEL)))
        {
            return Err("Tundra normal cubemap or snow level missing from map".into());
        }
        for instance in [REGION_GRASS_INSTANCE, REGION_ENV_INSTANCE] {
            if !check.iter().any(|r| {
                r.id.type_id == 0x00b1_b104
                    && r.id.group == AUTHORED_REGION_GROUP
                    && r.id.instance == instance
            }) {
                return Err(format!("Missing Tundra environment resource {instance:08X}"));
            }
        }
    }
    Ok(out)
}

pub fn sea_level(map: &[u8], sea: f32) -> Result<Vec<u8>, String> {
    if !sea.is_finite() {
        return Err("mapEditor.invalidSeaLevel".into());
    }
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    let row = rows
        .iter_mut()
        .find(|r| {
            r.id.type_id == 0x00b1b104
                && r.id.group == AUTHORED_REGION_GROUP
                && r.id.instance == REGION_DESCRIPTOR_INSTANCE
        })
        .ok_or("Authored map region descriptor is missing")?;
    let mut props = PropertyFile::parse(&row.data).map_err(|e| e.to_string())?;
    let property = props
        .values
        .iter_mut()
        .find(|p| p.hash == SEA_PROPERTY)
        .ok_or("Authored map sea property is missing")?;
    if property.kind == Kind::Scalar(Value::Float(sea)) {
        return Ok(map.to_vec());
    }
    property.kind = Kind::Scalar(Value::Float(sea));
    row.data = props.encode_canonical().map_err(|e| e.to_string())?;
    let decoded = PropertyFile::parse(&row.data).map_err(|e| e.to_string())?;
    if decoded.values != props.values {
        return Err("Authored sea property readback failed".into());
    }
    if let Some(meta_row) = rows
        .iter_mut()
        .find(|r| matches!(r.id.type_id, 0x0a98eaf0 | 0x4529f96f) && r.id.instance == 0x4529f96f)
    {
        if let Ok(mut meta) = serde_json::from_slice::<serde_json::Value>(&meta_row.data) {
            if let Some(cities) = meta
                .pointer_mut("/map/cities")
                .and_then(serde_json::Value::as_array_mut)
            {
                for city in cities {
                    if city.is_object() {
                        city["z"] = serde_json::json!(sea);
                    }
                }
                meta_row.data = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
            }
        }
    }
    let out = crate::half_coast::write_overlay(
        &rows
            .into_iter()
            .map(|r| OverlayEntry::new(r.id, r.data))
            .collect::<Vec<_>>(),
    )?;
    let check = dbpf::memory::entries(&out).map_err(|e| e.to_string())?;
    let descriptor = check
        .iter()
        .find(|r| {
            r.id.type_id == 0x00b1b104
                && r.id.group == AUTHORED_REGION_GROUP
                && r.id.instance == REGION_DESCRIPTOR_INSTANCE
        })
        .ok_or("Sea readback descriptor missing")?;
    if PropertyFile::parse(&descriptor.data)
        .map_err(|e| e.to_string())?
        .get(SEA_PROPERTY)
        .map(|p| &p.kind)
        != Some(&Kind::Scalar(Value::Float(sea)))
    {
        return Err("Authored map sea level differs from draft".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_package() -> Vec<u8> {
        let mut desc = PropertyFile::default();
        upsert_scalar(&mut desc, SEA_PROPERTY, PropType::Float, Value::Float(-870.0));
        upsert_scalar(
            &mut desc,
            DIFFUSE_CUBEMAP_PROP,
            PropType::Key,
            key_zero(Biome::Temperate.diffuse_cubemap()),
        );
        upsert_scalar(
            &mut desc,
            NORMAL_CUBEMAP_PROP,
            PropType::Key,
            key_zero(Biome::Temperate.normal_cubemap()),
        );
        let desc_bytes = encode_and_verify(&mut desc, "desc").unwrap();

        let mut grass = PropertyFile::default();
        upsert_scalar(&mut grass, GRASS_DISTANCE_PROP, PropType::Float, Value::Float(750.0));
        let grass_bytes = encode_and_verify(&mut grass, "grass").unwrap();

        let mut env = PropertyFile::default();
        upsert_scalar(&mut env, ENV_CUSTOM_BIOME_PROP, PropType::Bool, Value::Bool(false));
        let env_bytes = encode_and_verify(&mut env, "env").unwrap();

        let id = dbpf::ResourceId {
            type_id: 0x00b1_b104,
            group: AUTHORED_REGION_GROUP,
            instance: REGION_DESCRIPTOR_INSTANCE,
        };
        let grass_id = dbpf::ResourceId {
            type_id: 0x00b1_b104,
            group: AUTHORED_REGION_GROUP,
            instance: REGION_GRASS_INSTANCE,
        };
        let env_id = dbpf::ResourceId {
            type_id: 0x00b1_b104,
            group: AUTHORED_REGION_GROUP,
            instance: REGION_ENV_INSTANCE,
        };
        let other = dbpf::ResourceId {
            type_id: 0x03e4_21f0,
            group: 0xe11f_2425,
            instance: 5,
        };
        let meta_id = dbpf::ResourceId {
            type_id: 0x0a98_eaf0,
            group: 0x77fa_899e,
            instance: 0x4529_f96f,
        };
        let meta_json = br#"{"map":{"cities":[{"uid":1026,"x":0,"y":0,"z":-870}]}}"#.to_vec();
        crate::half_coast::write_overlay(&[
            OverlayEntry::new(id, desc_bytes),
            OverlayEntry::new(grass_id, grass_bytes),
            OverlayEntry::new(env_id, env_bytes),
            OverlayEntry::new(other, vec![1, 2, 3]),
            OverlayEntry::new(meta_id, meta_json),
        ])
        .unwrap()
    }

    #[test]
    fn author_water_is_written_and_other_resources_are_preserved() {
        let input = synthetic_package();
        assert_eq!(sea_level(&input, -870.).unwrap(), input);
        let output = sea_level(&input, -1000.).unwrap();
        let rows = dbpf::memory::entries(&output).unwrap();
        let other = dbpf::ResourceId {
            type_id: 0x03e4_21f0,
            group: 0xe11f_2425,
            instance: 5,
        };
        assert_eq!(rows.iter().find(|r| r.id == other).unwrap().data, vec![1, 2, 3]);
        let props = PropertyFile::parse(
            &rows
                .iter()
                .find(|r| r.id.instance == REGION_DESCRIPTOR_INSTANCE)
                .unwrap()
                .data,
        )
        .unwrap();
        assert_eq!(
            props.get(SEA_PROPERTY).unwrap().kind,
            Kind::Scalar(Value::Float(-1000.))
        );
        let meta: serde_json::Value = serde_json::from_slice(
            &rows
                .iter()
                .find(|r| r.id.instance == 0x4529_f96f)
                .unwrap()
                .data,
        )
        .unwrap();
        assert_eq!(meta["map"]["cities"][0]["z"], serde_json::json!(-1000.0));
        assert!(sea_level(&input, f32::NAN).is_err());
    }

    #[test]
    fn temperate_biome_is_identity_and_all_retail_biomes_validate_strides() {
        let input = synthetic_package();
        assert_eq!(Biome::parse("").unwrap(), Biome::Temperate);
        assert!(Biome::parse("mars").is_err());
        assert_eq!(apply_biome(&input, Biome::Temperate).unwrap(), input);

        for biome in Biome::ALL.into_iter().filter(|b| *b != Biome::Temperate) {
            assert_eq!(Biome::parse(biome.as_str()).unwrap(), biome);
            let output = apply_biome(&input, biome).unwrap();
            let rows = dbpf::memory::entries(&output).unwrap();
            let desc = PropertyFile::parse(
                &rows
                    .iter()
                    .find(|r| r.id.instance == REGION_DESCRIPTOR_INSTANCE)
                    .unwrap()
                    .data,
            )
            .unwrap();
            desc.validate_declared_strides().unwrap();
            assert_eq!(
                desc.get(DIFFUSE_CUBEMAP_PROP).unwrap().kind,
                Kind::Scalar(key_zero(biome.diffuse_cubemap()))
            );
            assert_eq!(
                desc.get(NORMAL_CUBEMAP_PROP).unwrap().kind,
                Kind::Scalar(key_zero(biome.normal_cubemap()))
            );
            assert_eq!(
                desc.get(LIGHTING_CONFIG_PROP).is_some(),
                biome.lighting_config().is_some()
            );
            if matches!(biome, Biome::Tropical | Biome::Desert) {
                assert_eq!(
                    desc.get(TREE_MODELS_PROP).unwrap().array().unwrap().len(),
                    4
                );
                assert_eq!(
                    desc.get(TREE_BOUNDS_PROP).unwrap().array().unwrap().len(),
                    4
                );
                assert_eq!(
                    desc.get(TREE_EFFECTS_PROP).unwrap().array().unwrap().len(),
                    4
                );
            } else {
                assert!(desc.get(TREE_MODELS_PROP).is_none());
            }

            let grass = PropertyFile::parse(
                &rows
                    .iter()
                    .find(|r| r.id.instance == REGION_GRASS_INSTANCE)
                    .unwrap()
                    .data,
            )
            .unwrap();
            grass.validate_declared_strides().unwrap();
            if biome == Biome::Tundra {
                assert_eq!(desc.get(SNOW_LEVEL_PROP).unwrap().kind, Kind::Scalar(Value::Float(224.)));
                assert_eq!(grass.get(0x2c3b_146f).unwrap().kind, Kind::Scalar(Value::Vector3([1.; 3])));
                assert_eq!(
                    grass.get(GRASS_SEASON_COLORS_PROP).unwrap().kind,
                    Kind::Array(vec![Value::Vector3([1.; 3]); 4])
                );
            } else {
                assert!(desc.get(SNOW_LEVEL_PROP).is_none());
            }
            let expected_dist = if biome == Biome::Desert { 0.0 } else { 750.0 };
            assert_eq!(
                grass.get(GRASS_DISTANCE_PROP).unwrap().kind,
                Kind::Scalar(Value::Float(expected_dist))
            );
            assert_eq!(
                grass
                    .get(GRASS_SEASON_COLORS_PROP)
                    .unwrap()
                    .array()
                    .unwrap()
                    .len(),
                4
            );

            let env = PropertyFile::parse(
                &rows
                    .iter()
                    .find(|r| r.id.instance == REGION_ENV_INSTANCE)
                    .unwrap()
                    .data,
            )
            .unwrap();
            assert_eq!(
                env.get(ENV_CUSTOM_BIOME_PROP).unwrap().kind,
                Kind::Scalar(Value::Bool(true))
            );
        }
    }

    #[test]
    #[ignore = "requires OPENSCP_MAP_SOURCE_DIR with installed SimCityData packages"]
    fn real_half_coast_package_preserves_golden_temperate_and_roundtrips_all_biomes() {
        let dir = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap());
        let terrain = dbpf::Package::open(dir.join("SimCity_RegionTerrain0.package")).unwrap();
        let ep1 = dbpf::Package::open(dir.join("SimCityDataEP1.package")).unwrap();
        let app = dbpf::Package::open(dir.join("SimCity_App.package")).unwrap();
        let game = dbpf::Package::open(dir.join("SimCity_Game.package")).unwrap();
        let locale = dbpf::Package::open(dir.join("Locale/en-us/Data.package")).unwrap();
        let built = crate::half_coast::build(
            &sc_properties::region_authoring::RetailSources {
                terrain: &terrain,
                ep1: &ep1,
                app: &app,
                game: &game,
                locale: &locale,
                language: sc_properties::region_authoring::RegionLocale::ZhTw,
            },
            sc_properties::region_authoring::CoastalRegionSpec { seed: 523 },
        )
        .unwrap();

        assert_eq!(apply_biome(&built.map, Biome::Temperate).unwrap(), built.map);

        let scratch = std::env::temp_dir().join(format!("openscp-biome-e2e-{}.package", std::process::id()));
        for biome in Biome::ALL.into_iter().filter(|b| *b != Biome::Temperate) {
            let patched = apply_biome(&built.map, biome).unwrap();
            let rows = dbpf::memory::entries(&patched).unwrap();
            for row in rows.iter().filter(|r| {
                r.id.type_id == 0x00b1_b104
                    && r.id.group == AUTHORED_REGION_GROUP
                    && matches!(
                        r.id.instance,
                        REGION_DESCRIPTOR_INSTANCE | REGION_GRASS_INSTANCE | REGION_ENV_INSTANCE
                    )
            }) {
                PropertyFile::parse(&row.data)
                    .unwrap()
                    .validate_declared_strides()
                    .unwrap();
            }
            std::fs::write(&scratch, &patched).unwrap();
            let pkg = dbpf::Package::open(&scratch).unwrap();
            assert_eq!(
                sc_properties::region_3d::region_terrain_cubemap(&pkg, AUTHORED_REGION_GROUP),
                Some(biome.diffuse_cubemap())
            );
            let faces = sc_properties::region_3d::region_terrain_detail_pngs(
                &pkg,
                AUTHORED_REGION_GROUP,
                &app,
            );
            assert_eq!(faces.len(), 4);
            let r3d = sc_properties::region_3d::region_3d(
                &pkg,
                AUTHORED_REGION_GROUP,
                Some(&ep1),
                Some(&game),
                None,
            )
            .unwrap();
            assert_eq!(r3d.desert, biome.is_desert());
        }
        let _ = std::fs::remove_file(&scratch);
    }
}
