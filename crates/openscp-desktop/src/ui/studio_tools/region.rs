//! MapPreviewPane uses the original 341-tile terrain assembly and EcoGame
//! sites. Keep a fitted overview in GPUI; hand off to the live GPU viewport
//! for camera navigation and editing at full terrain resolution.
use super::scope::{Sources, menu};
use super::*;
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use image::{Frame, RgbaImage};
use sc_properties::{
    region_3d::{self, Region3DPlot},
    region_bootstrap,
    region_state::StateSource,
};
use service::map_panel::{RegionSummaryDto, map_panel_list_regions};
use std::{cell::Cell, rc::Rc};

const KINDS: [(&str, &str, u32); 7] = [
    ("土壤", "Soil", 0xbc8958),
    ("区域地下水", "Regional groundwater", 0x4ebbef),
    ("城市地下水", "City groundwater", 0x68d6dc),
    ("森林", "Forest", 0x74ce63),
    ("煤炭", "Coal", 0xbba99a),
    ("矿石", "Ore", 0xe9ba68),
    ("石油", "Oil", 0xa39ae3),
];
const GRID: [(usize, u32); 4] = [
    (2, 0x0f92dc56),
    (4, 0xd779c976),
    (5, 0xd74af22b),
    (6, 0x76d10ff2),
];
type Image = Arc<RenderImage>;
pub(super) struct Panel {
    pub sources: Sources,
    pub regions: Vec<RegionSummaryDto>,
    group: Option<usize>,
    preview: Option<Plan>,
    resource: Option<usize>,
    controls: [bool; 4],
    selected: Option<usize>,
    opacity: Entity<SliderState>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}
