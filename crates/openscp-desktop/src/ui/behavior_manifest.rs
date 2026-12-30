//! Mirrors PackageProjectForm.vue: readManifest, setStringField,
//! resetAdvanced and save(). The workspace command owns revision checks.
use super::*;
const KEYS: [&str; 4] = ["name", "version", "description", "author"];
#[derive(Default)]
pub(in super::super) struct Manifest {
    source: Value,
    revision: String,
    form: Option<[Entity<InputState>; 4]>,
    raw: Option<Entity<InputState>>,
    snapshot: Value,
    initial: String,
}
pub(in super::super) fn read(
    a: &Services,
    project: &str,
) -> Result<CodeTextDocument, CommandError> {
    a.block_on(code_read_text(
        &a.state,
        CodePathRequest {
            project: project.to_string(),
            relative_path: "package.json".into(),
        },
    ))
}
impl Manifest {
    pub(in super::super) fn accept(&mut self, doc: CodeTextDocument) -> Value {
        let value = serde_json::from_str::<Value>(&doc.content).unwrap_or_default();
        self.source = value.clone();
        self.snapshot = value.clone();
        self.revision = doc.revision;
        value
    }
    fn form_values(&self, cx: &App) -> Value {
        let mut next = self.snapshot.clone();
        if let Some(form) = &self.form {
            for (input, k) in form.iter().zip(KEYS) {
                let text = val(input, cx);
                if next[k].as_str().unwrap_or_default() != text {
                    next[k] = json!(text);
                }
            }
        }
        next
    }
    pub(super) fn dirty(&self, cx: &App) -> bool {
        self.raw
            .as_ref()
            .is_some_and(|raw| val(raw, cx) != self.initial)
            || self.form.as_ref().is_some_and(|inputs| {
                inputs
                    .iter()
                    .zip(KEYS)
                    .any(|(v, k)| val(v, cx) != self.source[k].as_str().unwrap_or_default())
            })
    }
    pub(in super::super) fn request(
        &self,
        project: &str,
        l: Locale,
        cx: &App,
    ) -> Result<Option<CodeWriteTextRequest>, String> {
        if !self.dirty(cx) {
            return Ok(None);
        }
        let next = if let Some(raw) = &self.raw
            && val(raw, cx) != self.initial
        {
            serde_json::from_str::<Value>(&val(raw, cx)).map_err(|e| {
                format!("{}  {e}", l.t("清单 JSON 无效。", "Invalid manifest JSON."))
            })?
        } else {
            self.form_values(cx)
        };
        if !next.is_object() {
            return Err(l
                .t(
                    "清单必须是 JSON 对象。",
                    "The manifest must be a JSON object.",
                )
                .into());
        }
        if self.revision.is_empty() {
            return Err(l
                .t("请重新加载项目清单。", "Reload the project manifest.")
                .into());
        }
        Ok(Some(CodeWriteTextRequest {
            project: project.to_owned(),
            relative_path: "package.json".into(),
            expected_revision: Some(self.revision.clone()),
            content: serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?,
        }))
    }
    pub(super) fn enter(&mut self, section: Section, w: &mut Window, cx: &mut Context<Studio>) {
        if self.revision.is_empty() {
            return;
        }
        if section == Section::Basic {
            if self.form.is_none() {
                self.form = Some(KEYS.map(|k| {
                    field(
                        w,
                        cx,
                        self.snapshot[k].as_str().unwrap_or_default().to_owned(),
                    )
                }));
            }
        } else if section == Section::Advanced {
            self.reset(w, cx)
        }
    }
    fn reset(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        let text = serde_json::to_string_pretty(&self.form_values(cx)).unwrap_or_default();
        self.initial = text.clone();
        self.raw = Some(cx.new(|cx| {
            InputState::new(w, cx)
                .code_editor("json")
                .line_number(true)
                .soft_wrap(false)
                .default_value(text)
        }));
    }
    pub(in super::super) fn saved(&mut self, doc: CodeTextDocument, cx: &App) -> Value {
        if self
            .raw
            .as_ref()
            .is_some_and(|raw| val(raw, cx) != self.initial)
        {
            self.form = None;
        }
        let value = self.accept(doc);
        if let Some(raw) = &self.raw {
            self.initial = val(raw, cx);
        }
        value
    }
    pub(super) fn current(&self, cx: &App) -> Value {
        self.raw
            .as_ref()
            .filter(|raw| val(raw, cx) != self.initial)
            .and_then(|raw| serde_json::from_str(&val(raw, cx)).ok())
            .unwrap_or_else(|| self.form_values(cx))
    }
    pub(super) fn view(&self, section: Section, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut form = stack().flex_none().gap_3();
        if section == Section::Basic
            && let Some(inputs) = &self.form
        {
            form = form.child(muted(
                p,
                l.t(
                    "项目清单字段写入 package.json，结构性字段只读。",
                    "These fields are stored in package.json. Structural fields are read-only.",
                ),
            ));
            let labels = [
                l.t("项目名称（必填）", "Project name (required)"),
                l.t("版本（必填）", "Version (required)"),
                l.t("描述（必填）", "Description (required)"),
                l.t("作者（必填）", "Author (required)"),
            ];
            let entry = |i: usize| {
                stack()
                    .flex_1()
                    .gap_1()
                    .child(muted(p, labels[i]))
                    .child(Input::new(&inputs[i]).w_full())
            };
            form = form
                .child(
                    row()
                        .h(px(58.))
                        .flex_none()
                        .gap_2()
                        .child(entry(0))
                        .child(entry(1)),
                )
                .child(row().h(px(58.)).flex_none().child(entry(2)))
                .child(
                    row()
                        .h(px(58.))
                        .flex_none()
                        .child(entry(3))
                        .child(div().flex_1()),
                );
            let mut structural = row()
                .flex_wrap()
                .gap_3()
                .border_t_1()
                .border_color(rgb(p.line))
                .pt_2();
            for (key, label) in [
                ("mod_type", l.t("模组类型", "Mod type")),
                ("format", l.t("清单格式", "Manifest format")),
                ("manifest_version", l.t("清单版本", "Manifest version")),
            ] {
                let v = &self.snapshot[key];
                structural = structural.child(
                    stack().gap_1().child(muted(p, label)).child(
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string()),
                    ),
                );
            }
            return form.child(structural);
        }
        if section == Section::Advanced
            && let Some(raw) = self.raw.as_ref()
        {
            return form
                .child(muted(
                    p,
                    l.t(
                        "直接编辑 package.json 原文，保存时校验 JSON 语法。",
                        "Edit package.json directly. JSON syntax is checked when saving.",
                    ),
                ))
                .child(
                    row()
                        .justify_between()
                        .child(heading(l.t("package.json 原文", "package.json source")))
                        .child(
                            ctl(
                                "asset-json-reset",
                                l.t("还原为当前清单", "Reset to current manifest"),
                                false,
                                cx,
                                |s, w, cx| {
                                    if let Some(b) = s.shell.flow.behavior.as_mut() {
                                        b.assets.manifest.reset(w, cx);
                                        cx.notify()
                                    }
                                },
                            )
                            .debug_selector(|| "asset-json-reset".into()),
                        ),
                )
                .child(Input::new(raw).w_full().h(px(410.)));
        }
        form.child(muted(
            p,
            l.t("无法加载项目清单。", "Unable to load the project manifest."),
        ))
    }
}

#[cfg(all(test, feature = "overview-tests"))]
pub(super) fn test_field(b: &Behaviors, index: usize) -> Entity<InputState> {
    if index < 4 {
        b.assets.manifest.form.as_ref().unwrap()[index].clone()
    } else {
        b.assets.manifest.raw.as_ref().unwrap().clone()
    }
}
