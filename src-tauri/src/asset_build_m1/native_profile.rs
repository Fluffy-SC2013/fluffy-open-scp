//! Parent-free property identity (the author backend's `profile` route).
//!
//! Port of the external packager 0.8.0 chain:
//! - `flat_chain` materializes the generic schema chains (00B2CCCB walk,
//!   first record wins, parent edge dropped) — `independent_park_profile.flat`;
//! - the Asset dictionary (group 40E1C000) receives every Lot numeric field
//!   via `encode_lot_numeric` (`native_property_codec.LOT_TYPES`), the
//!   rotation-transformed ground raster/box, and the compiled prop/light
//!   instance columns (`prop_contract` / `light_contract`);
//! - the Unit leaf is the author's `tested-unit.bin` generic cUnit with
//!   cost/maintenance/category overrides (`backend_compile.profile`);
//! - props and lights are NOT lowered into a Lot property here (legacy
//!   route); they are written into the Asset dictionary exactly like the
//!   author's `compile_fields`.
//!
//! Menu/icon/locale/marquee resources stay with the game-verified `menu.rs`
//! shape; this module builds only the Unit + Asset dictionary identities.

use super::connector;
use super::menu::MenuRegistrationSpec;
use super::package::LodModelIds;
use super::scene::{SceneDocument, SceneUnit};
use dbpf::ResourceId;
use sc_properties::{
    Key, Kind, PropType, Property, PropertyEncoding, PropertyFile, Text, Transform, Value,
};
use sha2::{Digest, Sha256};

/// Generic Asset dictionary schema chain root (`independent_park_profile`).
/// The interaction/UI fields (`0AD90138`, `0AFE2FEB`, UI_FIELDS) are restored
/// separately from the `34CE7E14` chain — see INTERACTION_FIELDS.
pub const GENERIC_ASSET: ResourceId = ResourceId {
    type_id: 0x00B1_B104,
    group: 0x40E1_C000,
    instance: 0x9EC4_74FF,
};
const ELEMENTARY_ASSET_DONOR: ResourceId = ResourceId {
    type_id: 0x00B1_B104,
    group: 0x40E1_C000,
    instance: 0xC264_A268,
};
/// The lot-group twin of the generic unit template: the top of the
/// interaction chain that converges through `9EC474FF`.
pub const INTERACTION_CHAIN: ResourceId = ResourceId {
    type_id: 0x00B1_B104,
    group: 0x40E1_C000,
    instance: 0x34CE_7E14,
};
/// Author-selected interaction/query fields restored from the `34CE7E14`
/// chain (`interactive_park_profile`: `[0x0ad90138, 0x0afe2feb, *UI_FIELDS]`).
const INTERACTION_FIELDS: [u32; 15] = [
    0x0AD9_0138, // generic interaction flag (must be true; author byte-verifies)
    0x0AFE_2FEB,
    0x0A8E_881D,
    0x0A8E_881E,
    0x0CAB_B2CF,
    0x0CAB_B2FC,
    0x0CAF_BDC3,
    0x0CD4_E49C,
    0x0D7E_ADAC,
    0x0E54_4C70,
    0x0E7A_6FDE,
    0x0D79_70ED,
    0x0E8B_A0C6,
    0x0E8B_A0C7,
    0x0CA5_2005,
];
/// Generic menu schema chain root (presence check only; the Menu2 itself is
/// the game-verified minimal shape in `menu.rs`).
pub const GENERIC_MENU: ResourceId = ResourceId {
    type_id: 0x00B1_B104,
    group: 0x48E1_EB00,
    instance: 0xF970_A822,
};
/// Asset dictionary property group (the author's `asset_key` group).
pub const ASSET_GROUP: u32 = 0x40E1_C000;
/// cUnit behavior templates live in the 48E0C000 template group. Concrete
/// Unit leaves use 40E0C000; using that group for the parent keeps the leaf
/// on the generic park profile instead of inheriting education behavior.
const UNIT_TEMPLATE_GROUP: u32 = 0x48E0_C000;
/// Parent edge hash (00B2CCCB) — dropped when materializing a chain.
const HASH_PARENT: u32 = 0x00B2_CCCB;
/// cUnit → Asset dictionary edge (author `unit[0x08e17ed7]=key(asset_key)`).
const HASH_UNIT_ASSET: u32 = 0x08E1_7ED7;
/// Unit/Asset locale title edge (author `text(0x09fb78cb, table, 1)`).
const HASH_TITLE_LINK: u32 = 0x09FB_78CB;
/// Cost / maintenance per hour (author floatprop overrides on the unit).
const HASH_COST: u32 = 0x0A8A_41DA;
const HASH_MAINTENANCE: u32 = 0x09AE_19D7;
/// Unit simulation classification (author: category instance, type-less).
const HASH_UNIT_CATEGORY: u32 = 0x0AFE_27B1;
/// Elementary-school desk/student capacity (`kPropUnitEducationCapacity`).
/// This is a Unit property, separate from Work_TotalJobs (0x0A7917C3).
const HASH_STUDENT_CAPACITY: u32 = 0x0AD7_FAC9;
/// The category is a runtime behavior selector, not just a menu placement.
/// 07049250 is the park/diagnostic family; it does not attach education and
/// transport rules, so vehicle resource bins and UnitLocation anchors remain
/// inert even when the Asset columns are byte-correct.
pub(crate) const EDUCATION_CATEGORY: u32 = 0x95A9_D6FD;
const PARK_BEHAVIOR_CATEGORY: u32 = 0x0704_9250;
const ELEMENTARY_TEMPLATE: u32 = 0x7E4B_99E5;
/// LOD model references on the Asset dictionary.
pub const LOD_HASHES: [u32; 4] = [0x00F9_EFBB, 0x00F9_EFBC, 0x00F9_EFBD, 0x00F9_EFBE];
/// Asset model bounds (author `array(0x00f9efba, 57, [6f], 24, 0x801c)`).
const HASH_MODEL_BOUNDS: u32 = 0x00F9_EFBA;
/// Ground parcel size / overlay offset / tiling period / base tile.
const HASH_LOT_SIZE: u32 = 0x0CCB_7FC8;
const HASH_LOT_OFFSET: u32 = 0x0CCB_7FC9;
const HASH_LOT_PERIOD: u32 = 0x0CCB_7FD0;
const HASH_BASE_TILE: u32 = 0x0CCB_7FD6;
/// Ground mask raster reference (author `asset[0x0ccb7fd5]=key(mask_key)`).
pub const GROUND_MASK_HASH: u32 = 0x0CCB_7FD5;
/// Ground box (author `array(0x0fe01484, 57, [6f], 24, 0x801c)`).
const HASH_GROUND_BOX: u32 = 0x0FE0_1484;
/// Ground plane width/depth floats (author floatprops `0BBBCDED`/`0BBBCE2A`).
const HASH_GROUND_WIDTH: u32 = 0x0BBB_CDED;
const HASH_GROUND_DEPTH: u32 = 0x0BBB_CE2A;
/// Native ground atlas models required by the author chain
/// (`require((MODEL,0,0xa0da9e6c) in inventory …)`).
pub const GROUND_ATLAS_A: ResourceId = ResourceId {
    type_id: 0x2F4E_681B,
    group: 0,
    instance: 0xA0DA_9E6C,
};
pub const GROUND_ATLAS_B: ResourceId = ResourceId {
    type_id: 0x2F4E_681B,
    group: 0,
    instance: 0x60E7_805D,
};

/// The author resolves its generic Asset and interaction chains from the game
/// inventory. Older workbench projects sometimes saved only a DLC ground
/// package in build/reference.package. Fill only the missing stock inputs.
pub(super) fn fill_missing_stock_inputs(resources: &mut connector::Resources) -> Result<(), String> {
    let menu_parent = ResourceId { instance: super::menu::PLOP_MENU_PARENT, ..GENERIC_MENU };
    if [GENERIC_ASSET, INTERACTION_CHAIN, GENERIC_MENU, menu_parent, GROUND_ATLAS_A, GROUND_ATLAS_B]
        .iter().all(|id| resources.contains_key(id))
    {
        return Ok(());
    }
    let asset = |instance| ResourceId { instance, ..GENERIC_ASSET };
    let game = [
        GENERIC_ASSET,
        INTERACTION_CHAIN,
        GENERIC_MENU,
        menu_parent,
        asset(0x2A25_CF66), asset(0xF1CF_C5B0), asset(0xF98B_CB35), asset(0x593B_61D2),
    ];
    let graphics = [GROUND_ATLAS_A, GROUND_ATLAS_B];
    for (name, ids) in [("SimCity_Game.package", game.as_slice()),
                        ("SimCity_Graphics.package", graphics.as_slice())] {
        let missing: Vec<_> = ids.iter().copied().filter(|id| !resources.contains_key(id)).collect();
        if missing.is_empty() {
            continue;
        }
        let path = super::schema_discovery::resolve_source_package(name)?;
        let package = dbpf::Package::open(&path)
            .map_err(|error| format!("stock build input {}: {error}", path.display()))?;
        for id in missing {
            let entry = package.entry(id)
                .ok_or_else(|| format!("stock build input {} is missing {id}", path.display()))?;
            let bytes = package.read(entry)
                .map_err(|error| format!("stock build input {id}: {error}"))?;
            resources.insert(id, bytes);
        }
    }
    Ok(())
}
/// Lot numeric fields re-encoded into the Asset dictionary
/// (`native_property_codec.LOT_TYPES`).
const LOT_TYPES: &[(u32, PropType)] = &[
    (0x0CCB_7FC8, PropType::Vector2),
    (0x0CCB_7FC9, PropType::Vector2),
    (0x0CCB_7FD0, PropType::Vector2),
    (0x0CCB_7FD6, PropType::Int32),
    (0x0D02_D586, PropType::ColorRgba),
    (0x0D02_D587, PropType::ColorRgba),
    (0x0D02_D588, PropType::ColorRgba),
    (0x0D02_D589, PropType::ColorRgba),
    (0x0D02_D58A, PropType::Vector4),
    (0x0D02_D58B, PropType::Vector4),
    (0x0D7A_F042, PropType::ColorRgba),
    (0x0D7A_F043, PropType::ColorRgba),
    (0x0D7A_F044, PropType::ColorRgba),
    (0x0D7A_F045, PropType::ColorRgba),
    (0x0D7A_F046, PropType::Float),
    (0x0D7A_F047, PropType::Float),
    (0x0D7A_F048, PropType::Float),
    (0x0D7A_F049, PropType::Float),
];
/// Ground key fields exempt from the numeric whitelist (author
/// `require(h in ('0CCB7FD4','0CCB7FD5','0D0082F1'))`).
const GROUND_MODEL_KEY: u32 = 0x0CCB_7FD4;
const GROUND_ATLAS_KEY: u32 = 0x0D00_82F1;

// -- prop_contract.compile_fields ------------------------------------------

/// Prop instance-array field hashes (author `202567456+bin … 202567520+bin`).
const PROP_RESOURCE_KEY: u32 = 0x0C12_EF20;
const PROP_TRANSFORMS: u32 = 0x0C12_EF30;
const PROP_INDICES: u32 = 0x0C12_EF40;
const PROP_MARKERS: [u32; 2] = [0x0C12_EF50, 0x0C12_EF60];

// -- light_contract.compile_fields -----------------------------------------

