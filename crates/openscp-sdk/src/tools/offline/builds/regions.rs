//! Maps own their terrain, templates, localized labels and bootstraps. Only
//! the separate registry package owns the two global script TGIs.
use super::*;
use crate::{
    ResourceId,
    map::native,
    package::OverlayEntry,
    properties::region_3d::{fnv1_lower, parse_region_templates},
};
use sc_map::{
    authored_environment, authored_forest_bounds, identity,
    multi_city::{self, RegionSpec},
};
use std::collections::{BTreeMap, HashSet};
mod draft;

const MAX_REGIONS: usize = 32;
const UI_TYPE: u32 = 0x6777_1f5c;
const UI_GROUP: u32 = 0x4046_4200;

pub(super) fn register(t: &mut ToolRegistry, session: &Arc<Session>) -> Registry {
    if session.config.regions.len() > MAX_REGIONS {
        return Err(ToolError::LimitExceeded);
    }
    builder(
        t,
        session,
        tool_spec(
            "openscp.map.build-region",
            ToolEffect::Build,
            "生成独立地图数据包，另需共享注册包。边长 4096/8192（默认）/16384 米。坐标从中心向东、北为正。地形基准相对海面，笔刷按顺序叠加，资源圆斑按顺序覆盖（0 擦除）。城市中心间避免 2048 米方块相交。新图省略 mapKey，重建复用返回值。",
            "Build a region data package. Also build a shared registry. Side 4096/8192 (default)/16384 m. Metres east/north from center. Base above sea, additive terrain brushes, ordered resource disks (0 erases). Cities are non-overlapping 2048 m squares. Omit mapKey for a new map, reuse returned key to rebuild.",
            draft::schema(),
            fields([
                ("mapKey", string(96)),
                ("template", string(64)),
                ("numericId", string(16)),
                ("regionGroup", word()),
                ("sideMeters", word()),
                ("cityCount", size()),
                ("packageEntries", size()),
            ]),
        ),
        build,
    )?;
    if !session.config.regions.is_empty() {
        builder(
            t,
            session,
            tool_spec(
                "openscp.map.build-registry",
                ToolEffect::Build,
                "为宿主绑定的全部独立地图包生成唯一共享注册包。拒绝重复身份或资源冲突。",
                "Build the single shared registry for all host-bound region packages. Reject repeated identities and conflicting resources.",
                object([]),
                fields([
                    ("templates", array(string(64), 1, MAX_REGIONS)),
                    ("packageEntries", size()),
                ]),
            ),
            registry,
        )?;
    }
    Ok(())
}

fn key(a: &Value) -> Result<String, ToolError> {
    if let Some(k) = a["mapKey"].as_str() {
        if k.is_empty()
            || !k
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        {
            return Err(fail("map.invalid_key"));
        }
        return Ok(k.into());
    }
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| fail("map.identity_unavailable"))?;
    let nonce = u128::from_be_bytes(bytes);
    Ok(format!("{nonce:032x}"))
}

// Same OpenSCPMap + 16 hex digits and nonzero 31-bit region number as map projects.
fn names(token: u64) -> (String, String) {
    let mut n = (((token >> 32) as u32) & 0x7fff_ffff) | 0x1000_0000;
    if n == 1840525230 {
        n += 1;
    }
    (format!("OpenSCPMap{token:016x}"), n.to_string())
}

#[derive(Clone, Copy)]
pub(super) struct Check {
    token: u64,
    card: [u8; 32],
}

fn build(session: &Session, ctx: &ToolContext<'_>, a: &Value) -> Built {
    let src = session
        .config
        .coastal
        .as_ref()
        .ok_or(ToolError::Unauthorized)?;
    let map_key = key(a)?;
    let token = u64::from_be_bytes(Sha256::digest(map_key.as_bytes())[..8].try_into().unwrap());
    let (template, number) = names(token);
    let group = fnv1_lower(&number);
    let draft = draft::Draft::parse(a, ctx)?;
    ctx.checkpoint()?;
    let spec = RegionSpec {
        side_meters: draft.side,
        sea_level: draft::SEA,
        raw_per_meter: 32.,
        air: true,
        heights: &draft.terrain.heights,
        resources: &draft.layers,
        routes: &draft.routes,
        region_labels: draft.labels,
        cities: &draft.cities,
    };
    let err = |e| session.native_error("map.region_build_failed", e);
    let mut built =
        multi_city::build_with_artwork(&src.sources(), &spec, draft.biome, &BTreeMap::new())
            .map_err(err)?;
    ctx.checkpoint()?;
    built.map = authored_environment::apply_biome(&built.map, draft.biome).map_err(err)?;
    built.map = authored_forest_bounds::apply(&built.map).map_err(err)?;
    ctx.checkpoint()?;
    let built = identity::isolate(built, &template, &number, &src.app, &src.game).map_err(err)?;
    let script = std::str::from_utf8(&built.ui[0].data).map_err(|_| fail("map.invalid_card"))?;
    let card = identity::template_card(script, &template).map_err(err)?;
    let check = Check {
        token,
        card: Sha256::digest(card.as_bytes()).into(),
    };
    let pkg = MemoryPackage::parse(&built.map).map_err(|_| fail("map.invalid_package"))?;
    let count = pkg.entries().len();
    let mut seen = Namespace::default();
    check_ids(src, &mut seen, pkg.entries().iter().map(|entry| entry.id))?;
    for peer in &session.config.regions {
        check_ids(src, &mut seen, peer.entries().iter().map(|entry| entry.id))?;
    }
    Ok((
        Kind::Region(check),
        built.map,
        json!({"mapKey":map_key,"template":template,"numericId":number,
        "regionGroup":group,"sideMeters":draft.side,"cityCount":draft.cities.len(),"packageEntries":count}),
    ))
}

