use super::*;
use numeric_labels::numeric_label as label;

fn validate(v: &Value, fields: &[Value], l: Locale) -> Result<Value, String> {
    let mut edits = json!({});
    for f in fields {
        let id = text(&f["id"]);
        let Some(n) = v[id].as_f64() else {
            return Err(label("value", l).unwrap().into());
        };
        if Some(n) == f["original"].as_f64() {
            continue;
        }
        if n.fract() != 0.
            || n < f["minimum"].as_f64().unwrap_or_default()
            || n > f["maximum"].as_f64().unwrap_or_default()
        {
            return Err(format!(
                "{} · {}",
                label(id, l).unwrap_or(id),
                label("value", l).unwrap()
            ));
        }
        edits[id] = json!(n)
    }
    let jobs = ["jobsW1", "jobsW2", "jobsW3"];
    if jobs.iter().all(|id| v[id].is_number())
        && (jobs.iter().any(|id| edits.get(*id).is_some()) || edits.get("minimumWorkers").is_some())
    {
        let total = jobs.iter().map(|id| v[id].as_f64().unwrap()).sum::<f64>();
        if total > 100000. || v["minimumWorkers"].as_f64().is_some_and(|min| min > total) {
            return Err(label("jobs", l).unwrap().into());
        }
    }
    Ok(edits)
}
impl Desk {
    pub(super) fn numeric_fields(&self) -> Value {
        let a = &self.data["assets"][self.row];
        if a.is_null() {
            return json!({});
        }
        let mut values = json!({"name":a["name"]});
        for f in array(&a["fields"]) {
            let id = text(&f["id"]);
            values[id] = a["edits"].get(id).unwrap_or(&f["original"]).clone()
        }
        values
    }
    pub(super) fn flush_numeric(&mut self, l: Locale) -> Result<(), String> {
        let a = &mut self.data["assets"][self.row];
        let edited = validate(&self.form.value, array(&a["fields"]), l)?;
        a["name"] = self.form.value["name"].clone();
        a["edits"] = edited;
        Ok(())
    }
    pub(super) fn numeric_view(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let assets = array(&self.data["assets"]);
        let mut list = scroll("numeric-list");
        for (i, asset) in assets.iter().enumerate() {
            list = list.child(
                item(("n-asset", i), i == self.row, cx, move |s, _, cx| {
                    s.edit_special(cx, |d, _| {
                        d.raw = false;
                        d.row = i;
                        Ok(())
                    })
                })
                .h(px(54.))
                .child(
                    stack()
                        .min_w_0()
                        .child(div().truncate().child(text(&asset["name"]).to_string()))
                        .child(muted(p, text(&asset["input"]).to_string()).truncate()),
                ),
            )
        }
        let mut left = panel(p)
            .w(px(260.))
            .flex_none()
            .min_h_0()
            .child(heading(l.t("数值资产", "Numeric assets")));
        if let Some((tgi, name)) = &self.add {
            left = left
                .child(muted(p, l.t("资源 TGI", "Resource TGI")))
                .child(Input::new(tgi).disabled(busy))
                .child(muted(p, l.t("资产名称（可选）", "Asset name (optional)")))
                .child(Input::new(name).disabled(busy))
                .child(
                    row()
                        .flex_wrap()
                        .child(ctl(
                            "add-tgi",
                            l.t("识别并添加", "Resolve and add"),
                            true,
                            cx,
                            |s, _, cx| s.numeric_update(false, cx),
                        ))
                        .child(ctl(
                            "cancel-add",
                            l.t("取消", "Cancel"),
                            false,
                            cx,
                            |s, _, cx| {
                                if !s.shell.working {
                                    current(s).add = None;
                                    cx.notify()
                                }
                            },
                        )),
                )
        } else {
            left = left.child(ctl(
                "new-tgi",
                l.t("添加数值资产", "Add numeric asset"),
                true,
                cx,
                |s, w, cx| s.numeric_begin("", "", w, cx),
            ))
        }
        left = left.child(list);
        let mut layout = div().flex().gap_2().min_h_0().flex_1().child(left);
        let Some(a) = assets.get(self.row) else {
            return layout.child(panel(p).flex_1().child(heading(l.t("添加第一个数值资产","Add your first asset"))).child(muted(p,l.t("粘贴从源文件解析中复制的 Property TGI，读取当前游戏目录和配套模拟脚本。","Paste a Property TGI from the package browser to resolve it in the selected installation and its simulation scripts."))));
        };
        let mut main = panel(p)
            .flex_1()
            .min_w_0()
            .child(heading(text(&a["name"]).to_owned()).truncate())
            .child(muted(
                p,
                format!("{}  →  {}", text(&a["input"]), text(&a["core"])),
            ))
            .child(
                row()
                    .flex_wrap()
                    .child(ctl(
                        "refresh-asset",
                        l.t("刷新来源", "Refresh source"),
                        false,
                        cx,
                        |s, _, cx| s.numeric_update(true, cx),
                    ))
                    .child(ctl(
                        "raw-asset",
                        l.t("原始数值", "Raw values"),
                        self.raw,
                        cx,
                        |s, _, cx| {
                            current(s).raw = !current(s).raw;
                            cx.notify()
                        },
                    ))
                    .child(ctl(
                        "remove-asset",
                        l.t("移除", "Remove"),
                        false,
                        cx,
                        |s, w, cx| s.remove_member(w, cx),
                    )),
            );
        let mut fields = scroll("numeric-status");
        if self.raw {
            let info = &a["resourceInfo"];
            fields = fields.child(muted(
                p,
                l.t(
                    "原始属性只读，不会写入修改。",
                    "Raw properties are read-only.",
                ),
            ));
            for prop in array(&info["properties"]) {
                fields = fields.child(
                    stack()
                        .gap_1()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .child(div().child(format!(
                            "{}   {}   {}",
                            text(&prop["hash"]),
                            text(&prop["type"]),
                            prop["value"]
                        )))
                        .child(muted(p, text(&prop["owner"]).to_owned())),
                )
            }
        } else {
            let mut previous = "";
            for (i, f) in array(&a["fields"]).iter().enumerate() {
                let group = text(&f["group"]);
                if group != previous {
                    previous = group;
                    fields =
                        fields.child(heading(label(group, l).unwrap_or(group).to_string()).mt_2())
                }
                let id = text(&f["id"]).to_owned();
                let original = f["original"].clone();
                let key = id.clone();
                let changed = original.as_f64() != self.form.value[&id].as_f64();
                fields = fields.child(
                    row()
                        .flex_none()
                        .child(
                            item(("field-details", i), changed, cx, move |s, w, cx| {
                                if !s.shell.working {
                                    s.failed = form(s).select(format!("/{key}"), w, cx, l).err();
                                    cx.notify()
                                }
                            })
                            .flex_1()
                            .h(px(68.))
                            .child(
                                stack()
                                    .min_w_0()
                                    .child(div().truncate().child(format!(
                                        "{}   {}",
                                        label(&id, l).unwrap_or(&id),
                                        self.form.value[&id]
                                    )))
                                    .child(
                                        muted(
                                            p,
                                            format!(
                                                "{}   {}    ·    {} – {}",
                                                l.t("原值", "Original"),
                                                original,
                                                f["minimum"],
                                                f["maximum"]
                                            ),
                                        )
                                        .truncate(),
                                    )
                                    .child(
                                        muted(
                                            p,
                                            format!(
                                                "0x{:08X}   {}",
                                                f["hash"].as_u64().unwrap_or_default(),
                                                text(&f["owner"])
                                            ),
                                        )
                                        .truncate(),
                                    ),
                            ),
                        )
                        .when(changed, |v| {
                            v.child(ctl(
                                ("reset", i),
                                l.t("还原", "Reset"),
                                false,
                                cx,
                                move |s, _, cx| {
                                    if !s.shell.working {
                                        let form = form(s);
                                        if let Err(error) = form.flush(cx, l) {
                                            s.failed = Some(error)
                                        } else {
                                            form.replace(&format!("/{id}"), original.clone())
                                        }
                                        cx.notify()
                                    }
                                },
                            ))
                        }),
                )
            }
            if array(&a["fields"]).is_empty() {
                fields = fields.child(muted(
                    p,
                    l.t("已读取，只读资源", "Loaded read-only resource"),
                ))
            }
            for pending in array(&a["pendingFields"]) {
                let id = text(&pending["id"]);
                fields = fields.child(muted(
                    p,
                    format!(
                        "{}  ·  {}",
                        label(id, l).unwrap_or(id),
                        l.t("只读", "Read only")
                    ),
                ))
            }
        }
        main = main.child(fields);
        layout = layout.child(main);
        layout.child(
            panel(p)
                .w(px(300.))
                .flex_none()
                .child(heading(l.t("参数设置", "Parameters")))
                .child(self.form.show(p, cx, form, busy)),
        )
    }
}
impl Studio {
    pub(in crate::ui::shell) fn numeric_begin(
        &mut self,
        tgi: &str,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let tgi = field(w, cx, tgi.to_owned());
        let name = field(w, cx, name.to_owned());
        tgi.update(cx, |v, cx| v.focus(w, cx));
        current(self).add = Some((tgi, name));
        cx.notify()
    }
    pub(in crate::ui::shell) fn numeric_update(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = current(self);
        if let Err(error) = d.flush(cx, l) {
            self.failed = Some(error);
            cx.notify();
            return;
        }
        let (action, mut args, index) = if refresh {
            (
                "numeric-asset-refresh",
                json!({"id":d.data["assets"][d.row]["id"]}),
                d.row,
            )
        } else {
            let Some((tgi, name)) = &d.add else { return };
            let tgi = val(tgi, cx).trim().to_ascii_uppercase();
            if tgi.len() != 26
                || !tgi.starts_with("00B1B104:")
                || !tgi
                    .split(':')
                    .all(|s| s.len() == 8 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            {
                self.failed = Some(label("tgi", l).unwrap().into());
                cx.notify();
                return;
            }
            (
                "numeric-asset-add",
                json!({"tgi":tgi,"name":val(name,cx)}),
                array(&d.data["assets"]).len(),
            )
        };
        let project = d.project.clone();
        let dirty = d.modified;
        let payload = d.payload();
        self.service(
            cx,
            move |a| {
                let state = if dirty {
                    call(a, &project, Kind::Numeric.save(), payload, l)?
                } else {
                    payload
                };
                args["documentRevision"] = state["documentRevision"].clone();
                match call(a, &project, action, args, l) {
                    Ok(view) => Ok((Desk::new(project, Kind::Numeric, view, Some(index))?, None)),
                    Err(e) if dirty => Ok((
                        Desk::new(project, Kind::Numeric, state, Some(index))?,
                        Some(e),
                    )),
                    Err(e) => Err(e),
                }
            },
            move |s, (mut d, failure), _| {
                if refresh || failure.is_some() {
                    d.add = current(s).add.take()
                }
                s.shell.flow.special = Some(d);
                s.failed = failure.map(error_text)
            },
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Locale, json, validate};
    #[test]
    fn changed_jobs_must_cover_minimum_while_untouched_source_is_preserved() {
        let fields = ["jobsW1", "jobsW2", "jobsW3", "minimumWorkers"]
            .map(|id| json!({"id":id,"original":10,"minimum":0,"maximum":100000}));
        let mut data = json!({"jobsW1":10,"jobsW2":10,"jobsW3":10,"minimumWorkers":10});
        assert_eq!(validate(&data, &fields, Locale(false)).unwrap(), json!({}));
        data["minimumWorkers"] = json!(31);
        assert!(validate(&data, &fields, Locale(false)).is_err());
        data["jobsW2"] = json!(11);
        assert_eq!(
            validate(&data, &fields, Locale(true)).unwrap()["jobsW2"],
            11.
        );
        data["jobsW2"] = json!(20.5);
        assert!(validate(&data, &fields, Locale(true)).is_err())
    }
}
