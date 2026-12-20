//! Opt-in namespace for a second authored region. The verified legacy recipe
//! remains unchanged; only a project with an explicit identity is relocated.
use dbpf::{Package, ResourceId};
use sc_properties::{Kind, PropertyFile, Value, region_3d::fnv1_lower as hash};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
};

const OLD: &str = "OpenSCPHalfCoast";
const NUMBER: &str = "1840525230";

#[cfg(test)]
fn groups(template: &str, number: &str) -> BTreeMap<u32, u32> {
    groups_with_uids(template, number, &[])
}

fn groups_with_uids(template: &str, number: &str, uids: &[String]) -> BTreeMap<u32, u32> {
    let mut map: BTreeMap<u32, u32> = [
        (hash(NUMBER), hash(number)),
        (
            hash("openscp_halfcoast_city_environment"),
            hash(&format!("{template}_city_environment")),
        ),
        (
            hash("openscp_halfcoast_template_resources"),
            hash(&format!("{template}_template_resources")),
        ),
        (
            hash(&format!("00000000_citylist_{NUMBER}")) | 0x80000000,
            hash(&format!("00000000_citylist_{number}")) | 0x80000000,
        ),
    ]
    .into();
    for uid in uids {
        map.insert(
            hash(&format!("openscp_halfcoast_city_{uid}_environment")),
            hash(&format!("{template}_city_{uid}_environment")),
        );
    }
    map
}

fn discover_city_uids(rows: &[dbpf::OverlayEntry]) -> Vec<String> {
    let city_list_group = hash(&format!("00000000_citylist_{NUMBER}")) | 0x80000000;
    let Some(row) = rows.iter().find(|r| {
        r.id.type_id == 0x00b1b104 && r.id.group == city_list_group && r.id.instance == 0x2b9c480c
    }) else {
        return Vec::new();
    };
    let Ok(props) = PropertyFile::parse(&row.data) else {
        return Vec::new();
    };
    props
        .get(0x0543bc96)
        .and_then(|p| p.array())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| match v {
                    Value::String8(s) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}
fn resource(id: ResourceId, groups: &BTreeMap<u32, u32>, template: &str) -> ResourceId {
    let mut out = id;
    if let Some(group) = groups.get(&id.group) {
        out.group = *group;
    }
    if id.type_id == 0x00b1b104
        && id.group == 0x95f4aef0
        && id.instance == hash("openscp_halfcoast_template_binding")
    {
        out.instance = hash(&format!("{template}_template_binding"));
    }
    if id.type_id == 0x0a98eaf0 && id.instance == hash(OLD) {
        out.instance = hash(template);
    }
    if id.type_id == 0x2f7d0004 {
        for name in [
            format!("{OLD}_IsometricMap"),
            format!("{OLD}_LoadingBackDrop"),
            format!("BrowseSellSheet_{OLD}"),
            format!("thumb-{OLD}"),
        ] {
            if id.instance == hash(&name) {
                out.instance = hash(&name.replace(OLD, template));
            }
        }
    }
    out
}
fn property(value: &mut Value, groups: &BTreeMap<u32, u32>, template: &str, number: &str) {
    match value {
        Value::Key(key) => {
            let id = resource(
                ResourceId {
                    type_id: key.type_id,
                    group: key.group,
                    instance: key.instance,
                },
                groups,
                template,
            );
            key.type_id = id.type_id;
            key.group = id.group;
            key.instance = id.instance;
        }
        Value::UInt32(value) => {
            if let Some(new) = groups.get(value) {
                *value = *new;
            }
        }
        Value::String8(value) if value == NUMBER => *value = number.into(),
        _ => {}
    }
}
fn bootstrap(data: &[u8], groups: &BTreeMap<u32, u32>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(data)
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 128 * 1024 * 1024 || bytes.len() < 20 {
        return Err("mapEditor.invalidMapIdentity".into());
    }
    let addons = u32::from_be_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let at = 16 + addons * 8;
    let old = u32::from_be_bytes(
        bytes
            .get(at..at + 4)
            .ok_or("mapEditor.invalidMapIdentity")?
            .try_into()
            .unwrap(),
    );
    let new = groups.get(&old).ok_or("mapEditor.invalidMapIdentity")?;
    bytes[at..at + 4].copy_from_slice(&new.to_be_bytes());
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(&bytes).map_err(|e| e.to_string())?;
    out.finish().map_err(|e| e.to_string())
}
fn card(text: &str) -> Result<&str, String> {
    let start = text
        .find("OpenSCPHalfCoast:{Enabled:1,")
        .ok_or("mapEditor.invalidMapIdentity")?;
    let end = start
        + text[start..]
            .find("CapeTrinity:{Enabled:1,regionName:")
            .ok_or("mapEditor.invalidMapIdentity")?;
    Ok(&text[start..end])
}
fn without_card(text: &str, template: &str) -> Result<String, String> {
    let marker = format!("{template}:{{Enabled:1,");
    let Some(start) = text.find(&marker) else {
        return Ok(text.into());
    };
    if text.matches(&marker).count() != 1 {
        return Err("mapEditor.invalidMapIdentity".into());
    }
    let brace = start + template.len() + 1;
    let (mut depth, mut quoted, mut escape) = (0usize, false, false);
    for (offset, b) in text.as_bytes()[brace..].iter().copied().enumerate() {
        if quoted {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                quoted = false;
            }
        } else if b == b'"' {
            quoted = true;
        } else if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                let end = brace + offset + 1;
                let end = end + usize::from(text.as_bytes().get(end) == Some(&b','));
                return Ok(format!("{}{}", &text[..start], &text[end..]));
            }
        }
    }
    Err("mapEditor.invalidMapIdentity".into())
}

