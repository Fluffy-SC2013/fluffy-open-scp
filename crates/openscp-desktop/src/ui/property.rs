use super::*;
use gpui_component::switch::Switch;
use package::{PropertyPatch, PropertyPatchRequest, PropertyPatchValue as Patch};
use sc_properties::{Kind, PropType, Property, PropertyFile};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) struct PropertyDraft {
    file: PropertyFile,
    selected: Option<usize>,
    fields: BTreeMap<usize, Edit>,
    search: Entity<InputState>,
    page: usize,
}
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
impl Studio {
    pub(in crate::ui::shell) fn edit_properties(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        if tgi.type_id != sc_properties::PROPERTY_RESOURCE_TYPE {
            return;
        }
        let search = field(w, cx, "");
        cx.subscribe(
            &search,
            |s, _, _: &gpui_component::input::InputEvent, cx| {
                if let Some(d) = &mut s.shell.browser.edit {
                    d.page = 0;
                    cx.notify()
                }
            },
        )
        .detach();
        self.service(
            cx,
            move |a| read(a.package(id)?.as_ref(), tgi),
            move |s, file, _| {
                s.shell.browser.edit = Some(PropertyDraft {
                    file,
                    search,
                    page: 0,
                    fields: Default::default(),
                    selected: None,
                })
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
        let Some(p) = d.file.values.get(i) else {
            return;
        };
        if matches!(p.kind, Kind::Empty) {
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
        cx.notify()
    }
    fn exit_property_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if !self.shell.browser.property_changed(cx) {
            self.shell.browser.edit = None;
            cx.notify();
            return;
        }
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "放弃尚未导出的属性？",
                "Discard unexported property changes?",
            ),
            None,
            &[
                l.t("继续编辑", "Keep editing"),
                l.t("放弃修改", "Discard changes"),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    s.shell.browser.edit = None;
                    cx.notify()
                });
            }
        })
        .detach()
    }
    pub(in crate::ui::shell) fn write_properties(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let l = self.language;
        let b = &self.shell.browser;
        let Some((package_id, tgi)) = b.selected() else {
            return;
        };
        let Some(d) = &b.edit else { return };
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
                let prop = &d.file.values[i];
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
    pub(super) fn property_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let b = &self.shell.browser;
        let d = b.edit.as_ref().unwrap();
        let l = self.language;
        let changed = b.property_changed(cx);
        let title = row()
            .flex_none()
            .child(ctl(
                "back",
                l.t("返回资源", "Back to resource"),
                false,
                cx,
                |s, w, cx| s.exit_property_edit(w, cx),
            ))
            .child(heading(key(b.selected.as_ref().unwrap())))
            .when(changed, |d| {
                d.child(ctl(
                    "patch",
                    l.t("导出属性包", "Export property overlay"),
                    true,
                    cx,
                    |_, _, cx| {
                        let q = cx.prompt_for_new_path(
                            &std::env::current_dir().unwrap_or_default(),
                            Some("Properties.package"),
                        );
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(path))) = q.await {
                                let _ = this.update(cx, |s, cx| s.write_properties(path, cx));
                            }
                        })
                        .detach()
                    },
                ))
            });
        let mut left = panel(p)
            .w(px(335.))
            .flex_none()
            .child(muted(
                p,
                l.t("按名称、哈希或类型筛选", "Filter name, hash or type"),
            ))
            .child(Input::new(&d.search));
        let query = val(&d.search, cx).trim().to_lowercase();
        let mut list = scroll("property-list");
        let mut count = 0;
        for (i, property) in d.file.values.iter().enumerate() {
            let name = b
                .props
                .as_ref()
                .and_then(|v| v.entries.get(i))
                .filter(|e| e.hash == property.hash)
                .and_then(|v| v.name.as_deref())
                .unwrap_or_default();
            let label = format!(
                "{:08X}   {}   {:?}",
                property.hash, name, property.prop_type
            );
            if !query.is_empty() && !label.to_lowercase().contains(&query) {
                continue;
            }
            if count / 80 == d.page {
                if matches!(property.kind, Kind::Empty) {
                    list = list.child(muted(p, label).truncate().px_2().h(px(32.)).flex_none());
                    count += 1;
                    continue;
                }
                let modified = d.fields.get(&i).is_some_and(|e| e.changed(cx));
                list = list.child(
                    item(
                        ("property", i),
                        d.selected == Some(i),
                        cx,
                        move |s, w, cx| s.edit_row(i, w, cx),
                    )
                    .when(modified, |d| {
                        d.child(div().text_color(rgb(p.brand)).child("●"))
                    })
                    .child(div().truncate().child(label)),
                );
            }
            count += 1;
        }
        let page = d.page;
        left = left.child(list).child(
            row()
                .when(page > 0, |d| {
                    d.child(ctl("prev", "‹", false, cx, move |s, _, cx| {
                        if let Some(d) = &mut s.shell.browser.edit {
                            d.page = page - 1;
                            cx.notify()
                        }
                    }))
                })
                .child(muted(
                    p,
                    format!("{} / {}", page + 1, count.div_ceil(80).max(1)),
                ))
                .when(count > (page + 1) * 80, |d| {
                    d.child(ctl("next", "›", false, cx, move |s, _, cx| {
                        if let Some(d) = &mut s.shell.browser.edit {
                            d.page = page + 1;
                            cx.notify()
                        }
                    }))
                }),
        );
        let mut right = panel(p).flex_1();
        if let Some(i) = d.selected {
            let prop = &d.file.values[i];
            let edit = &d.fields[&i];
            let input = edit.input.clone();
            let original = edit.original.clone();
            let mut top = row().child(heading(format!(
                "{:08X}    {:?}",
                prop.hash, prop.prop_type
            )));
            if let Kind::Array(v) = &prop.kind {
                top = top.child(muted(
                    p,
                    format!("{} {}", l.t("固定长度", "Fixed length"), v.len()),
                ))
            }
            if edit.changed(cx) && !self.shell.working {
                top = top.child(ctl(
                    "reset",
                    l.t("恢复原值", "Reset"),
                    false,
                    cx,
                    move |_, w, cx| input.update(cx, |v, cx| v.set_value(original.clone(), w, cx)),
                ))
            }
            right = right.child(top);
            if matches!(prop.kind, Kind::Scalar(sc_properties::Value::Bool(_))) {
                let input = edit.input.clone();
                right = right.child(
                    Switch::new("property-switch")
                        .checked(val(&input, cx) == "true")
                        .label(l.t("启用", "Enabled"))
                        .on_click(cx.listener(move |s, checked: &bool, w, cx| {
                            if !s.shell.working {
                                input.update(cx, |v, cx| v.set_value(checked.to_string(), w, cx))
                            }
                        })),
                )
            } else {
                right = right.child(
                    div().flex_1().min_h_0().child(
                        Input::new(&edit.input)
                            .h_full()
                            .disabled(self.shell.working),
                    ),
                )
            }
        } else {
            right = right.child(muted(
                p,
                l.t(
                    "选择属性进行编辑。原始包保持只读。",
                    "Select a property to edit. The source package stays read-only.",
                ),
            ))
        }
        stack().flex_1().gap_3().child(title).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap_2()
                .child(left)
                .child(right),
        )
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