struct Plan {
    base: Image,
    water: Image,
    trees: Image,
    fields: [Option<Image>; 7],
    sites: Vec<Region3DPlot>,
    centers: Vec<Vec2>,
    roads: Arc<Vec<[Vec2; 4]>>,
    extent: f32,
    sea: f32,
    static_data: bool,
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
        title(
            l,
            &plot.name,
            &plot.name_en,
            &format!("{} {}", l.t("城市地块", "City site"), plot.uid),
        )
    }
}
fn image(pixels: RgbaImage) -> Image {
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}
fn color(kind: usize, value: u8) -> image::Rgba<u8> {
    let c = KINDS[kind].2;
    image::Rgba([c as u8, (c >> 8) as u8, (c >> 16) as u8, value])
}
fn field(
    sources: &[StateSource],
    origin: Vec2,
    spacing: f32,
    side: u32,
    id: u32,
    index: usize,
) -> Option<Image> {
    let mut result = None;
    for src in sources {
        let Some([x0, y0, x1, y1]) = src.bounds else {
            continue;
        };
        let Some(map) = src.maps.iter().find(|m| m.id == id && m.size > 0) else {
            continue;
        };
        let pixels = result.get_or_insert_with(|| RgbaImage::new(side, side));
        let coord =
            |v: f32, start: f32| ((v - start) / spacing).ceil().clamp(0., side as f32) as u32;
        let cell = |v: f32, min: f32, max: f32| {
            (((v - min) / (max - min) * map.size as f32) as usize).min(map.size - 1)
        };
        for y in coord(y0, origin.y)..coord(y1, origin.y) {
            let row = cell(origin.y + y as f32 * spacing, y0, y1) * map.size;
            for x in coord(x0, origin.x)..coord(x1, origin.x) {
                let col = cell(origin.x + x as f32 * spacing, x0, x1);
                if let Some(v) = map.values.get(row + col) {
                    pixels.put_pixel(
                        x,
                        y,
                        color(index, ((*v).clamp(0, 65535) as f32 / 257.).round() as u8),
                    );
                }
            }
        }
    }
    result.map(image)
}
fn render(path: &str, group: u32) -> Result<Plan, CommandError> {
    let root = Path::new(path).parent().unwrap_or(Path::new(""));
    let pkg = dbpf::Package::open(Path::new(path)).map_err(support::invalid)?;
    let other = |s: &str| dbpf::Package::open(root.join(s)).ok();
    let ep1 = other("SimCityDataEP1.package");
    let game = other("SimCity_Game.package");
    let locale = other("Locale/zh-tw/Data.package");
    let mut data = region_3d::region_3d(&pkg, group, ep1.as_ref(), game.as_ref(), locale.as_ref())
        .map_err(support::invalid)?;
    if let (Some(g), Some(en)) = (game.as_ref(), other("Locale/en-us/Data.package")) {
        let registry = sc_properties::region_city::registry(g, locale.as_ref(), Some(&en));
        for site in &mut data.plots {
            if let Some(info) = &mut site.info
                && let Ok(key) = u32::from_str_radix(&info.name_entry, 16)
                && let Some(entry) = registry.get(&key)
            {
                *info = entry.clone();
            }
        }
    }
    let mut layers = ep1
        .as_ref()
        .and_then(|e| region_bootstrap::load(&pkg, e, group).ok());
    if let Some(l) = &mut layers {
        sc_map::artwork_routes::resolve_city_avenues(l);
    }
    let sources = layers
        .as_ref()
        .map(|l| l.sources.as_slice())
        .unwrap_or_default();
    let height = image::load_from_memory(&data.height_png)
        .map_err(support::invalid)?
        .into_rgba8();
    let ground = image::load_from_memory(&data.ground_png)
        .map_err(support::invalid)?
        .into_rgba8();
    let stride = (data.size / 1024).max(1);
    let side = data.size / stride;
    let spacing = data.meters_per_pixel * stride as f32;
    let origin = Vec2::from(data.origin_world);
    let extent = side as f32 * spacing;
    let unit = |x: f32, y: f32| (Vec2::new(x, y) - origin) / extent;
    let centers = data.plots.iter().map(|s| unit(s.x, s.y)).collect();
    let roads = Arc::new(
        sources
            .iter()
            .flat_map(|s| {
                s.curves.iter().map(|c| {
                    c.controls
                        .map(|[x, y, _]| unit(x + s.origin[0], y + s.origin[1]))
                })
            })
            .collect(),
    );
    let z = |x: u32, y: u32| {
        let c = height.get_pixel(x * stride, y * stride);
        u16::from_be_bytes([c[0], c[1]]) as f32 / data.height_div + data.height_bias
    };
    let mut water = RgbaImage::new(side, side);
    let mut trees = RgbaImage::new(side, side);
    let mut eco = [0, 1, 3].map(|_| RgbaImage::new(side, side));
    let base = RgbaImage::from_fn(side, side, |x, y| {
        let h = z(x, y);
        let g = ground.get_pixel(x * stride, y * stride);
        let hill = ((z(x.saturating_sub(1), y) - h + z(x, y.saturating_sub(1)) - h) * 1.6)
            .clamp(-60., 60.) as i32;
        let tint = |c: i32| (c + hill).clamp(0, 255) as u8;
        eco[0].put_pixel(x, y, color(0, g[0]));
        eco[1].put_pixel(x, y, color(1, g[2]));
        eco[2].put_pixel(x, y, color(3, g[1]));
        trees.put_pixel(x, y, image::Rgba([44, 90, 37, g[1]]));
        if h <= data.water_z {
            let depth = (data.water_z - h).min(86.) as u8;
            water.put_pixel(
                x,
                y,
                image::Rgba([183 - depth / 2, 178 - depth, 83 - depth / 2, 245]),
            );
        }
        let grass = if data.desert {
            [101, 159, 192]
        } else {
            [75, 139 + (g[0] as i32) / 8, 129]
        };
        image::Rgba([tint(grass[0]), tint(grass[1]), tint(grass[2]), 255])
    });
    let mut fields = Default::default();
    let slots: &mut [Option<Image>; 7] = &mut fields;
    for (index, im) in [0, 1, 3].into_iter().zip(eco) {
        slots[index] = Some(image(im));
    }
    for (index, id) in GRID {
        slots[index] = field(sources, origin, spacing, side, id, index);
    }
    Ok(Plan {
        base: image(base),
        water: image(water),
        trees: image(trees),
        fields,
        sites: data.plots,
        centers,
        roads,
        extent,
        sea: data.water_z,
        static_data: layers.is_some(),
    })
}
impl Panel {
    pub fn new(cx: &mut Context<Studio>) -> Self {
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(75.)
        });
        cx.subscribe(&opacity, |_, _, _: &SliderEvent, cx| cx.notify())
            .detach();
        Self {
            sources: Default::default(),
            regions: vec![],
            group: None,
            preview: None,
            resource: None,
            controls: [true; 4],
            selected: None,
            opacity,
            bounds: Default::default(),
        }
    }
    pub fn reset(&mut self, cx: &mut Context<Studio>) {
        self.group = None;
        self.resource = None;
        self.selected = None;
        if let Some(v) = self.preview.take() {
            cx.defer(move |cx| {
                for im in [v.base, v.water, v.trees]
                    .into_iter()
                    .chain(v.fields.into_iter().flatten())
                {
                    cx.drop_image(im, None);
                }
            });
        }
    }
    fn plot(&self, p: Palette, cx: &Context<Studio>, data: &Plan) -> Div {
        let active = self.selected;
        let opacity = self.opacity.read(cx).value().start() / 100.;
        let layer = |im: Image, alpha: f32| {
            div()
                .absolute()
                .inset_0()
                .opacity(alpha)
                .child(img(im).size_full().object_fit(ObjectFit::Contain))
        };
        let centers = data.centers.clone();
        let roads = data.roads.clone();
        let extent = data.extent;
        let bounds = self.bounds.clone();
        let controls = self.controls;
        let graphics = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                bounds.set(b);
                let side = b.size.width.min(b.size.height);
                let origin = b.center() - point(side * 0.5, side * 0.5);
                let at = |v: Vec2| origin + point(side * v.x, side * v.y);
                if controls[3] {
                    let mut line = PathBuilder::stroke(px(1.2));
                    for c in roads.iter() {
                        line.move_to(at(c[0]));
                        for n in 1..=12 {
                            let t = n as f32 / 12.;
                            let u = 1. - t;
                            line.line_to(at(c[0] * u * u * u
                                + c[1] * 3. * t * u * u
                                + c[2] * 3. * t * t * u
                                + c[3] * t * t * t));
                        }
                    }
                    if let Ok(path) = line.build() {
                        w.paint_path(path, rgb(0xb9b4a8))
                    }
                }
                if controls[0] {
                    for (i, v) in centers.iter().enumerate() {
                        let edge = (side * (2048. / extent)).max(px(10.));
                        let rect = Bounds::new(
                            at(*v) - point(edge * 0.5, edge * 0.5),
                            gpui::size(edge, edge),
                        );
                        w.paint_quad(outline(
                            rect,
                            if active == Some(i) {
                                rgb(0xfccc59)
                            } else {
                                rgb(0xf5f7ff)
                            },
                            BorderStyle::Solid,
                        ));
                    }
                }
            },
        )
        .absolute()
        .size_full();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .bg(rgb(p.bg))
            .overflow_hidden()
            .child(layer(data.base.clone(), 1.))
            .when(self.controls[1], |d| d.child(layer(data.trees.clone(), 1.)))
            .when(self.controls[2], |d| d.child(layer(data.water.clone(), 1.)))
            .when_some(
                self.resource.and_then(|i| data.fields[i].clone()),
                |d, v| d.child(layer(v, opacity)),
            )
            .child(graphics)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    let m = &mut s.shell.tools.map;
                    let Some(plan) = &m.preview else {
                        return;
                    };
                    if !m.controls[0] {
                        return;
                    }
                    let b = m.bounds.get();
                    let side = b.size.width.min(b.size.height);
                    if side <= px(0.) {
                        return;
                    }
                    let xy = e.position - b.center();
                    let uv = Vec2::new(xy.x / side, xy.y / side) + Vec2::splat(0.5);
                    m.selected = plan
                        .centers
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| (**c - uv).abs().max_element() <= 1024. / plan.extent)
                        .min_by(|(_, a), (_, b)| {
                            a.distance_squared(uv).total_cmp(&b.distance_squared(uv))
                        })
                        .map(|(i, _)| i);
                    cx.notify();
                }),
            )
    }
}