/// Light resource group / night profile constants (`light_contract.GROUP`,
/// `light_native_profile.json`). `pub(crate)`: scene.rs reuses these instead
/// of hand-copying — a transcribed copy (0x1295_6239 for 0x1295_2639) kept
/// every light dark in University v9-v11. The decimal pins live in the
/// `light_profile_constants_match_author_json` test.
pub(crate) const LIGHT_GROUP: u32 = 0x8E43_F125;
pub(crate) const NIGHT_PERIOD: u32 = 0x1295_2639;
const NIGHT_RANGE: [f32; 2] = [0.875, 0.215_273_01];
const CULL_TIER: u32 = 0x3E7E_124D;
const LIGHT_POINT_TYPE: u32 = 0x75D4_C8CD;
const LIGHT_SPOT_TYPE: u32 = 0x2F0F_F9FD;
/// Line lights are vanilla-proven (fire station asset dict E917279C light #3:
/// type 0x0820ABAF, radius 5 / inner 1 / diffuse 0.5 / length 35) — the
/// author packager only validates POINT/SPOT, but coercing schema LINE to
/// POINT (pre-s2 behavior) turned authored 60 m facade strips into two faint
/// blobs. Pass LINE through verbatim.
const LIGHT_LINE_TYPE: u32 = 0x0820_ABAF;
/// Per-instance light columns: `(hash, prop_type)`.
const LIGHT_COLUMNS: [(u32, PropType); 14] = [
    (0x0CAA_8F10, PropType::Key),       // [0,0,GROUP]
    (0x0CAA_8F11, PropType::Key),       // [0,0,point|spot type]
    (0x0CAA_8F12, PropType::Transform), // flags 14 + 12f matrix
    (0x0CAA_8F13, PropType::ColorRgb),  // color
    (0x0CAA_8F14, PropType::Float),     // radius
    (0x0CAA_8F15, PropType::Float),     // innerRadius
    (0x0CAA_8F16, PropType::Float),     // intensity
    (0x0CAA_8F17, PropType::String8),   // "SC5_"+id[:24]
    (0x0D4C_96B4, PropType::Float),     // specular
    (0x0D4C_AD23, PropType::Float),     // length
    (0x0E01_200F, PropType::Key),       // [0,0,cullTier]
    (0x0E4D_F244, PropType::Float),     // 0.0
    (0x0E98_D445, PropType::Bool),      // false
    (0x0EC4_567E, PropType::Float),     // 0.0
];
/// Fixed light profile fields `(hash, prop_type)`.
const LIGHT_FIXED_GROUP: (u32, PropType) = (0x0CE7_1B10, PropType::Key);
const LIGHT_FIXED_NIGHT_PERIOD: (u32, PropType) = (0x0CE7_1B11, PropType::Key);
const LIGHT_FIXED_NIGHT_RANGE: (u32, PropType) = (0x0CE7_1B12, PropType::Vector2);
const LIGHT_FIXED_ZEROS: (u32, PropType) = (0x0CE7_1B13, PropType::Vector2);

// -- path columns (SC::CreatePathsFromProps contract, unit-props doc §4;
//    wire format byte-checked against vanilla fire station E917279C and a
//    Game.package-wide column scan, 2026-11-03). The author packager has no
//    path support — this is derived from vanilla + decompiled engine source.
const PATH_POINTS: u32 = 0x0CAA_680D;
const PATH_TANGENTS: u32 = 0x0CB0_0ED8;
const PATH_POINT_INDICES: u32 = 0x0CAA_6832;
const PATH_PAIRS: u32 = 0x0CAA_6841;
const PATH_ENTRIES: u32 = 0x0CC8_FE7A;
const PATH_SCOPES: u32 = 0x0D9A_4E54;
const PATH_ROAD_CONNECTS: u32 = 0x0D9A_A2BB;
/// Engine symbolic scopes (`SC::tPathScope` PDB 枚举，值即实例编码)：
/// kPathScopeLocal=0xF44F784A、kPathScopeGlobal=0x57572DAC。原版小学三组 =
/// [Global, Local, Local]（组1 是接入马路的车道）。
pub(crate) const PATH_SCOPE_LOCAL: u32 = 0xF44F_784A;
pub(crate) const PATH_SCOPE_GLOBAL: u32 = 0x5757_2DAC;
/// Engine road-connect enum（`SC::tRoadConnect` PDB 枚举）：
/// kRoadConnectNone=0xC186DA37、kRoadConnectFirst=0xF0F61CED。
/// 2026-11-06 s18 实机诊断修正：旧代码把 None（列扫描的高频值——因为多数
/// 原版路径是内部走道）误当"连接马路"的 YES 编码，导致 roadConnect:true
/// 被写成"不连接"，建筑永远接不进水电网（见
/// docs/re/building-eco-chain-and-s17-diagnosis-20261106.md §12）。
pub(crate) const PATH_ROAD_CONNECT_FIRST: u32 = 0xF0F6_1CED;
pub(crate) const PATH_ROAD_CONNECT_NONE: u32 = 0xC186_DA37;
/// Default PathEntry property group used by the pedestrian/road path family.
pub(crate) const PATH_ENTRY_GROUP: u32 = 0x40E0_C400;
/// The university door PathEntry is the known shipped exception: its resource
/// is in 40E1C400. Keep the group coupled to the resource closure so the lot
/// key and staged dependency always name the same property.
pub(crate) const PATH_ENTRY_UNIVERSITY_DOOR: u32 = 0x40E1_C400;

pub(crate) fn path_entry_group(instance: u32) -> u32 {
    if instance == 0x675B_61B1 {
        PATH_ENTRY_UNIVERSITY_DOOR
    } else {
        PATH_ENTRY_GROUP
    }
}

// -- spawner columns (SC::cUnitModel::mUnitLocations contract): vanilla
//    asset dicts fire station E917279C (16 anchors) and water pump
//    CEAA14AE (24 anchors) both carry PURE ids+transforms parallel arrays
//    (equal length, flags 14, ids as residual-TGI keys {0,0,instance}).
//    The first nine anchors are shared across every building family — the
//    universal walk-in/parking/service anchor library; tails are
//    per-family. No count/variation columns on the asset dict: the
//    building-variation trio (0x0E715928/29/0x0F0E2BF1) lives on the unit
//    property side only.

/// Parent-free identity output.
pub struct ParentFreeIdentity {
    /// Asset dictionary (40E1C000, new instance) with ground numerics,
    /// props/lights, LOD chain and ground box.
    pub asset: PropertyFile,
    /// Generic cUnit leaf (40E0C000, new instance, `tested-unit.bin` clone).
    pub unit: PropertyFile,
    /// Rotation-transformed ground raster for the new mask instance.
    pub mask: Option<(ResourceId, Vec<u8>)>,
    /// Build-report evidence (generic chain sources, instance counts).
    pub evidence: serde_json::Value,
}

/// Materialize a generic schema chain: walk `00B2CCCB` parents collecting the
/// first occurrence of every field (author `flat()`); the parent edge itself
/// is dropped.
pub(crate) fn flat_chain(
    resources: &connector::Resources,
    start: ResourceId,
) -> Result<(PropertyFile, Vec<String>), String> {
    let mut records: PropertyFile = PropertyFile::default();
    let mut seen: std::collections::HashSet<ResourceId> = std::collections::HashSet::new();
    let mut sources = Vec::new();
    let mut cursor = Some(start);
    while let Some(key) = cursor {
        if !seen.insert(key) {
            return Err(format!("cyclic generic schema at {key}"));
        }
        let bytes = resources.get(&key).ok_or_else(|| {
            format!(
                "generic schema chain is missing {key}; the reference package must contain the game's generic templates"
            )
        })?;
        let file = PropertyFile::parse(bytes).map_err(|e| format!("generic schema {key}: {e}"))?;
        sources.push(format!(
            "{:08X}:{:08X}:{:08X}",
            key.type_id, key.group, key.instance
        ));
        cursor = None;
        for property in file.values {
            if property.hash == HASH_PARENT {
                let parent = match &property.kind {
                    Kind::Scalar(value) => Some(value),
                    Kind::Array(values) => values.first(),
                    Kind::Empty => None,
                };
                if let Some(Value::Key(parent)) = parent {
                    cursor = Some(ResourceId {
                        type_id: parent.type_id,
                        group: parent.group,
                        instance: parent.instance,
                    });
                }
                continue;
            }
            if records.get(property.hash).is_none() {
                records.values.push(property);
            }
        }
    }
    records.claimed_count = records.values.len() as u32;
    Ok((records, sources))
}

fn upsert(file: &mut PropertyFile, property: Property) {
    match file.values.iter_mut().find(|p| p.hash == property.hash) {
        Some(existing) => *existing = property,
        None => file.values.push(property),
    }
}

fn scalar(hash: u32, prop_type: PropType, value: Value) -> Property {
    Property {
        hash,
        prop_type,
        kind: Kind::Scalar(value),
        encoding: PropertyEncoding::default(),
    }
}

pub(super) fn array(hash: u32, prop_type: PropType, values: Vec<Value>) -> Property {
    // Author-declared item sizes (light_native_profile.json / build_candidate
    // array calls): the game loader validates the declared step even though
    // each value serializes to the canonical size.
    let item_size = match prop_type {
        PropType::Key => Some(12),
        PropType::Float | PropType::Int32 | PropType::UInt32 => Some(4),
        PropType::Bool => Some(1),
        PropType::ColorRgb | PropType::Vector3 => Some(12),
        PropType::Vector2 => Some(8),
        PropType::String8 => Some(16),
        PropType::Transform => Some(56),
        PropType::BoundingBox => Some(24),
        PropType::Text => Some(sc_properties::TEXT_ARRAY_ITEM_SIZE),
        _ => None,
    };
    Property {
        hash,
        prop_type,
        kind: Kind::Array(values),
        encoding: PropertyEncoding {
            flags: 0,
            array_item_size: item_size,
        },
    }
}

fn key_value(key: Key) -> Value {
    Value::Key(key)
}

fn zero_key(instance: u32) -> Value {
    key_value(Key {
        type_id: 0,
        group: 0,
        instance,
    })
}

fn text_value(table_id: u32) -> Value {
    Value::Text(Text {
        table_id,
        instance_id: 1,
    })
}

pub(crate) fn vector2(property: Option<&Property>) -> Option<[f32; 2]> {
    match property.and_then(|p| p.scalar()) {
        Some(Value::Vector2(value)) => Some(*value),
        _ => None,
    }
}

/// `encode_lot_numeric` (`native_property_codec.py`): regenerate a Lot
/// numeric field from its typed value, refusing anything outside the
/// verified profile.
fn encode_lot_numeric(property: &Property) -> Result<Property, String> {
    let expected = LOT_TYPES
        .iter()
        .find(|(hash, _)| *hash == property.hash)
        .map(|(_, kind)| *kind)
        .ok_or_else(|| format!("unsupported Lot numeric field 0x{:08X}", property.hash))?;
    if property.prop_type != expected {
        return Err(format!(
            "Lot field 0x{:08X}: expected type {}, found {}",
            property.hash,
            expected.name(),
            property.prop_type.name()
        ));
    }
    if property.encoding.flags != 0 && property.encoding.flags & 0x30 != 0 {
        return Err(format!(
            "Lot numeric field 0x{:08X} must be scalar",
            property.hash
        ));
    }
    Ok(property.clone())
}

/// `asset_transforms.rotate_lot`: rotate the ground mask CCW by
/// `degrees/90` quarters and transform size/offset/period accordingly.
pub(crate) fn rotate_lot(
    mask: &image::RgbaImage,
    size: [f32; 2],
    offset: [f32; 2],
    period: [f32; 2],
    degrees: u32,
) -> Result<(image::RgbaImage, [f32; 2], [f32; 2], [f32; 2]), String> {
    let swapped = matches!(degrees, 90 | 270);
    let mut new_size = size;
    let mut new_period = period;
    if swapped {
        new_size = [size[1], size[0]];
        new_period = [period[1], period[0]];
    }
    let matrix = super::native_model::rotate_xyz_matrix(degrees)?;
    let rotated_offset = super::native_model::rotate_point(&matrix, [offset[0], offset[1], 0.0]);
    let quarters = degrees / 90;
    let mut out = mask.clone();
    for _ in 0..quarters {
        out = rot90_ccw(&out);
    }
    Ok((
        out,
        new_size,
        [rotated_offset[0], rotated_offset[1]],
        new_period,
    ))
}

