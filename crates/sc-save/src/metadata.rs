//! Bounded `misc/MetaData` summaries. Values are reported from this companion
//! document, not inferred from EGB maps. It may lag or lead a snapshot's ticks.
use crate::Error;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize)]
pub struct RegionSummary {
    pub region_id: Option<u64>,
    pub region_box_id: Option<u64>,
    pub name: Option<String>,
    pub template_name: Option<String>,
    pub updated_unix_ms: Option<u64>,
    /// Game's Continue-tab card: maximum boxes[].updated (not root.updated).
    pub last_played_unix_ms: Option<u64>,
    pub cities: Vec<CitySummary>,
    /// Complete JSON retained for unknown fields and provenance.
    pub original: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct CitySummary {
    pub box_id: u64,
    pub slot_uid: u64,
    pub name: Option<String>,
    pub template_name: Option<String>,
    pub claimed: Option<bool>,
    pub abandoned: Option<bool>,
    pub creator_id: Option<u64>,
    pub ticks: Option<u64>,
    /// True means recorded simulation ticks > 0, not proof of current ownership.
    pub has_simulated: Option<bool>,
    pub created_unix_ms: Option<u64>,
    /// Persisted metadata update time, not a measured session-end time.
    pub updated_unix_ms: Option<u64>,
    /// Game UI uses updated when ticks > 0; ticks == 0 displays JustClaimed.
    pub last_played_unix_ms: Option<u64>,
    /// Population shown by the retail city card (exponential presentation curve).
    pub population: Option<i64>,
    /// Actual total_Residential amount; not the displayed population.
    pub residential_agents: Option<i64>,
    /// Retail city-card balance; zero ticks displays the initial 50,000.
    pub displayed_simoleons: Option<i64>,
    /// All companion metadata resources, including unknown resource fields.
    pub resources: BTreeMap<String, Value>,
    pub simoleons: Option<i64>,
    pub simoleons_for_front_end: Option<i64>,
    pub mayor_rating: Option<i64>,
    pub position: Option<[f64; 3]>,
}

fn uint(v: &Value) -> Result<Option<u64>, Error> {
    if v.is_null() {
        return Ok(None);
    }
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .map(Some)
        .ok_or(Error::Invalid("expected unsigned integer"))
}
fn text(v: &Value) -> Result<Option<String>, Error> {
    if v.is_null() {
        return Ok(None);
    }
    v.as_str()
        .map(|s| Some(s.to_owned()))
        .ok_or(Error::Invalid("expected text"))
}
fn boolean(v: &Value) -> Result<Option<bool>, Error> {
    match v {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(*b)),
        Value::String(s) if s == "true" => Ok(Some(true)),
        Value::String(s) if s == "false" => Ok(Some(false)),
        _ => Err(Error::Invalid("expected boolean")),
    }
}
fn amount(city: &Value, key: &str) -> Result<Option<i64>, Error> {
    let v = &city["resources"][key]["amount"];
    if v.is_null() {
        return Ok(None);
    }
    v.as_i64()
        .map(Some)
        .ok_or(Error::Invalid("expected signed resource amount"))
}

