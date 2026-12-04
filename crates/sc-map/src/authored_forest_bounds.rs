//! Rebuild the native forest culling LUT from the actual encoded ecology tiles.
//! cTerrainSVT's forestMapMinMax (EFE654C7) uses the same mip/row/column
//! order as heightMapMinMax. A stale zero maximum suppresses tree geometry
//! while the ground shader still shows the authored forest density.
use dbpf::OverlayEntry;
use sc_properties::{Kind, PropertyFile, Value};
const GROUP: u32 = 0x6bec5dff;
pub const FOREST_BOUNDS: u32 = 0xefe654c7;
fn bounds(mut read: impl FnMut(u32) -> Result<Vec<u8>, String>) -> Result<Vec<Value>, String> {
    let mut values = Vec::with_capacity(341);
    for mip in 0..5 {
        let side = 16 >> mip;
        for row in &sc_properties::region_map::SHARED_ED_GRID[..side] {
            for &base in &row[..side] {
                let id = base ^ mip as u32;
                let tile = read(id)?;
                if tile.len() != 20 + 128 * 128 * 4 {
                    return Err("mapEditor.invalidForestBoundsTile".into());
                }
                let (mut min, mut max) = (255u8, 0u8);
                for px in tile[20..].chunks_exact(4) {
                    min = min.min(px[1]);
                    max = max.max(px[1]);
                }
                values.push(Value::Vector2([
                    f32::from(min) / 255.,
                    f32::from(max) / 255.,
                ]));
            }
        }
    }
    Ok(values)
}
pub fn apply(map: &[u8]) -> Result<Vec<u8>, String> {
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    let expected = bounds(|id| {
        rows.iter()
            .find(|r| r.id.type_id == 0x03e421ed && r.id.group == GROUP && r.id.instance == id)
            .map(|r| r.data.clone())
            .ok_or_else(|| "mapEditor.forestBoundsTileMissing".into())
    })?;
    let mut updated = false;
    for row in &mut rows {
        if row.id.type_id != 0x00b1b104 || row.id.group != GROUP {
            continue;
        }
        let mut props = PropertyFile::parse(&row.data).map_err(|e| e.to_string())?;
        let Some(property) = props.values.iter_mut().find(|p| p.hash == FOREST_BOUNDS) else {
            continue;
        };
        property.kind = Kind::Array(expected.clone());
        props
            .validate_declared_strides()
            .map_err(|e| e.to_string())?;
        row.data = props.encode_canonical().map_err(|e| e.to_string())?;
        updated = true;
    }
    if !updated {
        return Err("mapEditor.forestBoundsMissing".into());
    }
    let out = crate::half_coast::write_overlay(
        &rows
            .into_iter()
            .map(|r| OverlayEntry::new(r.id, r.data))
            .collect::<Vec<_>>(),
    )?;
    verify(&out)?;
    Ok(out)
}
pub fn verify(map: &[u8]) -> Result<(), String> {
    let rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    let expected = bounds(|id| {
        rows.iter()
            .find(|r| r.id.type_id == 0x03e421ed && r.id.group == GROUP && r.id.instance == id)
            .map(|r| r.data.clone())
            .ok_or_else(|| "mapEditor.forestBoundsTileMissing".into())
    })?;
    let table = rows
        .iter()
        .filter(|r| r.id.type_id == 0x00b1b104 && r.id.group == GROUP)
        .find_map(|r| {
            let props = PropertyFile::parse(&r.data).ok()?;
            props.get(FOREST_BOUNDS).map(|p| p.kind.clone())
        })
        .ok_or("mapEditor.forestBoundsMissing")?;
    if table != Kind::Array(expected) {
        return Err("mapEditor.forestBoundsMismatch".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn lut_uses_green_channel_and_native_mip_order_and_rejects_missing_tiles() {
        let table = super::bounds(|id| {
            let mut tile = vec![0; 20 + 128 * 128 * 4];
            for px in tile[20..].chunks_exact_mut(4) {
                px.copy_from_slice(&[255, 0, 255, 0]);
            }
            if id == sc_properties::region_map::SHARED_ED_GRID[7][7] {
                tile[21] = 255;
            }
            Ok(tile)
        })
        .unwrap();
        assert_eq!(table.len(), 341);
        assert_eq!(table[7 * 16 + 7], sc_properties::Value::Vector2([0., 1.]));
        assert_eq!(table[0], sc_properties::Value::Vector2([0., 0.]));
        assert!(super::bounds(|_| Err("missing".into())).is_err());
    }
}