/// `np.rot90` counter-clockwise: `out[i][j] = in[j][rows-1-i]`.
fn rot90_ccw(image: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (image.width(), image.height());
    let mut out = image::RgbaImage::new(h, w);
    for i in 0..h {
        for j in 0..w {
            out.put_pixel(i, j, *image.get_pixel(j, h - 1 - i));
        }
    }
    out
}

/// Validate and decode the ground mask raster (author `profile()` checks,
/// then `raw[28:][h,w,4][:,:,[2,1,0,3]]`).
fn decode_ground_raster(raw: &[u8]) -> Result<image::RgbaImage, String> {
    let be_u32 = |at: usize| -> Result<u32, String> {
        raw.get(at..at + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .ok_or_else(|| "truncated ground raster".to_string())
    };
    let version = be_u32(0)?;
    let width = be_u32(4)?;
    let height = be_u32(8)?;
    let kind = be_u32(16)?;
    let format = be_u32(20)?;
    // The author required w==h because their exporter only produced square
    // parcels. Native rectangular lots carry rectangular masks (the university
    // 192×96m lot ships 256×128), so validate per dimension instead.
    let pow2 = |v: u32| v & (v - 1) == 0;
    if version != 2
        || !(16..=2048).contains(&width)
        || !(16..=2048).contains(&height)
        || !pow2(width)
        || !pow2(height)
    {
        return Err("unsupported ground raster dimensions".into());
    }
    if format != 21 || kind != 8 {
        return Err("unsupported ground raster encoding".into());
    }
    let top_mip = be_u32(24)?;
    if top_mip != width * height * 4 || raw.len() < 28 + width as usize * height as usize * 4 {
        return Err("truncated ground raster".into());
    }
    let mut out = image::RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let at = 28 + ((y * width + x) * 4) as usize;
            out.put_pixel(
                x,
                y,
                image::Rgba([raw[at + 2], raw[at + 1], raw[at], raw[at + 3]]),
            );
        }
    }
    Ok(out)
}

fn resolve_raster(resources: &connector::Resources, key: &Key) -> Result<Vec<u8>, String> {
    let raster = super::materials::raster_type();
    let candidates = [
        ResourceId {
            type_id: key.type_id,
            group: key.group,
            instance: key.instance,
        },
        ResourceId {
            type_id: raster,
            group: key.group,
            instance: key.instance,
        },
        ResourceId {
            type_id: raster,
            group: 0,
            instance: key.instance,
        },
    ];
    candidates
        .iter()
        .find_map(|id| resources.get(id).cloned())
        .ok_or_else(|| {
            format!(
                "ground mask raster 0x{:08X} is not in the reference package",
                key.instance
            )
        })
}

fn alloc_raster_instance(resources: &connector::Resources, bytes: &[u8]) -> u32 {
    let mut instance = u32::from_be_bytes(Sha256::digest(bytes)[..4].try_into().unwrap());
    let raster = super::materials::raster_type();
    while resources.contains_key(&ResourceId {
        type_id: raster,
        group: 0,
        instance,
    }) {
        instance = instance.wrapping_add(1);
    }
    instance
}

/// Model bounds from the compiled model's BBox section (author passes
/// `model_bounds` through; the compiled RW4 carries the same values).
pub(super) fn model_bounds(
    resources: &connector::Resources,
    model_ids: &LodModelIds,
) -> Result<[f32; 6], String> {
    let bytes = resources
        .get(&model_ids[0])
        .ok_or("compiled model missing for bounds")?;
    let file = rw4::Rw4File::parse(bytes).map_err(|e| format!("compiled model parse: {e}"))?;
    let section = file
        .sections_of_type(rw4::SectionType::BBOX)
        .next()
        .ok_or("compiled model has no BBox section")?;
    let payload = file
        .payload(bytes, section.number)
        .map_err(|e| e.to_string())?;
    if payload.len() < 28 {
        return Err("compiled model BBox truncated".into());
    }
    let le = |at: usize| f32::from_le_bytes(payload[at..at + 4].try_into().unwrap());
    Ok([le(0), le(4), le(8), le(16), le(20), le(24)])
}

/// Rotate a prop/light local matrix about Z (`prop_contract.rotate_matrix`):
/// integer-quantized rotation `c = round(cos a); s = round(sin a)`, applied
/// to the three basis rows and the translation row alike.
pub(super) fn rotate_matrix(matrix: &[f32], degrees: u32) -> Result<[f32; 12], String> {
    if matrix.len() != 12 {
        return Err("unit transform matrix must contain 12 floats".into());
    }
    let (c, s) = match degrees {
        0 => (1.0_f32, 0.0_f32),
        90 => (0.0, 1.0),
        180 => (-1.0, 0.0),
        270 => (0.0, -1.0),
        other => return Err(format!("朝向仅支持 0、90、180、270 度（收到 {other}）")),
    };
    let mut out = [0f32; 12];
    for row in 0..4 {
        let x = matrix[row * 3];
        let y = matrix[row * 3 + 1];
        let z = matrix[row * 3 + 2];
        out[row * 3] = c * x - s * y;
        out[row * 3 + 1] = s * x + c * y;
        out[row * 3 + 2] = z;
    }
    Ok(out)
}

const IDENTITY_12: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// Apply the model translation for the native decal route.
pub(super) fn apply_model_translation(mut matrix: [f32; 12], scene: &SceneDocument) -> [f32; 12] {
    if let Some(model) = scene.model_transform {
        matrix[9] += model[9];
        matrix[10] += model[10];
        matrix[11] += model[11];
    }
    matrix
}

/// `prop_contract.compile_fields` driven by the workbench prop units.
/// Instances group by bin (the field offset); a bin holding several resource
/// ids writes one merged prototype set — ids = distinct resources in
/// first-appearance order, transforms = instances concatenated in scene
/// order. Parking uses an independent slot number for each transform.
fn compile_prop_fields(
    scene: Option<&SceneDocument>,
    degrees: u32,
) -> Result<Vec<Property>, String> {
    let Some(scene) = scene else {
        return Ok(Vec::new());
    };
    let mut bins: Vec<(usize, Vec<u32>, Vec<Transform>, Vec<i32>)> = Vec::new();
    for unit in &scene.units {
        let SceneUnit::Prop {
            bin,
            resource_id,
            transform,
            scale,
            ..
        } = unit
        else {
            continue;
        };
        let Some(resource) = resource_id else {
            return Err("prop unit is missing resourceId/modelTgi.instance".into());
        };
        let matrix = match transform {
            Some(matrix) => rotate_matrix(&matrix.matrix, degrees)?,
            None => IDENTITY_12,
        };
        let scale = scale.unwrap_or(1.0);
        if !(0.001..=100.0).contains(&scale) {
            return Err("道具缩放超出支持范围".into());
        }
        let record = Transform {
            // Author '>H13f' with [15, scale, *m]: flags 15 carries the
            // unknown float slot, which the author uses for the scale.
            flags: 15,
            unknown: Some(scale),
            matrix: matrix.to_vec(),
        };
        let bin = *bin;
        match bins
            .iter_mut()
            .find(|(group_bin, _, _, _)| *group_bin == bin)
        {
            Some((_, resources, records, indices)) => {
                let index = match resources.iter().position(|candidate| candidate == resource) {
                    Some(index) => index,
                    None => {
                        resources.push(*resource);
                        resources.len() - 1
                    }
                };
                records.push(record);
                indices.push(index as i32);
            }
            None => bins.push((bin, vec![*resource], vec![record], vec![0])),
        }
    }
    let mut out = Vec::new();
    for (bin, resources, records, mut indices) in bins {
        // Author semantics: the bin value IS the field offset
        // (`fields[202567456+bin]`); the author catalog uses 9..=12 (their
        // trees) and commercial777's control package used 10/11. Pass the
        // workbench bin through verbatim.
        let bin = bin as u32;
        // Resource key: wire order instance,type,group (author pack('>III')).
        let vehicle_bin = bin == 0
            && resources
                .iter()
                .any(|resource| (0x0AB4_DFE1..=0x0AB4_DFE3).contains(resource));
        let mut resources = resources;
        // Vehicle slots are a script resource family, not three unrelated
        // static models. Vanilla balloon park and school Assets always expose
        // the complete E1/E2/E3 family; the runtime chooses the variant per
        // slot. Emitting only E1 leaves the bin present but unresolvable.
        if vehicle_bin {
            // prop_contract.py uses range(n) for the slot column. For parking,
            // cUnitBinDraw assigns the vehicle resource to each slot at runtime.
            for (slot, index) in indices.iter_mut().enumerate() {
                *index = slot as i32;
            }
            for resource in 0x0AB4_DFE1..=0x0AB4_DFE3 {
                if !resources.contains(&resource) {
                    resources.push(resource);
                }
            }
        }
        out.push(array(
            PROP_RESOURCE_KEY + bin,
            PropType::Key,
            resources
                .iter()
                .map(|resource| zero_key(*resource))
                .collect(),
        ));
        out.push(array(
            PROP_TRANSFORMS + bin,
            PropType::Transform,
            records
                .iter()
                .map(|record| Value::Transform(record.clone()))
                .collect(),
        ));
        out.push(array(
            PROP_INDICES + bin,
            PropType::Int32,
            indices.into_iter().map(Value::Int32).collect(),
        ));
        out.push(scalar(
            PROP_MARKERS[0] + bin,
            PropType::Bool,
            Value::Bool(false),
        ));
        // 0x0C12EF60 is mUseBinPercent. Dynamic vehicle bins use the
        // simulation resource amount/capacity and vanilla sets this marker.
        out.push(scalar(
            PROP_MARKERS[1] + bin,
            PropType::Bool,
            Value::Bool(vehicle_bin),
        ));
    }
    Ok(out)
}

pub(super) fn verify_parking_slots(bytes: &[u8], scene: Option<&SceneDocument>) -> Result<(), String> {
    let Some(scene) = scene else {
        return Ok(());
    };
    let parking_props = scene.units.iter().filter_map(|unit| match unit {
        SceneUnit::Prop {
            bin: 0,
            resource_id,
            ..
        } => *resource_id,
        _ => None,
    });
    if !parking_props
        .clone()
        .any(|id| (0x0AB4_DFE1..=0x0AB4_DFE3).contains(&id))
    {
        return Ok(());
    }
    let count = parking_props.count();
    let lot = PropertyFile::parse(bytes).map_err(|error| error.to_string())?;
    let transforms = lot.get(PROP_TRANSFORMS).and_then(Property::array);
    let slots = lot.get(PROP_INDICES).and_then(Property::array);
    if !transforms.is_some_and(|values| values.len() == count)
        || !slots.is_some_and(|values| {
            values.len() == count
                && values.iter().enumerate().all(|(slot, value)| {
                    matches!(value, Value::Int32(index) if *index == slot as i32)
                })
        })
    {
        return Err(format!(
            "Parking slot readback mismatch (0C12EF30/0C12EF40, expected {count} slots)"
        ));
    }
    Ok(())
}

/// One authored light row, schema fields already defaulted to the author
/// packager's contract. Struct over tuple: the metadata panel now edits
/// cull/volumetric too, so a 13-tuple stopped being readable.
struct LightRow {
    kind: u32,
    matrix: [f32; 12],
    color: [f32; 3],
    radius: f32,
    inner: f32,
    intensity: f32,
    specular: f32,
    length: f32,
    cull: u32,
    falloff: f32,
    volumetric: bool,
    vol_strength: f32,
    name: String,
}

