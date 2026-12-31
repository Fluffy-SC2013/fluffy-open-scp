//! Editor-side authoring. World XY is horizontal, Z is height in metres.
//! Raster row zero is south. This crate never accesses saves or a game install.
mod deposit_bins;
pub mod artwork;
pub mod authored_environment;
pub mod authored_artwork;
pub mod artwork_routes;
pub mod isometric;
pub mod runtime_targets;
pub mod native_scripts;
pub mod native_8k;
pub mod half_coast;
pub mod multi_city;
mod swarm_bounds;
pub mod terrain;
pub mod native_height;
pub mod procedural;
pub mod transport;
pub mod interchange;
pub mod great_works;

use sc_properties::region_state::{
    StateMap,
    edit::{CellEdit, patch_maps},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapDocument {
    pub version: u32,
    pub terrain: terrain::Terrain,
    pub ecology: Vec<EcologyLayer>,
    pub routes: Vec<transport::Route>,
    pub text: LocalizedText,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalizedText {
    pub zh_cn: String,
    pub en_us: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EcologyKind {
    Forest,
    Desert,
    Coal,
    Ore,
    Oil,
    Water,
}

impl EcologyKind {
    /// Desert is an authored surface mask, not a guessed native EcoMap ID.
    pub fn native_id(self) -> Option<u32> {
        match self {
            Self::Forest => Some(0x1d52be3e),
            Self::Desert => None,
            Self::Coal => Some(0xd779c976),
            Self::Ore => Some(0xd74af22b),
            Self::Oil => Some(0x76d10ff2),
            Self::Water => Some(0x0f92dc56),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EcologyLayer {
    pub kind: EcologyKind,
    pub side: usize,
    /// Native density/deposit values, 0..=65534; zero erases a cell.
    pub values: Vec<i32>,
}

impl EcologyLayer {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=2048).contains(&self.side)
            || self.values.len() != self.side * self.side
            || self.values.iter().any(|v| !(0..=65534).contains(v))
        {
            return Err("map.ecology.invalidGrid".into());
        }
        Ok(())
    }
    pub fn paint(
        &mut self,
        bounds: [f64; 4],
        center: [f64; 2],
        radius: f64,
        value: i32,
    ) -> Result<(), String> {
        self.validate()?;
        if !(0..=65534).contains(&value) {
            return Err("map.ecology.invalidValue".into());
        }
        let edits = sc_properties::region_state::edit::round_stamp(
            self.side, bounds, center, radius, value,
        )?;
        for edit in edits {
            self.values[edit.y * self.side + edit.x] = edit.value;
        }
        Ok(())
    }
}

impl MapDocument {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("map.document.unsupportedVersion".into());
        }
        self.terrain.validate()?;
        if self.text.zh_cn.trim().is_empty() || self.text.en_us.trim().is_empty() {
            return Err("map.document.missingTranslation".into());
        }
        let mut kinds = BTreeSet::new();
        for layer in &self.ecology {
            layer.validate()?;
            if !kinds.insert(layer.kind) {
                return Err("map.ecology.duplicateLayer".into());
            }
        }
        transport::encode_paths(&self.routes)?;
        Ok(())
    }
    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|e| e.to_string())
    }
    pub fn from_json(json: &str) -> Result<Self, String> {
        let document: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        document.validate()?;
        Ok(document)
    }
    /// Patch only existing native layers; retain units, paths, zones and history.
    /// Desert needs the terrain-material writer and is deliberately rejected here.
    pub fn patch_ecology(&self, source: &[u8], environment: u32) -> Result<Vec<u8>, String> {
        self.validate()?;
        let state = sc_properties::region_state::read_state(source)?;
        let mut changes = BTreeMap::new();
        for layer in &self.ecology {
            let id = layer
                .kind
                .native_id()
                .ok_or("map.ecology.desertRequiresSurfaceWriter")?;
            if !state
                .maps
                .iter()
                .any(|m| m.id == id && m.size == layer.side)
            {
                return Err("map.ecology.nativeGridMismatch".into());
            }
            changes.insert(
                id,
                layer
                    .values
                    .iter()
                    .enumerate()
                    .map(|(i, &value)| CellEdit {
                        x: i % layer.side,
                        y: i / layer.side,
                        value,
                    })
                    .collect(),
            );
        }
        patch_maps(source, environment, &changes)
    }
    pub fn native_layers(&self) -> Result<Vec<StateMap>, String> {
        self.validate()?;
        self.ecology
            .iter()
            .map(|layer| {
                Ok(StateMap {
                    id: layer
                        .kind
                        .native_id()
                        .ok_or("map.ecology.desertRequiresSurfaceWriter")?,
                    size: layer.side,
                    values: layer.values.clone(),
                })
            })
            .collect()
    }
}
pub mod shore_junction;
pub mod plains;

pub mod plateaus;

pub mod coastal_direction;
pub mod ocean_depth;

pub mod authored_forest_bounds;

pub mod coastal_land;
pub mod gray_coast;

pub mod coastal_balance;
pub mod identity;
pub mod runtime_contract;
