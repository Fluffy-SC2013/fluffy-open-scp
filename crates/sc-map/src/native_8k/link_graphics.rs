//! The city-side Great Works connector inherits the engine's white debug box.
//! GB::cEcoUnit::Read/FillFromProps and GB::FindUnitNonSimProps use a nonzero
//! graphics group with the *same* instance. This leaves the simulation entry,
//! its original rules, UID, reference bin and connected units untouched.
use super::read;
use crate::great_works::LOCAL_LINK;
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_properties::{
    Key, PropertyFile, Value,
    region_state::{RegionState, observe_unit_ranges},
};

const BAD: &str = "mapEditor.invalidExpandedOutput";
const STOCK: u32 = 0x40e1_c000;
const PARENT: u32 = 0x00b2_cccb;
const MODEL: u32 = 0x00f9_efbb;
const UI: u32 = 0x0d79_70ed;
const PROP: u32 = 0x00b1_b104;

fn graphics(environment: u32) -> ResourceId {
    ResourceId {
        type_id: PROP,
        instance: LOCAL_LINK,
        group: sc_properties::region_3d::fnv1_lower(&format!(
            "openscp_city_{environment:08x}_links"
        )),
    }
}

fn key(props: &PropertyFile, hash: u32) -> Result<Key, String> {
    match props.get(hash).and_then(|p| p.scalar()) {
        Some(Value::Key(k)) => Ok(*k),
        _ => Err(BAD.into()),
    }
}

fn parse(data: &[u8]) -> Result<PropertyFile, String> {
    PropertyFile::parse(data).map_err(|_| BAD.into())
}

/// Only this one resource from Graphics is used. Include it in the saved
/// project's build inputs without hashing the entire texture package.
pub fn link_graphics_source(game: &std::path::Path) -> Result<Vec<u8>, String> {
    let file = Package::open(game.with_file_name("SimCity_Graphics.package"))
        .map_err(|_| BAD.to_string())?;
    read(
        &file,
        ResourceId {
            type_id: PROP,
            group: STOCK,
            instance: LOCAL_LINK,
        },
    )
}

// Flatten only the link and its immediate parent. Keep the model-free root,
// child overrides (including the attachment UI) and every non-model field.
fn art(game: &Package, id: ResourceId) -> Result<OverlayEntry, String> {
    let props = |group, instance| ResourceId {
        type_id: PROP,
        group,
        instance,
    };
    let child = parse(&link_graphics_source(game.path())?)?;
    let parent = key(&child, PARENT)?;
    if parent.group != STOCK || parent.instance != 0x41b1_1966 || parent.type_id != PROP {
        return Err(BAD.into());
    }
    let mut flat = parse(&read(game, props(parent.group, parent.instance))?)?;
    let root = key(&flat, PARENT)?;
    let base = parse(&read(game, props(root.group, root.instance))?)?;
    let model = key(&flat, MODEL)?;
    if model
        != (Key {
            type_id: 0,
            group: 0xd943_52ed,
            instance: 0x2099_b900,
        })
        || base.get(PARENT).is_some()
        || (MODEL..=MODEL + 3).any(|h| base.get(h).is_some())
    {
        return Err(BAD.into());
    }
    flat.values
        .retain(|p| p.hash == PARENT || (p.hash != MODEL && child.get(p.hash).is_none()));
    flat.values
        .extend(child.values.into_iter().filter(|p| p.hash != PARENT));
    let data = flat.encode_canonical().map_err(|_| BAD.to_string())?;
    validate_art(&data)?;
    Ok(OverlayEntry::new(id, data))
}

fn validate_art(data: &[u8]) -> Result<(), String> {
    let file = parse(data)?;
    let root = key(&file, PARENT)?;
    if root
        != (Key {
            type_id: PROP,
            group: STOCK,
            instance: 0x593b_61d2,
        })
        || (MODEL..=MODEL + 3).any(|h| file.get(h).is_some())
        || key(&file, UI)?.instance != 0xcf68_9ef5
        || file.get(0x00f9_efba).is_none()
    {
        return Err(BAD.into());
    }
    Ok(())
}