/// `light_contract.compile_fields` driven by the workbench light units.
pub(super) fn compile_light_fields(
    scene: Option<&SceneDocument>,
    degrees: u32,
) -> Result<Vec<Property>, String> {
    let Some(scene) = scene else {
        return Ok(Vec::new());
    };
    let mut lights: Vec<LightRow> = Vec::new();
    for unit in &scene.units {
        let SceneUnit::Light {
            transform,
            light_type,
            color,
            outer_radius,
            inner_radius,
            diffuse,
            specular,
            length,
            cull_distance,
            falloff_start,
            is_volumetric,
            volumetric_strength,
            debug_name,
        } = unit
        else {
            continue;
        };
        let matrix = match transform {
            Some(matrix) => rotate_matrix(&matrix.matrix, degrees)?,
            None => IDENTITY_12,
        };
        // Author rows carry POINT/SPOT; LINE passes through verbatim (see
        // LIGHT_LINE_TYPE). Anything unrecognized falls back to POINT.
        let kind = match *light_type {
            Some(hash) if hash == LIGHT_SPOT_TYPE || hash == LIGHT_LINE_TYPE => hash,
            _ => LIGHT_POINT_TYPE,
        };
        let name = format!(
            "SC5_{}",
            debug_name
                .as_deref()
                .unwrap_or("Light")
                .chars()
                .take(24)
                .collect::<String>()
        );
        lights.push(LightRow {
            kind,
            matrix,
            color: color.unwrap_or([1.0, 1.0, 1.0]),
            radius: outer_radius.unwrap_or(10.0),
            inner: inner_radius.unwrap_or(0.0),
            intensity: diffuse.unwrap_or(1.0),
            specular: specular.unwrap_or(0.0),
            length: length.unwrap_or(0.1),
            // Cull tier instance straight from the authored Near/Mid/Far/Max
            // enum (scene.rs maps it); author profile default = Max tier.
            cull: cull_distance.unwrap_or(CULL_TIER),
            falloff: falloff_start.unwrap_or(0.0),
            volumetric: is_volumetric.unwrap_or(false),
            vol_strength: volumetric_strength.unwrap_or(0.0),
            name,
        });
    }
    if lights.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for (hash, prop_type) in LIGHT_COLUMNS {
        let values = lights
            .iter()
            .map(|row| match (hash, prop_type) {
                (0x0CAA_8F10, _) => zero_key(LIGHT_GROUP),
                (0x0CAA_8F11, _) => zero_key(row.kind),
                (0x0CAA_8F12, _) => Value::Transform(Transform {
                    // Author '>H12f' with [14, *m].
                    flags: 14,
                    unknown: None,
                    matrix: row.matrix.to_vec(),
                }),
                (0x0CAA_8F13, _) => Value::ColorRgb {
                    r: row.color[0],
                    g: row.color[1],
                    b: row.color[2],
                },
                (0x0CAA_8F14, _) => Value::Float(row.radius),
                (0x0CAA_8F15, _) => Value::Float(row.inner),
                (0x0CAA_8F16, _) => Value::Float(row.intensity),
                (0x0CAA_8F17, _) => Value::String8(row.name.clone()),
                (0x0D4C_96B4, _) => Value::Float(row.specular),
                (0x0D4C_AD23, _) => Value::Float(row.length),
                (0x0E01_200F, _) => zero_key(row.cull),
                (0x0E4D_F244, _) => Value::Float(row.falloff),
                (0x0E98_D445, _) => Value::Bool(row.volumetric),
                (0x0EC4_567E, _) => Value::Float(row.vol_strength),
                _ => unreachable!("light column table is exhaustive"),
            })
            .collect();
        out.push(array(hash, prop_type, values));
    }
    let (group_hash, group_type) = LIGHT_FIXED_GROUP;
    out.push(array(group_hash, group_type, vec![zero_key(LIGHT_GROUP)]));
    let (period_hash, period_type) = LIGHT_FIXED_NIGHT_PERIOD;
    out.push(array(
        period_hash,
        period_type,
        vec![zero_key(NIGHT_PERIOD)],
    ));
    let (range_hash, range_type) = LIGHT_FIXED_NIGHT_RANGE;
    out.push(array(
        range_hash,
        range_type,
        vec![Value::Vector2(NIGHT_RANGE)],
    ));
    let (zeros_hash, zeros_type) = LIGHT_FIXED_ZEROS;
    out.push(array(
        zeros_hash,
        zeros_type,
        vec![Value::Vector2([0.0, 0.0])],
    ));
    Ok(out)
}

// -- effect columns (SP::cModelWorld::AddAttachments contract): five
//    parallel arrays. Vanilla presence is OPTIONAL per building (fire
//    station 1 / water pump 1 / institute 2 / law school + skate park 0 —
//    all-or-nothing). effectWorlds (0x02A907B9, misnamed EFFECT_ALWAYS_ZERO
//    in older notes) is the all-zero key constant on every vanilla row;
//    refs (external control id) may differ from the effect id (pump:
//    A4C827FA→B97AD80A; institute: two effects share ref 4C11EF2B).
//    Institute effect #1 ships a flags-15 transform with scale 0.3 —
//    authored scale flows through the same flags-15 slot as props.
const EFFECT_IDS: u32 = 0x02A9_07B5;
const EFFECT_TRANSFORMS: u32 = 0x02A9_07B6;
const EFFECT_WORLDS: u32 = 0x02A9_07B9;
const EFFECT_REFS: u32 = 0x02A9_07BB;
const EFFECT_ENABLED: u32 = 0x02A9_07BC;

/// Effect attachment columns: authored effect ids + rotated transforms +
/// zero worlds + external control refs (fallback = the effect id, the fire
/// station convention) + enabled flags.
fn compile_effect_fields(
    scene: Option<&SceneDocument>,
    degrees: u32,
) -> Result<Vec<Property>, String> {
    let Some(scene) = scene else {
        return Ok(Vec::new());
    };
    let mut ids: Vec<Value> = Vec::new();
    let mut transforms: Vec<Value> = Vec::new();
    let mut worlds: Vec<Value> = Vec::new();
    let mut refs: Vec<Value> = Vec::new();
    let mut enableds: Vec<Value> = Vec::new();
    for unit in &scene.units {
        let SceneUnit::Effect {
            transform,
            effect_id,
            external_id,
            enabled,
        } = unit
        else {
            continue;
        };
        let Some(effect_id) = effect_id else {
            return Err("effect unit is missing effectId".into());
        };
        let matrix = match transform {
            Some(matrix) => rotate_matrix(&matrix.matrix, degrees)?,
            None => IDENTITY_12,
        };
        // Workbench effect transforms are already authored in lot coordinates.
        ids.push(key_value(*effect_id));
        // Encoder invariant: flags 15 ⇔ unknown.is_some()。工作台场景文档
        // 的 effect transform 可能是 flags 15 但无 scale payload——规范化为
        // 14(原版惯例;institute #1 的 flags15+scale 形态经由 unknown 保留)。
        let (flags, unknown) = match transform.as_ref() {
            Some(t) if t.unknown.is_some() => (15u16, t.unknown),
            _ => (14u16, None),
        };
        transforms.push(Value::Transform(Transform {
            flags,
            unknown,
            matrix: matrix.to_vec(),
        }));
        worlds.push(Value::Key(Key {
            type_id: 0,
            group: 0,
            instance: 0,
        }));
        refs.push(key_value(external_id.unwrap_or(*effect_id)));
        enableds.push(Value::Bool(enabled.unwrap_or(false)));
    }
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![
        array(EFFECT_IDS, PropType::Key, ids),
        array(EFFECT_TRANSFORMS, PropType::Transform, transforms),
        array(EFFECT_WORLDS, PropType::Key, worlds),
        array(EFFECT_REFS, PropType::Key, refs),
        array(EFFECT_ENABLED, PropType::Bool, enableds),
    ])
}

pub(super) fn verify_attachment_transforms(
    lot: &PropertyFile,
    document: &SceneDocument,
    rotation: u32,
) -> Result<(), String> {
    let mut columns = std::collections::BTreeMap::<u32, Vec<[f32; 12]>>::new();
    for unit in &document.units {
        let (hash, authored) = match unit {
            SceneUnit::Effect { transform, .. } => (EFFECT_TRANSFORMS, transform),
            SceneUnit::Light { transform, .. } => (0x0CAA_8F12, transform),
            SceneUnit::Prop { bin, transform, .. } => (PROP_TRANSFORMS + *bin as u32, transform),
            _ => continue,
        };
        let matrix = match authored {
            Some(transform) => rotate_matrix(&transform.matrix, rotation)?,
            None => IDENTITY_12,
        };
        columns.entry(hash).or_default().push(matrix);
    }
    for (hash, expected) in columns {
        let Some(Kind::Array(actual)) = lot.get(hash).map(|property| &property.kind) else {
            return Err(format!("written-contract: attachment transforms {hash:08X} missing"));
        };
        if actual.len() != expected.len() {
            return Err(format!("written-contract: attachment transform count for {hash:08X} differs from the scene"));
        }
        for (index, (value, matrix)) in actual.iter().zip(expected).enumerate() {
            if !matches!(value, Value::Transform(transform) if transform.matrix == matrix) {
                return Err(format!("written-contract: attachment {hash:08X}[{index}] differs from the authored lot coordinates"));
            }
        }
    }
    Ok(())
}

/// Rotate a lot-local vector with the author's quantized rotation — same
/// transform math as props/lights: identity basis with the vector as
/// translation comes back with the translation rotated about lot origin.
fn rotate_vector(vector: &[f32; 3], degrees: u32) -> Result<[f32; 3], String> {
    let matrix = rotate_matrix(
        &[
            1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, vector[0], vector[1], vector[2],
        ],
        degrees,
    )?;
    Ok([matrix[9], matrix[10], matrix[11]])
}

