use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use packages::studio_scene::{Lens, Source, Stage, View};
use serde_json::{Value, json};
use service::city_camera;
use studio_tools::scope::menu;
use support::invalid;
#[path = "camera_workbench.rs"]
mod workbench;
use workbench::*;
#[path = "camera_samples.rs"]
mod samples;
use samples::*;

struct Curve {
    instance: u32,
    hash: u32,
    inherited: bool,
    was_override: bool,
    override_value: bool,
    reflected: String,
    source: Vec<f32>,
    saved: String,
    value: Entity<InputState>,
}
struct EditorForm {
    source_path: String,
    revision: String,
    curves: Vec<Curve>,
    strength: Entity<SliderState>,
    saved_strength: f32,
    autos: std::collections::HashMap<u32, [f32; 11]>,
    instance: u32,
    selected: u32,
    sample: Option<usize>,
    chart: FocusHandle,
    preview: FocusHandle,
    precise: Entity<InputState>,
    precise_value: Option<(u32, u32, usize, u32)>,
    batch: bool,

    drag: Option<Drag>,
    pose: Pose,
    base_strength: f32,
}
#[derive(Default)]
pub(super) struct CameraDesk {
    pending: Option<Value>,
    project: Option<String>,
    document_revision: Value,
    form: Option<EditorForm>,
    output: Option<String>,
    stage: Stage,
    cached: Option<String>,
    restore_pose: bool,
}
fn samples_text(values: &[f32]) -> String {
    values
        .iter()
        .map(f32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
fn parse(text: &str) -> Option<Vec<f32>> {
    let trimmed = text.trim();
    if trimmed.starts_with([',', '，']) || trimmed.ends_with([',', '，']) {
        return None;
    }
    let samples: Vec<_> = trimmed
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '，')
        .filter(|s| !s.is_empty())
        .take(1025)
        .map(|s| s.parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()?;
    (1..=1024).contains(&samples.len()).then_some(samples)
}
fn title(hash: u32, l: Locale) -> String {
    match hash {
        0x00fc5228 => l.t("镜头距离", "Zoom distance (m)"),
        0x00fc6857 => l.t("视野角 (°)", "Field of view (°)"),
        0x00fc7047 => l.t("近裁剪面 (m)", "Near clip (m)"),
        0x00fc704c => l.t("远裁剪面 (m)", "Far clip (m)"),
        0x00fc71fc => l.t("最小俯角 (°)", "Minimum pitch (°)"),
        0x00fc7205 => l.t("最大俯角 (°)", "Maximum pitch (°)"),
        0x00fc78e7 => l.t("朝向 (°)", "Heading (°)"),
        0x0d2d0452 => l.t("对焦模式", "Focus mode"),
        0x0e9ffe89 => l.t("对焦距离（米）", "Focus distance (m)"),
        0x0e9ffe8a => l.t("清晰范围半径（米）", "Sharp radius (m)"),
        0x0e9ffe8b => l.t("近处虚化过渡（米）", "Near blur ramp (m)"),
        0x0e9ffe8c => l.t("远处虚化过渡（米）", "Far blur ramp (m)"),
        _ => return format!("{hash:08X}"),
    }
    .into()
}
impl CameraDesk {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(super) fn smoke_edit(&self, w: &mut Window, cx: &mut Context<Studio>) {
        let form = self.form.as_ref().unwrap();
        assert!(!form.curves.is_empty());
        form.strength.update(cx, |v, cx| v.set_value(0.375, w, cx));
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(super) fn awaiting_form(&self) -> bool {
        self.pending.is_some()
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.form.as_ref().is_some_and(|f| {
            f.strength.read(cx).value().start() != f.saved_strength
                || f.curves.iter().any(|c| c.dirty(cx))
        })
    }
    fn payload(&self, l: Locale, cx: &App) -> Result<Value, String> {
        let form = self
            .form
            .as_ref()
            .ok_or_else(|| l.t("未选择相机来源", "No camera source").to_owned())?;
        let mut edits = vec![];
        for c in &form.curves {
            if c.inherited && !c.overridden(cx) {
                continue;
            }
            let values = parse(&val(&c.value, cx))
                .filter(|v| valid(c.hash, v))
                .ok_or_else(|| {
                    format!(
                        "{} · {}",
                        title(c.hash, l),
                        l.t("请检查数值范围与顺序", "Check sample range and order")
                    )
                })?;
            if c.inherited || values != c.source {
                edits.push(json!({"instance":c.instance,"hash":c.hash,"samples":values}))
            }
        }
        let strength = form.strength.read(cx).value().start();
        Ok(
            json!({"documentRevision":self.document_revision,"sourcePath":form.source_path,"revision":form.revision,"edits":edits,"motionStrength":(strength!=form.base_strength).then_some(strength)}),
        )
    }
}
impl Studio {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(super) fn studio_effect_state(
        &mut self,
        state: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match state {
            "filter-base" => self.filter_command(super::filters::Operation::Select(1), cx),
            "filter-sources" => self.open_filter_settings(w, cx),
            "road-info" | "road-pack" | "road-list" | "road-menu" => {
                self.studio_road_state(state, cx)
            }
            "camera-batch" | "camera-focus" => {
                let f = self
                    .shell
                    .camera
                    .form
                    .as_mut()
                    .expect("camera editor was not loaded");
                if state == "camera-batch" {
                    f.batch = true;
                } else {
                    let c = f.curve(MODE).expect("camera focus mode");
                    c.value.update(cx, |v, cx| v.set_value("2", w, cx));
                }
                cx.notify();
            }
            _ => panic!("Unknown studio effect state {state}"),
        }
    }
    pub(super) fn camera_packages_changed(&mut self, cx: &mut Context<Self>) {
        let path = self
            .editor_packages()
            .iter()
            .find(|path| path.to_ascii_lowercase().ends_with("simcity_app.package"))
            .cloned();
        self.shell.camera.cached = path.clone();
        self.shell.camera.stage.reset(cx);
        if let Some(path) = path
            && self.shell.camera.form.is_none()
            && !self.shell.working
        {
            self.read_camera(path, cx);
        }
    }
    pub(super) fn mount_camera(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.shell.camera.form {
            f.reflect_point(w, cx);
        }

        let Some(value) = self.shell.camera.pending.take() else {
            return;
        };
        let camera = &mut self.shell.camera;
        if let Some(path) = value["cached"].as_str() {
            camera.cached = Some(path.into());
        }
        camera.document_revision = value["documentRevision"].clone();
        let previous = camera
            .form
            .take()
            .filter(|_| std::mem::take(&mut camera.restore_pose));
        camera.output = None;
        let source = &value["source"];
        let Some(profiles) = source["profiles"].as_array() else {
            return;
        };
        let mut curves = vec![];
        for profile in profiles {
            let instance = &profile["instance"];
            for c in profile["curves"].as_array().into_iter().flatten() {
                let hash = &c["hash"];
                let saved = value["edits"].as_array().and_then(|entries| {
                    entries
                        .iter()
                        .find(|e| e["instance"] == *instance && e["hash"] == *hash)
                });
                let source: Vec<f32> =
                    serde_json::from_value(c["samples"].clone()).unwrap_or_default();
                let samples = saved
                    .and_then(|e| serde_json::from_value::<Vec<f32>>(e["samples"].clone()).ok())
                    .unwrap_or_else(|| source.clone());
                let was_override = saved.is_some() && c["inherited"] == true;
                let saved = samples_text(&samples);
                let input = if hash.as_u64().is_some_and(|id| id < u64::from(MODE)) {
                    cx.new(|cx| {
                        InputState::new(w, cx)
                            .multi_line(true)
                            .default_value(saved.clone())
                    })
                } else {
                    field(w, cx, saved.clone())
                };
                cx.subscribe(
                    &input,
                    |s, entity, event: &gpui_component::input::InputEvent, cx| {
                        if matches!(event, gpui_component::input::InputEvent::Change)
                            && let Some(f) = &mut s.shell.camera.form
                            && f.curves.iter().any(|c| c.value == entity && c.dirty(cx))
                        {
                            f.pose.original = false;
                            s.saved = false;
                            cx.notify();
                        } else {
                            cx.notify();
                        }
                    },
                )
                .detach();
                curves.push(Curve {
                    instance: instance.as_u64().unwrap_or_default() as u32,
                    hash: hash.as_u64().unwrap_or_default() as u32,
                    inherited: c["inherited"] == true,
                    source,
                    value: input,
                    reflected: saved.clone(),
                    was_override,
                    override_value: was_override,
                    saved,
                });
            }
        }
        let base_strength = source["motionStrength"].as_f64().unwrap_or(1.) as f32;
        let saved_strength = value["motionStrength"]
            .as_f64()
            .map(|v| v as f32)
            .unwrap_or(base_strength);
        let autos = profiles
            .iter()
            .filter_map(|p| {
                let a = p["autoFocus"].as_array()?;
                let row = a.get(1).or_else(|| a.first())?;
                Some((
                    p["instance"].as_u64()? as u32,
                    serde_json::from_value(row.clone()).ok()?,
                ))
            })
            .collect();
        let instance = profiles
            .first()
            .and_then(|p| p["instance"].as_u64())
            .unwrap_or_default() as u32;
        let precise = field(w, cx, "");
        cx.subscribe_in(
            &precise,
            w,
            |s, field, e: &gpui_component::input::InputEvent, w, cx| {
                if !s.shell.working
                    && matches!(
                        e,
                        gpui_component::input::InputEvent::PressEnter { .. }
                            | gpui_component::input::InputEvent::Blur
                    )
                    && let Some(f) = &mut s.shell.camera.form
                    && f.precise == *field
                {
                    let raw = val(field, cx);
                    if let Ok(next) = raw.trim().parse::<f32>()
                        && next.is_finite()
                        && f.precise_value
                            .is_some_and(|(_, _, _, prev)| prev != next.to_bits())
                    {
                        f.edit_point(next, w, cx);
                    }
                    f.precise_value = None;
                    cx.notify();
                }
            },
        )
        .detach();
        let mut form = EditorForm {
            source_path: value["sourcePath"].as_str().unwrap_or_default().into(),
            revision: source["revision"].as_str().unwrap_or_default().into(),
            curves,
            saved_strength,
            base_strength,
            strength: slider(saved_strength, cx, true),
            autos,
            instance,
            selected: DISTANCE,
            sample: None,
            drag: None,
            chart: cx.focus_handle(),
            preview: cx.focus_handle(),
            precise,
            precise_value: None,
            batch: false,
            pose: Pose::new(cx),
        };
        if let Some(previous) =
            previous.filter(|previous| form.curves.iter().any(|c| c.instance == previous.instance))
        {
            form.instance = previous.instance;
            form.selected = previous.selected;
            form.pose = previous.pose;
            form.pose.drag = None;
            form.sync(w, cx);
            if let Some(index) = previous.sample {
                form.select(index, w, cx);
            }
        } else {
            form.sync(w, cx);
        }
        form.reflect_point(w, cx);
        camera.form = Some(form)
    }
    fn camera_confirm(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        next: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if !self.shell.camera.changed(cx) {
            return next(self, cx);
        }
        let l = self.language;
        let q = w.prompt(
            PromptLevel::Warning,
            l.t("放弃未保存的相机调整？", "Discard unsaved camera edits?"),
            None,
            &[l.t("取消", "Cancel"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = q.await {
                let _ = this.update(cx, next);
            }
        })
        .detach()
    }
    pub(super) fn open_camera_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .map(|v| v.rel_path.clone())
        else {
            return;
        };
        self.camera_confirm(w, cx, move |s, cx| {
            let req = FlowRequest {
                project: project.clone(),
                action: "camera-project-read".into(),
                payload: Value::Null,
            };
            let cached = s
                .shell
                .browser
                .current
                .as_ref()
                .map(|c| c.package.path.clone())
                .filter(|path| path.to_ascii_lowercase().ends_with("simcity_app.package"));
            s.read_service(
                cx,
                move |a| {
                    let mut result = a.block_on(code_flow(&a.state, req))?;
                    let path = cached.or_else(|| {
                        a.block_on(settings_get(&a.state))
                            .ok()?
                            .game_data_path
                            .map(|dir| {
                                PathBuf::from(dir)
                                    .join("SimCity_App.package")
                                    .display()
                                    .to_string()
                            })
                    });
                    if let Some(path) = path.filter(|path| std::path::Path::new(path).is_file()) {
                        result["cached"] = json!(path);
                        if result["source"].is_null()
                            && let Ok(source) = a.block_on(city_camera::read_city_camera(
                                &a.state,
                                Some(path.clone()),
                                None,
                            ))
                        {
                            result["source"] = json!(source);
                            result["sourcePath"] = json!(path);
                        }
                    }
                    Ok(result)
                },
                move |s, v, cx| {
                    s.shell.camera.project = Some(project);
                    s.shell.camera.pending = Some(v);
                    s.navigate(Page::Camera, cx)
                },
            )
        })
    }
    pub(super) fn read_camera(&mut self, path: String, cx: &mut Context<Self>) {
        let revision = self.shell.camera.document_revision.clone();
        self.read_service(cx,move|a|{
 let source=a.block_on(city_camera::read_city_camera(&a.state,Some(path.clone()),None))?;
 Ok(json!({"sourcePath":path,"source":source,"documentRevision":revision,"edits":[]}))
 },|s,v,_|s.shell.camera.pending=Some(v))
    }
    fn camera_picker(&self, w: &mut Window, cx: &mut Context<Self>) {
        let q = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(
                    self.language
                        .t("选择相机资源包", "Choose camera package")
                        .into(),
                ),
            },
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = q.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update_in(cx, |s, w, cx| {
                    s.camera_confirm(w, cx, move |s, cx| {
                        s.read_camera(path.display().to_string(), cx)
                    })
                });
            }
        })
        .detach()
    }
    pub(super) fn save_camera(&mut self, cx: &mut Context<Self>) {
        let mut payload = match self.shell.camera.payload(self.language, cx) {
            Ok(v) => v,
            Err(e) => {
                self.failed = Some(e);
                cx.notify();
                return;
            }
        };
        if let Some(project) = &self.shell.camera.project {
            let req = FlowRequest {
                project: project.clone(),
                action: "camera-project-save".into(),
                payload,
            };
            self.service(
                cx,
                move |a| a.block_on(code_flow(&a.state, req)),
                |s, v, _| {
                    s.shell.camera.pending = Some(v);
                    s.shell.camera.restore_pose = true;
                    s.saved = true
                },
            );
        } else {
            let q = crate::ui::path_dialog::pick(
                cx,
                PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(
                        self.language
                            .t("选择导出目录", "Choose export folder")
                            .into(),
                    ),
                },
            );
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(mut paths))) = q.await
                    && let Some(path) = paths.pop()
                {
                    payload["outputDirectory"] = json!(path);
                    let _ = this.update(cx, |s, cx| {
                        s.service(
                            cx,
                            move |a| {
                                a.block_on(city_camera::export_city_camera(
                                    serde_json::from_value(payload).map_err(invalid)?,
                                ))
                            },
                            |s, path, _| s.shell.camera.output = Some(path),
                        )
                    });
                }
            })
            .detach()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{parse, samples_text};
    #[test]
    fn localized_samples_are_lossless() {
        let samples = [10.25, 90., -5.125];
        assert_eq!(parse(&samples_text(&samples)).unwrap(), samples);
        assert_eq!(parse("3， 4,5").unwrap(), [3., 4., 5.]);
        assert!(parse("3,").is_none());
        assert!(parse("NaN").is_none())
    }
}
