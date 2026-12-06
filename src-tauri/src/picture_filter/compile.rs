use super::*;
use sc_properties::locale::{LocaleItem, serialize_locale_items};
pub const MARKER: &str = "OpenSCP picture-filter registry";
fn unique_id(namespace: &str, key: &str, used: &mut BTreeSet<u32>) -> Result<u32, String> {
    let id = hash_id(&format!("picture-filter/{namespace}/{key}"));
    if !used.insert(id) {
        return Err("filter_id_collision".into());
    }
    Ok(id)
}
pub fn entries(
    root: &Path,
    document: &Document,
    namespace: &str,
) -> Result<Vec<OverlayEntry>, String> {
    model::validate(document)?;
    let source = source::open(root, &document.source)?;
    let mut used = source
        .entries()
        .iter()
        .map(|e| e.id.instance)
        .collect::<BTreeSet<_>>();
    // Locale tables have separate IDs, so both languages coexist without overriding Settings.json.
    let en_table = unique_id(namespace, "locale/en", &mut used)?;
    let zh_table = unique_id(namespace, "locale/zh", &mut used)?;
    let mut label_ids = Vec::new();
    for slot in 0..21 {
        label_ids.push(unique_id(
            namespace,
            &format!("original/{slot}"),
            &mut used,
        )?)
    }
    for e in &document.entries {
        label_ids.push(unique_id(namespace, &format!("label/{}", e.id), &mut used)?)
    }
    let names = document
        .original_names
        .iter()
        .chain(document.entries.iter().map(|e| &e.names))
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    for (table, chinese) in [(en_table, false), (zh_table, true)] {
        let items = names
            .iter()
            .zip(&label_ids)
            .map(|(n, id)| LocaleItem {
                key: format!("0x{id:08x}"),
                id: Some(*id),
                text: if chinese { n.zh.trim() } else { n.en.trim() }.into(),
            })
            .collect::<Vec<_>>();
        out.push(OverlayEntry::new(
            ResourceId {
                type_id: 0x0A98EAF0,
                group: 0x02FABF01,
                instance: table,
            },
            serialize_locale_items(&items)?,
        ));
    }
    let mut master = bag(&source, MASTER)?;
    let index = source::master_range(&source)?;
    let mut ends = uints(&master, ENDS)?;
    ends[index] = (21 + document.entries.len()) as u32;
    let old = master.values.iter_mut().find(|p| p.hash == ENDS).unwrap();
    old.kind = Kind::Array(ends.into_iter().map(Value::UInt32).collect());
    out.push(OverlayEntry::new(
        MASTER,
        master.encode_canonical().map_err(|e| e.to_string())?,
    ));
    let labels = serde_json::to_string(&label_ids).map_err(|e| e.to_string())?;
    let patch = format!(
        "/* {MARKER} */populateDropdown:function(drop){{var code=String(scrui.gUIManager.mLocaleManager.mLocaleCode||'en-us').toLowerCase();var table=code.indexOf('zh')===0?{zh_table}:{en_table};var ids={labels};drop.SetItemData(ids.map(function(id){{return scrui.TextFromLocaleProperty({{tableID:table,stringID:id}});}}));}},"
    );
    for id in [MENU, GAME_MENU] {
        let bytes = resource(&source, id)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| "filter_menu_invalid")?;
        let (span, _) = source::menu_keys(text)?;
        let mut menu = text.to_owned();
        menu.replace_range(span, &patch);
        out.push(OverlayEntry::new(id, menu.into_bytes()));
    }
    for (i, e) in document.entries.iter().enumerate() {
        let instance = unique_id(namespace, &format!("lut/{}", e.id), &mut used)?;
        let raw = resource(&source, texture(document.source.textures[e.base]))?;
        let baked = lut::bake(&raw, e.base, e.parameters)?;
        let mut props = bag(&source, profile(e.base))?;
        set(
            &mut props,
            prop(ENABLE, Kind::Scalar(Value::Bool(true)), PropType::Bool),
        );
        set(
            &mut props,
            prop(
                COLOR_BLIND,
                Kind::Scalar(Value::Bool(false)),
                PropType::Bool,
            ),
        );
        set(
            &mut props,
            prop(
                CLUT,
                Kind::Scalar(Value::Key(sc_properties::Key {
                    type_id: 0,
                    group: 0,
                    instance: instance,
                })),
                PropType::Key,
            ),
        );
        out.push(OverlayEntry::new(
            profile(21 + i),
            props.encode_canonical().map_err(|e| e.to_string())?,
        ));
        out.push(OverlayEntry::new(texture(instance), baked));
    }
    Ok(out)
}
pub fn verify(path: &Path, expected: &[OverlayEntry]) -> Result<(), String> {
    let package = Package::open(path).map_err(|e| e.to_string())?;
    if package.entries().len() != expected.len() {
        return Err("filter_readback_failed".into());
    }
    for entry in expected {
        if resource(&package, entry.id)? != entry.data {
            return Err("filter_readback_failed".into());
        }
        if entry.id.type_id == 0x2F4E681B {
            lut::decoded(&entry.data)?;
        } else if entry.id.type_id == 0x00B1B104 {
            PropertyFile::parse(&entry.data).map_err(|e| e.to_string())?;
        } else if entry.id.type_id == 0x0A98EAF0 {
            sc_properties::locale::parse_string_table(&entry.data)?;
        }
    }
    Ok(())
}
