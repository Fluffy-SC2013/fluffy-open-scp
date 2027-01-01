//! Stock building variants use a pending project until the source Unit and
//! Lot have been validated by the same registrar used by the compiler.
use super::*;
use serde_json::{Value, json};
use service::asset_build_m1::vanilla_variant::{selection, workbench as registrar};
#[path = "variant_catalogue.rs"]
mod catalogue;
#[path = "variant_scene.rs"]
mod scene;
#[path = "variant_view.rs"]
mod view;
use catalogue::{Choice, catalogue, entry_for};
const PENDING: &str = ".vanilla-variant-project.json";
const MANIFEST: &str = "package.json";
const KIND: &str = "vanilla_variant";
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn pending_file(p: &ModProjectView) -> bool {
    p.folder_path.as_deref().is_some_and(|dir| {
        let path = std::path::Path::new(dir);
        path.join(PENDING).is_file() && !path.join(MANIFEST).exists()
    })
}
pub(super) fn applicable(p: &Project) -> bool {
    p.kind_name == KIND || p.kind_name.is_empty() && p.selected.as_ref().is_some_and(pending_file)
}
fn canonical(input: &str) -> Option<String> {
    let mut values = Vec::new();
    for part in input.trim().split(':') {
        let hex = part
            .strip_prefix("0x")
            .or_else(|| part.strip_prefix("0X"))
            .unwrap_or(part);
        if !(1..=8).contains(&hex.len()) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        values.push(format!("{:08X}", u32::from_str_radix(hex, 16).ok()?))
    }
    (values.len() == 3).then(|| values.join(":"))
}