/// Path entity columns for the Asset dictionary: points/tangents/indices
/// (per pathPoint, authored order) and start-end pairs + entry/scope/
/// road-connect keys (per authored path). Tangents must stay point-count
/// equal (engine returns 1 otherwise) and pairs are inclusive (start,end).
fn compile_path_fields(
    scene: Option<&SceneDocument>,
    degrees: u32,
) -> Result<Vec<Property>, String> {
    let Some(scene) = scene else {
        return Ok(Vec::new());
    };
    if scene.paths.is_empty() {
        return Ok(Vec::new());
    }
    // One global point pool, exactly like scene::apply_units. A point shared by
    // two paths is emitted once and both pairs address its global row. The
    // editor's per-path pointIndex is deliberately ignored: accepting it made
    // the second path point back at the first path's geometry.
    let mut point_indices: std::collections::HashMap<&str, i32> = Default::default();
    let mut points: Vec<Value> = Vec::new();
    let mut tangents: Vec<Value> = Vec::new();
    let mut indices: Vec<Value> = Vec::new();
    for unit in &scene.units {
        let SceneUnit::PathPoint {
            point,
            tangent,
            id,
            ..
        } = unit
        else {
            continue;
        };
        let (Some(point), Some(tangent)) = (point, tangent) else {
            return Err(format!("pathPoint {id} needs both point and tangent"));
        };
        let pool_index = points.len() as i32;
        if point_indices.insert(id.as_str(), pool_index).is_some() {
            return Err(format!("duplicate pathPoint id {id}"));
        }
        points.push(Value::Vector3(rotate_vector(point, degrees)?));
        tangents.push(Value::Vector3(rotate_vector(tangent, degrees)?));
        indices.push(Value::Int32(pool_index));
    }
    let mut pairs: Vec<Value> = Vec::new();
    let mut entries: Vec<Value> = Vec::new();
    let mut scopes: Vec<Value> = Vec::new();
    let mut connects: Vec<Value> = Vec::new();
    for (path_index, path) in scene.paths.iter().enumerate() {
        if path.point_ids.len() < 2 {
            return Err(format!(
                "path #{path_index} has {} point(s); at least two are required",
                path.point_ids.len()
            ));
        }
        let mut path_indices = Vec::with_capacity(path.point_ids.len());
        for id in &path.point_ids {
            let Some(index) = point_indices.get(id.as_str()) else {
                return Err(format!(
                    "path #{path_index} references missing pathPoint {id}"
                ));
            };
            path_indices.push(*index);
        }
        path_indices.sort_unstable();
        pairs.push(Value::Int32(path_indices[0]));
        pairs.push(Value::Int32(*path_indices.last().expect("path has points")));
        // 类型 → 配方由 path_catalog 统一换算（与 scene 写回同一条链）。
        let recipe = super::path_catalog::resolve(
            path.kind.as_deref(),
            path.entry.as_deref(),
            path.scope_local,
            path.road_connect,
        )
        .map_err(|error| format!("path #{path_index}: {error}"))?;
        entries.push(Value::Key(Key {
            type_id: 0x00B1_B104,
            group: recipe.entry_group,
            instance: recipe.entry_instance,
        }));
        // scope/connect 逐路径编码（原版小学三组 = Global+First / Local+None /
        // Local+None）：目录类型以配方为准，高级模式保留作者声明。
        scopes.push(zero_key(if recipe.scope_local {
            PATH_SCOPE_LOCAL
        } else {
            PATH_SCOPE_GLOBAL
        }));
        connects.push(zero_key(if recipe.road_connect {
            PATH_ROAD_CONNECT_FIRST
        } else {
            PATH_ROAD_CONNECT_NONE
        }));
    }
    let mut out = Vec::new();
    if !points.is_empty() {
        out.push(array(PATH_POINTS, PropType::Vector3, points));
        out.push(array(PATH_TANGENTS, PropType::Vector3, tangents));
        out.push(array(PATH_POINT_INDICES, PropType::Int32, indices));
        out.push(array(PATH_PAIRS, PropType::Int32, pairs));
        out.push(array(PATH_ENTRIES, PropType::Key, entries));
        out.push(array(PATH_SCOPES, PropType::Key, scopes));
        if !connects.is_empty() {
            out.push(array(PATH_ROAD_CONNECTS, PropType::Key, connects));
        }
    }
    Ok(out)
}

