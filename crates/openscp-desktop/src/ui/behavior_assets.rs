//! Asset configuration lives on the same workbench revision as behavior edits.
//! Keep the draft intact across tabs and only commit via Save.
use super::*;
#[path = "behavior_annex.rs"]
mod annex;
#[path = "behavior_batch.rs"]
mod batch;
#[path = "behavior_display.rs"]
pub(super) mod display;
#[path = "behavior_export.rs"]
pub(super) mod export;
#[path = "behavior_gizmo.rs"]
mod gizmo;
#[cfg(all(test, feature = "overview-tests"))]
#[path = "behavior_headless.rs"]
mod headless;
#[path = "behavior_import.rs"]
mod imports;
#[path = "behavior_inspector.rs"]
pub(super) mod inspector;
#[path = "behavior_issues.rs"]
pub(super) mod issues;
#[path = "behavior_lod.rs"]
mod lod;
#[path = "behavior_lot.rs"]
mod lot;
#[path = "behavior_manifest.rs"]
pub(super) mod manifest;
#[path = "behavior_menu.rs"]
mod menu;
#[path = "behavior_overview.rs"]
pub(super) mod overview;
#[path = "behavior_panel.rs"]
pub(super) mod panels;
#[path = "behavior_parts.rs"]
pub(super) mod parts;
#[path = "behavior_paths.rs"]
mod paths;
#[path = "behavior_source.rs"]
pub(super) mod source;
#[path = "behavior_summary.rs"]
mod summary;
#[path = "behavior_tgi.rs"]
mod tgi;
#[path = "behavior_trial.rs"]
mod trial;
#[path = "behavior_viewport.rs"]
mod viewport;
#[cfg(all(feature = "shell-smoke", debug_assertions))]
#[path = "behavior_visual.rs"]
mod visual;
#[path = "behavior_workspace.rs"]
pub(super) mod workspace;
use imports::Binding;
use packages::studio_scene::{Source as StageSource, Stage, View};
use std::collections::HashMap;
fn asset_icon(name: &str, size: f32) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(size))
}

