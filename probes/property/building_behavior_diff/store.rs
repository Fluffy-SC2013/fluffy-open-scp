//! Read-only package index with inherited property provenance and explicit owners.
use super::aeb;
use dbpf::Package;
use sc_properties::{Key, Kind, Property, PropertyFile, Value};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
};

pub const PROP: u32 = 0x00B1B104;
pub type Tgi = (u32, u32, u32);
pub type Fields = BTreeMap<u32, (Property, Tgi)>;
pub fn tgi(k: Tgi) -> String {
    format!("{:08X}:{:08X}:{:08X}", k.0, k.1, k.2)
}
pub fn reference(k: &Key, group: u32) -> Tgi {
    (
        if k.type_id == 0 { PROP } else { k.type_id },
        if k.group == 0 { group } else { k.group },
        k.instance,
    )
}
pub fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn file_sha(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}
pub fn keys(f: &Fields, h: u32) -> Vec<Key> {
    f.get(&h)
        .map(|(p, _)| p.keys().copied().collect())
        .unwrap_or_default()
}
pub fn values(p: &Property) -> Vec<&Value> {
    match &p.kind {
        Kind::Scalar(v) => vec![v],
        Kind::Array(v) => v.iter().collect(),
        Kind::Empty => vec![],
    }
}
#[derive(Clone)]
pub struct Record {
    pub owner: String,
    pub path: String,
    pub sha256: String,
    pub file: PropertyFile,
}
#[derive(Serialize)]
pub struct Input {
    pub owner: String,
    pub path: String,
    pub sha256: String,
    pub properties: usize,
    pub aebs: Vec<serde_json::Value>,
}
#[derive(Default)]
pub struct Store {
    pub records: BTreeMap<Tgi, Record>,
    pub rules: BTreeMap<String, BTreeMap<u32, aeb::Rule>>,
    pub inputs: Vec<Input>,
    pub errors: Vec<serde_json::Value>,
    pub overrides: Vec<serde_json::Value>,
}
fn allowed(g: u32) -> bool {
    matches!(
        g & 0xffff,
        0x0200 | 0x0201 | 0xC000 | 0xC100 | 0xC500 | 0xC600 | 0xC700 | 0xC800 | 0xC900 | 0xEB00
    ) || matches!(g, 0x09878A01 | 0x0C298BDD | 0x0F978DAC)
}
impl Store {
    pub fn load(&mut self, owner: &str, path: &Path) -> Result<(), String> {
        let pkg =
            Package::open(path).map_err(|e| format!("PACKAGE_OPEN:{}:{e}", path.display()))?;
        let mut input = Input {
            owner: owner.into(),
            path: path.display().to_string(),
            sha256: file_sha(path)?,
            properties: 0,
            aebs: vec![],
        };
        for e in pkg.entries() {
            if e.id.type_id != PROP && e.id.type_id != 0x08068AEB {
                continue;
            }
            if e.id.type_id == PROP && !allowed(e.id.group) {
                continue;
            }
            let bytes = pkg
                .read(e)
                .map_err(|err| format!("PACKAGE_READ:{}:{err}", e.id))?;
            if e.id.type_id == 0x08068AEB {
                match aeb::parse(&bytes) {
                    Ok(lib) => {
                        input.aebs.push(serde_json::json!({"tgi":e.id.to_string(),"sha256":sha(&bytes),"units":lib.unit_count,"maps":lib.map_count,"globals":lib.global_count,"zones":lib.zone_count,"exact":true}));
                        let map = self.rules.entry(owner.into()).or_default();
                        for (id, r) in lib.rules {
                            if map.insert(id, r).is_some() {
                                return Err(format!(
                                    "DUPLICATE_RULE_WITHIN_OWNER:{owner}:{id:08X}"
                                ));
                            }
                        }
                    }
                    Err(err) => return Err(format!("AEB_PARSE:{}:{}:{err}", path.display(), e.id)),
                }
            } else {
                match PropertyFile::parse(&bytes){
                    Ok(file)=>{
                        if file.claimed_count as usize!=file.values.len(){self.errors.push(serde_json::json!({"phase":"property_count","path":input.path,"tgi":e.id.to_string()}));}
                        let key=(e.id.type_id,e.id.group,e.id.instance);
                        let rec=Record{owner:owner.into(),path:input.path.clone(),sha256:sha(&bytes),file};
                        if let Some(old)=self.records.insert(key,rec){
                            self.overrides.push(serde_json::json!({"tgi":tgi(key),"previous":old.path,"selected":input.path}));
                        }input.properties+=1;
                    }
                    Err(err)=>self.errors.push(serde_json::json!({"phase":"property_parse","path":input.path,"tgi":e.id.to_string(),"error":err.to_string()})),
                }
            }
        }
        self.inputs.push(input);
        Ok(())
    }
    pub fn effective(&self, key: Tgi) -> Result<Fields, String> {
        self.flatten(key, &mut BTreeSet::new())
    }
    fn flatten(&self, key: Tgi, seen: &mut BTreeSet<Tgi>) -> Result<Fields, String> {
        if !seen.insert(key) {
            return Err(format!("PARENT_CYCLE:{}", tgi(key)));
        }
        if seen.len() > 128 {
            return Err("PARENT_DEPTH".into());
        }
        let r = self
            .records
            .get(&key)
            .ok_or_else(|| format!("MISSING_PROPERTY:{}", tgi(key)))?;
        let mut fields = if let Some(k) = r.file.get(0x00B2CCCB).and_then(|p| p.keys().next()) {
            self.flatten(reference(k, key.1), seen)?
        } else {
            BTreeMap::new()
        };
        for p in &r.file.values {
            fields.insert(p.hash, (p.clone(), key));
        }
        Ok(fields)
    }
    pub fn label(
        &self,
        key: Tgi,
        fields: &Fields,
        registry: &sc_registry::Registry,
        locale: &sc_properties::Locale,
    ) -> String {
        for h in [0x09FB78CB, 0x0A09F5FA, 0x09B711C3, 0x0E28B5BC, 0x0E28B5D5] {
            if let Some((p, _)) = fields.get(&h) {
                for v in values(p) {
                    match v {
                        Value::Text(t) => {
                            if let Some(s) = locale.get(t.table_id, t.instance_id) {
                                return s.into();
                            }
                        }
                        Value::String8(s) | Value::String16(s) if !s.is_empty() => {
                            return s.clone();
                        }
                        _ => {}
                    }
                }
            }
        }
        registry.instance_name(key.2)
    }
    pub fn rule<'a>(
        &'a self,
        id: u32,
        active: &BTreeSet<String>,
    ) -> Result<Option<(&'a str, &'a aeb::Rule)>, String> {
        let mut found = None;
        for owner in active {
            if let Some((name, rs)) = self.rules.get_key_value(owner) {
                if let Some(r) = rs.get(&id) {
                    if found.is_some() {
                        return Err(format!("AMBIGUOUS_RULE_OWNER:{id:08X}"));
                    }
                    found = Some((name.as_str(), r));
                }
            }
        }
        Ok(found)
    }
}
/// Numeric highest per prefix; explicitly a disk scenario, not loaded DLC state.
pub fn latest_scripts(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut files: BTreeMap<String, (u64, PathBuf)> = BTreeMap::new();
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = e.map_err(|e| e.to_string())?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some((prefix, ver)) = name
            .strip_suffix(".package")
            .and_then(|n| n.rsplit_once("-Scripts_"))
        else {
            continue;
        };
        let Ok(version) = ver.parse::<u64>() else {
            continue;
        };
        if files.get(prefix).is_none_or(|(v, _)| version > *v) {
            files.insert(prefix.into(), (version, path));
        }
    }
    let mut out: Vec<_> = files
        .into_iter()
        .map(|(owner, (_, path))| (owner, path))
        .collect();
    out.sort_by_key(|(owner, _)| (owner != "SimCity", owner.clone()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prop(h: u32, v: Value) -> Property {
        Property {
            hash: h,
            prop_type: sc_properties::PropType::Key,
            kind: Kind::Scalar(v),
            encoding: Default::default(),
        }
    }
    #[test]
    fn parent_cycle_and_missing_are_errors() {
        let k = (PROP, 1, 2);
        let mut s = Store::default();
        s.records.insert(
            k,
            Record {
                owner: "SimCity".into(),
                path: "fixture".into(),
                sha256: String::new(),
                file: PropertyFile {
                    values: vec![prop(
                        0x00B2CCCB,
                        Value::Key(Key {
                            type_id: 0,
                            group: 0,
                            instance: 2,
                        }),
                    )],
                    claimed_count: 1,
                },
            },
        );
        assert!(s.effective(k).unwrap_err().starts_with("PARENT_CYCLE"));
        assert!(
            s.effective((PROP, 1, 3))
                .unwrap_err()
                .starts_with("MISSING_PROPERTY")
        );
    }
    #[test]
    fn never_guess_ambiguous_rule_owner() {
        let s = Store::default();
        assert!(s.rule(1, &BTreeSet::new()).unwrap().is_none());
    }
}