/// Build the parent-free Unit + Asset identities from the reference package.
///
/// `ground_lot` is the schema fallback. When `ground_source` is present, its
/// independent snapshot is authoritative for both parcel defaults and pixels.
/// `instance` is the new shared identity for the Unit/Asset properties.
#[allow(clippy::too_many_arguments)]
pub fn build(
    spec: &MenuRegistrationSpec,
    resources: &connector::Resources,
    ground_lot: ResourceId,
    ground_source: Option<(&connector::Resources, ResourceId)>,
    instance: u32,
    scene: Option<&SceneDocument>,
    model_ids: Option<&LodModelIds>,
    rotation_degrees: u32,
    author_building40: bool,
) -> Result<ParentFreeIdentity, String> {
    // Prefer explicit donor (behavior_family adapter / schema). Building40 no
    // longer implies university complete-building when the adapter chose park.
    let donor = spec.unit_donor.as_deref().unwrap_or_else(|| {
        if spec.simulation_template_instance == Some(ELEMENTARY_TEMPLATE) {
            "elementary-school"
        } else if author_building40 {
            // Legacy geometry-only Building40 schemas without a family adapter
            // still use the complete-building skeleton; workbench builds always
            // enrich unit_donor via behavior_family.
            "complete-building"
        } else {
            "generic-park"
        }
    });
    // Keep each behavior family's complete Asset skeleton. In particular, the
    // Building40 reference is not an elementary school with a different Unit:
    // the school donor carries education-only columns and empty arrays that the
    // author's candidate never emits. Start from the matching complete donor,
    // then add absent generic fields and overlay authored geometry/props below.
    let (mut asset, sources) = if matches!(donor, "elementary-school" | "complete-building") {
        let (bytes, label, source) = if donor == "complete-building" {
            (
                &include_bytes!("../../resources/sc5/complete-building-asset.bin")[..],
                "complete-building-asset.bin",
                ResourceId {
                    type_id: 0x00B1_B104,
                    group: ASSET_GROUP,
                    instance: 0x4C0E_8889,
                },
            )
        } else {
            (
                &include_bytes!("../../resources/sc5/elementary-school-asset.bin")[..],
                "elementary-school-asset.bin",
                ELEMENTARY_ASSET_DONOR,
            )
        };
        let mut asset = PropertyFile::parse(bytes).map_err(|e| format!("{label} parse: {e}"))?;
        patch_donor_instance_refs(&mut asset, source.instance, instance);
        let (generic, generic_sources) = flat_chain(resources, GENERIC_ASSET)?;
        for property in generic.values {
            if asset.get(property.hash).is_none() {
                asset.values.push(property);
            }
        }
        asset.claimed_count = asset.values.len() as u32;
        let mut sources = vec![format!(
            "{:08X}:{:08X}:{:08X}",
            source.type_id, source.group, source.instance
        )];
        sources.extend(generic_sources);
        (asset, sources)
    } else if donor == "generic-park" {
        flat_chain(resources, GENERIC_ASSET)?
    } else {
        return Err(format!("unsupported unit donor {donor:?}"));
    };
    if let Some(template) = spec.simulation_template_instance {
        upsert(
            &mut asset,
            scalar(
                HASH_PARENT,
                PropType::Key,
                Value::Key(Key {
                    type_id: 0x00B1_B104,
                    group: ASSET_GROUP,
                    instance: template,
                }),
            ),
        );
    }
    // Restore the author-selected interaction/query fields from the deeper
    // 34CE7E14 chain (first occurrence wins, like the author's setdefault).
    let (interaction, interaction_sources) = flat_chain(resources, INTERACTION_CHAIN)?;
    let interaction_flag = interaction.get(INTERACTION_FIELDS[0]).cloned();
    for hash in INTERACTION_FIELDS {
        if let Some(property) = interaction.get(hash) {
            upsert(&mut asset, property.clone());
        }
    }
    if let Some(flag) = &interaction_flag {
        if flag.prop_type != PropType::Bool || flag.kind != Kind::Scalar(Value::Bool(true)) {
            return Err(format!(
                "generic interaction flag profile changed: expected 0AD90138=true, got {flag:?}"
            ));
        }
    }
    // 城市看板绑定（0x0D7970ED）必须跟随建筑的功能家族：交互链会把公园的
    // 看板残留值覆盖上来，教育/服务类建筑由 schema 显式声明正确看板。
    if let Some(board) = spec.lot_board_instance {
        upsert(
            &mut asset,
            scalar(
                0x0D79_70ED,
                PropType::Key,
                Value::Key(Key {
                    type_id: 0,
                    group: 0,
                    instance: board,
                }),
            ),
        );
    }
    if resources
        .get(&ResourceId {
            type_id: GENERIC_MENU.type_id,
            group: GENERIC_MENU.group,
            instance: GENERIC_MENU.instance,
        })
        .is_none()
    {
        return Err(format!(
            "generic menu chain root {GENERIC_MENU} missing from the reference package"
        ));
    }
    // Ground property: re-encode numeric fields into the Asset dictionary. An
    // explicit editor ground source is a complete Lot, so unrelated behavior
    // columns stay in that snapshot; the schema fallback remains minimal/strict.
    let (ground_resources, ground_lot) = ground_source.unwrap_or((resources, ground_lot));
    let ground_bytes = ground_resources
        .get(&ground_lot)
        .ok_or_else(|| format!("ground lot {ground_lot} missing from its source snapshot"))?;
    let ground = PropertyFile::parse(ground_bytes).map_err(|e| format!("ground lot parse: {e}"))?;
    for property in &ground.values {
        if LOT_TYPES.iter().any(|(hash, _)| *hash == property.hash) {
            upsert(&mut asset, encode_lot_numeric(property)?);
            continue;
        }
        if ground_source.is_some() {
            // 自绘地面（authored）：快照的 surface 键（0CCB7FD4，直指游戏
            // 共享规范实例 0xA0DA9E6C）覆盖模板缺省；mask 键由下方独立处理。
            if property.hash == GROUND_MODEL_KEY {
                upsert(&mut asset, property.clone());
            }
            continue;
        }
        if property.hash != HASH_PARENT
            && property.hash != GROUND_MODEL_KEY
            && property.hash != GROUND_ATLAS_KEY
            && property.hash != GROUND_MASK_HASH
        {
            return Err(format!(
                "ground lot carries unsupported field 0x{:08X} ({}) — export a minimal ground property",
                property.hash,
                property.prop_type.name()
            ));
        }
    }
    // Parcel geometry, rotated to the asset orientation (author order:
    // size > offset > period > baseTile > width/depth > ground box). The scene
    // is authoritative: a complete donor supplies missing fields, never its own
    // parcel dimensions over the asset currently being built.
    let size = match scene.and_then(|document| document.lot_size) {
        Some(size) => size,
        None => vector2(ground.get(HASH_LOT_SIZE))
            .ok_or("ground lot is missing LotSize (0x0CCB7FC8)")?,
    };
    if size[0] <= 0.0 || size[1] <= 0.0 {
        return Err("invalid parcel dimensions".into());
    }
    let offset = scene
        .and_then(|document| document.lot_offset)
        .unwrap_or_else(|| vector2(ground.get(HASH_LOT_OFFSET)).unwrap_or([0.0, 0.0]));
    let period = scene
        .and_then(|document| document.ground_style.tile_period)
        .unwrap_or_else(|| vector2(ground.get(HASH_LOT_PERIOD)).unwrap_or([8.0, 8.0]));
    let base_tile = match scene.and_then(|document| document.ground_style.base_tile) {
        Some(tile) => i32::from(tile),
        None => match ground.get(HASH_BASE_TILE).and_then(|p| p.scalar()) {
            Some(Value::Int32(tile)) => *tile,
            _ => 1,
        },
    };
    let placement_turn = super::street_placement::compensation(spec.street_facing_degrees)?;
    let ground_rotation = super::street_placement::mask_rotation(rotation_degrees, placement_turn);
    let (mut new_size, mut new_offset, mut new_period) = (size, offset, period);
    let mut mask = None;
    if let Some(mask_property) = ground.get(GROUND_MASK_HASH) {
        let Kind::Scalar(Value::Key(key)) = &mask_property.kind else {
            return Err("ground mask is not a Key".into());
        };
        let raw = resolve_raster(ground_resources, key)?;
        let decoded = decode_ground_raster(&raw)?;
        let (rotated, rotated_size, rotated_offset, rotated_period) =
            rotate_lot(&decoded, size, offset, period, ground_rotation)?;
        let encoded = super::materials::encode_rgba_raster(
            rotated.width(),
            rotated.height(),
            &rotated.pixels().map(|p| p.0).collect::<Vec<_>>(),
        )?;
        let instance = alloc_raster_instance(resources, &encoded);
        let mask_id = ResourceId {
            type_id: super::materials::raster_type(),
            group: 0,
            instance,
        };
        mask = Some((mask_id, encoded));
        upsert(
            &mut asset,
            scalar(
                GROUND_MASK_HASH,
                PropType::Key,
                key_value(Key {
                    type_id: mask_id.type_id,
                    group: mask_id.group,
                    instance: mask_id.instance,
                }),
            ),
        );
        new_size = rotated_size;
        new_offset = if placement_turn == 0 {
            rotated_offset
        } else {
            super::street_placement::ground_offset(offset, (rotation_degrees + placement_turn) % 360)
        };
        new_period = rotated_period;
    }
    if placement_turn != 0 && mask.is_none() {
        return Err("street placement: ground compensation requires a LotMask".into());
    }
    upsert(
        &mut asset,
        scalar(HASH_LOT_SIZE, PropType::Vector2, Value::Vector2(new_size)),
    );
    upsert(
        &mut asset,
        scalar(
            HASH_LOT_OFFSET,
            PropType::Vector2,
            Value::Vector2(new_offset),
        ),
    );
    upsert(
        &mut asset,
        scalar(
            HASH_LOT_PERIOD,
            PropType::Vector2,
            Value::Vector2(new_period),
        ),
    );
    upsert(
        &mut asset,
        scalar(HASH_BASE_TILE, PropType::Int32, Value::Int32(base_tile)),
    );
    if let Some(document) = scene {
        for (hash, value) in super::scene::ground_values(document) {
            // Period and base tile were consumed above so quarter-turn parcel
            // rotation remains consistent with the rotated ground raster.
            if matches!(hash, HASH_LOT_PERIOD | HASH_BASE_TILE) {
                continue;
            }
            let prop_type = match &value {
                Value::ColorRgba { .. } => PropType::ColorRgba,
                Value::Vector4(_) => PropType::Vector4,
                Value::Float(_) => PropType::Float,
                other => {
                    return Err(format!(
                        "unsupported authored ground value {hash:08X}: {other:?}"
                    ));
                }
            };
            upsert(&mut asset, scalar(hash, prop_type, value));
        }
    }
    upsert(
        &mut asset,
        scalar(
            HASH_GROUND_WIDTH,
            PropType::Float,
            Value::Float(new_size[0]),
        ),
    );
    upsert(
        &mut asset,
        scalar(
            HASH_GROUND_DEPTH,
            PropType::Float,
            Value::Float(new_size[1]),
        ),
    );
    // Ground box + native ground atlases.
    let bounds = match model_ids {
        Some(model_ids) => model_bounds(resources, model_ids)?,
        None => [0.0, 0.0, 0.0, new_size[0], new_size[1], 1.0],
    };
    if matches!(placement_turn, 90 | 270) {
        // FillFromProps clamps the parcel extents against the model's
        // unchanged bounding box. A quarter-turn must preserve the clamped
        // footprint in model space.
        let span_x = bounds[3] - bounds[0];
        let span_y = bounds[4] - bounds[1];
        if new_size[0].max(span_x) != new_size[0].max(span_y)
            || new_size[1].max(span_y) != new_size[1].max(span_x)
        {
            return Err(format!(
                "street placement: the game would change the parcel footprint to fit the model bounds; enlarge the Lot to at least {:.2} on both axes before selecting this edge",
                span_x.max(span_y)
            ));
        }
    }
    upsert(
        &mut asset,
        array(
            HASH_GROUND_BOX,
            PropType::BoundingBox,
            vec![Value::BoundingBox {
                min: [
                    new_offset[0] - new_size[0] / 2.0,
                    new_offset[1] - new_size[1] / 2.0,
                    0.0,
                ],
                max: [
                    new_offset[0] + new_size[0] / 2.0,
                    new_offset[1] + new_size[1] / 2.0,
                    bounds[5],
                ],
            }],
        ),
    );
    for atlas in [GROUND_ATLAS_A, GROUND_ATLAS_B] {
        if !resources.contains_key(&atlas) {
            return Err(format!(
                "native ground atlas {atlas} missing from the reference package"
            ));
        }
    }
    upsert(
        &mut asset,
        scalar(
            GROUND_MODEL_KEY,
            PropType::Key,
            key_value(Key {
                type_id: GROUND_ATLAS_A.type_id,
                group: GROUND_ATLAS_A.group,
                instance: GROUND_ATLAS_A.instance,
            }),
        ),
    );
    upsert(
        &mut asset,
        scalar(
            GROUND_ATLAS_KEY,
            PropType::Key,
            key_value(Key {
                type_id: GROUND_ATLAS_B.type_id,
                group: GROUND_ATLAS_B.group,
                instance: GROUND_ATLAS_B.instance,
            }),
        ),
    );
    // LOD chain + model bounds (author `for i,h in enumerate(range(0x00f9efbb,…))`).
    if let Some(model_ids) = model_ids {
        for (hash, model) in LOD_HASHES.iter().zip(model_ids.iter()) {
            upsert(
                &mut asset,
                scalar(
                    *hash,
                    PropType::Key,
                    key_value(Key {
                        type_id: model.type_id,
                        group: model.group,
                        instance: model.instance,
                    }),
                ),
            );
        }
    }
    upsert(
        &mut asset,
        array(
            HASH_MODEL_BOUNDS,
            PropType::BoundingBox,
            vec![Value::BoundingBox {
                min: [bounds[0], bounds[1], bounds[2]],
                max: [bounds[3], bounds[4], bounds[5]],
            }],
        ),
    );
    // Props and lights → Asset dictionary columns (author compile_fields
    // wire format, byte-verified against prepare_asset.py output). Path
    // columns follow the vanilla CreatePathsFromProps contract. Spawner columns
    // use cUnitModel::mUnitLocations with positions supplied by the scene.
    for property in compile_prop_fields(scene, rotation_degrees)? {
        upsert(&mut asset, property);
    }
    for property in compile_light_fields(scene, rotation_degrees)? {
        upsert(&mut asset, property);
    }
    for property in compile_path_fields(scene, rotation_degrees)? {
        upsert(&mut asset, property);
    }
    if scene.is_some() {
        asset.values.retain(|property| {
            !super::spawner::LOCATION_COLUMNS.contains(&property.hash)
        });
    }
    for property in super::spawner::compile_spawner_fields(scene, rotation_degrees)? {
        upsert(&mut asset, property);
    }
    for property in compile_effect_fields(scene, rotation_degrees)? {
        upsert(&mut asset, property);
    }
    if let Some(scene) = scene {
        for property in super::decal::native_columns(scene, rotation_degrees)? {
            upsert(&mut asset, property);
        }
    }
    // Unit/Asset locale title edge (author `unit/asset[0x09fb78cb]=text(t,1)`).
    upsert(
        &mut asset,
        array(HASH_TITLE_LINK, PropType::Text, vec![text_value(instance)]),
    );
    // Interior controller enabler (report §5.3): without 0F169C46=true the
    // game never creates the per-building interior controller and the model
    // uploads fixed thresholds (1,1,1) — windows stay in one state forever
    // (day rooms visible, night lights never fire). The author's
    // build_candidate ships it via asset_bool_overrides.
    upsert(
        &mut asset,
        scalar(super::interior_lighting::ACTIVE_CONTROLLER, PropType::Bool, Value::Bool(true)),
    );
    // The school donor carries an empty optional footprint. Native
    // candidate assets omit it when there is no footprint to serialize.
    asset.values.retain(|property| {
        !(0x0A14_EDB3..=0x0A14_EDB7).contains(&property.hash)
            || !matches!(&property.kind, Kind::Array(values) if values.is_empty())
    });
    asset.claimed_count = asset.values.len() as u32;

    // Keep the full Unit donor. A simulation template alone is not enough:
    // the elementary Unit carries the education bundles, UnitLocations,
    // utility fields and vehicle/path dependencies on the leaf itself. The
    // previous empty-Unit route silently shadowed all of those fields.
    let mut unit = match donor {
        "elementary-school" => PropertyFile::parse(include_bytes!(
            "../../resources/sc5/elementary-school-unit.bin"
        ))
        .map_err(|e| format!("elementary-school-unit.bin parse: {e}"))?,
        "complete-building" => {
            let mut complete = PropertyFile::parse(include_bytes!(
                "../../resources/sc5/complete-building-unit.bin"
            ))
            .map_err(|e| format!("complete-building-unit.bin parse: {e}"))?;
            patch_donor_instance_refs(&mut complete, 0x4C0E_8889, instance);
            complete
        }
        "generic-park" => {
            PropertyFile::parse(include_bytes!("../../resources/sc5/tested-unit.bin"))
                .map_err(|e| format!("tested-unit.bin parse: {e}"))?
        }
        other => return Err(format!("unsupported unit donor {other:?}")),
    };
    if let Some(cost) = spec.construction_cost {
        upsert(
            &mut unit,
            scalar(HASH_COST, PropType::Float, Value::Float(cost as f32)),
        );
    }
    if let Some(maintenance) = spec.maintenance_cost {
        upsert(
            &mut unit,
            scalar(
                HASH_MAINTENANCE,
                PropType::Float,
                Value::Float(maintenance as f32),
            ),
        );
    }
    // Menu placement and runtime behavior are separate axes. The former is
    // `category_instance` in Menu2; this value is written only to the Unit's
    // simulation category field. Never infer it from the visible menu.
    let category = spec.behavior_category_instance.unwrap_or_else(|| {
        if donor == "elementary-school" {
            EDUCATION_CATEGORY
        } else {
            PARK_BEHAVIOR_CATEGORY
        }
    });
    upsert(
        &mut unit,
        scalar(HASH_UNIT_CATEGORY, PropType::Key, zero_key(category)),
    );
    if let Some(template) = spec.simulation_template_instance {
        upsert(
            &mut unit,
            scalar(
                HASH_PARENT,
                PropType::Key,
                Value::Key(Key {
                    type_id: 0x00B1_B104,
                    group: UNIT_TEMPLATE_GROUP,
                    instance: template,
                }),
            ),
        );
    }
    if let Some(capacity) = spec.student_capacity {
        if capacity < 0 {
            return Err(format!(
                "student capacity must be finite and non-negative, got {capacity}"
            ));
        }
        upsert(
            &mut unit,
            scalar(
                HASH_STUDENT_CAPACITY,
                PropType::Float,
                Value::Float(capacity as f32),
            ),
        );
    }
    upsert(
        &mut unit,
        scalar(
            HASH_UNIT_ASSET,
            PropType::Key,
            key_value(Key {
                // Vanilla cUnit→Asset keys are type-less. Using the Property type here
                // breaks the lookup even when group/instance are otherwise correct.
                type_id: 0,
                group: ASSET_GROUP,
                instance,
            }),
        ),
    );
    upsert(
        &mut unit,
        array(HASH_TITLE_LINK, PropType::Text, vec![text_value(instance)]),
    );
    // Tree-decoration 行为绑定（tree-regression-analysis-20261106.md §2b）：
    // 树 bin 来自共享原版 bundle E7690450（0x07E0AD23=[14984C6B,6A,69,68]、
    // 0x07E0AD24=[10,10,10,10]、填充规则 26D4942C/2D/2E/2F）。教育模板链不
    // 激活它（s14 的树来自 tested-unit 公园字段，s15 剥公园字段时被连坐剥
    // 掉）。Lot 侧 BinDraw 渲染端（0x0C12EF2C=[14984C68,C8B4254A]+10
    // transforms+percent-fill）已随 donor lot 到位——缺的只有这一项引用。
    // 单字段变更、可独立验收（菜单加载时长 + 一次性城市看树）。
    const TREE_BUNDLE: u32 = 0xE769_0450;
    if spec.tree_decoration {
        let bundles_property = unit.values.iter().position(|p| p.hash == 0x0A02_09A5);
        match bundles_property {
            Some(index) => {
                if let Kind::Array(values) = &mut unit.values[index].kind {
                    if !values
                        .iter()
                        .any(|v| matches!(v, Value::Key(k) if k.instance == TREE_BUNDLE))
                    {
                        values.push(Value::Key(Key {
                            type_id: 0,
                            group: 0,
                            instance: TREE_BUNDLE,
                        }));
                    }
                }
            }
            None => {
                upsert(
                    &mut unit,
                    array(
                        0x0A02_09A5,
                        PropType::Key,
                        vec![Value::Key(Key {
                            type_id: 0,
                            group: 0,
                            instance: TREE_BUNDLE,
                        })],
                    ),
                );
            }
        }
    }
    unit.claimed_count = unit.values.len() as u32;

    let authored_behavior = scene.is_some_and(|document| {
        document
            .paths
            .iter()
            .any(|path| path.kind.is_some() || path.entry.is_some())
            || document.units.iter().any(|unit| {
                matches!(
                    unit,
                    SceneUnit::Spawner { .. }
                        | SceneUnit::Prop {
                            resource_id: Some(0x0AB4_DFE1..=0x0AB4_DFE3),
                            ..
                        }
                )
            })
    });
    Ok(ParentFreeIdentity {
        asset,
        unit,
        mask,
        evidence: serde_json::json!({
            "profile": "project-native-display-v1",
            "genericSources": sources,
            "interactionSources": interaction_sources,
            "rotationDegrees": rotation_degrees,
            "props": compile_prop_count(scene),
            "lights": compile_light_count(scene),
            "behavior": {
                "categoryInstance": format!("0x{category:08X}"),
                "menuCategoryInstance": spec
                    .category_instance
                    .map(|value| format!("0x{value:08X}")),
                "unitDonor": donor,
                "studentCapacity": spec.student_capacity,
                "authoredPathOrVehicleOrSpawner": authored_behavior,
                "simulationTemplate": donor == "elementary-school",
                "simulationTemplateInstance": spec
                    .simulation_template_instance
                    .map(|value| format!("0x{value:08X}")),
                // tree-decoration 闭环台账（tree-regression-analysis §1 链路
                // 五环：bundle 引用 + BinDraw 列 + percent-fill + 填充规则
                // ID。缺任何一环树不可见）。
                "treeDecoration": {
                    "enabled": spec.tree_decoration,
                    "treeBundle": "E7690450",
                    "treeBinResource": "14984C68",
                    "treeBinCapacity": 10,
                    "fillRules": ["26D4942C", "26D4942D", "26D4942E", "26D4942F"],
                    "lotBinDrawSet3": "0x0C12EF2C=[14984C68,C8B4254A]",
                    "lotPercentFill": "0x0C12EF60=true",
                },
            },
        }),
    })
}