pub(super) struct Binding {
    offsets: Vec<usize>,
    pub art: OverlayEntry,
}

impl Binding {
    pub fn prepare(raw: &[u8], game: &Package, source: &Package) -> Result<Self, String> {
        let mut offsets = vec![];
        let (state, _) = observe_unit_ranges(raw, |id, range| {
            if id == LOCAL_LINK {
                offsets.push(range.start + 12);
            }
        })?;
        let id = graphics(state.environment);
        if offsets.is_empty() || matches!(id.group, 0 | STOCK) || source.entry(id).is_some() {
            return Err(BAD.into());
        }
        Ok(Self {
            offsets,
            art: art(game, id)?,
        })
    }

    fn replace(&self, raw: &mut [u8], from: u32, to: u32) -> Result<(), String> {
        for &at in &self.offsets {
            let group = raw.get_mut(at..at + 4).ok_or(BAD)?;
            if group != from.to_be_bytes() {
                return Err(BAD.into());
            }
            group.copy_from_slice(&to.to_be_bytes());
        }
        Ok(())
    }

    pub fn bind(&self, raw: &mut [u8]) -> Result<(), String> {
        self.replace(raw, 0, self.art.id.group)
    }

    pub fn restore_checked(&self, raw: &mut [u8]) -> Result<(), String> {
        self.replace(raw, self.art.id.group, 0)
    }
}

pub(super) fn verify(rows: &[OverlayEntry], state: &RegionState) -> Result<(), String> {
    let id = graphics(state.environment);
    let mut links = state.units.iter().filter(|u| u.id == LOCAL_LINK).peekable();
    if links.peek().is_none() {
        return Ok(());
    }
    if links.any(|u| u.graphics_group != id.group || u.graphics_state != 0) {
        return Err(BAD.into());
    }
    let mut art = rows.iter().filter(|row| row.id == id);
    validate_art(&art.next().ok_or(BAD)?.data)?;
    if art.next().is_some() {
        return Err(BAD.into());
    }
    Ok(())
}

#[test]
#[ignore = "requires offline OPENSCP_GAME_DATA"]
fn great_works_links_use_private_graphics_without_changing_simulation() {
    use sc_properties::region_state::{StateUnit, read_state, write_state};
    let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_GAME_DATA").unwrap());
    let game = Package::open(root.join("SimCity_Game.package")).unwrap();
    let original = write_state(&RegionState {
        version: 20,
        environment: 0xb9fe_a06a,
        maps: vec![],
        curves: vec![],
        units: [LOCAL_LINK, 0x3232_4e80, LOCAL_LINK]
            .into_iter()
            .map(|id| StateUnit {
                id,
                graphics_group: 0,
                graphics_state: 0,
                position: [3118., -1765., -626.],
                scale: 1.,
                rotation: [1., 0., 0., 0., 1., 0., 0., 0., 1.],
            })
            .collect(),
    })
    .unwrap();
    let binding = Binding::prepare(&original, &game, &game).unwrap();
    let mut raw = original.clone();
    binding.bind(&mut raw).unwrap();
    let bound = read_state(&raw).unwrap();
    assert_eq!(bound.units[1].graphics_group, 0);
    let art = std::slice::from_ref(&binding.art);
    verify(art, &bound).unwrap();
    assert!(verify(&[], &bound).is_err());
    assert!(verify(art, &read_state(&original).unwrap()).is_err());
    let mut wrong = parse(&binding.art.data).unwrap();
    let donor = parse(
        &read(
            &game,
            ResourceId {
                type_id: PROP,
                group: STOCK,
                instance: 0x41b1_1966,
            },
        )
        .unwrap(),
    )
    .unwrap();
    wrong.values.push(donor.get(MODEL).unwrap().clone());
    assert!(validate_art(&wrong.encode_canonical().unwrap()).is_err());
    binding.restore_checked(&mut raw).unwrap();
    assert_eq!(raw, original);
}
