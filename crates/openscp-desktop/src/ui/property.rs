use super::*;
use gpui_component::switch::Switch;
use package::{PropertyPatch, PropertyPatchRequest, PropertyPatchValue as Patch};
use sc_properties::{Kind, PropType, Property, PropertyFile};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) struct PropertyDraft {
    id: u64,
    tgi: Tgi,
    file: Option<PropertyFile>,
    filtered: Vec<usize>,
    scroll: UniformListScrollHandle,
    confirm: bool,
    closing: bool,
    selected: Option<usize>,
    fields: BTreeMap<usize, Edit>,
    search: Entity<InputState>,
    page: usize,
}
#[cfg(all(test, feature = "overview-tests"))]
#[path = "property_headless.rs"]
mod headless;
#[path = "property_sheet.rs"]
mod sheet;
struct Edit {
    original: String,
    input: Entity<InputState>,
}
impl Edit {
    fn changed(&self, cx: &App) -> bool {
        self.original != val(&self.input, cx)
    }
}
fn body(value: &sc_properties::Value) -> Value {
    // sc_properties::Value uses an externally tagged enum. Show only the
    // payload. Neither the type nor the property hash is user-editable.
    let decoded = serde_json::to_value(value).unwrap_or_default();
    decoded
        .as_object()
        .and_then(|m| m.values().next())
        .cloned()
        .unwrap_or_default()
}
fn original(p: &Property) -> Option<String> {
    match &p.kind {
        Kind::Scalar(sc_properties::Value::String8(s) | sc_properties::Value::String16(s)) => {
            Some(s.clone())
        }
        Kind::Scalar(v) => serde_json::to_string_pretty(&body(v)).ok(),
        Kind::Array(v) => {
            serde_json::to_string_pretty(&v.iter().map(body).collect::<Vec<_>>()).ok()
        }
        Kind::Empty => None,
    }
}
fn scalar(ty: PropType, value: Value) -> Result<Patch, String> {
    macro_rules! decoded {
        () => {
            serde_json::from_value(value).map_err(|e| e.to_string())?
        };
    }
    Ok(match ty {
        PropType::Bool => Patch::Bool(decoded!()),
        PropType::Int32 => Patch::Int32(decoded!()),
        PropType::UInt32 => Patch::UInt32(decoded!()),
        PropType::Float => Patch::Float(decoded!()),
        PropType::String8 => Patch::String8(decoded!()),
        PropType::String16 => Patch::String16(decoded!()),
        PropType::Vector2 => Patch::Vector2(decoded!()),
        PropType::Vector3 => Patch::Vector3(decoded!()),
        PropType::Vector4 => Patch::Vector4(decoded!()),
        PropType::Transform => Patch::Transform(decoded!()),
        PropType::ColorRgb
        | PropType::ColorRgba
        | PropType::BoundingBox
        | PropType::Key
        | PropType::Text => {
            let name = match ty {
                PropType::ColorRgb => "colorRgb",
                PropType::ColorRgba => "colorRgba",
                PropType::BoundingBox => "boundingBox",
                PropType::Key => "key",
                _ => "text",
            };
            serde_json::from_value(serde_json::json!({"kind":name,"value":value}))
                .map_err(|e| e.to_string())?
        }
    })
}
fn parse(p: &Property, s: &str, l: Locale) -> Result<PropertyPatch, String> {
    let json = || serde_json::from_str::<Value>(s).map_err(|e| e.to_string());
    let value = match &p.kind {
        Kind::Scalar(sc_properties::Value::String8(_)) => Patch::String8(s.to_owned()),
        Kind::Scalar(sc_properties::Value::String16(_)) => Patch::String16(s.to_owned()),
        Kind::Scalar(_) => scalar(p.prop_type, json()?)?,
        Kind::Array(old) => {
            let data = json()?;
            let Some(values) = data.as_array().filter(|v| v.len() == old.len()) else {
                return Err(format!(
                    "{} {}",
                    l.t("数组长度必须为", "Expected array length"),
                    old.len()
                ));
            };
            Patch::Array(
                values
                    .iter()
                    .cloned()
                    .map(|v| scalar(p.prop_type, v))
                    .collect::<Result<_, _>>()?,
            )
        }
        Kind::Empty => return Err(l.t("空标记不可编辑", "Empty markers are read-only").into()),
    };
    Ok(PropertyPatch {
        hash: p.hash,
        value,
    })
}
fn read(file: &dbpf::Package, tgi: Tgi) -> Result<PropertyFile, CommandError> {
    let row = file
        .entry(tgi.into())
        .ok_or_else(|| support::invalid("resource.notFound"))?;
    if row.decompressed_size as u64 > package::RESOURCE_DATA_MAX {
        return Err(support::invalid("input.size"));
    }
    PropertyFile::parse(&file.read(row).map_err(support::invalid)?).map_err(support::invalid)
}
impl Browser {
    pub(in crate::ui::shell) fn property_changed(&self, cx: &App) -> bool {
        self.edit
            .as_ref()
            .is_some_and(|d| d.fields.values().any(|v| v.changed(cx)))
    }
}
impl PropertyDraft {
    fn new(id: u64, tgi: Tgi, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let search = field(w, cx, "");
        cx.subscribe(
            &search,
            |s, input, event: &gpui_component::input::InputEvent, cx| {
                if !matches!(event, gpui_component::input::InputEvent::Change) {
                    return;
                }
                let b = &mut s.shell.browser;
                if let Some(d) = b.edit.as_mut().filter(|d| d.search == input) {
                    d.filter(b.props.as_ref(), cx);
                    cx.notify()
                }
            },
        )
        .detach();
        search.update(cx, |input, cx| input.focus(w, cx));
        Self {
            id,
            tgi,
            file: None,
            search,
            page: 0,
            filtered: vec![],
            fields: Default::default(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            closing: false,
            confirm: false,
        }
    }
    fn filter(&mut self, props: Option<&package::PropertyPreviewData>, cx: &App) {
        self.page = 0;
        self.scroll = UniformListScrollHandle::new();
        self.filtered.clear();
        let Some(file) = &self.file else { return };
        let query = val(&self.search, cx).trim().to_lowercase();
        self.filtered
            .extend(file.values.iter().enumerate().filter_map(|(i, prop)| {
                if query.is_empty() {
                    return Some(i);
                }
                let name = entry_at(props, i, prop)
                    .and_then(|e| e.name.as_deref())
                    .unwrap_or("");
                format!("0x{:08x} {} {:?}", prop.hash, name, prop.prop_type)
                    .to_lowercase()
                    .contains(&query)
                    .then_some(i)
            }));
    }
}
fn entry_at<'a>(
    props: Option<&'a package::PropertyPreviewData>,
    i: usize,
    prop: &Property,
) -> Option<&'a package::PropertyPreviewEntry> {
    props?.entries.get(i).filter(|e| e.hash == prop.hash)
}
impl Studio {
    pub(in crate::ui::shell) fn edit_properties(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        if self.shell.working
            || self.shell.browser.edit.is_some()
            || tgi.type_id != sc_properties::PROPERTY_RESOURCE_TYPE
        {
            return;
        }
        // Show the sheet on the click. A late read must never reopen a closed
        // sheet or put one resource's properties into another resource.
        let draft = PropertyDraft::new(id, tgi.clone(), w, cx);
        let ticket = draft.search.entity_id();
        self.shell.browser.edit = Some(draft);
        self.service(
            cx,
            move |a| read(a.package(id)?.as_ref(), tgi),
            move |s, file, cx| {
                let b = &mut s.shell.browser;
                if let Some(d) = b.edit.as_mut().filter(|d| d.search.entity_id() == ticket) {
                    d.file = Some(file);
                    d.filter(b.props.as_ref(), cx);
                }
            },
        )
    }
    pub(in crate::ui::shell) fn edit_row(
        &mut self,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let Some(d) = &mut self.shell.browser.edit else {
            return;
        };
        let Some(p) = d.file.as_ref().and_then(|file| file.values.get(i)) else {
            return;
        };
        if d.confirm || d.closing || matches!(p.kind, Kind::Empty) {
            return;
        }
        d.fields.entry(i).or_insert_with(|| {
            let original = original(p).unwrap_or_default();
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .multi_line(true)
                    .default_value(original.clone())
            });
            cx.subscribe(&input, |_, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify()
            })
            .detach();
            Edit { original, input }
        });
        d.selected = Some(i);
        self.failed = None;
        if !matches!(p.kind, Kind::Scalar(sc_properties::Value::Bool(_))) {
            d.fields[&i].input.update(cx, |v, cx| v.focus(w, cx));
        }
        cx.notify()
    }
    fn exit_property_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.shell.browser.property_changed(cx);
        let Some(d) = &mut self.shell.browser.edit else {
            return;
        };
        if d.closing || (d.file.is_some() && self.shell.working) {
            return;
        }
        if dirty {
            d.confirm = true;
            cx.notify();
        } else {
            self.close_property_sheet(w, cx)
        }
    }
    fn close_property_sheet(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.shell.browser.edit else {
            return;
        };
        if d.closing {
            return;
        }
        self.failed = None;
        self.focus.focus(w);
        if !motion::motion_enabled() {
            self.shell.browser.edit = None;
        } else {
            d.closing = true;
            let ticket = d.search.entity_id();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(140))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.shell
                        .browser
                        .edit
                        .as_ref()
                        .is_some_and(|d| d.search.entity_id() == ticket)
                    {
                        s.shell.browser.edit = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify()
    }
    pub(in crate::ui::shell) fn property_edit_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.shell.page != Page::Packages {
            return false;
        }
        let Some(d) = self.shell.browser.edit.as_mut() else {
            return false;
        };
        let command = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
        if e.keystroke.key == "escape" || (command && e.keystroke.key == "w") {
            if d.confirm {
                d.confirm = false;
                cx.notify();
            } else {
                self.exit_property_edit(w, cx)
            }
            w.prevent_default();
            cx.stop_propagation();
        }
        e.keystroke.key != "f11"
    }
    pub(in crate::ui::shell) fn write_properties(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let l = self.language;
        let b = &self.shell.browser;
        let Some((package_id, tgi)) = b.selected() else {
            return;
        };
        let Some(d) = &b.edit else { return };
        let Some(file) = &d.file else { return };
        if d.confirm || d.closing || self.shell.working {
            return;
        }
        if d.id != package_id || d.tgi != tgi {
            self.failed = Some(
                l.t(
                    "资源已切换，无法导出。",
                    "Resource selection changed. Export stopped.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if !studio_tools::overlay_destination(&path) {
            self.failed = Some(
                l.t(
                    "请另存为游戏数据目录外的新 .package 文件。",
                    "Save a new .package file outside SimCityData.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let mut patches = vec![];
        for (&i, v) in &d.fields {
            if v.changed(cx) {
                let prop = &file.values[i];
                match parse(prop, &val(&v.input, cx), l) {
                    Ok(patch) => patches.push(patch),
                    Err(e) => {
                        self.failed = Some(format!(
                            "{} {:08X} · {e}",
                            l.t("无效属性", "Invalid property"),
                            prop.hash
                        ));
                        cx.notify();
                        return;
                    }
                }
            }
        }
        if patches.is_empty() {
            return;
        }
        self.service(
            cx,
            move |a| {
                a.block_on(package::patch_property_overlay(
                    &a.state,
                    PropertyPatchRequest {
                        package_id,
                        tgi,
                        patches,
                        output_path: path.display().to_string(),
                    },
                ))
            },
            |s, _, _| {
                s.shell.browser.edit = None;
                s.saved = true;
            },
        )
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn smoke_property_input(
        &mut self,
        value: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = self.shell.browser.edit.as_ref().unwrap();
        d.fields[&0]
            .input
            .update(cx, |v, cx| v.set_value(value.to_owned(), w, cx));
    }
    fn export_property_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.shell.browser.edit else {
            return;
        };
        if self.shell.working || d.closing || d.confirm {
            return;
        }
        let ticket = d.search.entity_id();
        let q = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_default(),
            Some("Properties.package"),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = q.await {
                let _ = this.update(cx, |s, cx| {
                    if s.shell
                        .browser
                        .edit
                        .as_ref()
                        .is_some_and(|d| d.search.entity_id() == ticket)
                    {
                        s.write_properties(path, cx)
                    }
                });
            }
        })
        .detach()
    }
}
#[cfg(test)]
mod tests {
    use super::{Kind, Locale, Patch, PropType, Property, original, parse};
    use sc_properties::{PropertyEncoding, Value as V};
    #[test]
    fn typed_property_values_keep_their_shape() {
        let mut p = Property {
            prop_type: PropType::Key,
            hash: 5,
            encoding: PropertyEncoding::default(),
            kind: Kind::Scalar(V::Key(sc_properties::Key {
                instance: 7,
                group: 3,
                type_id: 11,
            })),
        };
        let value = parse(&p, &original(&p).unwrap(), Locale(false))
            .unwrap()
            .value;
        assert!(matches!(
            value,
            Patch::Key {
                instance: 7,
                group: 3,
                type_id: 11
            }
        ));
        p.prop_type = PropType::UInt32;
        p.kind = Kind::Array(vec![V::UInt32(1), V::UInt32(2)]);
        for s in ["[1]", "[1,-1]", "[1,4294967296]", "false"] {
            assert!(parse(&p, s, Locale(false)).is_err())
        }
        assert!(
            matches!(parse(&p,"[2,3]",Locale(true)).unwrap().value,Patch::Array(v) if v.len()==2)
        );
    }
}