// Check *after* relocation, including language tables, artwork, bindings and all levels of both tile pyramids.
#[derive(Default)]
struct Namespace {
    ids: HashSet<ResourceId>,
    // Native metadata exposes only the low 31 bits of the catalog group.
    catalogs: HashSet<u32>,
}
fn check_ids(
    src: &CoastalSources,
    seen: &mut Namespace,
    ids: impl Iterator<Item = ResourceId>,
) -> Registry {
    let stock = [&src.terrain, &src.ep1, &src.locale, &src.app, &src.game];
    for id in ids {
        let is_catalog = id.type_id == 0x0a98_eaf0 && id.instance == 0x4529_f96f;
        if id.type_id == UI_TYPE
            || !seen.ids.insert(id)
            || stock.iter().any(|p| p.entry(id).is_some())
            || (is_catalog && !seen.catalogs.insert(id.group & 0x7fff_ffff))
        {
            return Err(fail("map.resource_conflict"));
        }
    }
    Ok(())
}

fn read_card(pkg: &Package) -> Result<(String, String), String> {
    const BAD: &str = "map.invalid_region";
    let templates = parse_region_templates(pkg);
    let [t] = templates.as_slice() else {
        return Err(BAD.into());
    };
    let hex = t.name.strip_prefix("OpenSCPMap").ok_or(BAD)?;
    let (template, number) = names(u64::from_str_radix(hex, 16).map_err(|_| BAD)?);
    let group = fnv1_lower(&number);
    if t.name != template
        || t.region != Some(group)
        || !pkg
            .entries()
            .iter()
            .any(|e| e.id.type_id == 0x0a98_eaf0 && e.id.instance == fnv1_lower(&template))
    {
        return Err(BAD.into());
    }
    identity::verify(pkg, &template, &number)?;
    let plots = native::city_plots(pkg, &number, None).ok_or(BAD)?;
    if plots.len() != t.cities.len()
        || plots
            .iter()
            .zip(&t.cities)
            .any(|(p, (uid, x, y, _))| p.uid != *uid || p.x as f64 != *x || p.y as f64 != *y)
    {
        return Err(BAD.into());
    }
    let sea = native::sea_level(pkg, group).ok_or(BAD)?;
    let card = multi_city::registry::road_card(pkg, &template, group, sea)?;
    Ok((template, card))
}

pub(super) fn verify(pkg: &Package, expected: Check) -> Result<(), String> {
    let (template, card) = read_card(pkg)?;
    if template != names(expected.token).0 || Sha256::digest(card.as_bytes())[..] != expected.card {
        return Err("map.card_mismatch".into());
    }
    Ok(())
}

fn registry(session: &Session, ctx: &ToolContext<'_>, _: &Value) -> Built {
    let src = session
        .config
        .coastal
        .as_ref()
        .ok_or(ToolError::Unauthorized)?;
    let mut cards = BTreeMap::new();
    let mut seen = Namespace::default();
    for pkg in &session.config.regions {
        ctx.checkpoint()?;
        check_ids(src, &mut seen, pkg.entries().iter().map(|entry| entry.id))?;
        let (name, body) =
            read_card(pkg).map_err(|e| session.native_error("map.invalid_region", e))?;
        if cards.insert(name, body).is_some() {
            return Err(fail("map.resource_conflict"));
        }
    }
    let mut rows = vec![];
    for (pkg, instance) in [(&src.app, 0x6964_47ea), (&src.game, 0x7ccc_548c)] {
        ctx.checkpoint()?;
        let id = ResourceId {
            type_id: UI_TYPE,
            group: UI_GROUP,
            instance,
        };
        let bytes = pkg
            .read(pkg.entry(id).ok_or_else(|| fail("map.registry_missing"))?)
            .map_err(|_| fail("map.registry_missing"))?;
        let err = |e| session.native_error("map.registry_build", e);
        let mut text = String::from_utf8(bytes).map_err(|_| fail("map.registry_encoding"))?;
        for (name, body) in &cards {
            ctx.checkpoint()?;
            text = identity::merge_template_card(&text, name, body).map_err(err)?;
            if instance == 0x7ccc_548c {
                text = identity::template_trade_scope(&text, name).map_err(err)?;
                text = crate::distribution::install::map_ui::region_totals(&text, name)
                    .map_err(err)?;
            }
        }
        rows.push(OverlayEntry::new(id, text.into_bytes()));
    }
    let bytes = write_uncompressed_overlay(&rows).map_err(|_| fail("map.registry_build"))?;
    let package = MemoryPackage::parse(&bytes).map_err(|_| fail("map.registry_readback"))?;
    for row in rows {
        let script = package
            .entry(row.id)
            .and_then(|e| package.read_raw(e).ok())
            .and_then(|b| std::str::from_utf8(b).ok())
            .ok_or_else(|| fail("map.registry_readback"))?;
        for (name, card) in &cards {
            if identity::template_card(script, name).as_ref() != Ok(card) {
                return Err(fail("map.registry_readback"));
            }
        }
    }
    Ok((
        Kind::Registry,
        bytes,
        json!({"templates":cards.keys().collect::<Vec<_>>(),"packageEntries":2}),
    ))
}