// A shared hierarchy for tools in the narrow component library. Keep
// labels and controls in the same group even when the panel wraps.
fn tool_section(p: Palette) -> Div {
    stack()
        .flex_none()
        .gap_2()
        .border_t_1()
        .border_color(rgb(p.line))
        .pt_2()
}
fn tool_header(icon: &str, title: impl Into<SharedString>) -> Div {
    row()
        .flex_none()
        .gap_1()
        .child(asset_icon(icon, 14.))
        .child(heading(title))
}
fn tool_field(p: Palette, label: &'static str, control: impl IntoElement) -> Div {
    row()
        .flex_wrap()
        .gap_1()
        .child(muted(p, label).min_w(px(68.)))
        .child(
            div()
                .min_w_0()
                .rounded(crate::ui::control_radius())
                .bg(rgb(p.bg))
                .child(control),
        )
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Section {
    #[default]
    Scene,
    Model,
    Summary,
    Basic,
    Advanced,
    Properties,
    Ground,
    Schema,
    Annex,
    Parts,
    Material,
    Paths,
    Menu,
    Panels,
    Logic,
    Dependencies,
}
#[derive(Default)]
pub(super) struct Panel {
    pub(super) section: Section,
    inspector: inspector::Inspector,
    pub(super) sheet: Option<fields::sheet::Leaf>,
    pub(super) shift_drag: Option<fields::schedule::Drag>,
    pub(super) tree: source::Tree,
    summary_toggles: [bool; 6],
    pub(super) child: bool,
    pub(super) editing_primary: bool,
    creating: bool,
    tgi: Option<tgi::Sheet>,
    native: Option<(PathBuf, [u32; 3])>,
    editing: Option<Text>,
    images: HashMap<String, Arc<gpui::Image>>,

    pub(super) ground: bool,
    highlighted_path: Option<String>,
    stage: Stage,
    native_preview: Stage,
    ground_revision: u64,
    camera: View,
    tools: viewport::Tools,
    split: workspace::Split,
    locked: bool,
    model_selected: bool,
    pub(super) to_remove: Vec<String>,
    panning: Option<Point<Pixels>>,
    drawing_path: bool,
    path_kind: usize,
    last_point_index: Option<u64>,
    path_drag: Option<paths::edit::Drag>,
    render: packages::studio_scene::BuildingDisplay,
    lod: usize,
    drag: Option<Point<Pixels>>,
    tap: Option<Point<Pixels>>,
    parts: parts::Library,
    planner: trial::Planner,
    pub(super) panel: Option<panels::Config>,
    pub(super) manifest: manifest::Manifest,
    panel_error: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Menu(&'static str),
    Size(usize),
    Offset(usize),
    Unit(inspector::Unit, inspector::Property),
    Path(usize, &'static str),
    Annex(usize, &'static str),
}
impl Key {
    fn display(self, data: &Value) -> String {
        let v = match self {
            Self::Menu(k) => &data["menu"][k],
            Self::Size(i) => &data["lotSize"][i],
            Self::Unit(unit, property) => unit.display(data, property),
            Self::Offset(i) => &data["modelTransform"][i + 9],
            Self::Path(i, k) => &data["paths"][i][k],
            Self::Annex(i, k) => &data["nearbyDraft"][i][k],
        };
        match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            _ => v.to_string(),
        }
    }
    fn patch(self, data: &mut Value, text: &str, l: Locale) -> Result<(), String> {
        match self {
            Self::Menu(k) => {
                let value=match k {
                    "label" | "description"=>json!(text),
                    _ if text.trim().is_empty()=>Value::Null,
                    _=>json!(text.trim().parse::<i64>()
                        .ok().filter(|&n|k=="uiPosition"||n>=0).ok_or_else(||
                            l.t("排序需为整数，成本需为非负整数。","Use an integer for position and nonnegative integers for costs.").to_owned())?),
                };
                menu::binding(data)[k] = value;
            }
            Self::Annex(i, k) => annex::patch(data, i, k, text, l)?,
            Self::Path(i, k) => {
                if let Some(path) = data["paths"].get_mut(i).filter(|path| path.is_object()) {
                    path[k] = json!(text);
                }
            }
            Self::Unit(unit, property) => unit.patch(data, property, text, l)?,
            Self::Offset(i) => {
                let amount = text
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| {
                        l.t("模型偏移量必须是有效数字。", "Enter a finite model offset.")
                            .to_owned()
                    })?;
                if data["modelTransform"].is_null() {
                    data["modelTransform"] =
                        json!([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]);
                }
                let matrix = data["modelTransform"]
                    .as_array_mut()
                    .filter(|arr| arr.len() == 12)
                    .ok_or_else(|| {
                        l.t("模型变换矩阵无效。", "The model transform is invalid.")
                            .to_owned()
                    })?;
                matrix[i + 9] = json!(amount);
            }
            Self::Size(i) => {
                let amount = text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.)
                    .ok_or_else(|| {
                        l.t("地块尺寸必须大于零。", "Lot dimensions must be positive.")
                            .to_owned()
                    })?;
                let mut size =
                    serde_json::from_value::<[f64; 2]>(data["lotSize"].clone()).unwrap_or([32.; 2]);
                size[i] = amount;
                data["lotSize"] = json!(size);
            }
        }
        Ok(())
    }
}
struct Text {
    key: Key,
    original: String,
    input: Entity<InputState>,
}
impl Panel {
    pub(super) fn render_available(&self, b: &Behaviors) -> bool {
        self.native.is_some()
            || (!b.base.revision.is_empty()
                && (b.draft.data["source"] != "none" || b.draft.data["modelRemoved"] == true))
            || ["assetPath", "nativeLotm"]
                .iter()
                .any(|&k| b.draft.data[k].is_string())
            || b.draft.data["pendingScene"].is_object()
    }
    pub(super) fn show_level(&mut self, index: usize) {
        self.show_overview();
        self.lod = index;
    }
    pub(super) fn show_overview(&mut self) {
        self.editing_primary = false;
        self.section = Section::Scene;
        self.creating = false;
        self.tgi = None;
        self.native = None;
        self.lod = 0;
    }
    pub(super) fn load(a: &Services, project: &str, base: &BehaviorSource) -> Self {
        let mut panel = Self::default();
        panel.refresh_units(base);
        panel.parts.project_art(base);
        panel.tree.replace(source::read(a, project));
        if let Ok(doc) = manifest::read(a, project) {
            panel.manifest.accept(doc);
        }
        match panels::Config::read(a, project) {
            Ok(config) => panel.panel = Some(config),
            Err(error) => panel.panel_error = Some(error_text(error)),
        }
        for key in ["iconPng", "marqueePng"] {
            if let Some(path) = base.authored["menu"][key]
                .as_str()
                .filter(|p| !p.is_empty())
                && let Some(image) = workflow::artwork(a, project, path)
                    .ok()
                    .and_then(variant::image)
            {
                panel.images.insert(path.to_owned(), image);
            }
        }
        if let Ok(scene) = serde_json::from_slice::<Value>(&base.revision) {
            let wb = &scene["editor"]["workbench"];

            panel.ground =
                wb["lotStyle"]["authored"] == true || !wb["lotStyle"]["sourceLot"].is_null();
        }
        panel
    }
    pub(super) fn pending(&self, cx: &App) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|e| val(&e.input, cx) != e.original)
            || self.manifest.dirty(cx)
            || self.panel.as_ref().is_some_and(panels::Config::dirty)
    }
    pub(super) fn patch(
        &mut self,
        data: &Value,
        cx: &App,
        l: Locale,
    ) -> Result<Option<Value>, String> {
        let mut next = None;
        if let Some(e) = self
            .editing
            .as_ref()
            .filter(|e| val(&e.input, cx) != e.original)
        {
            let mut updated = data.clone();
            e.key.patch(&mut updated, &val(&e.input, cx), l)?;
            next = Some(updated);
        }
        self.editing = None;
        Ok(next)
    }
}
fn start_edit(s: &mut Studio, key: Key, w: &mut Window, cx: &mut Context<Studio>) {
    let mut ready = false;
    s.edit_behavior(cx, |_, _| ready = true);
    if ready && let Some(b) = s.shell.flow.behavior.as_mut() {
        let original = key.display(&b.draft.data);
        let input = field(w, cx, original.clone());
        input.update(cx, |v, cx| v.focus(w, cx));
        b.assets.editing = Some(Text {
            key,
            original,
            input,
        });
    }
}
fn text_field(
    b: &Behaviors,
    key: Key,
    id: &'static str,
    title: &'static str,
    hint: &'static str,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let line = row().flex_none().min_h(px(36.)).child(
        div()
            .w(px(
                if matches!(key, Key::Unit(..) | Key::Size(..) | Key::Offset(..) | Key::Path(..)) {
                    86.
                } else {
                    148.
                },
            ))
            .child(title),
    );
    if let Some(e) = b.assets.editing.as_ref().filter(|e| e.key == key) {
        return line
            .child(div().flex_1().min_w_0().child(Input::new(&e.input)))
            .child(
                ctl(
                    "asset-field-apply",
                    l.t("应用", "Apply"),
                    true,
                    cx,
                    |s, w, cx| {
                        s.focus.focus(w);
                        s.edit_behavior(cx, |_, _| {});
                    },
                )
                .debug_selector(|| "asset-field-apply".into()),
            )
            .child(ctl(
                "asset-field-cancel",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, w, cx| {
                    s.focus.focus(w);
                    if !s.shell.working
                        && let Some(b) = s.shell.flow.behavior.as_mut()
                    {
                        b.assets.editing = None;
                        s.failed = None;
                        cx.notify();
                    }
                },
            ));
    }
    let value = key.display(&b.draft.data);
    line.child(
        item(id, false, cx, move |s, w, cx| {
            start_edit(s, key, w, cx);
        })
        .debug_selector(move || id.into())
        .min_w_0()
        .flex_1()
        .bg(rgb(p.bg))
        .child(if value.is_empty() {
            muted(p, hint)
        } else {
            div().truncate().child(value)
        }),
    )
}