impl RegionSummary {
    /// Continue-tab's "joined" label is the earliest created value among boxes
    /// whose creator.id matches the current user. This is not last-played time.
    pub fn joined_unix_ms(&self, user_id: u64) -> Result<Option<u64>, Error> {
        let mut earliest = None;
        for city in self.original["boxes"]
            .as_array()
            .ok_or(Error::Invalid("metadata boxes required"))?
        {
            if uint(&city["creator"]["id"])? == Some(user_id)
                && let Some(created) = uint(&city["created"])?
            {
                earliest = Some(earliest.map_or(created, |old: u64| old.min(created)));
            }
        }
        Ok(earliest)
    }
    /// Bind an explicitly selected snapshot to a metadata slot. Environment IDs
    /// alone cannot establish city/region identity. Tick disagreement is exposed
    /// because metadata and state files can describe different save phases.
    pub fn bind_snapshot(
        &self,
        slot_uid: u64,
        filename: &str,
        save: &crate::Save,
    ) -> Result<SnapshotBinding, Error> {
        let city = self
            .cities
            .iter()
            .find(|c| c.slot_uid == slot_uid)
            .ok_or(Error::Invalid("snapshot slot absent from metadata"))?;
        let file = SnapshotName::parse(filename)?;
        let snapshot = save.inspect()?;
        if file.ticks != u64::from(snapshot.header.ticks) {
            return Err(Error::Invalid("snapshot filename/header tick mismatch"));
        }
        Ok(SnapshotBinding {
            region_id: self.region_id,
            region_box_id: self.region_box_id,
            city_box_id: city.box_id,
            slot_uid,
            environment: snapshot.header.environment,
            snapshot_ticks: snapshot.header.ticks,
            metadata_ticks: city.ticks,
            saved_unix_ms: file.saved_unix_ms,
            metadata_updated_unix_ms: city.updated_unix_ms,
            metadata_matches_snapshot: city.ticks.map(|ticks| ticks == file.ticks),
        })
    }
    /// Byte/count limits are checked before summary construction. JSON parser
    /// recursion limits remain enabled. Unknown fields are retained, not guessed.
    pub fn parse(bytes: &[u8], max_bytes: usize, max_cities: usize) -> Result<Self, Error> {
        if bytes.len() > max_bytes {
            return Err(Error::Limit("metadata bytes"));
        }
        let root: Value =
            serde_json::from_slice(bytes).map_err(|_| Error::Invalid("metadata JSON"))?;
        if !root.is_object() {
            return Err(Error::Invalid("metadata object required"));
        }
        let boxes = root["boxes"]
            .as_array()
            .ok_or(Error::Invalid("metadata boxes required"))?;
        if boxes.len() > max_cities {
            return Err(Error::Limit("metadata boxes"));
        }
        let positions = root["map"]["cities"].as_array();
        if positions.is_some_and(|p| p.len() > max_cities) {
            return Err(Error::Limit("map cities"));
        }
        let mut ids = BTreeSet::new();
        let mut uids = BTreeSet::new();
        let mut cities = Vec::new();
        let mut last_played_unix_ms = None;
        for city in boxes {
            if let Some(updated) = uint(&city["updated"])?.filter(|v| *v != 0) {
                last_played_unix_ms =
                    Some(last_played_unix_ms.map_or(updated, |old: u64| old.max(updated)));
            }
            if city["type"].as_str() != Some("CITY") {
                continue;
            }
            let box_id = uint(&city["id"])?.ok_or(Error::Invalid("missing city Box ID"))?;
            let slot_uid = uint(&city["uid"])?.ok_or(Error::Invalid("missing city UID"))?;
            if !ids.insert(box_id) || !uids.insert(slot_uid) {
                return Err(Error::Invalid("duplicate city identity"));
            }
            let ticks = uint(&city["ticks"])?;
            let mut position = None;
            for p in positions.into_iter().flatten() {
                if uint(&p["uid"])? == Some(slot_uid) {
                    if position.is_some() {
                        return Err(Error::Invalid("duplicate slot position"));
                    }
                    let mut xyz = [0.; 3];
                    for (i, key) in ["x", "y", "z"].into_iter().enumerate() {
                        xyz[i] = p[key]
                            .as_f64()
                            .filter(|v| v.is_finite())
                            .ok_or(Error::Invalid("invalid slot coordinates"))?;
                    }
                    position = Some(xyz);
                }
            }
            cities.push(CitySummary {
                box_id,
                slot_uid,
                name: text(&city["name"])?,
                template_name: text(&city["regionTemplateName"])?,
                claimed: boolean(&city["isClaimed"])?,
                abandoned: boolean(&city["abandoned"])?,
                creator_id: uint(&city["creatorId"])?,
                ticks,
                has_simulated: ticks.map(|v| v > 0),
                created_unix_ms: uint(&city["created"])?,
                updated_unix_ms: uint(&city["updated"])?,
                last_played_unix_ms: if ticks.is_some_and(|v| v > 0) {
                    uint(&city["updated"])?.filter(|v| *v != 0)
                } else {
                    None
                },
                population: amount(city, "total_Residential")?.map(display_population),
                residential_agents: amount(city, "total_Residential")?,
                displayed_simoleons: match ticks {
                    Some(0) => Some(50_000),
                    Some(_) => amount(city, "simoleonsForFrontEnd")?,
                    None => None,
                },
                resources: match &city["resources"] {
                    Value::Null => BTreeMap::new(),
                    Value::Object(values) => {
                        values.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
                    }
                    _ => return Err(Error::Invalid("expected resource object")),
                },
                simoleons: amount(city, "simoleons")?,
                simoleons_for_front_end: amount(city, "simoleonsForFrontEnd")?,
                mayor_rating: amount(city, "mayor_Rating")?,
                position,
            });
        }
        Ok(Self {
            region_id: uint(&root["id"])?,
            region_box_id: uint(&root["boxId"])?,
            name: text(&root["name"])?,
            template_name: text(&root["template"]["name"])?,
            updated_unix_ms: uint(&root["updated"])?,
            last_played_unix_ms,
            cities,
            original: root,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotBinding {
    pub region_id: Option<u64>,
    pub region_box_id: Option<u64>,
    pub city_box_id: u64,
    pub slot_uid: u64,
    pub environment: u32,
    pub snapshot_ticks: u32,
    pub metadata_ticks: Option<u64>,
    pub saved_unix_ms: u64,
    pub metadata_updated_unix_ms: Option<u64>,
    pub metadata_matches_snapshot: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SnapshotName {
    pub ticks: u64,
    pub saved_unix_ms: u64,
}
impl SnapshotName {
    /// Same ordering as the existing editor: persisted wall-clock timestamp,
    /// then tick. Only explicit state filenames, no filesystem time guessing.
    pub fn latest<'a>(
        names: impl IntoIterator<Item = &'a str>,
        max_files: usize,
    ) -> Result<Option<&'a str>, Error> {
        let mut best: Option<((u64, u64), &'a str)> = None;
        for (i, name) in names.into_iter().enumerate() {
            if i >= max_files {
                return Err(Error::Limit("snapshot files"));
            }
            let parsed = Self::parse(name)?;
            let key = (parsed.saved_unix_ms, parsed.ticks);
            if best.as_ref().is_none_or(|(previous, _)| key > *previous) {
                best = Some((key, name));
            }
        }
        Ok(best.map(|(_, name)| name))
    }
    /// Parses the existing client's `state_file_<ticks>_<epoch-ms>.egb` naming
    /// convention. A bare EGB has no wall-clock play timestamp in its header.
    pub fn parse(name: &str) -> Result<Self, Error> {
        let value = name
            .strip_prefix("state_file_")
            .and_then(|s| s.strip_suffix(".egb"))
            .ok_or(Error::Invalid("snapshot filename"))?;
        let (ticks, time) = value
            .split_once('_')
            .ok_or(Error::Invalid("snapshot filename"))?;
        let decimal = |s: &str| {
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                s.parse().ok()
            } else {
                None
            }
        };
        Ok(Self {
            ticks: decimal(ticks).ok_or(Error::Invalid("snapshot ticks"))?,
            saved_unix_ms: decimal(time).ok_or(Error::Invalid("snapshot time"))?,
        })
    }
}

/// Exact retail gUIToolbox.GetExponentialPopulation branches (launcher JS).
/// This is presentation only; never use it to count agents or sum region agents.
pub fn display_population(agents: i64) -> i64 {
    if agents <= 500 {
        agents
    } else if agents > 40_845 {
        (8.25 * agents as f64).floor() as i64
    } else {
        ((agents as f64 - 500.0).powf(1.2) + 500.0).round() as i64
    }
}
