//! Maps owns its camera and selection. The inline pane and fullscreen
//! sheet share one GPU scene and the last completed frame.
use super::scope::Sources;
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::{
    Disableable, Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use sc_properties::{region_3d::Region3DPlot, region_state::StateSource};
use service::map_panel::{
    Region3DDto, RegionSummaryDto, map_panel_list_regions, map_panel_region_3d,
};
use std::{cell::Cell, rc::Rc};
#[path = "region/assets.rs"]
mod assets;
#[path = "region/authored.rs"]
mod authored;
pub(crate) use render_gpu::Scene as MapScene;
#[path = "region/details.rs"]
mod details;
#[path = "region/guide.rs"]
mod guide;
#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "region/headless.rs"]
mod headless;
#[path = "region/loading.rs"]
mod loading;
#[path = "region/orbit.rs"]
mod orbit;
#[path = "region/gpu.rs"]
mod render_gpu;
#[cfg(all(feature = "shell-smoke", debug_assertions))]
#[path = "region/review.rs"]
mod review;
#[path = "region/viewport.rs"]
mod viewport;
use orbit::Orbit;
use render_gpu::{Scene, Shot};
pub(in crate::ui::shell) use viewport::ResourcePreview;

const KINDS: [(&str, &str, u32); 7] = [
    ("土壤", "Soil", 0xa06a3b),
    ("区域地下水", "Regional Groundwater", 0x2f86eb),
    ("城市地下水", "City Groundwater", 0x2f86eb),
    ("森林", "Forest", 0x2e9e44),
    ("煤矿", "Coal", 0x4a423c),
    ("原矿", "Raw Ore", 0xf0b429),
    ("原油", "Crude Oil", 0x26221f),
];
const IDS: [u32; 7] = [
    0x28f896a4, 0, 0x0f92dc56, 0x1d52be3e, 0xd779c976, 0xd74af22b, 0x76d10ff2,
];
const COVERAGE: [u32; 9] = [
    IDS[4], IDS[5], IDS[6], IDS[2], IDS[3], IDS[0], 0x5b9db0f3, 0x1d716f2e, 0xf69df1c6,
];
type Image = Arc<RenderImage>;

pub(super) struct Panel {
    pub sources: Sources,
    pub scope_error: Option<String>,
    pub regions: Vec<RegionSummaryDto>,
    guide: Option<guide::Guide>,
    group: Option<usize>,
    preview: Option<Plan>,
    loader: loading::Loader,
    generation: u64,
    fullscreen: bool,
    narrow: Option<Pixels>,
    resource: Option<usize>,
    controls: [bool; 4],
    selected: Option<usize>,
    opacity: Entity<SliderState>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    camera: Orbit,
    drag: Option<(MouseButton, Vec2, Vec2)>,
    frame: Option<(Shot, Image)>,
    last_frame: std::time::Instant,
    wave_pending: bool,
}
struct Plan {
    engine: Option<Box<Scene>>,
    sites: Vec<Region3DPlot>,
    summaries: Vec<Summary>,
    extent: f32,
    origin: Vec2,
    spacing: f32,
    sea: f32,
    peak: f32,
    water: bool,
    available: [bool; 7],
    status: String,
    roads: bool,
}
struct Summary {
    environment: Option<String>,
    coverage: [Option<f32>; 9],
}
impl Plan {
    fn home(&self) -> Orbit {
        let mut camera = Orbit::reset(self.extent);
        camera.target = (self.origin + Vec2::splat(self.extent * 0.5)).extend(0.);
        camera
    }
}
fn title(l: Locale, zh: &Option<String>, en: &Option<String>, fallback: &str) -> String {
    (if l.0 {
        en.as_ref().or(zh.as_ref())
    } else {
        zh.as_ref().or(en.as_ref())
    })
    .cloned()
    .unwrap_or_else(|| fallback.to_owned())
}
fn site_name(l: Locale, plot: &Region3DPlot) -> String {
    if plot.kind == "greatwork" {
        l.t("伟大工程位", "Great Work Site").into()
    } else {
        if l.0 {
            plot.name_en
                .clone()
                .unwrap_or_else(|| format!("{} {}", l.t("城市地块", "City Site"), plot.uid))
        } else {
            plot.name
                .clone()
                .or_else(|| plot.name_en.clone())
                .unwrap_or_else(|| plot.uid.to_string())
        }
    }
}

// map-state-fields.ts. The second channel distinguishes an observed
// zero from a region where no city raster exists, including at city edges.
fn field(
    pixels: &mut [u8],
    sources: &[StateSource],
    origin: Vec2,
    spacing: f32,
    side: u32,
    id: u32,
) -> bool {
    let mut present = false;
    for src in sources {
        let Some([x0, y0, x1, y1]) = src.bounds else {
            continue;
        };
        let Some(map) = src.maps.iter().find(|m| m.id == id && m.size > 0) else {
            continue;
        };
        present = true;
        let coord =
            |v: f32, start: f32| ((v - start) / spacing).ceil().clamp(0., side as f32) as u32;
        let cell = |v: f32, min: f32, max: f32| {
            (((v - min) / (max - min) * map.size as f32) as usize).min(map.size - 1)
        };
        for y in coord(y0, origin.y)..coord(y1, origin.y) {
            let row = cell(origin.y + y as f32 * spacing, y0, y1) * map.size;
            for x in coord(x0, origin.x)..coord(x1, origin.x) {
                let col = cell(origin.x + x as f32 * spacing, x0, x1);
                let value = map.values.get(row + col).copied().unwrap_or_default();
                let index = ((y * side + x) * 2) as usize;
                pixels[index] = (value.clamp(0, 65535) as f32 / 257.).round() as u8;
                pixels[index + 1] = 255;
            }
        }
    }
    present
}
fn coverage(src: Option<&StateSource>) -> [Option<f32>; 9] {
    COVERAGE.map(|id| {
        let map = src?
            .maps
            .iter()
            .find(|m| m.id == id && !m.values.is_empty())?;
        Some(100. * map.values.iter().filter(|v| **v > 0).count() as f32 / map.values.len() as f32)
    })
}
fn prepare(
    gpu: &Gpu,
    dto: Region3DDto,
    cancel: &std::sync::atomic::AtomicBool,
) -> anyhow::Result<Plan> {
    #[cfg(test)]
    let start = std::time::Instant::now();
    let layers = dto.static_layers.as_ref();
    let sources = layers.map(|v| v.sources.as_slice()).unwrap_or_default();
    let origin = Vec2::from(dto.origin_world);
    let spacing = dto.meters_per_pixel;
    let extent = dto.size as f32 * spacing;
    let stride = (dto.size * dto.size * 2) as usize;
    let extra = [0x1d716f2e, service::resources::POLLUTION];
    let custom = sources
        .iter()
        .any(|s| s.maps.iter().any(|m| extra.contains(&m.id)));
    let mut fields = vec![0; stride * if custom { 9 } else { 7 }];
    if custom {
        for (i, id) in extra.into_iter().enumerate() {
            field(
                &mut fields[(7 + i) * stride..(8 + i) * stride],
                sources,
                origin,
                spacing,
                dto.size,
                id,
            );
        }
    }
    let available = std::array::from_fn(|i| {
        let local = IDS[i] != 0
            && field(
                &mut fields[i * stride..(i + 1) * stride],
                sources,
                origin,
                spacing,
                dto.size,
                IDS[i],
            );
        local || matches!(i, 0 | 1 | 3)
    });
    let summaries = dto
        .plots
        .iter()
        .map(|s| {
            let environment = layers
                .and_then(|v| v.cities.iter().find(|c| c.site == s.uid))
                .map(|c| c.environment.clone());
            Summary {
                environment,
                coverage: coverage(
                    sources
                        .iter()
                        .find(|r| r.site == s.uid && r.bounds.is_some()),
                ),
            }
        })
        .collect();
    #[cfg(test)]
    eprintln!("map prepare state grids: {:?}", start.elapsed());
    let engine = Scene::new(gpu, &dto, fields, cancel)?;
    Ok(Plan {
        origin,
        spacing,
        extent,
        summaries,
        available,
        sites: dto.plots,
        status: dto.static_status,
        sea: dto.water_z,
        peak: engine.peak,
        water: engine.water_present,
        roads: dto.road_assets.is_some(),
        engine: Some(Box::new(engine)),
    })
}

impl Panel {
    pub fn new(cx: &mut Context<Studio>) -> Self {
        cx.observe_self(|s, _| {
            if s.shell.page != Page::Maps && s.shell.tools.map.loader.busy() {
                s.shell.tools.map.loader.cancel();
            }
        })
        .detach();
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(5.)
                .default_value(75.)
        });
        cx.subscribe(&opacity, |_, _, _: &SliderEvent, cx| cx.notify())
            .detach();
        Self {
            fullscreen: false,
            narrow: None,
            sources: Default::default(),
            scope_error: None,
            regions: vec![],
            guide: None,
            group: None,
            preview: None,
            loader: Default::default(),
            resource: None,
            controls: [true; 4],
            selected: None,
            opacity,
            bounds: Default::default(),
            generation: 0,
            camera: Orbit::reset(1.),
            drag: None,
            frame: None,
            last_frame: std::time::Instant::now(),
            wave_pending: false,
        }
    }
    pub fn reset(&mut self, cx: &mut Context<Studio>) {
        self.loader.reset();
        self.generation = self.generation.wrapping_add(1);
        self.fullscreen = false;
        self.group = None;
        self.resource = None;
        self.selected = None;
        self.drag = None;
        self.preview = None;
        self.wave_pending = false;
        if let Some((_, old)) = self.frame.take() {
            crate::ui::frame_retirement::retire(cx, old);
        }
    }
}
// The opened-package name and region label are intentionally shorter
// than their respective menu rows, especially with translated region names.
fn picker(
    id: &'static str,
    values: Vec<String>,
    selected: Option<usize>,
    label: String,
    guided_item: Option<(usize, tour::Anchor)>,
    cx: &Context<Studio>,
    on_select: fn(&mut Studio, usize, &mut Context<Studio>),
) -> AnyElement {
    let package = id == "region-file";
    let icon = if package {
        "lucide/Package.svg"
    } else {
        "lucide/MapPin.svg"
    };
    let width = px(if package { 320. } else { 300. });
    let owner = cx.weak_entity();
    let empty = values.is_empty();
    let button = Button::new(id).map(crate::ui::pressable)
        .small()
        .h(px(34.))
        .max_w(px(336.))
        .disabled(empty)
        .when(package, |v| {
            v.icon(Icon::default().path(icon).size(px(14.)))
        })
        .child(div().min_w_0().truncate().child(label))
        .tab_index(if package { 1 } else { 2 })
        .tab_stop(!empty)
        .dropdown_caret(true);
    if empty {
        return div().opacity(0.48).child(button).into_any_element();
    }
    button
        .dropdown_menu(move |mut menu, _, _| {
            for (i, label) in values.iter().enumerate() {
                let owner = owner.clone();
                let mark = if selected == Some(i) {
                    "lucide/Check.svg"
                } else {
                    icon
                };
                let item = if let Some((_, anchor)) = guided_item.as_ref().filter(|(idx, _)| *idx == i)
                {
                    let anchor = anchor.clone();
                    let label = label.clone();
                    PopupMenuItem::element(move |_, _| {
                        // Include the popup's leading icon and gap in the outline.
                        anchor.mark_menu_item(
                            div().debug_selector(|| "map-guide-option".into())
                                .flex_1()
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .ml(-px(20.))
                                .pl(px(20.))
                                .child(label.clone()),
                        )
                    })
                } else {
                    PopupMenuItem::new(label.clone())
                };
                menu = menu.item(
                    item.icon(Icon::default().path(mark))
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                if !s.shell.working {
                                    on_select(s, i, cx)
                                }
                            });
                        }),
                );
            }
            menu.min_w(width).max_w(width)
        })
        .into_any_element()
}
impl Studio {
    pub(in crate::ui::shell) fn map_fullscreen(&self) -> bool {
        self.shell.page == Page::Maps && self.shell.tools.map.fullscreen
    }
    pub(in crate::ui::shell) fn close_map_fullscreen(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.map_fullscreen() {
            return false;
        }
        self.shell.tools.map.fullscreen = false;
        cx.notify();
        true
    }
    pub(in crate::ui::shell) fn map_source(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let m = &self.shell.tools.map;
        let files = picker(
            "region-file",
            m.sources.paths.iter().map(|s| scope::name(s)).collect(),
            Some(m.sources.selected),
            m.sources
                .current()
                .map(|s| scope::name(&s))
                .unwrap_or_else(|| l.t("选择已加载的资源包", "Choose a loaded package").into()),
            None,
            cx,
            Studio::map_file,
        );
        let regions = picker(
            "region-group",
            m.regions
                .iter()
                .map(|r| {
                    format!(
                        "{}（{}）",
                        title(l, &r.display_name, &r.display_name_en, &r.group),
                        r.plot_count
                    )
                })
                .collect(),
            m.group,
            m.group
                .and_then(|i| m.regions.get(i))
                .map(|r| title(l, &r.display_name, &r.display_name_en, &r.group))
                .unwrap_or_else(|| l.t("选择区域", "Pick a region").into()),
            m.guided_item(),
            cx,
            |s, i, cx| s.shell.tools.map.select_group(i, cx),
        );
        let files = m.mark_picker(guide::Spot::Package, files);
        let regions = m.mark_picker(guide::Spot::Region, regions);
        let busy = m.loader.busy();
        let ready = m.group.is_some() && !busy && !self.shell.working;
        let top = stack().tab_group().flex_1().min_w_0().gap_3().child(
            row()
                .flex_none()
                .flex_wrap()
                .justify_between()
                .py_2()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(
                    row()
                        .child(
                            Icon::default()
                                .path("lucide/Map.svg")
                                .size(px(19.))
                                .text_color(rgb(p.brand)),
                        )
                        .child(heading(Page::Maps.title(l)).text_size(px(16.))),
                )
                .child(
                    row().flex_wrap().child(files).child(regions).child(
                        ctl(
                            "region-render",
                            if busy && m.group.is_some() {
                                l.t(
                                    "渲染中…（首次含 ED 求解，较慢）",
                                    "Rendering… (first pass solves ED, takes a while)",
                                )
                            } else {
                                l.t("渲染", "Render")
                            },
                            true,
                            cx,
                            move |s, _, cx| {
                                if ready {
                                    s.render_map(cx)
                                }
                            },
                        )
                        .h(px(34.))
                        .debug_selector(|| "region-render".into())
                        .map(|d| m.guide_mark(guide::Spot::Render, d))
                        .flex_row_reverse()
                        .px_3()
                        .child(Icon::default().path("lucide/Play.svg").size(px(14.)))
                        .when(ready, |d| d.tab_index(3))
                        .when(!ready, |d| d.opacity(0.48).cursor_default()),
                    ),
                ),
        );
        let top = top.when_some(m.loader.error.as_ref(), |d, error| {
            d.child(
                row()
                    .debug_selector(|| "map-read-error".into())
                    .border_l_2()
                    .border_color(rgb(p.danger))
                    .px_2()
                    .child(div().flex_1().text_color(rgb(p.danger)).child(format!(
                        "{} · {}",
                        l.t("地图读取失败", "Map read failed"),
                        crate::ui::feedback::message(error, l)
                    )))
                    .child(
                        ctl(
                            "map-retry",
                            l.t("重试", "Retry"),
                            false,
                            cx,
                            |s, _, cx| {
                                let m = &s.shell.tools.map;
                                if m.group.is_some() {
                                    s.render_map(cx)
                                } else {
                                    s.map_file(m.sources.selected, cx)
                                }
                            },
                        )
                        .tab_index(4)
                        .debug_selector(|| "map-retry".into()),
                    ),
            )
        });
        // flex_1 sets a zero basis, which would collapse the viewer when
        // the workspace switches to a vertically scrolling column.
        let card = panel(p).p_0().gap_0().overflow_hidden().when(
            m.narrow.is_none() || m.fullscreen || m.preview.is_none(),
            |d| d.flex_1().h_full(),
        );
        let Some(data) = &m.preview else {
            if busy && m.group.is_some() {
                return top.child(card.child(startup_loading(
                    "region-loading",
                    p,
                    l.t("正在生成地图预览…", "Rendering map preview…"),
                )));
            }
            let hint = if busy {
                l.t("正在加载区域数据…", "Loading region data…")
            } else if m.sources.paths.is_empty() {
                l.t("未找到区域地形包，请在本页选择 SimCityData 目录。","No region terrain packages found. Choose your SimCityData folder on this page.")
            } else {
                l.t(
                    "选择已加载的资源包和区域，点击「渲染」查看地图。",
                    "Choose a loaded package and a region, then click Render to preview the map.",
                )
            };
            let lattice = canvas(
                |_, _, _| (),
                move |b, _, w, _| {
                    let tint = rgba((p.brand << 8) | 30);
                    let mut path = PathBuilder::stroke(px(1.));
                    for i in 0..=(f32::from(b.size.width) / 32.) as usize {
                        let x = b.left() + px(i as f32 * 32.);
                        path.move_to(point(x, b.top()));
                        path.line_to(point(x, b.bottom()));
                    }
                    for j in 0..=(f32::from(b.size.height) / 32.) as usize {
                        let y = b.top() + px(j as f32 * 32.);
                        path.move_to(point(b.left(), y));
                        path.line_to(point(b.right(), y));
                    }
                    if let Ok(line) = path.build() {
                        w.paint_path(line, tint);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full();
            return top.child(
                card.relative()
                    .items_center()
                    .justify_center()
                    .child(lattice)
                    .child(
                        panel(p)
                            .debug_selector(|| "region-empty".into())
                            .shadow_md()
                            .max_w(px(400.))
                            .items_center()
                            .text_center()
                            .gap_2()
                            .child(
                                Icon::default()
                                    .path("lucide/Map.svg")
                                    .size(px(32.))
                                    .text_color(rgb(p.muted)),
                            )
                            .child(heading(l.t("暂无地图预览", "No map preview yet")))
                            .child(muted(p, hint)),
                    ),
            );
        };
        let Some(r) = m.group.and_then(|i| m.regions.get(i)) else {
            return top;
        };

        let title = title(l, &r.display_name, &r.display_name_en, &r.group);
        let viewer = card
            .tab_group()
            .relative()
            .child(m.toolbar(data, title, p, cx))
            .child(m.plot(p, cx, data))
            .child(m.switches(p, cx).when(m.fullscreen, |bar| {
                bar.absolute()
                    .top(px(110.))
                    .right(px(24.))
                    .flex_col()
                    .items_start()
                    .rounded(crate::ui::control_radius())
                    .border_1()
                    .occlude()
            }));
        if m.fullscreen {
            return viewer;
        }
        let notice=match data.status.as_str(){
            "invalid"=>Some(l.t("静态地图模板缺失或校验失败。城市资源和原生路网不可用。","The static map template is missing or failed validation. City resources and native roads are unavailable.")),
            "ready" if !data.roads=>Some(l.t("缺少同目录的 SimCity_Game.package，无法显示道路材质。","SimCity_Game.package is missing from this directory. Road materials are unavailable.")),
            "ready"=>None,
            _=>Some(l.t("未找到同目录的 SimCityDataEP1.package。城市资源和原生路网不可用。","SimCityDataEP1.package is missing from this directory. City resources and native roads are unavailable.")),
        };
        top.when_some(notice, |d, msg| d.child(muted(p, msg)))
            .child(
                row()
                    .id("region-workspace")
                    .min_h_0()
                    .min_w_0()
                    .flex_1()
                    .gap_3()
                    .when(m.narrow.is_some(), |d| d.flex_col().overflow_y_scroll())
                    .child(viewer.when_some(m.narrow, |d, height| {
                        d.flex_none().w_full().h(height).min_h(height)
                    }))
                    .child(m.details(data, p)),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{Gpu, IDS, KINDS, Shot, StateSource, Vec2, coverage, field, prepare};
    #[test]
    fn map_layer_registration_and_absence() {
        use sc_properties::region_state::StateMap;
        let sources = [StateSource {
            site: "A".into(),
            bounds: Some([-8., 0., 8., 16.]),
            origin: [0., 8.],
            maps: vec![StateMap {
                id: IDS[2],
                size: 2,
                values: vec![65535, 0, 0, 65535],
            }],
            curves: vec![],
        }];
        let mut data = [0; 32];
        assert!(!field(
            &mut data,
            &sources,
            Vec2::splat(-16.),
            8.,
            4,
            IDS[4]
        ));
        assert!(field(&mut data, &sources, Vec2::splat(-16.), 8., 4, IDS[2]));
        let pixel = |x: usize, y: usize| {
            let i = (y * 4 + x) * 2;
            [data[i], data[i + 1]]
        };
        assert_eq!(
            [
                pixel(0, 2),
                pixel(1, 2),
                pixel(2, 2),
                pixel(2, 3),
                pixel(3, 3)
            ],
            [[0, 0], [255, 255], [0, 255], [255, 255], [0, 0]]
        );
        assert_eq!(coverage(Some(&sources[0]))[3], Some(50.));
        assert_eq!(coverage(Some(&sources[0]))[1], None);
        assert_eq!(KINDS[2].0, "城市地下水");
    }
    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and adjacent terrain packages"]
    fn map_panel_real_region_and_fields() {
        use openscp_app::map_panel::{map_panel_list_regions, map_panel_region_3d};
        let terrain =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap())
                .with_file_name("SimCity_RegionTerrain0.package");
        let path = terrain.display().to_string();
        let regions = map_panel_list_regions(path.clone()).unwrap();
        let entry = regions
            .iter()
            .find(|r| r.group.eq_ignore_ascii_case("A0B60DDE"))
            .unwrap();
        super::loading::check_cache_hit(&path, &entry.group);
        let gpu = pollster::block_on(Gpu::new()).unwrap();
        let start = std::time::Instant::now();
        let dto = map_panel_region_3d(path, entry.group.clone()).unwrap();
        let loaded = start.elapsed();
        let mut plan = prepare(&gpu, dto, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        let prepared = start.elapsed();
        assert_eq!(
            entry.plot_count,
            plan.sites.iter().filter(|s| s.kind == "city").count()
        );
        assert!(plan.available[0] && plan.available[1] && plan.available[3]);
        let mut shot = Shot {
            size: [1024, 640],
            camera: plan.home(),
            layers: [true; 4],
            resource: None,
            opacity: 0.75,
        };
        let engine = plan.engine.as_mut().unwrap();
        let original = shot;
        let bindings = engine.resident_objects();
        let first = engine.draw(shot).unwrap();
        assert!(engine.streaming(), "a complete region must span multiple frames");
        let frame = engine.draw_settled(shot).unwrap();
        assert!(!engine.streaming());
        assert!(first != frame);
        let targets = engine.targets();
        let rendered = start.elapsed();
        assert!(frame.pixels().filter(|p| p.0 != [23, 15, 11, 255]).count() > 32000);
        shot.layers[1] = false;
        shot.layers[2] = false;
        shot.resource = Some(0);
        let switch_at = std::time::Instant::now();
        let soil = engine.draw_settled(shot).unwrap();
        let overlay = switch_at.elapsed();
        let pixels = |a: &image::RgbaImage, b: &image::RgbaImage| {
            a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count()
        };
        assert!(pixels(&soil, &frame) > 24000);
        shot.camera.drag(Vec2::new(110., 20.), 640., false);
        let orbit_at = std::time::Instant::now();
        let rotated = engine.draw_settled(shot).unwrap();
        let moved = orbit_at.elapsed();
        assert!(pixels(&soil, &rotated) > 24000);
        let roads = engine.road_count();
        let mut changed = 0;
        if roads > 0 {
            shot.camera.scroll(680., plan.extent);
            let on = engine.draw_settled(shot).unwrap();
            shot.layers[3] = false;
            let off = engine.draw_settled(shot).unwrap();
            changed = pixels(&on, &off);
            assert!(changed > 0);
        }
        // Isolate GPU+readback latency from CPU validation. Verify the same
        // resident resources and staging buffer survive a drag and layer sweep.
        let mut turns = vec![];
        let mut swaps = vec![];
        let mut current = original;
        let mut last_id = None;
        for step in 0..21 {
            current.camera.drag(Vec2::new(12., 0.), 640., false);
            let begin = std::time::Instant::now();
            let image =
                gpui::RenderImage::new(vec![image::Frame::new(engine.draw(current).unwrap())]);
            turns.push(begin.elapsed());
            assert_ne!(last_id, Some(image.id));
            last_id = Some(image.id);
            let layer = Shot {
                resource: Some(step % 7),
                layers: [true, false, false, true],
                ..current
            };
            let begin = std::time::Instant::now();
            let _ = engine.draw(layer).unwrap();
            swaps.push(begin.elapsed());
            assert_eq!(engine.resident_objects(), bindings);
            assert_eq!(engine.targets(), targets);
        }
        let mut fixed = original;
        fixed.layers[1] = false;
        fixed.layers[2] = false;
        fixed.resource = Some(0);
        assert_eq!(engine.draw(fixed).unwrap().as_raw(), soil.as_raw());
        fixed.size = [1280, 720];
        let _ = engine.draw(fixed).unwrap();
        assert_eq!(engine.resident_objects(), bindings);
        assert_ne!(engine.targets(), targets);
        turns.sort_unstable();
        swaps.sort_unstable();
        eprintln!(
            "21 rotations + 21 switches: orbit p50={:?} p95={:?}, resource p50={:?} p95={:?}, reused groups={} buffers={}",
            turns[10],
            turns[19],
            swaps[10],
            swaps[19],
            bindings.0.len(),
            bindings.1.len()
        );
        eprintln!(
            "regions={} sites={} layers={:?} road materials={} changed road pixels={} load={:?} prepare={:?} settled={:?} switch={:?} orbit={:?}",
            regions.len(),
            plan.sites.len(),
            plan.available,
            roads,
            changed,
            loaded,
            prepared - loaded,
            rendered - prepared,
            overlay,
            moved
        );
    }
}