pub(super) fn tabs(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut tabs = row().flex_none().flex_wrap().gap_2();
    for (section, id, label) in [
        (
            Section::Scene,
            "asset-return-scene",
            l.t("← 返回场景", "← Back to scene"),
        ),
        (Section::Summary, "asset-package", "package.json"),
        (
            Section::Model,
            "asset-model",
            l.t("模型与地块", "Model & Lot"),
        ),
        (
            Section::Material,
            "asset-material",
            l.t("材质槽", "Material slots"),
        ),
        (Section::Parts, "asset-parts", l.t("组件库", "Components")),
        (Section::Annex, "asset-annex", l.t("附楼管理", "Annexes")),
        (Section::Paths, "asset-paths", l.t("路径规划", "Paths")),
        (
            Section::Panels,
            "asset-panels",
            l.t("建筑面板", "Building panels"),
        ),
        (Section::Menu, "asset-menu", l.t("菜单绑定", "Menu binding")),
        (Section::Logic, "asset-logic", l.t("行为", "Behaviors")),
        (
            Section::Dependencies,
            "asset-dependencies",
            l.t("依赖", "Dependencies"),
        ),
    ] {
        if section == Section::Annex && b.assets.child {
            continue;
        }
        tabs = tabs.child(
            ctl(
                id,
                label,
                section == b.assets.section,
                cx,
                move |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.section = section),
            )
            .debug_selector(move || id.into()),
        );
    }
    tabs
}
#[path = "behavior_dependencies.rs"]
mod dependencies;

