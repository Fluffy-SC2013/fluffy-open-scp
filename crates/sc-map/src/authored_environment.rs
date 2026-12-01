//! Authored-map settings applied after the frozen Half Coast assembler.
//! Sea property: cTerrainRegion::FillFromProps (dev source line 233309).
use dbpf::OverlayEntry;
use sc_properties::{Kind, PropertyFile, Value};

pub const SEA_PROPERTY: u32 = 0x0e16_be1a;

pub fn sea_level(map: &[u8], sea: f32) -> Result<Vec<u8>,String> {
    if !sea.is_finite() {return Err("mapEditor.invalidSeaLevel".into());}
    let mut rows=dbpf::memory::entries(map).map_err(|e|e.to_string())?;
    let row=rows.iter_mut().find(|r|r.id.type_id==0x00b1b104 && r.id.group==0x6bec5dff && r.id.instance==0x51e7a18d)
        .ok_or("Authored map region descriptor is missing")?;
    let mut props=PropertyFile::parse(&row.data).map_err(|e|e.to_string())?;
    let property=props.values.iter_mut().find(|p|p.hash==SEA_PROPERTY).ok_or("Authored map sea property is missing")?;
    if property.kind==Kind::Scalar(Value::Float(sea)) {return Ok(map.to_vec());}
    property.kind=Kind::Scalar(Value::Float(sea));
    row.data=props.encode_canonical().map_err(|e|e.to_string())?;
    let decoded=PropertyFile::parse(&row.data).map_err(|e|e.to_string())?;
    if decoded.values!=props.values {return Err("Authored sea property readback failed".into());}
    if let Some(meta_row)=rows.iter_mut().find(|r|matches!(r.id.type_id, 0x0a98eaf0 | 0x4529f96f) && r.id.instance==0x4529f96f) {
        if let Ok(mut meta)=serde_json::from_slice::<serde_json::Value>(&meta_row.data) {
            if let Some(cities)=meta.pointer_mut("/map/cities").and_then(serde_json::Value::as_array_mut) {
                for city in cities {
                    if city.is_object() {
                        city["z"]=serde_json::json!(sea);
                    }
                }
                meta_row.data=serde_json::to_vec(&meta).map_err(|e|e.to_string())?;
            }
        }
    }
    let out=crate::half_coast::write_overlay(&rows.into_iter().map(|r|OverlayEntry::new(r.id,r.data)).collect::<Vec<_>>())?;
    let check=dbpf::memory::entries(&out).map_err(|e|e.to_string())?;
    let descriptor=check.iter().find(|r|r.id.type_id==0x00b1b104 && r.id.group==0x6bec5dff && r.id.instance==0x51e7a18d).ok_or("Sea readback descriptor missing")?;
    if PropertyFile::parse(&descriptor.data).map_err(|e|e.to_string())?.get(SEA_PROPERTY).map(|p|&p.kind)!=Some(&Kind::Scalar(Value::Float(sea))) {
        return Err("Authored map sea level differs from draft".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn author_water_is_written_and_other_resources_are_preserved() {
        let mut props=Vec::new();
        props.extend(1u32.to_be_bytes());props.extend(SEA_PROPERTY.to_be_bytes());
        props.extend(13u16.to_be_bytes());props.extend(0x8000u16.to_be_bytes());props.extend((-870f32).to_be_bytes());
        let id=dbpf::ResourceId{type_id:0x00b1b104,group:0x6bec5dff,instance:0x51e7a18d};
        let other=dbpf::ResourceId{type_id:0x03e421f0,group:0xe11f2425,instance:5};
        let meta_id=dbpf::ResourceId{type_id:0x0a98eaf0,group:0x77fa899e,instance:0x4529f96f};
        let meta_json=br#"{"map":{"cities":[{"uid":1026,"x":0,"y":0,"z":-870}]}}"#.to_vec();
        let input=crate::half_coast::write_overlay(&[OverlayEntry::new(id,props),OverlayEntry::new(other,vec![1,2,3]),OverlayEntry::new(meta_id,meta_json)]).unwrap();
        assert_eq!(sea_level(&input,-870.).unwrap(),input);
        let output=sea_level(&input,-1000.).unwrap();
        let rows=dbpf::memory::entries(&output).unwrap();
        assert_eq!(rows.iter().find(|r|r.id==other).unwrap().data,vec![1,2,3]);
        let props=PropertyFile::parse(&rows.iter().find(|r|r.id==id).unwrap().data).unwrap();
        assert_eq!(props.get(SEA_PROPERTY).unwrap().kind,Kind::Scalar(Value::Float(-1000.)));
        let meta:serde_json::Value=serde_json::from_slice(&rows.iter().find(|r|r.id==meta_id).unwrap().data).unwrap();
        assert_eq!(meta["map"]["cities"][0]["z"],serde_json::json!(-1000.0));
        assert!(sea_level(&input,f32::NAN).is_err());
    }
}