pub fn template_card(text:&str,template:&str)->Result<String,String>{
    let start=text.find(&format!("{template}:{{Enabled:1,")).ok_or("mapEditor.runtimeUiInvalid")?;
    let removed=without_card(text,template)?;
    Ok(text[start..start+text.len()-removed.len()].into())
}

pub fn merge_template_card(text:&str,template:&str,body:&str)->Result<String,String>{
    if !template.bytes().all(|b|b.is_ascii_alphanumeric()) || template_card(body,template)?!=body {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    let base=without_card(text,template)?;
    let primary="CapeTrinity:{Enabled:1,regionName:";
    let anchor=if base.contains(primary){primary}else{"CapeTrinity:{Enabled:!0,regionName:"};
    if base.matches(anchor).count()!=1 {return Err("mapEditor.runtimeUiInvalid".into());}
    Ok(base.replacen(anchor,&format!("{body}{anchor}"),1))
}

pub fn template_trade_scope(text:&str,template:&str)->Result<String,String>{
    if !template.bytes().all(|b|b.is_ascii_alphanumeric()) {return Err("mapEditor.runtimeUiInvalid".into());}
    let mid=".mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(";
    let keys="&&Object.keys(";
    let mut offset=0usize;
    while let Some(rel)=text[offset..].find(mid) {
        let mid_pos=offset+rel;
        offset=mid_pos+mid.len();
        let Some(keys_pos)=text[..mid_pos].rfind(keys) else {continue;};
        let ctx=&text[keys_pos+keys.len()..mid_pos];
        let mut chars=ctx.bytes();
        let valid=chars.next().is_some_and(|f|f.is_ascii_alphabetic()||matches!(f,b'_'|b'$'))
            && chars.all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'$'));
        if !valid || !text[offset..].starts_with(&format!("{ctx}.mRegionData.mBoxes,1026)")) {continue;}
        let new=format!("{ctx}.mRegionData.mRegionTypeName===\"{template}\"");
        if text.contains(&new) {return Ok(text.into());}
        let prefix=format!("{ctx}.mRegionData.mRegionTypeName===\"");
        let start=text[..keys_pos].rfind(&prefix).ok_or("mapEditor.runtimeUiInvalid")?;
        let quote=start+prefix.len()+text[start+prefix.len()..keys_pos].find('"').ok_or("mapEditor.runtimeUiInvalid")?;
        let scope=&text[start..quote+1];
        return Ok(text.replace(scope,&format!("({scope}||{new})")));
    }
    sc_properties::region_authoring::single_city_trade_ui_for_template(text.into(),template)
}