pub(super) fn page(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Option<Div> {
    let l = p.language;
    let data = &b.draft.data;
    let panel = panel(p).flex_none();
    let panel = if data["source"] != "native"
        && array(&data["paths"]).is_empty()
        && nodes(data)
            .iter()
            .any(|node| kind(data, node) == "park" && attached(data, node))
    {
        panel.child(
            muted(
                p,
                l.t(
                    "公园缺少路径。在“路径规划”中从临街边绘制人行道。",
                    "No park path. Draw a pedestrian path from the street-facing edge in Paths.",
                ),
            )
            .text_color(rgb(p.danger)),
        )
    } else {
        panel
    };
    let content = match b.assets.section {
        Section::Logic
        | Section::Scene
        | Section::Summary
        | Section::Basic
        | Section::Advanced
        | Section::Properties => return None,
        Section::Schema => export::schema(panel, b, p),
        Section::Ground => panel.child(lot::shelves::view(b, p, cx)),
        Section::Model => {
            let fresh = b.base.revision.is_empty();
            let mut card=panel.child(lot::view(b,p,cx)).child(heading(l.t("建筑模型","Building model")).mt_2())
                .child(muted(p,l.t("导入 .blend、.lotm 或 .glb 文件。次级模型需从 LOD2 开始依次绑定，按相反顺序移除。","Import .blend, .lotm or .glb. Bind secondary models starting at LOD2 and remove them in reverse order.")));
            let levels = array(&data["lodModels"]).len();
            for level in 0..=3 {
                let enabled = level == 0 || (data["source"] == "lotm" && level <= levels + 1);
                let remove = if level == 0 {
                    levels == 0 && array(&data["nearbyDraft"]).is_empty() && !b.assets.child
                } else {
                    level == levels
                };
                card = card.child(imports::line(
                    b,
                    Binding::Model(level),
                    format!("LOD{}", level + 1),
                    enabled,
                    remove,
                    p,
                    cx,
                ));
            }
            if data["source"] == "lotm" && levels < 3 {
                card = card.child(
                    ctl(
                        "asset-lod-generate",
                        l.t("自动生成次级模型", "Generate remaining LODs"),
                        false,
                        cx,
                        |s, _, cx| lod::start(s, cx),
                    )
                    .debug_selector(|| "asset-lod-generate".into()),
                );
            }
            if matches!(data["source"].as_str(), Some("glb" | "lotm")) {
                for (i, id, title) in [
                    (0, "asset-offset-x", l.t("模型偏移 X（米）", "Model X (m)")),
                    (1, "asset-offset-y", l.t("模型偏移 Y（米）", "Model Y (m)")),
                    (2, "asset-offset-z", l.t("模型偏移 Z（米）", "Model Z (m)")),
                ] {
                    card = card.child(text_field(b, Key::Offset(i), id, title, "0", p, cx));
                }
            }
            if fresh {
                card.child(muted(
                    p,
                    l.t(
                        "保存草稿后可编辑场景和绘制地面。",
                        "Save the draft to open the scene and paint the ground.",
                    ),
                ))
            } else {
                let ground = if b.assets.ground {
                    l.t("已绑定地面", "Ground applied")
                } else {
                    l.t("尚未绑定地面", "No ground applied")
                };
                card.child(
                    row()
                        .flex_wrap()
                        .child(
                            ctl(
                                "asset-scene",
                                l.t("编辑场景", "Edit scene"),
                                true,
                                cx,
                                |s, w, cx| {
                                    if !s.flow_guard(cx) {
                                        if let Some(b) = s.shell.flow.behavior.as_ref() {
                                            let path = b.base.path.clone();
                                            s.confirm_view(w, cx, move |s, cx| {
                                                s.load(path, crate::document::Open::Auto, cx)
                                            });
                                        }
                                    }
                                },
                            )
                            .debug_selector(|| "asset-scene".into()),
                        )
                        .child(
                            ctl(
                                "asset-ground",
                                l.t("绘制地面", "Paint ground"),
                                false,
                                cx,
                                |s, _, cx| {
                                    s.edit_behavior(cx, |b, _| b.assets.section = Section::Ground);
                                },
                            )
                            .debug_selector(|| "asset-ground".into()),
                        )
                        .child(muted(p, ground)),
                )
            }
        }
        Section::Material => {
            let mut card=panel.child(heading(l.t("六槽材质","Six-slot material")))
                .child(muted(p,l.t("为 GLB 绑定项目内的材质参数和纹理。LOTM 内嵌的材质随模型导入。","Bind material parameters and textures for a GLB. LOTM materials are imported with the model.")));
            for (k, label) in [
                ("params", l.t("参数表", "Parameter table")),
                ("slot1", l.t("着色遮罩", "Tint")),
                ("slot2", l.t("法线", "Normal")),
                ("slot3", l.t("材质", "Shader")),
                ("slot4", l.t("调色板", "Palette")),
                ("slot5", l.t("假内景", "Interior")),
            ] {
                card = card.child(imports::line(
                    b,
                    Binding::Slot(k),
                    format!("{k}  ·  {label}"),
                    data["source"] != "native",
                    true,
                    p,
                    cx,
                ));
            }
            card
        }
        Section::Parts => parts::view(b, p, cx),
        Section::Annex => annex::view(b, p, cx),
        Section::Paths => paths::view(b, p, cx),
        Section::Menu => menu::view(b, p, cx),
        Section::Panels => panels::view(b, p, cx),
        Section::Dependencies => dependencies::view(
            panel, &b.assets.manifest.current(cx), data, &b.base.authored, p,
        ),
    };
    if b.assets.section == Section::Annex
        && (data["assetPath"].is_string() || data["nativeLotm"].is_string())
    {
        return Some(
            div()
                .flex()
                .flex_wrap()
                .w_full()
                .gap_3()
                .child(scene_preview(b, None, p, cx).h(px(480.)))
                .child(content.flex_1().min_w(px(432.))),
        );
    }
    Some(content)
}

// Blender's native scene exporter uses floats even for tile indices. The
// original saveAuthoredLot JSON.stringify writes 2.0 as 2. Preserve invalid
// fractional and out-of-range inputs for the Ground validator to reject.
fn imported_tile_indices(meta: &mut Value) {
    fn index(value: &mut Value) {
        if let Some(n) = value.as_f64()
            && (0.0..=15.0).contains(&n)
            && n.fract() == 0.0
        {
            *value = json!(n as u8);
        }
    }
    for color in meta
        .get_mut("colors")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(tile) = color.get_mut(3) {
            index(tile);
        }
    }
    if let Some(patterns) = meta
        .get_mut("borderPatternIndices")
        .and_then(Value::as_array_mut)
    {
        for pattern in patterns {
            index(pattern);
        }
    }
}