impl Studio {
    fn map_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let m = &mut self.shell.tools.map;
        let Some(path) = m.sources.paths.get(index).cloned() else {
            return;
        };
        m.reset(cx);
        m.regions.clear();
        m.sources.selected = index;
        self.service(
            cx,
            move |_| map_panel_list_regions(path).map_err(support::invalid),
            |s, regions, _| s.shell.tools.map.regions = regions,
        );
    }
    fn render_map(&mut self, cx: &mut Context<Self>) {
        let m = &self.shell.tools.map;
        let Some(index) = m.group else {
            return;
        };
        let (Some(path), Some(group)) = (m.sources.current(), hex(&m.regions[index].group)) else {
            return;
        };
        self.service(
            cx,
            move |_| render(&path, group),
            move |s, view, cx| {
                let m = &mut s.shell.tools.map;
                m.reset(cx);
                m.group = Some(index);
                m.preview = Some(view)
            },
        );
    }
    fn inspect_map(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let m = &self.shell.tools.map;
        let Some(r) = m.group.and_then(|i| m.regions.get(i)) else {
            return;
        };
        let (Some(path), Some(group)) = (m.sources.current(), hex(&r.group)) else {
            return;
        };
        let label = title(self.language, &r.display_name, &r.display_name_en, &r.group);
        self.confirm_view(w, cx, move |s, cx| {
            s.request(
                false,
                move || {
                    let file = dbpf::Package::open(PathBuf::from(path))?;
                    document::Document::region(&file, group, label).map(Loaded::Doc)
                },
                cx,
            )
        });
    }
    pub(super) fn map_source(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let m = &self.shell.tools.map;
        let files = menu(
            "region-file",
            m.sources.paths.iter().map(|s| scope::name(s)).collect(),
            Some(m.sources.selected),
            l.t("选择已加载的资源包", "Choose a loaded package"),
            cx,
            |s, i, _, cx| s.map_file(i, cx),
        );
        let regions = menu(
            "region-group",
            m.regions
                .iter()
                .map(|r| {
                    format!(
                        "{} ({})",
                        title(l, &r.display_name, &r.display_name_en, &r.group),
                        r.plot_count
                    )
                })
                .collect(),
            m.group,
            l.t("选择区域", "Pick a region"),
            cx,
            |s, i, _, cx| {
                let m = &mut s.shell.tools.map;
                if m.group != Some(i) {
                    m.reset(cx);
                    m.group = Some(i);
                    cx.notify()
                }
            },
        );
        let ready = m.group.is_some() && !self.shell.working;
        let top = stack().flex_1().gap_3().child(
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
                            Icon::new(IconName::Map)
                                .size(px(19.))
                                .text_color(rgb(p.brand)),
                        )
                        .child(heading(Page::Maps.title(l)).text_size(px(16.))),
                )
                .child(
                    row()
                        .flex_wrap()
                        .child(files)
                        .child(regions)
                        .child(
                            ctl(
                                "region-render",
                                if self.shell.working && m.group.is_some() {
                                    l.t("渲染中…", "Rendering…")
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
                            .when(!ready, |d| d.opacity(0.48).cursor_default()),
                        )
                        .child(self.source_actions(true, p, cx)),
                ),
        );
        let card = panel(p).p_0().gap_0().flex_1().h_full().overflow_hidden();
        let Some(data) = &m.preview else {
            return top.child(card.items_center().justify_center().gap_2()
                .child(Icon::new(IconName::Map).size(px(32.)).text_color(rgb(p.muted)))
                .child(heading(l.t("暂无地图预览","No map preview yet")))
                .child(muted(p,if m.sources.paths.is_empty(){l.t("未找到区域地形包，请在本页选择 SimCityData 目录。","No region terrain packages found. Choose your SimCityData folder on this page.")}
                    else{l.t("选择已加载的资源包和区域，点击「渲染」查看地图。","Choose a loaded package and region, then click Render to preview the map.")})));
        };
        let Some(r) = m.group.and_then(|i| m.regions.get(i)) else {
            return top;
        };
        let available = available_layers(data);
        let layer = menu(
            "region-layer",
            std::iter::once(l.t("资源分布", "Resource layers").into())
                .chain(
                    available
                        .iter()
                        .map(|&i| l.t(KINDS[i].0, KINDS[i].1).to_owned()),
                )
                .collect(),
            Some(
                m.resource
                    .and_then(|index| available.iter().position(|&v| v == index))
                    .map_or(0, |i| i + 1),
            ),
            l.t("资源分布", "Resource layers"),
            cx,
            |s, i, _, cx| {
                let m = &mut s.shell.tools.map;
                m.resource = m.preview.as_ref().and_then(|v| {
                    i.checked_sub(1)
                        .and_then(|idx| available_layers(v).get(idx).copied())
                });
                cx.notify()
            },
        );
        let bar = row()
            .px_3()
            .py_2()
            .flex_none()
            .child(
                heading(title(l, &r.display_name, &r.display_name_en, &r.group))
                    .flex_1()
                    .truncate(),
            )
            .child(layer)
            .when(m.resource.is_some(), |d| {
                d.child(div().w(px(95.)).child(Slider::new(&m.opacity)))
            })
            .child(
                ctl(
                    "region-full",
                    l.t("全屏检查", "Inspect in 3D"),
                    false,
                    cx,
                    |s, w, cx| s.inspect_map(w, cx),
                )
                .child(Icon::new(IconName::Maximize).size(px(13.))),
            );
        let mut switches = row().px_3().py_2().flex_none().flex_wrap();
        for (i, name) in [
            l.t("地块框", "Plots"),
            l.t("植被", "Vegetation"),
            l.t("水面", "Water"),
            l.t("道路", "Roads"),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 3 && data.roads.is_empty() {
                continue;
            }
            switches = switches.child(
                Switch::new(("map-layer", i))
                    .checked(m.controls[i])
                    .label(name)
                    .on_click(cx.listener(move |s, v: &bool, _, cx| {
                        s.shell.tools.map.controls[i] = *v;
                        cx.notify()
                    })),
            );
        }
        let mut detail = scroll("region-details")
            .gap_2()
            .flex_none()
            .w(px(258.))
            .h_full()
            .px_2()
            .child(heading(l.t("区域属性", "Region properties")))
            .child(muted(
                p,
                format!(
                    "{}   {} m × {} m",
                    l.t("尺寸", "Size"),
                    data.extent,
                    data.extent
                ),
            ))
            .child(muted(
                p,
                format!("{}   {} m", l.t("水位面", "Water plane"), data.sea),
            ))
            .child(muted(
                p,
                format!("{}   {}", l.t("城市地块", "City sites"), r.plot_count),
            ))
            .when(!data.static_data, |d| {
                d.child(muted(
                    p,
                    l.t("未读取到静态图层。", "Static layers are unavailable."),
                ))
            });
        if let Some(site) = m.selected.and_then(|i| data.sites.get(i)) {
            detail = detail.child(heading(site_name(l, site))).child(muted(
                p,
                format!("X {:.0}   Y {:.0}   Z {:.0} m", site.x, site.y, site.z),
            ));
            if let Some(info) = &site.info {
                detail = detail.child(muted(
                    p,
                    title(l, &info.description, &info.description_en, ""),
                ));
                for (name, n) in [
                    (l.t("可建设面积", "Buildable land"), info.buildable),
                    (l.t("风力", "Wind"), info.wind),
                    (l.t("地下水", "Groundwater"), info.water),
                    (l.t("煤炭", "Coal"), info.coal),
                    (l.t("矿石", "Ore"), info.ore),
                    (l.t("石油", "Oil"), info.oil),
                ] {
                    if let Some(n) = n {
                        detail = detail.child(
                            row()
                                .justify_between()
                                .child(muted(p, name))
                                .child(n.to_string()),
                        );
                    }
                }
            }
        }
        for (i, site) in data.sites.iter().enumerate() {
            detail = detail.child(
                item(
                    ("region-site", i),
                    Some(i) == m.selected,
                    cx,
                    move |s, _, cx| {
                        s.shell.tools.map.selected = Some(i);
                        cx.notify()
                    },
                )
                .child(div().truncate().child(site_name(l, site))),
            );
        }
        top.child(
            row()
                .min_h_0()
                .flex_1()
                .gap_3()
                .child(card.child(bar).child(m.plot(p, cx, data)).child(switches))
                .child(detail),
        )
    }
}
fn available_layers(plan: &Plan) -> Vec<usize> {
    plan.fields
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.is_some().then_some(i))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{GRID, KINDS, StateSource, Vec2, available_layers, field, render};

    #[test]
    fn map_layer_registration_and_absence() {
        use sc_properties::region_state::StateMap;
        let (layer, id) = GRID[0];
        let source = StateSource {
            site: "A".into(),
            bounds: Some([-8., 0., 8., 16.]),
            origin: [0., 8.],
            maps: vec![StateMap {
                id,
                size: 2,
                values: vec![65535, 0, 0, 65535],
            }],
            curves: vec![],
        };
        let sources = [source];
        assert!(field(&sources, Vec2::splat(-16.), 8., 4, GRID[1].1, layer).is_none());
        let result = field(&sources, Vec2::splat(-16.), 8., 4, id, layer).unwrap();
        let data = result.as_bytes(0).unwrap();
        let alpha = |x: usize, y: usize| data[(y * 4 + x) * 4 + 3];
        assert_eq!(
            [
                alpha(0, 2),
                alpha(1, 2),
                alpha(2, 2),
                alpha(2, 3),
                alpha(3, 3)
            ],
            [0, 255, 0, 255, 0]
        );
        assert_eq!(KINDS[layer].0, "城市地下水");
    }
    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and adjacent terrain packages"]
    fn map_panel_real_region_and_fields() {
        let terrain =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap())
                .with_file_name("SimCity_RegionTerrain0.package");
        let path = terrain.display().to_string();
        let regions = openscp_app::map_panel::map_panel_list_regions(path.clone()).unwrap();
        let entry = regions
            .iter()
            .find(|r| r.group.eq_ignore_ascii_case("A0B60DDE"))
            .unwrap();
        let start = std::time::Instant::now();
        let plan = render(&path, 0xA0B60DDE).unwrap();
        assert_eq!(
            entry.plot_count,
            plan.sites.iter().filter(|s| s.kind == "city").count()
        );
        assert!(!plan.centers.is_empty() && plan.centers.iter().all(|v| v.is_finite()));
        assert!(plan.fields[0].is_some() && plan.fields[1].is_some() && plan.fields[3].is_some());
        eprintln!(
            "regions={} plots={} layers={:?} roads={} overview={:?}",
            regions.len(),
            plan.sites.len(),
            available_layers(&plan),
            plan.roads.len(),
            start.elapsed()
        );
    }
}