pub fn isolate(
    mut built: crate::half_coast::Build,
    template: &str,
    number: &str,
    launcher: &Package,
    panel: &Package,
) -> Result<crate::half_coast::Build, String> {
    if template == OLD
        || !template.starts_with("OpenSCP")
        || !template.bytes().all(|b| b.is_ascii_alphanumeric())
        || number == NUMBER
        || number.parse::<u32>().is_err()
    {
        return Err("mapEditor.invalidMapIdentity".into());
    }
    let mut rows = dbpf::memory::entries(&built.map).map_err(|e| e.to_string())?;
    let uids = discover_city_uids(&rows);
    let groups = groups_with_uids(template, number, &uids);
    for row in &mut rows {
        if row.id.type_id == 0x2f7d0004 {
            for uid in &uids {
                let old = hash(&format!("{OLD}_{uid}_Zoom"));
                if row.id.instance == old {
                    row.id.instance = hash(&format!("{template}_{uid}_Zoom"));
                    break;
                }
            }
        }
        let owned = groups.contains_key(&row.id.group);
        if row.id.type_id == 0x00b1b104 {
            let mut props = PropertyFile::parse(&row.data).map_err(|e| e.to_string())?;
            for prop in &mut props.values {
                match &mut prop.kind {
                    Kind::Scalar(v) => property(v, &groups, template, number),
                    Kind::Array(vs) => {
                        for v in vs {
                            property(v, &groups, template, number)
                        }
                    }
                    Kind::Empty => {}
                }
            }
            row.data = props.encode_canonical().map_err(|e| e.to_string())?;
        } else if row.id.type_id == 0x08068aed && owned {
            row.data = bootstrap(&row.data, &groups)?;
        } else if row.id.type_id == 0x0a98eaf0 && owned && row.id.instance == 0x4529f96f {
            let mut json: serde_json::Value =
                serde_json::from_slice(&row.data).map_err(|e| e.to_string())?;
            json["name"] = template.into();
            json["localizedName"] = template.into();
            json["key"] = (hash(&format!("{template}_template_resources")) & 0x7fffffff)
                .to_string()
                .into();
            row.data = serde_json::to_vec(&json).map_err(|e| e.to_string())?;
        }
        row.id = resource(row.id, &groups, template);
    }
    built.map = dbpf::write_uncompressed_overlay(&rows).map_err(|e| e.to_string())?;
    for (ui, source) in built.ui.iter_mut().zip([launcher, panel]) {
        let generated = std::str::from_utf8(&ui.data).map_err(|e| e.to_string())?;
        let new_card = card(generated)?.replace(OLD, template);
        let original = source
            .read(source.entry(ui.id).ok_or("mapEditor.invalidMapIdentity")?)
            .map_err(|e| e.to_string())?;
        let original = std::str::from_utf8(&original).map_err(|e| e.to_string())?;
        let base = if original.contains("OpenSCPHalfCoast:{Enabled:1,") {
            original.to_string()
        } else {
            without_card(generated, OLD)?
        };
        let original = without_card(&base, template)?;
        // Preserve the existing map card and every unrelated shared UI change.
        let anchor = "CapeTrinity:{Enabled:1,regionName:";
        if original.matches(anchor).count() != 1 {
            return Err("mapEditor.invalidMapIdentity".into());
        }
        let merged = original.replacen(anchor, &format!("{new_card}{anchor}"), 1);
        let scope = "b.mRegionData.mRegionTypeName===\"OpenSCPHalfCoast\"";
        ui.data = if merged.contains(&format!("b.mRegionData.mRegionTypeName===\"{template}\"")) {
            merged
        } else {
            merged.replace(
                scope,
                &format!("({scope}||b.mRegionData.mRegionTypeName===\"{template}\")"),
            )
        }
        .into_bytes();
    }
    Ok(built)
}