#[cfg(test)]
mod imported_ground_tests {
    use super::{imported_tile_indices, json};
    #[test]
    fn studio_imported_tile_numbers_do_not_truncate_or_wrap() {
        let mut meta = json!({"colors":[[140,117,112,2.0],[65,100,43,8.0],[0,0,0,3.25],[0,0,0,256.0]],"borderPatternIndices":[0.0,1.0,2.0,3.0]});
        imported_tile_indices(&mut meta);
        assert_eq!(
            meta["colors"],
            json!([
                [140, 117, 112, 2],
                [65, 100, 43, 8],
                [0, 0, 0, 3.25],
                [0, 0, 0, 256.0]
            ])
        );
        assert_eq!(meta["borderPatternIndices"], json!([0, 1, 2, 3]));
    }
}

pub(super) fn save_ground(base: &BehaviorSource, lot: &Value) -> Result<(), String> {
    use base64::Engine;
    let root = base.path.parent().ok_or("lot.scene")?;
    let size = serde_json::from_value(base.authored["lotSize"].clone()).unwrap_or([32., 32.]);
    let (mut g, _, _) = openscp_project::lot::Ground::open(root, size)?;
    if std::fs::read(&base.path).map_err(|e| e.to_string())? != *base.revision {
        return Err("flow.stale".into());
    }
    let mut meta = lot["meta"].clone();
    imported_tile_indices(&mut meta);
    let [x, y]: [f64; 2] =
        serde_json::from_value(meta["size"].clone()).map_err(|_| "lot.invalid")?;
    let w = meta["width"]
        .as_u64()
        .filter(|w| *w > 0)
        .ok_or("lot.invalid")? as f64;
    meta["size"] = json!([x.ceil().max(1.), y.round().max(1.)]);
    meta["metersPerPixel"] = json!(x.ceil().max(1.) / w);
    g.meta = meta;
    g.applied = true;
    let pixels = base64::engine::general_purpose::STANDARD
        .decode(lot["mask"].as_str().ok_or("lot.mask")?)
        .map_err(|_| "lot.mask")?;
    g.save(&pixels)
}