pub(super) fn image(bytes: Vec<u8>) -> Option<Arc<gpui::Image>> {
    let format = match image::guess_format(&bytes).ok()? {
        image::ImageFormat::Png => gpui::ImageFormat::Png,
        image::ImageFormat::Jpeg => gpui::ImageFormat::Jpeg,
        _ => return None,
    };
    let size = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if size.0 > 8192 || size.1 > 8192 {
        return None;
    }
    Some(Arc::new(gpui::Image::from_bytes(format, bytes)))
}
type Picture = Option<Arc<gpui::Image>>;
struct Loaded {
    project: String,
    manifest: Value,
    revision: String,
    pending: bool,
    data_dir: String,
    scripts: String,
    warnings: Vec<String>,
    overrides: [Picture; 2],
    originals: [Picture; 2],
    scene_revision: Option<String>,
    has_scene: bool,
}
fn read(a: &Services, project: &str, file: &str) -> Result<CodeTextDocument, CommandError> {
    a.block_on(code_read_text(
        &a.state,
        CodePathRequest {
            project: project.into(),
            relative_path: file.into(),
        },
    ))
}
fn load(a: &Services, project: String, pending: bool) -> Result<Loaded, CommandError> {
    let raw = read(a, &project, if pending { PENDING } else { MANIFEST })?;
    let mut doc: Value = serde_json::from_str(&raw.content).map_err(support::invalid)?;
    if doc["mod_type"] != KIND || !doc.is_object() {
        return Err(support::invalid("variant.project"));
    }
    let mut warnings = Vec::new();
    let source = &mut doc["vanillaVariant"];
    if !source["unit"].is_null() && !text(&source["unit"]).is_empty() {
        if source["utilityFieldsVersion"].as_u64().unwrap_or(0) == 0 {
            match a.block_on(registrar::vanilla_variant_utility_fields(
                &a.state,
                project.clone(),
            )) {
                Ok(mut available) => {
                    if let Some(fields) = source["fields"].as_object() {
                        available.extend(fields.clone())
                    }
                    source["fields"] = Value::Object(available);
                    source["utilityFieldsVersion"] = json!(1)
                }
                Err(e) => warnings.push(error_text(e)),
            }
        }
        if source.get("powerProduction").is_none() {
            match a.block_on(registrar::vanilla_variant_power_fields(
                &a.state,
                project.clone(),
            )) {
                Ok(values) => source["powerProduction"] = values,
                Err(e) => warnings.push(error_text(e)),
            }
        }
    }
    let data_dir = source["gameData"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| a.block_on(settings_get(&a.state)).ok()?.game_data_path)
        .unwrap_or_default();
    let scripts = text(&source["scripts"]).to_owned();
    let overrides = ["iconPng", "marqueePng"].map(|key| {
        let path = source[key].as_str().filter(|v| !v.is_empty())?;
        image(service::workflow::artwork(a, &project, path).ok()?)
    });
    let originals = stock_artwork(a, text(&source["unit"]));
    let scene = read(a, &project, scene::SCENE).ok();
    let has_scene = scene
        .as_ref()
        .is_some_and(|s| scene::matches_scene(&s.content, text(&source["lot"])));
    let scene_revision = scene.map(|s| s.revision);
    let _ = catalogue();
    Ok(Loaded {
        project,
        manifest: doc,
        revision: raw.revision,
        pending,
        data_dir,
        scripts,
        warnings,
        overrides,
        originals,
        scene_revision,
        has_scene,
    })
}
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Picker,
    Menu,
    Fields,
    Dependencies,
}
struct Edit {
    path: String,
    name: String,
    original: f64,
    initial: String,
    input: Entity<InputState>,
    power: bool,
}
struct Inputs {
    directory: Entity<InputState>,
    scripts: Entity<InputState>,
    query: Entity<InputState>,
    title: Entity<InputState>,
    description: Entity<InputState>,
}
pub(super) struct Variant {
    saved: Loaded,
    inputs: Option<Inputs>,
    tab: Tab,
    paths: bool,
    by_tgi: bool,
    category: usize,
    sub: Option<usize>,
    selected: Option<usize>,
    matches: Vec<Choice>,
    menu: Option<String>,
    edit: Option<Edit>,
    modified: bool,
    dependencies_page: usize,
}
fn initial_selection(matches: &[Choice]) -> Option<usize> {
    matches
        .first()
        .filter(|first| matches.iter().all(|v| v.unit == first.unit))
        .map(|_| 0)
}
fn verify_registration(
    expected: &str,
    current: &str,
    expected_scene: Option<&str>,
    current_scene: Option<&str>,
    manifest_appeared: bool,
) -> bool {
    expected == current && expected_scene == current_scene && !manifest_appeared
}
impl Variant {
    fn new(saved: Loaded) -> Self {
        let paths = saved.data_dir.is_empty();
        let tab = if text(&saved.manifest["vanillaVariant"]["unit"]).is_empty() {
            Tab::Picker
        } else {
            Tab::Menu
        };
        Self {
            saved,
            inputs: None,
            tab,
            paths,
            by_tgi: false,
            category: catalogue::FIRE,
            sub: None,
            selected: None,
            matches: vec![],
            menu: None,
            edit: None,
            modified: false,
            dependencies_page: 0,
        }
    }
    pub fn changed(&self, cx: &App) -> bool {
        let source = &self.saved.manifest["vanillaVariant"];
        self.modified
            || self
                .edit
                .as_ref()
                .is_some_and(|edit| val(&edit.input, cx) != edit.initial)
            || self.inputs.as_ref().is_some_and(|v| {
                val(&v.title, cx) != text(&source["title"])
                    || val(&v.description, cx) != text(&source["description"])
                    || self.tab == Tab::Picker
                        && (val(&v.directory, cx) != self.saved.data_dir
                            || val(&v.scripts, cx) != self.saved.scripts)
            })
    }
    fn set_matches(&mut self, menu: Option<String>, matches: Vec<Choice>) {
        self.selected = initial_selection(&matches);
        self.matches = matches;
        self.menu = menu
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        let Some(e) = &self.edit else { return Ok(()) };
        let raw = val(&e.input, cx);
        if raw != e.initial {
            let Some(v) = raw
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|&v| valid_number(&e.name, v, e.power))
            else {
                return Err(l.t("请输入范围内的有效数值，水电参数必须为整数。","Use a value within range. Utility and generation parameters require integers.").into());
            };
            let field = self
                .saved
                .manifest
                .pointer_mut(&e.path)
                .ok_or_else(|| l.t("字段不存在。", "Missing field.").to_owned())?;
            field["value"] = json!(v);
            self.modified = true
        }
        self.edit = None;
        Ok(())
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub fn document(&self) -> &Value {
        &self.saved.manifest
    }
}
fn valid_number(key: &str, v: f64, power: bool) -> bool {
    if !v.is_finite() || v < 0. {
        return false;
    }
    let utility = matches!(
        key,
        "powerAmount"
            | "powerCapacity"
            | "powerInterval"
            | "waterAmount"
            | "waterCapacity"
            | "waterInterval"
    );
    if !power && !utility {
        return true;
    }
    if v.fract() != 0. || v > 16_777_216. {
        return false;
    }
    if power {
        match key {
            "windElectricity" => v >= 4. && v % 4. == 0.,
            "airPollution" | "groundPollution" => true,
            _ => v >= 1.,
        }
    } else {
        !key.ends_with("Interval") || v >= 1.
    }
}
fn validate(source: &Value, l: Locale) -> Result<(), String> {
    if text(&source["title"]).trim().is_empty() {
        return Err(l.t("请填写菜单标题。", "Enter a menu title.").into());
    }
    let fields = &source["fields"];
    for prefix in ["power", "water"] {
        let [amount, capacity, interval] =
            ["Amount", "Capacity", "Interval"].map(|key| &fields[format!("{prefix}{key}")]);
        if [amount, capacity, interval]
            .iter()
            .any(|v| v["value"].as_f64() != v["original"].as_f64())
            && let (Some(a), Some(c)) = (amount["value"].as_f64(), capacity["value"].as_f64())
            && c < a
        {
            return Err(l
                .t(
                    "供水和供电容量不能小于单次用量。",
                    "Water and power capacity must cover the amount per cycle.",
                )
                .into());
        }
    }
    Ok(())
}
fn active(s: &mut Studio) -> &mut Variant {
    s.shell.flow.variant.as_mut().expect("active variant")
}
fn watch(input: &Entity<InputState>, cx: &mut Context<Studio>) {
    cx.subscribe(input, |_, _, _: &gpui_component::input::InputEvent, cx| {
        cx.notify()
    })
    .detach()
}
impl Studio {
    pub(super) fn mount_variant(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self
            .shell
            .flow
            .variant
            .as_mut()
            .filter(|v| v.inputs.is_none())
        else {
            return;
        };
        let source = &v.saved.manifest["vanillaVariant"];
        let data = Inputs {
            directory: field(w, cx, v.saved.data_dir.clone()),
            scripts: field(w, cx, v.saved.scripts.clone()),
            query: field(w, cx, ""),
            title: field(w, cx, text(&source["title"]).to_owned()),
            description: cx.new(|cx| {
                InputState::new(w, cx)
                    .multi_line(true)
                    .default_value(text(&source["description"]).to_owned())
            }),
        };
        for input in [&data.title, &data.description] {
            watch(input, cx)
        }
        for input in [&data.directory, &data.scripts, &data.query] {
            cx.subscribe(
                input,
                |s, input, e: &gpui_component::input::InputEvent, cx| {
                    let Some(v) = s.shell.flow.variant.as_mut() else {
                        return;
                    };
                    let Some(fields) = &v.inputs else { return };
                    if matches!(e, gpui_component::input::InputEvent::Change)
                        && (input != fields.query || v.by_tgi)
                    {
                        v.set_matches(None, vec![])
                    }
                    cx.notify()
                },
            )
            .detach()
        }
        v.inputs = Some(data)
    }
    pub(super) fn load_variant(&mut self, project: String, cx: &mut Context<Self>) {
        let pending = self
            .shell
            .project
            .selected
            .as_ref()
            .is_some_and(pending_file);
        self.read_service(
            cx,
            move |a| load(a, project, pending),
            |s, saved, _| {
                s.shell.project.kind_name = KIND.into();
                s.shell.flow.variant = Some(Variant::new(saved))
            },
        )
    }
    pub(super) fn variant_select(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if let Some(entry) = catalogue()
            .groups
            .iter()
            .flat_map(|g| g.entries.iter())
            .find(|e| e.id == id)
        {
            active(self).set_matches(Some(id.to_owned()), entry.variants.clone());
            self.failed = None;
            cx.notify()
        }
    }
    pub(super) fn variant_lookup(&mut self, tgi: &str, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let v = active(self);
        v.set_matches(None, vec![]);
        let Some(tgi) = canonical(tgi) else {
            self.failed = Some(
                l.t(
                    "请输入完整的类型、组和实例编号。",
                    "Enter a complete type, group and instance identifier.",
                )
                .into(),
            );
            cx.notify();
            return;
        };
        let input = v.inputs.as_ref().unwrap();
        let payload = json!({"gameData":val(&input.directory,cx).trim(),"scripts":val(&input.scripts,cx).trim(),"tgi":tgi});
        self.read_service(
            cx,
            move |a| {
                let req = serde_json::from_value(payload).map_err(support::invalid)?;
                let result = a.block_on(selection::vanilla_variant_lookup(&a.state, req))?;
                serde_json::from_value(serde_json::to_value(result).map_err(support::invalid)?)
                    .map_err(support::invalid)
            },
            move |s, rows: Vec<Choice>, _| {
                if rows.is_empty() {
                    s.failed = Some(
                        l.t(
                            "未找到对应的原版建筑。",
                            "No stock building matched the resource.",
                        )
                        .into(),
                    )
                }
                active(s).set_matches(None, rows)
            },
        )
    }
    pub(super) fn register_variant(&mut self, cx: &mut Context<Self>) {
        let l = self.language;
        if self.shell.working {
            return;
        }
        if self.shell.text_changed(cx) || self.changed() {
            self.failed = Some(
                l.t(
                    "请先保存文件和场景修改。",
                    "Save file and scene edits first.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let v = active(self);
        let Some(choice) = v.selected.and_then(|i| v.matches.get(i)) else {
            return;
        };
        let input = v.inputs.as_ref().unwrap();
        if val(&input.directory, cx).trim().is_empty() {
            v.paths = true;
            self.failed = Some(
                l.t("请选择游戏数据目录。", "Choose the game data directory.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let project = v.saved.project.clone();
        let revision = v.saved.revision.clone();
        let pending = v.saved.pending;
        let scene_rev = v.saved.scene_revision.clone();
        let payload = json!({"project":project,"gameData":val(&input.directory,cx).trim(),"scripts":val(&input.scripts,cx).trim(),"unit":choice.unit,"lot":choice.lot});
        self.service(
            cx,
            move |a| {
                let current = read(a, &project, if pending { PENDING } else { MANIFEST })?;
                let current_scene = read(a, &project, scene::SCENE).ok();
                if !verify_registration(
                    &revision,
                    &current.revision,
                    scene_rev.as_deref(),
                    current_scene.as_ref().map(|s| s.revision.as_str()),
                    pending && read(a, &project, MANIFEST).is_ok(),
                ) {
                    return Err(support::invalid(l.t(
                        "项目已改变，请重新加载。",
                        "The project changed. Reload before proceeding.",
                    )));
                }
                let request = serde_json::from_value(payload).map_err(support::invalid)?;
                let registration =
                    a.block_on(registrar::vanilla_variant_register(&a.state, request))?;
                scene::initialize(a, project, &registration, scene_rev)
            },
            |s, loaded, _| {
                s.shell.flow.variant = Some(Variant::new(loaded));
                s.saved = true
            },
        )
    }
    pub(super) fn save_variant(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        if self.shell.text_changed(cx) {
            self.failed = Some(
                l.t("请先保存项目文件。", "Save the project file first.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let v = active(self);
        if v.tab == Tab::Picker {
            self.failed = Some(
                l.t(
                    "请选择外观并确认注册。",
                    "Select an appearance and confirm registration.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if let Err(e) = v.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        let fields = v.inputs.as_ref().unwrap();
        let mut doc = v.saved.manifest.clone();
        let source = &mut doc["vanillaVariant"];
        source["title"] = json!(val(&fields.title, cx));
        source["description"] = json!(val(&fields.description, cx));
        if let Err(e) = validate(source, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        let req = CodeWriteTextRequest {
            project: v.saved.project.clone(),
            relative_path: MANIFEST.into(),
            content: serde_json::to_string_pretty(&doc).unwrap(),
            expected_revision: Some(v.saved.revision.clone()),
        };
        self.service(
            cx,
            move |a| a.block_on(code_write_text(&a.state, req)),
            move |s, saved, _| {
                let v = active(s);
                v.saved.manifest = doc;
                v.saved.revision = saved.revision;
                v.modified = false;
                s.saved = true
            },
        )
    }
}

fn stock_artwork(a: &Services, unit: &str) -> [Picture; 2] {
    use base64::Engine;
    use service::game_assets::{GameAssetRequest, GameTgi, game_asset};
    let Some(entry) = entry_for(unit) else {
        return [None, None];
    };
    let fetch = |instance: Option<u32>, kind, group| {
        let tgi = GameTgi {
            r#type: kind,
            instance: instance?,
            group,
        };
        let raw = a
            .block_on(game_asset(
                &a.state,
                GameAssetRequest {
                    path: None,
                    tgi: Some(tgi),
                },
            ))
            .ok()?;
        image(
            base64::engine::general_purpose::STANDARD
                .decode(raw.data_base64)
                .ok()?,
        )
    };
    [
        fetch(entry.icon, 0x2F7D_0004, Some(0x40E0_2400))
            .or_else(|| fetch(entry.icon, 0x2F7D_0004, None)),
        fetch(entry.marquee, 0x3F86_62EA, Some(0)),
    ]
}
#[cfg(all(feature = "shell-smoke", debug_assertions))]
impl Studio {
    pub(super) fn variant_mounted(&self) -> bool {
        self.shell
            .flow
            .variant
            .as_ref()
            .is_some_and(|v| v.inputs.is_some())
    }
    pub(super) fn variant_title(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        active(self)
            .inputs
            .as_ref()
            .unwrap()
            .title
            .update(cx, |v, cx| v.set_value(name.to_owned(), w, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Choice, Locale, canonical, initial_selection, json, valid_number, validate,
        verify_registration,
    };
    #[test]
    fn ambiguous_appearances_require_a_choice() {
        let choice = |unit: &str, lot: &str| Choice {
            name: "Test".into(),
            primary: false,
            matched: true,
            unit: unit.into(),
            lot: lot.into(),
        };
        assert!(initial_selection(&[]).is_none());
        assert_eq!(
            initial_selection(&[choice("a", "1"), choice("a", "2")]),
            Some(0)
        );
        assert!(initial_selection(&[choice("a", "1"), choice("b", "2")]).is_none())
    }
    #[test]
    fn registration_rejects_external_edits_to_either_document() {
        assert!(verify_registration("x", "x", None, None, false));
        assert!(!verify_registration("x", "y", None, None, false));
        assert!(!verify_registration("x", "x", None, None, true));
        assert!(!verify_registration("x", "x", None, Some("z"), false));
        assert!(!verify_registration("x", "x", Some("z"), Some("y"), false));
        assert!(verify_registration("x", "x", Some("z"), Some("z"), false))
    }
    #[test]
    fn hexadecimal_resource_identifiers_are_normalized() {
        assert_eq!(
            canonical(" 0xB1B104:40E0c000:0xf "),
            Some("00B1B104:40E0C000:0000000F".to_owned())
        );
        for s in [
            "0:1",
            "1:2:3:4",
            "1:2:-3",
            "0xffffffff0:1:3",
            "1:2:",
            "2:3:G",
        ] {
            assert!(canonical(s).is_none(), "{s}")
        }
    }
    #[test]
    fn power_and_water_edits_follow_the_compiler_limits() {
        assert!(valid_number("windElectricity", 4., true));
        assert!(!valid_number("windElectricity", 6., true));
        assert!(valid_number("groundPollution", 0., true));
        assert!(!valid_number("electricity", 0., true));
        assert!(!valid_number("powerInterval", 0., false));
        assert!(!valid_number("waterCapacity", 1.2, false));
        assert!(!valid_number("waterAmount", 16_777_217., false));
        assert!(!valid_number("constructionCost", f64::NAN, false));
        assert!(valid_number("maintenanceCost", 2.5, false))
    }
    #[test]
    fn unrelated_edits_preserve_legacy_capacity_while_new_edits_are_checked() {
        let mut source = json!({"title":"Test","fields":{"waterAmount":{"original":15,"value":15},"waterCapacity":{"original":8,"value":8}}});
        assert!(validate(&source, Locale(true)).is_ok());
        source["fields"]["waterCapacity"]["value"] = json!(12);
        assert!(
            validate(&source, Locale(true))
                .unwrap_err()
                .contains("capacity")
        );
        assert!(
            validate(&source, Locale(false))
                .unwrap_err()
                .contains("容量")
        );
        source["fields"]["waterCapacity"]["value"] = json!(15);
        assert!(validate(&source, Locale(false)).is_ok());
        source["title"] = json!("   ");
        assert!(validate(&source, Locale(true)).is_err())
    }
}
