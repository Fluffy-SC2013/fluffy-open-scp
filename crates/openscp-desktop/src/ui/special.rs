//! Native project editors sharing the same revisioned services as Actions.
use super::*;
use forms::Form;
use serde_json::{Value, json};
#[path = "numeric.rs"]
mod numeric;
#[path = "road.rs"]
pub(super) mod road;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Road,
    Numeric,
}
impl Kind {
    pub fn for_type(kind: &str) -> Option<Self> {
        match kind {
            "road" => Some(Self::Road),
            "numeric_tuning" => Some(Self::Numeric),
            _ => None,
        }
    }
    fn read(self) -> &'static str {
        match self {
            Self::Road => "road-project-read",
            Self::Numeric => "numeric-project-read",
        }
    }
    fn save(self) -> &'static str {
        match self {
            Self::Road => "road-project-save",
            Self::Numeric => "numeric-project-save",
        }
    }
}
pub(super) struct Desk {
    project: String,
    kind: Kind,
    data: Value,
    pub form: Form,
    row: usize,
    strip: usize,
    road: road::Workbench,
    modified: bool,
    add: Option<(Entity<InputState>, Entity<InputState>)>,
    raw: bool,
}
fn current(s: &mut Studio) -> &mut Desk {
    s.shell
        .flow
        .special
        .as_mut()
        .expect("active project editor")
}
fn form(s: &mut Studio) -> &mut Form {
    &mut current(s).form
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn call(
    a: &Services,
    project: &str,
    action: &str,
    payload: Value,
    l: Locale,
) -> Result<Value, CommandError> {
    a.block_on(code_flow(
        &a.state,
        FlowRequest {
            project: project.to_owned(),
            action: action.into(),
            payload,
        },
    ))
    .map_err(|mut e| {
        let message = match e.message.as_str() {
            "road_manifest_revision_conflict" => Some(l.t(
                "道路项目已被修改，请重新加载。",
                "Road project changed. Reload to continue.",
            )),
            "road_schema_invalid" => Some(l.t(
                "请检查道路名称和断面尺寸。",
                "Check the road title and strip widths.",
            )),
            "road_unit_cost_invalid" => {
                Some(l.t("造价不能小于零。", "Unit cost cannot be negative."))
            }
            msg => msg
                .strip_prefix("numericStudio.errors.")
                .and_then(|k| numeric_labels::numeric_label(k, l)),
        };
        if let Some(msg) = message {
            e.message = format!("{msg} · {}", e.message)
        }
        e
    })
}
impl Desk {
    fn new(
        project: String,
        kind: Kind,
        mut data: Value,
        index: Option<usize>,
    ) -> Result<Self, CommandError> {
        let legacy = kind == Kind::Road && data["schema"]["format"] == "openscp.road-asset/1";
        let row = match kind {
            Kind::Road => road::read(&mut data, index)?,
            Kind::Numeric => index
                .unwrap_or(0)
                .min(array(&data["assets"]).len().saturating_sub(1)),
        };
        let mut d = Self {
            project,
            kind,
            row,
            data,
            form: Form::default(),
            strip: 0,
            road: road::Workbench::new(legacy),
            modified: false,
            add: None,
            raw: false,
        };
        d.reset();
        Ok(d)
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.modified
            || self.road.field_error(Locale(false)).is_some()
            || self.form.changed(cx)
            || self
                .add
                .as_ref()
                .is_some_and(|(a, b)| !val(a, cx).is_empty() || !val(b, cx).is_empty())
    }
    fn reset(&mut self) {
        self.road.reset_fields();
        self.form = Form::new(match self.kind {
            Kind::Road => self.road_fields(),
            Kind::Numeric => self.numeric_fields(),
        });
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        if let Some(problem) = self.road.field_error(l) {
            return Err(problem.to_owned());
        }
        self.form.flush(cx, l)?;
        if self.form.changed(cx) {
            match self.kind {
                Kind::Road => self.flush_road()?,
                Kind::Numeric => self.flush_numeric(l)?,
            }
            self.modified = true;
            self.reset()
        }
        Ok(())
    }
    fn payload(&self) -> Value {
        match self.kind {
            Kind::Road => self.road_payload(),
            Kind::Numeric => {
                json!({"documentRevision":self.data["documentRevision"],"assets":array(&self.data["assets"]).iter().map(|v|json!({"id":v["id"],"name":v["name"],"edits":v["edits"]})).collect::<Vec<_>>()})
            }
        }
    }
}
impl Studio {
    pub(super) fn load_special(&mut self, project: String, kind: Kind, cx: &mut Context<Self>) {
        let l = self.language;
        self.read_service(
            cx,
            move |a| {
                let data = call(a, &project, kind.read(), json!({}), l)?;
                let mut d = Desk::new(project, kind, data, None)?;
                if kind == Kind::Road {
                    d.road_thumbnails(a, l);
                }
                Ok(d)
            },
            |s, d, _| s.shell.flow.special = Some(d),
        )
    }
    fn edit_special(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Desk, Locale) -> Result<(), String>,
    ) {
        if self.shell.working || self.shell.flow.special.is_none() {
            return;
        }
        let l = self.language;
        let d = current(self);
        let result = d.flush(cx, l).and_then(|_| act(d, l));
        if result.is_ok() {
            d.reset()
        }
        self.failed = result.err();
        self.saved = false;
        cx.notify()
    }
    pub(super) fn save_special(&mut self, cx: &mut Context<Self>) {
        self.save_special_then(cx, None)
    }
    fn save_special_then(&mut self, cx: &mut Context<Self>, page: Option<road::Tab>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = current(self);
        if let Err(e) = d.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        if !d.modified {
            if let Some(tab) = page {
                d.road.tab = tab;
                cx.notify();
            }
            return;
        }
        let project = d.project.clone();
        let (kind, payload, row) = (d.kind, d.payload(), d.row);
        self.service(
            cx,
            move |a| {
                let data = call(a, &project, kind.save(), payload, l)?;
                Desk::new(project, kind, data, Some(row))
            },
            move |s, mut ready, _| {
                if ready.kind == Kind::Road {
                    let old = current(s);
                    ready.strip = old.strip;
                    ready.road = std::mem::take(&mut old.road);
                    if let Some(tab) = page {
                        ready.road.tab = tab;
                    }
                    ready.reset();
                }
                ready.add = current(s).add.take();
                s.shell.flow.special = Some(ready);
                s.saved = true;
            },
        )
    }
    pub(super) fn special_view(&self, p: Palette, cx: &Context<Self>, top: Div) -> Div {
        let d = self.shell.flow.special.as_ref().unwrap();
        let l = self.language;
        if matches!(d.kind, Kind::Road) {
            return stack().flex_1().min_h_0().child(top).child(d.road_view(
                p,
                cx,
                self.shell.working,
            ));
        }
        let top = top
            .child(ctl(
                "reload-tool",
                l.t("重新加载", "Reload"),
                false,
                cx,
                |s, w, cx| s.discard_flow(w, cx),
            ))
            .when(d.modified || d.form.changed(cx), |v| {
                v.child(ctl(
                    "save-tool",
                    l.t("保存项目", "Save project"),
                    true,
                    cx,
                    |s, _, cx| s.save_special(cx),
                ))
            });
        let body = match d.kind {
            Kind::Road => d.road_view(p, cx, self.shell.working),
            Kind::Numeric => d.numeric_view(p, cx, self.shell.working),
        };
        stack().flex_1().min_h_0().gap_2().child(top).child(body)
    }
}

impl Studio {
    fn remove_member(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = current(self);
        let stamp = (d.project.clone(), d.kind, d.row);
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "从当前项目移除这项资产？",
                "Remove this asset from the project?",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("移除", "Remove")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    if !s.shell.flow.special.as_ref().is_some_and(|d| {
                        d.project == stamp.0 && d.kind == stamp.1 && d.row == stamp.2
                    }) {
                        return;
                    }
                    match stamp.1 {
                        Kind::Road => s.change_road_series(road::RoadAction::Remove, cx),
                        Kind::Numeric => s.edit_special(cx, |d, _| {
                            let a = d.data["assets"].as_array_mut().unwrap();
                            if d.row < a.len() {
                                a.remove(d.row);
                                d.row = d.row.min(a.len().saturating_sub(1));
                                d.modified = true
                            }
                            Ok(())
                        }),
                    }
                });
            }
        })
        .detach()
    }
}