fn scene_preview(b: &Behaviors, game: Option<String>, p: Palette, cx: &Context<Studio>) -> Div {
    let a = &b.assets;
    let l = p.language;
    let mut snapshot = json!({"gameDirectory":game});
    let data = &b.draft.data;
    let lods = array(&data["lodModels"]);
    let level = a.lod.min(lods.len());
    for k in [
        "assetPath",
        "modelTransform",
        "nativeLotm",
        "lotSize",
        "source",
        "materialSlots",
        "modelRemoved",
        "paths",
        "pathPointUnits",
    ] {
        snapshot[k] = data[k].clone();
    }
    if level != 0 {
        snapshot["assetPath"] = lods[level - 1].clone();
    } else if !snapshot["assetPath"].is_string() {
        snapshot["assetPath"] = data["nativeLotm"].clone();
    }
    snapshot["groundRevision"] = json!(a.ground_revision);
    let source = if let Some((path, tgi)) = &a.native {
        StageSource::Property(path.clone(), *tgi, false)
    } else {
        StageSource::Building(
            b.base.path.parent().unwrap().to_path_buf(),
            inspector::projection(b, &mut snapshot),
            snapshot,
            false,
        )
    };
    let preview = if a.native.is_some() {
        &a.native_preview
    } else {
        &a.stage
    };
    let mut stage = preview.show_with_display(source, a.camera, Some(a.render), p, cx);
    if (a.child || a.editing_primary) && a.native.is_none() && !a.inspector.hide_dimensions {
        stage = a.stage.building_dimensions(stage, p, b.lot_facing());
    }
    let change = |s: &mut Studio, cx: &mut Context<Studio>, k: f32| {
        if let Some(b) = s.shell.flow.behavior.as_mut() {
            let v = &mut b.assets.camera;
            v.zoom = (v.zoom + k).clamp(-0.45, 3.);
            cx.notify();
        }
    };
    let canvas = div()
        .id("asset-3d-preview")
        .debug_selector(|| "asset-3d-preview".into())
        .w_full()
        .h_full()
        .relative()
        .overflow_hidden()
        .child(stage)
        .when(
            a.native.is_none()
                && (a.section == Section::Paths
                    || matches!(a.inspector.selected, Some(inspector::Unit::Path(_)))),
            |v| v.child(paths::overlay(b, p)),
        )
        .when(paths::drawing(b), |v| v.cursor_crosshair())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, e: &MouseDownEvent, w, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    s.focus.focus(w);
                    if batch::begin(b, e) {
                        cx.notify();
                        return;
                    }
                    if b.assets.tools.mode != 0
                        && let Err(message) = b.flush(cx, s.language)
                    {
                        s.failed = Some(message);
                        cx.notify();
                        return;
                    }
                    b.assets.path_drag = paths::edit::start(b, e.position);
                    b.assets.tools.gesture = gizmo::start(b, e.position);
                    b.assets.drag = Some(e.position);
                    b.assets.tap = Some(e.position);
                    cx.notify();
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|s, e: &MouseDownEvent, _, _| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    b.assets.path_drag = None;
                    b.assets.inspector.batch.drag = None;
                    b.assets.panning = Some(e.position);
                    b.assets.tools.gesture = None;
                    b.assets.tap = None;
                    b.assets.drag = None;
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(|s, _, _, _| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    b.assets.panning = None;
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Right,
            cx.listener(|s, _, _, _| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    b.assets.panning = None;
                }
            }),
        )
        .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
            let Some(b) = s.shell.flow.behavior.as_mut() else {
                return;
            };
            if let Some(start) = b.assets.panning
                && e.pressed_button == Some(MouseButton::Right)
            {
                let delta = e.position - start;
                b.assets.camera.pan += 2. * Vec2::new(f32::from(delta.x), -f32::from(delta.y))
                    / b.assets.stage.image_rect().1.max(Vec2::ONE);
                b.assets.panning = Some(e.position);
                if !b.assets.stage.camera_busy() {
                    cx.notify();
                }
                return;
            }
            if !e.dragging() {
                if paths::drawing(b) {
                    cx.notify();
                }
                b.assets.drag = None;
                return;
            }
            if let Some(rect) = &mut b.assets.inspector.batch.drag {
                rect.end = e.position;
                cx.notify();
                return;
            }
            if b.assets.tools.gesture.is_some() {
                gizmo::drag(b, e.position);
                cx.notify();
                return;
            }
            if b.assets.path_drag.is_some() {
                paths::edit::drag(b, e.position);
                cx.notify();
                return;
            }
            if let Some(start) = b.assets.drag {
                let delta = e.position - start;
                if b.assets.tap.is_some() {
                    if Vec2::new(delta.x.into(), delta.y.into()).length() <= 6. {
                        return;
                    }
                    b.assets.tap = None;
                }
                let camera = &mut b.assets.camera;
                // Match ThreeViewer.orbit and the package preview. Pitch is a
                // polar angle, so dragging down reduces it.
                let radians = 0.6f32.to_radians();
                camera.yaw += f32::from(delta.x) * radians;
                camera.pitch = (camera.pitch - f32::from(delta.y) * radians).clamp(-1.45, 1.45);
                b.assets.drag = Some(e.position);
                if !b.assets.stage.camera_busy() {cx.notify();}
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    b.assets.drag = None;
                    if let Some(rect) = b.assets.inspector.batch.drag.take() {
                        s.edit_behavior(cx, |b, _| batch::finish(b, rect, e.position));
                        return;
                    }
                    let tap = b.assets.tap.take();
                    if b.assets.tools.gesture.is_some() {
                        gizmo::drag(b, e.position);
                        b.assets.tools.gesture = None;
                        cx.notify();
                        return;
                    }
                    if b.assets.path_drag.is_some() {
                        paths::edit::drag(b, e.position);
                        b.assets.path_drag = None;
                        cx.notify();
                        return;
                    }
                    let (origin, wh) = b.assets.stage.image_rect();
                    if wh.min_element() <= 0. {
                        return;
                    }
                    let pos = tap.unwrap_or(e.position);
                    let at = (Vec2::new(pos.x.into(), pos.y.into()) - origin) / wh;
                    let ndc = Vec2::new(at.x * 2. - 1., 1. - at.y * 2.);
                    if !ndc.is_finite() || ndc.abs().max_element() > 1. {
                        return;
                    }
                    if let Some(payload) = b.assets.parts.dragging.take() {
                        parts::drop_component(s, payload, ndc, e.modifiers.shift, cx);
                    } else if let Some(start) = tap
                        && Vec2::new(
                            f32::from(e.position.x - start.x),
                            f32::from(e.position.y - start.y),
                        )
                        .length()
                            <= 6.
                    {
                        s.edit_behavior(cx, |b, _| viewport::click(b, ndc, wh, e.modifiers.shift));
                    }
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|s, _, _, _| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    b.assets.inspector.batch.drag = None;
                    b.assets.tap = None;
                    b.assets.drag = None;
                    b.assets.path_drag = None;
                    b.assets.tools.gesture = None;
                }
            }),
        )
        .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
            cx.stop_propagation();
            change(s, cx, viewport::wheel_step(e.delta));
        }));
    if !a.child && !a.editing_primary && level > 0 {
        return stack().flex_1().child(canvas.flex_1().min_h_0());
    }
    let mut viewport = div()
        .relative()
        .flex()
        .flex_1()
        .min_h_0()
        .child(canvas.flex_1().min_h_0());
    if let Some(overlay) = batch::overlay(b, p) {
        viewport = viewport.child(overlay);
    }
    if let Some(overlay) = gizmo::overlay(b, p, cx) {
        viewport = viewport.child(overlay);
    }
    if a.native.is_none() && (data["assetPath"].is_string() || data["nativeLotm"].is_string()) {
        viewport = viewport.child(inspector::layers(b, p, cx));
    }
    if a.native.is_some() {
        viewport = viewport.child(
            ctl(
                "asset-close-native",
                l.t("关闭游戏资源", "Close game asset"),
                false,
                cx,
                |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.native = None),
            )
            .absolute()
            .top(px(8.))
            .left(px(8.)),
        );
    }
    stack()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .h_full()
        .child(viewport::controls(viewport, b, p, level, lods, cx))
        .child(inspector::status(b, p))
}