pub fn verify(package: &Package, template: &str, number: &str) -> Result<(), String> {
    let bindings = sc_properties::region_bootstrap::catalog(package)?;
    let binding = bindings
        .iter()
        .find(|b| b.region == hash(number))
        .ok_or("mapEditor.invalidMapIdentity")?;
    let templates = sc_properties::region_3d::parse_region_templates(package);
    let matched = templates
        .iter()
        .find(|t| t.name == template && t.region == Some(hash(number)))
        .ok_or("mapEditor.invalidMapIdentity")?;
    if matched.cities.is_empty() || binding.sites.len() != matched.cities.len() + 1 {
        return Err("mapEditor.invalidMapIdentity".into());
    }
    let uids: Vec<String> = matched.cities.iter().map(|(u, _, _, _)| u.clone()).collect();
    let old_groups = groups_with_uids(template, number, &uids);
    if package
        .entries()
        .iter()
        .any(|row| old_groups.contains_key(&row.id.group))
    {
        return Err("mapEditor.invalidMapIdentity".into());
    }
    for (_, key) in &binding.sites {
        if package
            .entry(ResourceId {
                type_id: key.type_id,
                group: key.group,
                instance: key.instance,
            })
            .is_none()
        {
            return Err("mapEditor.invalidMapIdentity".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trade_scope_accumulates_independent_maps_without_a_half_coast_card(){
        let source="if(b.mRegionData.mRegionTypeName===\"OpenSCPMapA\"&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,1026)){}";
        let two=template_trade_scope(source,"OpenSCPMapB").unwrap();
        let three=template_trade_scope(&two,"OpenSCPMapC").unwrap();
        for name in ["OpenSCPMapA","OpenSCPMapB","OpenSCPMapC"]{assert!(three.contains(name));}
        assert_eq!(template_trade_scope(&three,"OpenSCPMapC").unwrap(),three);
    }
    #[test]
    fn namespaces_are_disjoint_and_citylist_follows_native_lookup() {
        let g = groups("OpenSCPLanZhou", "1840525231");
        assert!(g.iter().all(|(a, b)| a != b && !g.contains_key(b)));
        assert_eq!(
            g[&(hash(&format!("00000000_citylist_{NUMBER}")) | 0x80000000)],
            hash("00000000_citylist_1840525231") | 0x80000000
        );
    }
    #[test]
    fn existing_map_card_is_replaced_without_dropping_neighbor_cards() {
        let text = "Other:{Enabled:1},OpenSCPLanZhou:{Enabled:1,cities:{1026:{name:\"a}b\"}}},CapeTrinity:{Enabled:1}";
        assert_eq!(
            without_card(text, "OpenSCPLanZhou").unwrap(),
            "Other:{Enabled:1},CapeTrinity:{Enabled:1}"
        );
    }
    #[test]
    fn bootstrap_only_changes_environment_and_keeps_units_and_maps_exact() {
        let mut raw = vec![0; 64];
        raw[..4].copy_from_slice(&20u32.to_be_bytes());
        raw[16..20].copy_from_slice(&hash(NUMBER).to_be_bytes());
        raw[32..].fill(71);
        let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        zip.write_all(&raw).unwrap();
        let mapped = bootstrap(
            &zip.finish().unwrap(),
            &groups("OpenSCPLanZhou", "1840525231"),
        )
        .unwrap();
        let mut decoded = Vec::new();
        flate2::read::GzDecoder::new(&mapped[..])
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(&decoded[..16], &raw[..16]);
        assert_eq!(&decoded[20..], &raw[20..]);
        assert_eq!(&decoded[16..20], &hash("1840525231").to_be_bytes());
    }
}
