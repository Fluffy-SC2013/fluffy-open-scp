//! Standalone profiles and source catalogue from RasterEditor.vue.
use super::scope::{Sources, menu};
use super::*;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;

const PROFILES: [&str; 3] = ["lot-mask", "decal-sign", "decal-graffiti"];
const SIGN: [[u32; 2]; 3] = [[256, 128], [128, 256], [128, 128]];
const GRAFFITI: [[u32; 2]; 3] = [[128, 64], [64, 128], [64, 64]];
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    package_id: u64,
    owner_package_id: u64,
    #[serde(default)]
    path: String,
    #[serde(default)]
    owner_path: String,
    tgi: package::TgiDto,
    owner: package::TgiDto,
    entry_index: Option<usize>,
    #[serde(default)]
    key: String,
}
fn tgi(v: &package::TgiDto) -> String {
    format!("{:08x}:{:08x}:{:08x}", v.type_id, v.group, v.instance)
}
pub(super) struct Panel {
    browser: dictionary::Browser,
    desk: Desk,
    pub sources: Sources,
    profile: Option<usize>,
    catalogue: Vec<Source>,
    listed: bool,
    loading: bool,
    generation: u64,
    visible: Vec<usize>,
    query: Entity<InputState>,
    width: Entity<InputState>,
    height: Entity<InputState>,
    scroll: UniformListScrollHandle,
}
impl Panel {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let query = field(w, cx, "");
        cx.subscribe(
            &query,
            |s, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    s.shell.tools.raster.filter(cx);
                    cx.notify();
                }
            },
        )
        .detach();
        Self {
            browser: dictionary::Browser::new(w, cx),
            desk: Desk::new(w, cx),
            sources: Default::default(),
            profile: None,
            catalogue: vec![],
            visible: vec![],
            generation: 0,
            loading: false,
            listed: false,
            scroll: UniformListScrollHandle::new(),
            query,
            width: field(w, cx, "64"),
            height: field(w, cx, "64"),
        }
    }
    fn filter(&mut self, cx: &App) {
        let query = val(&self.query, cx).to_ascii_lowercase();
        let needle = query.trim().trim_start_matches("0x");
        self.visible = self
            .catalogue
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.key.contains(needle).then_some(i))
            .collect();
        self.scroll = UniformListScrollHandle::new();
    }
    pub fn clear(&mut self, _cx: &mut Context<Studio>) {
        self.catalogue.clear();
        self.browser.reset();
        if self.desk.sheet.take().is_some()
            && let Some(art) = &mut self.desk.art
            && art.profile == 0
        {
            art.invalidate();
            self.desk.refresh()
        }
        self.generation += 1;
        self.loading = false;
        self.visible.clear();
        self.listed = false;
        self.scroll = UniformListScrollHandle::new();
    }
}
fn catalogue(
    a: &Services,
    dir: String,
    path: String,
    profile: usize,
) -> Result<(Vec<Source>, Option<ground::Sheet>), CommandError> {
    scope::acquire(a, dir, false, |scope| {
        let file = scope
            .packages
            .iter()
            .find(|f| f.path == path)
            .ok_or_else(|| support::invalid("package.notFound"))?;
        let list = a.block_on(service::raster_catalog::list_raster_catalog(
            &a.state,
            file.package_id,
            PROFILES[profile].to_owned(),
        ))?;
        let mut entries: Vec<Source> =
            serde_json::from_value(serde_json::to_value(list).map_err(support::invalid)?)
                .map_err(support::invalid)?;
        for e in &mut entries {
            let path = |id| {
                scope
                    .packages
                    .iter()
                    .find(|v| v.package_id == id)
                    .map(|v| v.path.clone())
                    .ok_or_else(|| support::invalid("package.notFound"))
            };
            e.path = path(e.package_id)?;
            e.owner_path = path(e.owner_package_id)?;
            let suffix = e.entry_index.map(|i| format!(" #{i}")).unwrap_or_default();
            e.key = format!("{} · {}{suffix}", tgi(&e.tgi), tgi(&e.owner));
        }
        let sheet = if profile == 0 {
            ground::Sheet::load(a)
        } else {
            None
        };
        Ok((entries, sheet))
    })
}
fn snapshot(
    profile: usize,
    name: String,
    size: [u32; 2],
    pixels: &[u8],
    mips: bool,
) -> serde_json::Value {
    json!({
        "format":"openscp.raster","schema_version":1,"profile":PROFILES[profile],"name":name,"source":null,
        "image":{"width":size[0],"height":size[1],"encoding":"rgba8-base64",
            "data":base64::engine::general_purpose::STANDARD.encode(pixels)},
        "parameters":null,"sampling":{"generateMips":mips,"metersPerPixel":0.75},
        "lot":{"colors":[[0,0,0,0],[255,0,0,0],[0,255,0,0],[0,0,255,0]],"baseTile":8,
          "borderColors":[[156,156,156],[156,156,156],[156,156,156],[156,156,156]],
          "borderPatternIndices":[0,0,0,0],"borderWidths":[0,0,0,0],"target":null},
        "decal":{"colors":["#ffffff","#ffffff","#ffffff","#ffffff"],
            "aspectRatio":size[0] as f64/size[1] as f64,"entryId":"","replaceInstance":"","atlas":null}
    })
}
impl Studio {
    pub(super) fn raster_list(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let r = &mut self.shell.tools.raster;
        let (Some(profile), Some(path)) = (r.profile, r.sources.current()) else {
            return;
        };
        if r.loading {
            return;
        }
        let dir = r.sources.directory.clone();
        r.loading = true;
        let generation = r.generation;
        // Catalogue scanning can outlive a tab change; ignore stale rows and
        // allow the editor and directory selector to remain usable meanwhile.
        let task = cx
            .background_executor()
            .spawn(async move { catalogue(&app, dir, path, profile) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let r = &mut s.shell.tools.raster;
                if r.generation != generation {
                    return;
                }
                r.loading = false;
                match result {
                    Ok((items, sheet)) => {
                        r.desk.lot.bind(sheet.as_ref());
                        r.desk.planner.bind(sheet.as_ref());
                        r.desk.sheet = sheet;
                        if let Some(art) = &mut r.desk.art
                            && art.profile == 0
                        {
                            art.invalidate();
                            r.desk.refresh()
                        }

                        r.browser.populate(&items);
                        r.catalogue = items;
                        r.listed = true;
                        r.filter(cx);
                    }
                    Err(e) if s.shell.page == Page::Raster => s.failed = Some(error_text(e)),
                    Err(_) => {}
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn raster_catalogue(&self, p: Palette, cx: &Context<Self>) -> Div {
        let r = &self.shell.tools.raster;
        let l = self.language;
        let profile = r.profile.unwrap_or(0);
        let owner = cx.weak_entity();
        let sources = stack()
            .flex_none()
            .w_full()
            .when(profile != 0, |d| d.h(px(470.)))
            .py_2()
            .gap_2()
            .bg(rgb(p.surface))
            .border_t_1()
            .border_color(rgb(p.line))
            .child(heading(if profile == 0 {
                l.t("新建地块", "New lot")
            } else {
                l.t("创建 / 载入副本", "Create / load copy")
            }))
            .when(profile < 3, |d| {
                d.child(
                    row()
                        .child(muted(p, l.t("宽 px", "W px")))
                        .child(div().min_w_0().flex_1().child(Input::new(&r.width)))
                        .child(muted(p, l.t("高 px", "H px")))
                        .child(div().min_w_0().flex_1().child(Input::new(&r.height))),
                )
                .child(ctl(
                    "new-raster-size",
                    if profile == 0 {
                        l.t("新建空白地块", "New blank lot")
                    } else {
                        l.t("创建空白副本", "Create blank copy")
                    },
                    false,
                    cx,
                    |s, w, cx| {
                        let r = &s.shell.tools.raster;
                        let size = |v: &Entity<InputState>| {
                            val(v, cx)
                                .trim()
                                .parse::<u32>()
                                .ok()
                                .filter(|n| (1..=4096).contains(n))
                        };
                        if let (Some(width), Some(height)) = (size(&r.width), size(&r.height)) {
                            s.raster_blank([width, height], w, cx)
                        } else {
                            s.failed = Some(
                                s.language
                                    .t(
                                        "宽高须为 1 到 4096 像素。",
                                        "Width and height must be between 1 and 4096 pixels.",
                                    )
                                    .into(),
                            );
                            cx.notify()
                        }
                    },
                ))
            });
        if profile == 0 {
            return sources;
        }
        let sources = sources
            .child(muted(p, l.t("已打开的包", "Opened packages")))
            .child(menu(
                "raster-packages",
                r.sources.paths.iter().map(|v| scope::name(v)).collect(),
                Some(r.sources.selected),
                l.t("选择资源包", "Choose package"),
                cx,
                |s, i, _, cx| {
                    let r = &mut s.shell.tools.raster;
                    r.sources.selected = i;
                    r.clear(cx);
                    s.raster_list(cx);
                    cx.notify()
                },
            ))
            .child(ctl(
                "raster-catalogue",
                if r.loading {
                    l.t("正在读取资源…", "Reading resources…")
                } else {
                    l.t("读取资源目录", "Load catalogue")
                },
                false,
                cx,
                |s, _, cx| s.raster_list(cx),
            ))
            .child(
                row().child(muted(p, l.t("筛选 TGI", "Filter TGI"))).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&r.query).cleanable(true)),
                ),
            )
            .when(r.listed, |d| {
                d.child(muted(
                    p,
                    format!(
                        "{} / {} {}",
                        r.visible.len(),
                        r.catalogue.len(),
                        l.t("项", "entries")
                    ),
                ))
            })
            .child(
                uniform_list("raster-sources", r.visible.len(), move |range, _, cx| {
                    let Some(entity) = owner.upgrade() else {
                        return vec![];
                    };
                    let r = &entity.read(cx).shell.tools.raster;
                    range
                        .filter_map(|i| {
                            let i = *r.visible.get(i)?;
                            let e = r.catalogue.get(i)?;
                            let owner = owner.clone();
                            Some(
                                stack()
                                    .id(("raster-resource", i))
                                    .h(px(42.))
                                    .justify_center()
                                    .px_2()
                                    .cursor_pointer().map(crate::ui::pressable)
                                    .hover(move |d| d.bg(rgb(p.hover)))
                                    .child(div().text_size(px(12.)).child(tgi(&e.tgi)))
                                    .child(muted(
                                        p,
                                        format!(
                                            "{}{}",
                                            tgi(&e.owner),
                                            e.entry_index
                                                .map(|idx| format!(" #{idx}"))
                                                .unwrap_or_default()
                                        ),
                                    ))
                                    .on_click(move |_, w, cx| {
                                        let _ = owner.update(cx, |s, cx| s.raster_entry(i, w, cx));
                                    }),
                            )
                        })
                        .collect()
                })
                .track_scroll(r.scroll.clone())
                .flex_1()
                .min_h_0()
                .w_full(),
            );
        sources
    }
}
#[cfg(test)]
mod tests {
    use super::{GRAFFITI, PROFILES, SIGN, snapshot};
    use base64::Engine as _;
    #[test]
    fn raster_profiles_export_lossless_mask_channels() {
        for (i, [w, h]) in [[64, 64], SIGN[0], GRAFFITI[0]].into_iter().enumerate() {
            let pixels = [0u8, 35, 193, 255].repeat((w * h) as usize);
            let v = snapshot(i, "测试".into(), [w, h], &pixels, true);
            assert_eq!(v["format"], "openscp.raster");
            assert_eq!(v["profile"], PROFILES[i]);
            assert_eq!(v["sampling"]["generateMips"], true);
            assert_eq!(v["image"]["encoding"], "rgba8-base64");
            assert_eq!(
                base64::engine::general_purpose::STANDARD
                    .decode(v["image"]["data"].as_str().unwrap())
                    .unwrap(),
                pixels
            );
        }
    }
}

#[path = "raster/projection.rs"]
mod projection;
#[path = "raster/board.rs"]
mod board;
#[path = "raster/controls.rs"]
mod controls;
#[path = "raster/dictionary.rs"]
mod dictionary;
#[path = "raster/files.rs"]
mod files;
#[path = "raster/ground.rs"]
mod ground;
#[path = "raster/lot_preview.rs"]
pub(in crate::ui::shell) mod lot_preview;
#[path = "raster/lettering.rs"]
pub(in crate::ui) mod lettering;
#[path = "raster/paint.rs"]
mod paint;
#[path="raster/project.rs"]
pub(in crate::ui::shell) mod project;
#[path = "raster/plan.rs"]
pub(in crate::ui::shell) mod plan;
#[path = "raster/planner.rs"]
mod planner;
#[path = "raster/sign.rs"]
mod sign;
use files::Format;
use gpui_component::color_picker::{ColorPickerEvent, ColorPickerState};
use paint::{Art, Brush, Pen, Pt};
use sign::Recipe;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
type Bitmap = Arc<RenderImage>;

struct Desk {
    draft: paint::Style,
    planner: planner::Planner,
    art: Option<Art>,
    brush: Brush,
    radius: i32,
    small_screen: ScrollHandle,
    sheet: Option<ground::Sheet>,
    lot: lot_preview::Panel,
    projection: projection::Overlay,
    pattern_base: bool,
    mode: usize,
    palette: usize,
    options: sign::decal::Options,
    free: bool,
    fold: [bool; 6],
    caption: Entity<InputState>,
    seed: Entity<InputState>,
    name: Entity<InputState>,
    colors: [Entity<InputState>; 4],
    pickers: [Entity<ColorPickerState>; 4],
    entry: Entity<InputState>,
    replace: Entity<InputState>,
    layout: Rc<Cell<(Vec2, f32)>>,
    zoom: f32,
    pan: Vec2,
    panning: Option<Vec2>,
    cursor: Option<Pt>,
    drag: Vec<Pt>,
    drawing: bool,
    tiles: Rc<RefCell<board::Tiles>>,
    variants: RefCell<Option<(Recipe, Vec<Bitmap>)>>,
    counter: u64,
    night: bool,
    playing: bool,
}
fn set(
    input: &Entity<InputState>,
    value: impl Into<SharedString>,
    w: &mut Window,
    cx: &mut Context<Studio>,
) {
    let value = value.into();
    if input.read(cx).value() != value {
        input.update(cx, |i, cx| i.set_value(value, w, cx))
    }
}
impl Desk {
    fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let caption = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .rows(2)
                .default_value("ORBIT\nHOTEL")
        });
        let seed = field(w, cx, "2076");
        let name = field(w, cx, "Raster");
        let colors =
            std::array::from_fn(|i| field(w, cx, format!("#{:06x}", sign::SIGN_COLORS[i])));
        let pickers = std::array::from_fn(|i| {
            let picker =
                cx.new(|cx| ColorPickerState::new(w, cx).default_value(rgb(sign::SIGN_COLORS[i])));
            cx.subscribe_in(
                &picker,
                w,
                move |s, _, ColorPickerEvent::Change(value): &ColorPickerEvent, w, cx| {
                    let Some(value) = value else { return };
                    let d = &mut s.shell.tools.raster.desk;
                    if d.style().layers[i].locked {
                        return;
                    }
                    let rgb = value.to_rgb();
                    let channel = |v: f32| (v * 255.).round() as u8;
                    let n = u32::from_be_bytes([0, channel(rgb.r), channel(rgb.g), channel(rgb.b)]);
                    if d.style().colors[i] != n {
                        d.change_style(|s| s.colors[i] = n)
                    }
                    set(&d.colors[i], format!("#{n:06x}"), w, cx);
                    cx.notify()
                },
            )
            .detach();
            picker
        });
        let entry = field(w, cx, "");
        let replace = field(w, cx, "");
        for (i, input) in [&caption, &seed, &name, &entry, &replace]
            .into_iter()
            .chain(colors.iter())
            .enumerate()
        {
            cx.subscribe_in(
                input,
                w,
                move |s, f, event: &gpui_component::input::InputEvent, w, cx| {
                    if !matches!(event, gpui_component::input::InputEvent::Change) {
                        return;
                    }
                    let value = val(&f, cx);
                    let d = &mut s.shell.tools.raster.desk;
                    match i {
                        2 if d.style().name != value => d.change_style(|v| v.name = value),
                        3 | 4 => {
                            let k = if i == 3 { "entryId" } else { "replaceInstance" };
                            if d.style().meta["decal"][k].as_str().unwrap_or("") != value {
                                d.change_style(|v| v.meta["decal"][k] = json!(value))
                            }
                        }
                        5..=8 => {
                            let raw = value.trim_start_matches('#');
                            if raw.len() == 6
                                && let Some(color) = hex(raw)
                                && d.style().colors[i - 5] != color
                            {
                                d.change_style(|v| v.colors[i - 5] = color);
                                d.pickers[i - 5]
                                    .update(cx, |picker, cx| picker.set_value(rgb(color), w, cx))
                            }
                        }
                        _ => {}
                    }
                    cx.notify()
                },
            )
            .detach()
        }
        Self {
            draft: paint::Style::new(1),
            planner: planner::Planner::new(w, cx),
            art: None,
            brush: Brush::default(),
            radius: 16,
            small_screen: ScrollHandle::new(),
            sheet: None,
            lot: Default::default(),
            projection: Default::default(),
            pattern_base: false,
            mode: 0,
            palette: 0,
            options: Default::default(),
            free: false,
            fold: [true, true, false, true, false, false],
            caption,
            seed,
            name,
            colors,
            pickers,
            entry,
            replace,
            layout: Default::default(),
            zoom: 1.,
            pan: Vec2::ZERO,
            panning: None,
            cursor: None,
            drag: vec![],
            drawing: false,
            tiles: Default::default(),
            variants: Default::default(),
            counter: 0,
            night: false,
            playing: true,
        }
    }
    fn recipe(&self, cx: &App) -> Option<Recipe> {
        let caption = if sign::decal::text(self.mode) {
            val(&self.caption, cx)
        } else {
            String::new()
        };
        let mut r = Recipe::parse(
            self.mode,
            &caption,
            val(&self.seed, cx).trim().parse().ok()?,
            self.palette,
        )?;
        if self.mode >= sign::decal::CLASSIC {
            r.options = self.options;
        }
        Some(r)
    }
    fn install(
        &mut self,
        profile: usize,
        art: Option<Art>,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        self.counter += 1;
        self.planner.installed(art.as_ref(), w, cx);
        self.small_screen.set_offset(point(px(0.), px(0.)));
        self.art = None;
        self.draft = paint::Style::new(profile);
        self.brush = Brush::default();
        self.fold = [true, true, false, art.is_none(), false, false];
        self.pan = Vec2::ZERO;
        self.zoom = 1.;
        self.panning = None;
        self.cursor = None;
        self.drag.clear();
        self.drawing = false;
        self.mode = if profile == 2 { 16 } else { 0 };
        self.palette = if profile == 2 { 2 } else { 0 };
        self.options = Default::default();
        self.free = false;
        self.tiles.borrow_mut().reset();
        self.variants.take();
        let style = art
            .as_ref()
            .map(|art| art.style.clone())
            .unwrap_or_else(|| paint::Style::new(profile));
        if let Some(recipe) = &style.recipe {
            self.mode = recipe.mode;
            self.palette = recipe.palette;
            self.options = recipe.options;
            self.fold[1] = false;
            self.free = false
        } else if art
            .as_ref()
            .is_some_and(|a| a.pixels.iter().any(|&c| c != 0))
        {
            self.free = true;
            self.fold[1] = false
        }
        set(
            &self.caption,
            style
                .recipe
                .as_ref()
                .map(|r| r.title().replace(' ', "\n"))
                .unwrap_or_else(|| {
                    if self.free || !sign::decal::text(self.mode) {
                        String::new()
                    } else {
                        "ORBIT\nHOTEL".into()
                    }
                }),
            w,
            cx,
        );
        set(
            &self.seed,
            style
                .recipe
                .as_ref()
                .map(|r| r.seed)
                .unwrap_or(2076)
                .to_string(),
            w,
            cx,
        );
        set(&self.name, style.name, w, cx);
        set(
            &self.entry,
            style.meta["decal"]["entryId"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            w,
            cx,
        );
        set(
            &self.replace,
            style.meta["decal"]["replaceInstance"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            w,
            cx,
        );
        for (i, c) in style.colors.into_iter().enumerate() {
            set(&self.colors[i], format!("#{c:06x}"), w, cx);
            self.pickers[i].update(cx, |picker, cx| picker.set_value(rgb(c), w, cx));
        }
        self.lot = Default::default();
        self.art = art;
        self.refresh();
        cx.notify()
    }
    fn refresh(&mut self) {
        if let Some(art) = &mut self.art {
            self.tiles.borrow_mut().update(art, self.sheet.as_ref())
        }
    }
    fn end_path(&mut self, commit: bool) {
        if let Some(art) = &mut self.art {
            if commit {
                art.finish()
            } else {
                art.reset_preview()
            }
        }
        self.drawing = false;
        self.drag.clear();
        self.panning = None;
        self.refresh()
    }
    fn history(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Studio>) {
        self.end_path(false);
        if let Some(art) = &mut self.art {
            let before = art.style.recipe.clone();
            art.undo(redo);
            self.lot.history(art, self.sheet.as_ref());
            if before != art.style.recipe {
                self.sync_design(w, cx);
            }
        }
        self.refresh()
    }
    fn select(&mut self, pen: Pen) {
        self.end_path(false);
        self.brush.pen = pen
    }
}
impl Tools {
    pub(crate) fn raster_dirty(&self) -> bool {
        self.raster.desk.art.as_ref().is_some_and(Art::dirty)
    }
}
impl Studio {
    pub(crate) fn raster_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = &e.keystroke;
        let command = k.modifiers.control || k.modifiers.platform;
        let d = &mut self.shell.tools.raster.desk;
        if d.lot.expanded.is_some() {
            if k.key=="escape" {
                d.lot.expanded=None;
                d.lot.moving=None;
                cx.notify();
            }
            return true
        }
        if d.planner.enabled {
            if k.key == "escape" {
                d.planner.cancel();
                cx.notify();
                return true;
            }
            return false;
        }
        if d.art.is_none() {
            return false;
        }
        match k.key.as_str() {
            "z" if command => d.history(k.modifiers.shift, w, cx),
            "y" if command => d.history(true, w, cx),
            "s" if command => self.raster_save(Format::Json, cx),
            "escape" if !d.drag.is_empty() => d.end_path(false),
            "enter" if !d.drag.is_empty() => d.end_path(true),
            "b" if !command => d.select(Pen::Brush),
            "e" if !command => d.select(Pen::Eraser),
            "i" if !command => d.select(Pen::Picker),
            "f" if !command => d.select(Pen::Fill),
            "0" if !command => {
                d.zoom = 1.;
                d.pan = Vec2::ZERO
            }
            "[" => d.brush.width = (d.brush.width - 1).max(1),
            "]" => d.brush.width = (d.brush.width + 1).min(256),
            _ => return false,
        }
        cx.notify();
        true
    }
    fn raster_replace(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.shell.working {
            return;
        }
        if !self.shell.tools.raster_dirty() {
            run(self, w, cx);
            return;
        }
        let l = self.language;
        let ask = w.prompt(
            PromptLevel::Warning,
            l.t(
                "放弃当前 Raster 中未保存的修改？",
                "Discard unsaved changes to this raster?",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = ask.await {
                let _ = this.update_in(cx, run);
            }
        })
        .detach()
    }
    fn raster_install(
        &mut self,
        profile: usize,
        art: Option<Art>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let change = self.shell.tools.raster.profile != Some(profile);
        let mut art = art;
        let desk = &self.shell.tools.raster.desk;
        if !change
            && desk.art.is_none()
            && let Some(art) = &mut art
            && art.style.meta.is_null()
        {
            let draft = &desk.draft;
            art.style.layers = draft.layers;
            art.style.vertical = draft.vertical;
            art.style.speed = draft.speed;
            art.style.marquee = draft.marquee;
            if art.style.recipe.is_none() {
                art.style.colors = draft.colors
            }
            art.style.meta = draft.meta.clone();
            if draft.name != "Raster" && art.style.recipe.is_none() {
                art.style.name = draft.name.clone()
            }
        }

        if let Some(art) = &art {
            self.shell.tools.mips = art.style.meta["sampling"]["generateMips"]
                .as_bool()
                .unwrap_or(true)
        }
        let r = &mut self.shell.tools.raster;
        r.profile = Some(profile);
        if change {
            r.clear(cx);
            set(&r.query, "", w, cx)
        }
        if let Some(art) = &art {
            set(&r.width, art.size[0].to_string(), w, cx);
            set(&r.height, art.size[1].to_string(), w, cx)
        }
        let brush = r.desk.brush;
        r.desk.install(profile, art, w, cx);
        if !change {
            r.desk.brush = brush
        }

        self.failed = None;
        self.saved = false;
        if change {
            self.raster_list(cx)
        }
        cx.notify()
    }
    fn raster_profile(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.tools.raster.profile == Some(i) {
            return;
        }
        self.raster_replace(w, cx, move |s, w, cx| s.raster_install(i, None, w, cx))
    }
    fn raster_blank(&mut self, size: [u32; 2], w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.shell.tools.raster.profile else {
            return;
        };
        self.raster_replace(w, cx, move |s, w, cx| {
            s.raster_install(
                profile,
                Some(Art::new(
                    profile,
                    size,
                    vec![0; (size[0] * size[1] * 4) as usize],
                )),
                w,
                cx,
            )
        })
    }
    fn raster_open_task(
        &mut self,
        op: impl FnOnce() -> Result<Art, CommandError> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = &self.shell.tools.raster.desk;
        let ticket = (d.counter, d.art.as_ref().map(|a| a.revision));
        let task = cx.background_executor().spawn(async move { op() });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |s, w, cx| {
                let d = &s.shell.tools.raster.desk;
                if ticket != (d.counter, d.art.as_ref().map(|a| a.revision)) || !d.drag.is_empty() {
                    return;
                }
                match result {
                    Ok(art) => s.raster_install(art.profile, Some(art), w, cx),
                    Err(e) => {
                        s.failed = Some(error_text(e));
                        cx.notify()
                    }
                }
            });
        })
        .detach()
    }
    fn raster_entry(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let r = &self.shell.tools.raster;
        let (Some(source), Some(profile), Some(app)) = (
            r.catalogue.get(index).cloned(),
            r.profile,
            self.shell.services.clone(),
        ) else {
            return;
        };
        let dir = r.sources.directory.clone();
        let l = self.language;
        self.raster_replace(w, cx, move |s, w, cx| {
            s.raster_open_task(move || files::entry(&app, dir, source, profile, l), w, cx)
        })
    }
    fn raster_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.raster_files(None, w, cx)
    }
    fn raster_drop(&mut self, files: Vec<std::path::PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        self.raster_files(Some(files), w, cx)
    }
    fn raster_files(&mut self, dropped: Option<Vec<std::path::PathBuf>>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.shell.tools.raster.profile else {
            return;
        };
        let l = self.language;
        let q = crate::ui::path_dialog::pick_or_drop(cx, dropped, PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                l.t("导入图片或 Raster JSON", "Import image or raster JSON")
                    .into(),
            ),
        }, &[]);
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = q.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |s, w, cx| {
                    s.raster_replace(w, cx, move |s, w, cx| {
                        s.raster_open_task(move || files::import(&path, profile, l), w, cx)
                    })
                });
            }
        })
        .detach()
    }
    fn raster_save(&mut self, kind: Format, cx: &mut Context<Self>) {
        let r = &self.shell.tools.raster;
        let d = &r.desk;
        let Some(art) = &d.art else { return };
        if !d.drag.is_empty() || self.shell.working {
            return;
        }
        let l = self.language;
        if matches!(kind, Format::Atlas | Format::Package) && art.style.marquee {
            return;
        }
        let name = art
            .style
            .name
            .trim()
            .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "-");
        if name.is_empty() {
            self.failed = Some(l.t("请输入文档名。", "Enter a document name.").into());
            cx.notify();
            return;
        }
        let suffix = match kind {
            Format::Png => "png",
            Format::Json => "raster.json",
            _ => "package",
        };
        let q = crate::ui::path_dialog::save(cx, &std::env::current_dir().unwrap_or_default(),
            Some(&format!("{name}.{suffix}")),
        );
        let ticket = (d.counter, art.revision);
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = q.await {
                let _ = this.update(cx, |s, cx| {
                    let r = &s.shell.tools.raster;
                    let Some(art) = &r.desk.art else { return };
                    if (r.desk.counter, art.revision) != ticket {
                        return;
                    }
                    let data = files::schema(art, s.shell.tools.mips);
                    let dir = r.sources.directory.clone();
                    let owner = art.owner_path.clone();
                    s.service(
                        cx,
                        move |app| files::save(app, path, kind, data, owner, dir, l),
                        move |s, _, _| {
                            let d = &mut s.shell.tools.raster.desk;
                            if let Some(art) = &mut d.art
                                && (d.counter, art.revision) == ticket
                            {
                                if kind == Format::Json {
                                    art.saved = art.revision
                                }
                                s.saved = true
                            }
                        },
                    )
                });
            }
        })
        .detach()
    }
    fn raster_generate(&mut self, choice: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let r = &mut self.shell.tools.raster;
        let profile = r.profile.unwrap_or(1);
        let d = &mut r.desk;
        if !d.free && d.style().layers.iter().any(|l| l.locked) {
            return;
        }
        if d.free && choice.is_none() {
            if let Some(art) = &mut d.art {
                let text = val(&d.caption, cx);
                let Some(mask) = lettering::mask(art.size, &text) else {
                    self.failed = Some(
                        self.language
                            .t(
                                "使用不超过 240 个字符，需有对应的系统字体。",
                                "Use up to 240 characters supported by an installed font.",
                            )
                            .into(),
                    );
                    cx.notify();
                    return;
                };
                for (i, slot) in mask.into_iter().enumerate() {
                    if slot > 0 {
                        let x = i % art.size[0] as usize;
                        let y = i / art.size[0] as usize;
                        art.paint(
                            [x as i32, y as i32],
                            Brush {
                                pen: Pen::Brush,
                                ..d.brush
                            },
                        )
                    }
                }
                art.finish();
                d.refresh();
                cx.notify()
            }
            return;
        }
        let Some(mut recipe) = d.recipe(cx) else {
            return;
        };
        if let Some(index) = choice {
            recipe.seed = recipe.seed.wrapping_add(index as u32)
        }
        let graphic = recipe.mode >= sign::decal::CLASSIC;
        let label = if graphic && recipe.sub.is_empty() {
            Some(format!("{} #{}", controls::design_name(recipe.mode, self.language), recipe.seed))
        } else {
            None
        };
        if let Some(art) = &mut d.art
            && let Some(old) = art.style.recipe.as_ref()
            && old.mode == recipe.mode
            && art.size == recipe.size()
            && (graphic || choice.is_none())
        {
            if !graphic {
                recipe.seed = old.seed;
                recipe.palette = old.palette;
            }
            if *old != recipe {
                art.revise(recipe);
                if let Some(name) = label {
                    art.style.name = name;
                }
                d.sync_design(w, cx);
                d.refresh();
                cx.notify();
            }
            return;
        }
        self.raster_replace(w, cx, move |s, w, cx| {
            let mut art = Art::sign(recipe, profile);
            if let Some(name) = label {
                art.style.name = name;
            }
            s.raster_install(profile, Some(art), w, cx)
        })
    }
    fn raster_mural(&mut self, kind: usize, w: &mut Window, cx: &mut Context<Self>) {
        let seed = val(&self.shell.tools.raster.desk.seed, cx)
            .parse()
            .unwrap_or(2076);
        self.raster_replace(w, cx, move |s, w, cx| {
            let (size, bytes) = sign::mural(kind, seed);
            let mut art = Art::new(2, size, bytes);
            art.style.name = format!(
                "{} #{seed}",
                [
                    s.language.t("像素机器人", "Pixel robot"),
                    s.language.t("日落街区", "Sunset skyline"),
                    s.language.t("几何花卉", "Geometric flower")
                ][kind]
            );
            s.raster_install(2, Some(art), w, cx);
            set(&s.shell.tools.raster.desk.seed, seed.to_string(), w, cx);
        })
    }
}

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "raster/headless.rs"]
mod headless;