/// Rebind type-less/property keys in an embedded vanilla donor to the new
/// asset identity. Keeping the original C264A268 references would make the
/// new building's connected-unit/removal graph point back at the base school.
fn patch_donor_instance_refs(file: &mut PropertyFile, old: u32, new: u32) {
    for property in &mut file.values {
        match &mut property.kind {
            Kind::Scalar(Value::Key(key)) => patch_donor_key(key, old, new),
            Kind::Array(values) => {
                for value in values {
                    if let Value::Key(key) = value {
                        patch_donor_key(key, old, new);
                    }
                }
            }
            _ => {}
        }
    }
}

fn patch_donor_key(key: &mut Key, old: u32, new: u32) {
    if key.instance == old && (key.type_id == 0 || key.type_id == 0x00B1_B104) {
        key.instance = new;
    }
}

fn compile_prop_count(scene: Option<&SceneDocument>) -> usize {
    scene
        .map(|scene| {
            scene
                .units
                .iter()
                .filter(|unit| matches!(unit, SceneUnit::Prop { .. }))
                .count()
        })
        .unwrap_or(0)
}

fn compile_light_count(scene: Option<&SceneDocument>) -> usize {
    scene
        .map(|scene| {
            scene
                .units
                .iter()
                .filter(|unit| matches!(unit, SceneUnit::Light { .. }))
                .count()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset_build_m1::scene::{SceneDocument, parse_document as parse_scene};
    use serde_json::json;

    /// Decimal pins against the author's `light_native_profile.json` (the
    /// packager's measured native profile). NIGHT_PERIOD was once hand-
    /// transcribed as 0x1295_6239 — a digit swap of 0x1295_2639 — and every
    /// light in University v9-v11 stayed dark because the light→night-period
    /// binding never resolved. Asserting the decimal values makes any hex
    /// transcription error a loud test failure instead of a dark building.
    #[test]
    fn light_profile_constants_match_author_json() {
        assert_eq!(LIGHT_GROUP, 0x8E43_F125, "light_contract.GROUP");
        assert_eq!(
            NIGHT_PERIOD, 311_764_537,
            "light_native_profile.json nightPeriod == 0x1295_2639"
        );
        assert_eq!(
            CULL_TIER, 1_048_449_613,
            "light_native_profile.json cullTier == 0x3E7E_124D"
        );
        assert_eq!(
            LIGHT_POINT_TYPE, 0x75D4_C8CD,
            "light_contract LightTypes Point"
        );
        assert_eq!(
            LIGHT_SPOT_TYPE, 0x2F0F_F9FD,
            "light_contract LightTypes Spot"
        );
        assert_eq!(
            LIGHT_LINE_TYPE, 0x0820_ABAF,
            "vanilla fire station E917279C light #3 type (Line)"
        );
    }

    fn scene_with_prop() -> SceneDocument {
        let value = json!({
            "units": [{
                "kind": "prop",
                "bin": 0,
                "resourceId": 305419896u64,
                "scale": 2.0,
                "transform": {
                    "flags": 15,
                    "matrix": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 4.0, 5.0, 6.0]
                }
            }]
        });
        parse_scene(&value).expect("scene")
    }

    fn scene_with_light(kind: &str) -> SceneDocument {
        let value = json!({
            "units": [{
                "kind": "light",
                "lightType": kind,
                "color": [1.0, 0.5, 0.25],
                "outerRadius": 12.0,
                "innerRadius": 1.5,
                "diffuse": 3.0,
                "specular": 0.5,
                "length": 0.2,
                "debugName": "Window",
                "transform": {
                    "flags": 15,
                    "matrix": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0]
                }
            }]
        });
        parse_scene(&value).expect("scene")
    }

    /// Light type column carries the authored type hash verbatim: LINE stays
    /// LINE (vanilla fire station E917279C light #3 uses 0x0820ABAF); it must
    /// not be coerced to POINT — that coercion was s1's "5 strips → 2 faint
    /// blobs" regression.
    #[test]
    fn light_fields_pass_authored_type_through() {
        let kind_of = |scene: &SceneDocument| {
            compile_light_fields(Some(scene), 0)
                .expect("light fields")
                .iter()
                .find(|p| p.hash == 0x0CAA_8F11)
                .and_then(|p| match &p.kind {
                    Kind::Array(values) => values.first(),
                    _ => None,
                })
                .cloned()
                .expect("light type column")
        };
        for (name, expected) in [
            ("Point", LIGHT_POINT_TYPE),
            ("Spot", LIGHT_SPOT_TYPE),
            ("Line", LIGHT_LINE_TYPE),
        ] {
            match kind_of(&scene_with_light(name)) {
                Value::Key(key) => assert_eq!(key.instance, expected, "lightType {name}"),
                other => panic!("light type must be a key, got {other:?}"),
            }
        }
    }

    /// Cull tier and volumetric fields flow from the scene doc into the wire
    /// columns instead of the static profile defaults — the metadata panel
    /// edits these since 2026-11-03 (user report: visible in the read-only
    /// 属性 tab, missing from the 元数据 editor; the builder also used to
    /// hardwire cull=CULL_TIER/volumetric=false, so panel edits never
    /// reached the package).
    #[test]
    fn light_fields_carry_cull_and_volumetric() {
        let value = json!({
            "units": [{
                "kind": "light",
                "lightType": "Spot",
                "cullDistance": "Near",
                "isVolumetric": true,
                "volumetricStrength": 2.5,
                "falloffStart": 0.25,
                "transform": {
                    "flags": 15,
                    "matrix": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0]
                }
            }]
        });
        let scene = parse_scene(&value).expect("scene");
        let fields = compile_light_fields(Some(&scene), 0).expect("light fields");
        let first = |hash: u32| -> Value {
            fields
                .iter()
                .find(|p| p.hash == hash)
                .and_then(|p| match &p.kind {
                    Kind::Array(values) => values.first().cloned(),
                    _ => None,
                })
                .expect("column with one row")
        };
        match first(0x0E01_200F) {
            // CULL_NEAR 0x4394_551B (lot_unit.rs), not the Max-tier default.
            Value::Key(key) => assert_eq!(key.instance, 0x4394_551B),
            other => panic!("cull must be a key, got {other:?}"),
        }
        assert_eq!(first(0x0E98_D445), Value::Bool(true));
        assert_eq!(first(0x0EC4_567E), Value::Float(2.5));
        assert_eq!(first(0x0E4D_F244), Value::Float(0.25));
    }

    /// Path columns follow the vanilla fire-station wire: points/tangents/
    /// indices per pathPoint (rotated with the author orientation), one
    /// inclusive (start,end) pair + entry/scope/connect keys per path.
    /// scope/connect 是 SC::tPathScope / SC::tRoadConnect 引擎枚举（PDB 值）；
    /// 2026-11-06 s18 实机诊断修正 roadConnect:true = kRoadConnectFirst。
    #[test]
    fn path_fields_match_vanilla_wire() {
        let value = json!({
            "units": [
                {"id": "pathPoint:0", "kind": "pathPoint", "index": 0,
                 "point": [1.0, 2.0, 0.0], "tangent": [3.0, -4.0, 0.0], "pointIndex": 0},
                {"id": "pathPoint:1", "kind": "pathPoint", "index": 1,
                 "point": [5.0, 6.0, 0.0], "tangent": [7.0, -8.0, 0.0], "pointIndex": 1}
            ],
            "editor": {"workbench": {"paths": [
                {"id": "path:1", "entry": "675b61b1", "scope": "local",
                 "roadConnect": true,
                 "pointIds": ["pathPoint:0", "pathPoint:1"]}
            ]}}
        });
        let scene = parse_scene(&value).expect("scene");
        let fields = compile_path_fields(Some(&scene), 180).expect("path fields");
        let column = |hash: u32| -> Vec<Value> {
            fields
                .iter()
                .find(|p| p.hash == hash)
                .map(|p| match &p.kind {
                    Kind::Array(values) => values.clone(),
                    _ => panic!("column must be an array"),
                })
                .unwrap_or_else(|| panic!("missing column {hash:08X}"))
        };
        // 180° flips x/y about lot origin for points and tangents alike.
        assert_eq!(column(0x0CAA_680D)[0], Value::Vector3([-1.0, -2.0, 0.0]));
        assert_eq!(column(0x0CB0_0ED8)[1], Value::Vector3([-7.0, 8.0, 0.0]));
        assert_eq!(column(0x0CAA_6832), vec![Value::Int32(0), Value::Int32(1)]);
        // One path over two points = single inclusive pair.
        assert_eq!(column(0x0CAA_6841), vec![Value::Int32(0), Value::Int32(1)]);
        assert_eq!(
            column(0x0CC8_FE7A),
            vec![Value::Key(Key {
                type_id: 0x00B1_B104,
                group: 0x40E1_C400,
                instance: 0x675B_61B1,
            })]
        );
        assert_eq!(
            column(0x0D9A_4E54),
            vec![Value::Key(Key {
                type_id: 0,
                group: 0,
                instance: 0xF44F_784A,
            })]
        );
        assert_eq!(
            column(0x0D9A_A2BB),
            vec![Value::Key(Key {
                type_id: 0,
                group: 0,
                // roadConnect:true = kRoadConnectFirst（s18 实机诊断修正，
                // 旧编码误用 kRoadConnectNone=0xC186DA37）。
                instance: 0xF0F6_1CED,
            })]
        );
    }

    /// Spawner columns = pure ids+transforms parallel arrays (vanilla fire
    /// station 16 / water pump 24): flags-14 rotated transforms, residual
    /// TGI keys verbatim, and NO count/variation columns (unit-side only).
    #[test]
    fn spawner_fields_match_vanilla_wire() {
        let value = json!({
            "units": [
                {"id": "spawner:0", "kind": "spawner", "index": 0,
                 "spawnerId": {"typeId": 0, "group": 0, "instance": 2450748962u64},
                 "transform": {"flags": 15,
                               "matrix": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0]}},
                {"id": "spawner:1", "kind": "spawner", "index": 1,
                 "spawnerId": {"typeId": 0, "group": 0, "instance": 379778996u64},
                 "transform": {"flags": 15,
                               "matrix": [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 5.0, 6.0, 7.0]}}
            ]
        });
        let scene = parse_scene(&value).expect("scene");
        let fields = super::super::spawner::compile_spawner_fields(Some(&scene), 180).expect("spawner fields");
        let column = |hash: u32| -> Vec<Value> {
            fields
                .iter()
                .find(|p| p.hash == hash)
                .map(|p| match &p.kind {
                    Kind::Array(values) => values.clone(),
                    _ => panic!("column must be an array"),
                })
                .unwrap_or_else(|| panic!("missing column {hash:08X}"))
        };
        let ids = column(0x0E1B_AC61);
        assert_eq!(ids.len(), 2);
        assert_eq!(
            ids[0],
            Value::Key(Key {
                type_id: 0,
                group: 0,
                instance: 379778996
            })
        );
        assert_eq!(
            ids[1],
            Value::Key(Key {
                type_id: 0,
                group: 0,
                instance: 2450748962
            })
        );
        match column(0x0E1B_AC62)[0].clone() {
            Value::Transform(t) => {
                assert_eq!(t.flags, 14, "vanilla spawner transforms carry flags 14");
                assert_eq!(
                    t.matrix[9..],
                    [-5.0, -6.0, 7.0],
                    "180° flips the translation (BTreeMap order: 379778996 first)"
                );
            }
            other => panic!("spawner transform: {other:?}"),
        }
        // Vanilla asset dicts never carry the variation trio — the builder
        // must not invent them.
        assert!(
            fields
                .iter()
                .all(|p| { !matches!(p.hash, 0x0E71_5928 | 0x0E71_5929 | 0x0F0E_2BF1) })
        );
    }

    /// Author wire: record header `>IHHII` with flags 0x809C, and the
    /// resource key value carries the instance in wire order (instance,type,group).
    #[test]
    fn prop_fields_match_author_wire() {
        let scene = scene_with_prop();
        let fields = compile_prop_fields(Some(&scene), 180).expect("prop fields");
        let encoded = PropertyFile {
            values: fields,
            claimed_count: 0,
        }
        .encode_canonical()
        .expect("encode");
        // First record: 0x0C12EF20, type 32, flags 0x809C, count 1, size 12.
        let header = struct_pack_header(&encoded, 0x0C12_EF20);
        assert_eq!(header, (0x0C12_EF20, 32, 0x809C, 1, 12));
        let payload = record_payload(&encoded, 0x0C12_EF20);
        // pack('>III', rid, 0, 0): instance first.
        assert_eq!(&payload[0..4], &305419896u32.to_be_bytes());
        assert_eq!(&payload[4..12], &[0; 8]);
        // Transforms record: type 56 (Transform), count 1, size 56.
        let transform_header = struct_pack_header(&encoded, 0x0C12_EF30);
        assert_eq!(transform_header, (0x0C12_EF30, 56, 0x809C, 1, 56));
    }

    #[test]
    fn prop_slots_map_instances_to_distinct_prototypes() {
        let units = [10, 10, 20]
            .into_iter()
            .map(|resource_id| {
                json!({
                    "kind": "prop", "bin": 1, "resourceId": resource_id,
                    "transform": {"flags": 15, "matrix": IDENTITY_12}
                })
            })
            .collect::<Vec<_>>();
        let scene = parse_scene(&json!({ "units": units })).expect("three prop instances");
        let fields = compile_prop_fields(Some(&scene), 0).expect("prop fields");
        let column = |hash| {
            fields
                .iter()
                .find(|property| property.hash == hash)
                .and_then(Property::array)
                .unwrap_or_else(|| panic!("missing {hash:08X}"))
        };
        let ids = column(PROP_RESOURCE_KEY + 1);
        assert_eq!(ids.len(), 2);
        assert!(matches!(ids[0], Value::Key(Key { instance: 10, .. })));
        assert!(matches!(ids[1], Value::Key(Key { instance: 20, .. })));
        assert_eq!(column(PROP_TRANSFORMS + 1).len(), 3);
        assert_eq!(
            column(PROP_INDICES + 1),
            &[Value::Int32(0), Value::Int32(0), Value::Int32(1)]
        );
    }

    #[test]
    fn parking_slots_are_independent_of_vehicle_resource() {
        let units = (0..15)
            .map(|index| {
                json!({
                    "kind": "prop", "bin": 0,
                    "resourceId": if index < 7 { 0x0AB4_DFE1 } else { 0x0AB4_DFE2 },
                    "transform": {"flags": 15, "matrix": IDENTITY_12}
                })
            })
            .collect::<Vec<_>>();
        let scene = parse_scene(&json!({ "units": units })).unwrap();
        let mut lot = PropertyFile {
            values: compile_prop_fields(Some(&scene), 0).unwrap(),
            claimed_count: 0,
        };
        verify_parking_slots(&lot.encode_canonical().unwrap(), Some(&scene)).unwrap();

        upsert(
            &mut lot,
            array(
                PROP_INDICES,
                PropType::Int32,
                (0..15)
                    .map(|index| Value::Int32(i32::from(index >= 7)))
                    .collect(),
            ),
        );
        assert!(
            verify_parking_slots(&lot.encode_canonical().unwrap(), Some(&scene))
                .unwrap_err()
                .contains("Parking slot readback mismatch")
        );
    }

    /// Light columns land at the author's hashes with the fixed profile
    /// fields alongside; the point/spot split follows the type hash.
    #[test]
    fn light_fields_match_author_wire() {
        let scene = scene_with_light("Point");
        let fields = compile_light_fields(Some(&scene), 0).expect("light fields");
        let by_hash: std::collections::HashMap<u32, &Property> =
            fields.iter().map(|p| (p.hash, p)).collect();
        assert!(by_hash.contains_key(&0x0CAA_8F10));
        assert!(by_hash.contains_key(&0x0CE7_1B10));
        let kind = by_hash
            .get(&0x0CAA_8F11)
            .and_then(|p| match &p.kind {
                Kind::Array(values) => values.first(),
                _ => None,
            })
            .cloned()
            .expect("light type column");
        match kind {
            Value::Key(key) => assert_eq!(key.instance, LIGHT_POINT_TYPE),
            _ => panic!("light type must be a key"),
        }
        let spot = compile_light_fields(Some(&scene_with_light("Spot")), 0).expect("spot fields");
        let spot_kind = spot
            .iter()
            .find(|p| p.hash == 0x0CAA_8F11)
            .and_then(|p| match &p.kind {
                Kind::Array(values) => values.first(),
                _ => None,
            })
            .cloned()
            .expect("spot type column");
        match spot_kind {
            Value::Key(key) => assert_eq!(key.instance, LIGHT_SPOT_TYPE),
            _ => panic!("spot type must be a key"),
        }
    }

    /// rotate_matrix 180° negates x/y basis rows and translation.
    #[test]
    fn rotate_matrix_quantized_rotation() {
        let matrix = rotate_matrix(&IDENTITY_12, 180).expect("rotate");
        assert_eq!(matrix[0], -1.0);
        assert_eq!(matrix[4], -1.0);
        assert_eq!(matrix[8], 1.0);
        // Translation row flips too (author applies the same row transform).
        let translated = rotate_matrix(
            &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 4.0, 5.0, 6.0],
            270,
        )
        .expect("rotate");
        assert!((translated[9] - 5.0).abs() < 1e-6);
        assert!((translated[10] + 4.0).abs() < 1e-6);
    }

    /// `encode_lot_numeric` rejects unknown hashes (fail closed, like the
    /// author's `require(hash_id in LOT_TYPES)`).
    #[test]
    fn encode_lot_numeric_rejects_unknown_field() {
        let property = scalar(0x1234_5678, PropType::Float, Value::Float(1.0));
        assert!(encode_lot_numeric(&property).is_err());
        let ok = scalar(0x0D7A_F046, PropType::Float, Value::Float(0.006));
        assert!(encode_lot_numeric(&ok).is_ok());
    }

    #[test]
    fn complete_building_asset_donor_has_no_school_only_empty_arrays() {
        let file = PropertyFile::parse(include_bytes!(
            "../../resources/sc5/complete-building-asset.bin"
        ))
        .expect("complete Building40 Asset donor");
        assert_eq!(file.values.len(), 125);
        assert!(file.get(0x0A14_EDB3).is_none());
        assert!(file.get(0x0A14_EDB4).is_none());
        assert!(file.values.iter().all(|property| !matches!(
            &property.kind,
            Kind::Array(values) if values.is_empty()
        )));
        assert_eq!(
            file.get(0x0F16_9C46).and_then(Property::scalar),
            Some(&Value::Bool(true))
        );
        file.validate_declared_strides()
            .expect("reference Asset must satisfy the final layout gate");
    }

    /// PropertyFile byte layout helper mirroring the author parser:
    /// array record = hash(u32) + type(u16) + flags(u16) + count(u32) + item(u32).
    fn struct_pack_header(encoded: &[u8], hash: u32) -> (u32, u16, u16, u32, u32) {
        let (offset, _) = record_span(encoded, hash);
        let read = |at: usize| u32::from_be_bytes(encoded[at..at + 4].try_into().unwrap());
        let read16 = |at: usize| u16::from_be_bytes(encoded[at..at + 2].try_into().unwrap());
        (
            read(offset),
            read16(offset + 4),
            read16(offset + 6),
            read(offset + 8),
            read(offset + 12),
        )
    }

    fn record_payload(encoded: &[u8], hash: u32) -> &[u8] {
        let (offset, size) = record_span(encoded, hash);
        &encoded[offset + 16..offset + size]
    }

    fn record_span(encoded: &[u8], hash: u32) -> (usize, usize) {
        // Scan records: count then (hash u32, type u16, flags u16) + payload.
        let count = u32::from_be_bytes(encoded[0..4].try_into().unwrap()) as usize;
        let mut pos = 4usize;
        for _ in 0..count {
            let start = pos;
            let record_hash = u32::from_be_bytes(encoded[pos..pos + 4].try_into().unwrap());
            let prop_type = u16::from_be_bytes(encoded[pos + 4..pos + 6].try_into().unwrap());
            let flags = u16::from_be_bytes(encoded[pos + 6..pos + 8].try_into().unwrap());
            pos += 8;
            if flags & 0x30 == 0 {
                pos += scalar_size(prop_type);
            } else {
                let items = u32::from_be_bytes(encoded[pos..pos + 4].try_into().unwrap()) as usize;
                let item =
                    u32::from_be_bytes(encoded[pos + 4..pos + 8].try_into().unwrap()) as usize;
                pos += 8 + items * item;
            }
            if record_hash == hash {
                return (start, pos - start);
            }
        }
        panic!("record 0x{hash:08X} not found");
    }

    fn scalar_size(prop_type: u16) -> usize {
        match prop_type {
            1 => 1,
            9 | 10 | 13 => 4,
            32 => 12,
            34 => 8,
            48 => 8,
            49 | 50 => 12,
            51 | 52 => 16,
            57 => 24,
            other => panic!("variable/unknown type {other} in test helper"),
        }
    }
}
