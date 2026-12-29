//! North-up city selection in the authored region coordinate system.
//! The terrain texture is independent of form and selection changes.
use super::*;
use image::{Frame, Rgba, RgbaImage};
use openscp_project::MapProject;
use std::{cell::Cell, rc::Rc};

fn meters(c: &Value, k: &str) -> f32 {
    c[k].as_f64().unwrap_or_default() as f32
}
fn to_plan(x: f32, y: f32, side: f32) -> Vec2 {
    Vec2::new(0.5 + x / side, 0.5 - y / side)
}
#[derive(Clone, Copy)]
struct Plot {
    center: Vec2,
    extent: Vec2,
}
impl Plot {
    fn new(c: &Value, side: f32) -> Self {
        let extent = |field: &str| {
            c[field]
                .as_f64()
                .unwrap_or_else(|| c["size"].as_f64().unwrap_or_default()) as f32
        };
        Self {
            center: to_plan(meters(c, "x"), meters(c, "y"), side),
            extent: Vec2::new(extent("width"), extent("height")) / side,
        }
    }
    fn contains(self, q: Vec2) -> bool {
        (q - self.center).abs().cmple(self.extent * 0.5).all()
    }
}
fn hit(plots: &[Plot], q: Vec2) -> Option<usize> {
    // All old plots remain accessible in the list, even in overlapping drafts.
    plots
        .iter()
        .enumerate()
        .filter(|(_, c)| c.contains(q))
        .min_by(|(_, a), (_, b)| {
            let area = |p: &Plot| p.extent.x * p.extent.y;
            area(a).total_cmp(&area(b))
        })
        .map(|(i, _)| i)
}
fn relief(root: PathBuf) -> Result<Arc<RenderImage>, String> {
    let (map, data) = MapProject::open(&root)?;
    let n = map.side();
    if data.len() != n * n || n == 0 {
        return Err("map.terrain.invalidGrid".into());
    }
    let side = n.min(512);
    let scale = map.raw_per_meter() as f32;
    let sea = map.water() as f32;
    let sample =
        |x: usize, y: usize| data[(n - 1 - y * n / side) * n + x * n / side] as f32 / scale - 1024.;
    let image = RgbaImage::from_fn(side as u32, side as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let z = sample(x, y);
        let h = z - sea;
        let (low, high, t) = if h < 0. {
            ([25., 54., 85.], [59., 130., 158.], (h / 100. + 1.).max(0.))
        } else {
            ([79., 133., 112.], [202., 190., 149.], (h / 300.).min(1.))
        };
        let slope = z * 2. - sample(x.saturating_sub(1), y) - sample(x, y.saturating_sub(1));
        let shade = (slope * 1.5).clamp(-38., 38.);
        let c = |i: usize| (low[i] + (high[i] - low[i]) * t + shade) as u8;
        Rgba([c(2), c(1), c(0), 255])
    });
    Ok(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}
pub(super) struct Plan {
    bounds: Rc<Cell<(Vec2, f32)>>,
    plots: Arc<[Plot]>,
    routes: Arc<[Vec<Vec2>]>,
    image: Option<Arc<RenderImage>>,
    pending: bool,
    error: Option<String>,
}
impl Plan {
    pub(super) fn new(d: &Value) -> Self {
        let side = meters(d, "sideMeters");
        let plots = cities(d).iter().map(|c| Plot::new(c, side)).collect();
        let routes = d["routes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let path = r["vertices"].as_array()?;
                if path.len() < 2 {
                    return None;
                }
                Some(
                    path.iter()
                        .map(|v| {
                            to_plan(
                                v[0].as_f64().unwrap_or_default() as f32,
                                v[1].as_f64().unwrap_or_default() as f32,
                                side,
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        Self {
            bounds: Default::default(),
            plots,
            routes,
            image: None,
            pending: false,
            error: None,
        }
    }
    pub(super) fn add_plot(&mut self, d: &Value) {
        self.plots = Self::new(d).plots;
    }
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some(old) = self.image.take() {
            cx.defer(move |cx| cx.drop_image(old, None))
        }
    }
    pub(super) fn load(&mut self, root: PathBuf, cx: &mut Context<Studio>) {
        let ticket = self.bounds.clone();
        self.pending = true;
        let task = cx.background_executor().spawn(async move { relief(root) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |s, cx| {
                let Some(layout) = &mut s.shell.flow.cities else {
                    return;
                };
                let plan = &mut layout.plan;
                if !Rc::ptr_eq(&plan.bounds, &ticket) {
                    return;
                }
                plan.pending = false;
                match result {
                    Ok(img) => plan.image = Some(img),
                    Err(e) => plan.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach()
    }
    pub(super) fn show(&self, a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let selected = a.tab;
        let (bounds, plots, routes, image) = (
            self.bounds.clone(),
            self.plots.clone(),
            self.routes.clone(),
            self.image.clone(),
        );
        let drawing = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                let size = xy(point(b.size.width, b.size.height));
                let side = size.min_element() - 8.;
                let origin = xy(b.origin) + (size - Vec2::splat(side)) * 0.5;
                bounds.set((origin, side));
                if side < 2. {
                    return;
                }
                let at = |q: Vec2| {
                    let pos = origin + side * q;
                    point(px(pos.x), px(pos.y))
                };
                let rect = Bounds::new(at(Vec2::ZERO), gpui::size(px(side), px(side)));
                w.paint_quad(fill(rect, rgb(p.bg)));
                if let Some(img) = &image {
                    let _ = w.paint_image(rect, Corners::default(), img.clone(), 0, false);
                } else {
                    for i in 1..8 {
                        let t = i as f32 / 8.;
                        w.paint_quad(fill(
                            Bounds::new(at(Vec2::new(0., t)), gpui::size(px(side), px(1.))),
                            rgb(p.line),
                        ));
                        w.paint_quad(fill(
                            Bounds::new(at(Vec2::new(t, 0.)), gpui::size(px(1.), px(side))),
                            rgb(p.line),
                        ));
                    }
                }
                w.paint_quad(outline(rect, rgb(p.line), BorderStyle::Solid));
                for route in routes.iter() {
                    let mut line = PathBuilder::stroke(px(1.5));
                    line.move_to(at(route[0]));
                    for q in &route[1..] {
                        line.line_to(at(*q))
                    }
                    if let Ok(path) = line.build() {
                        w.paint_path(path, rgb(if image.is_some() { 0xffe3a7 } else { p.muted }))
                    }
                }
                for (i, c) in plots.iter().enumerate() {
                    let rect = Bounds::new(
                        at(c.center - c.extent / 2.),
                        gpui::size(px(side * c.extent.x), px(side * c.extent.y)),
                    );
                    let selected = selected == Tab::City(i);
                    let tone = if selected {
                        p.brand
                    } else if image.is_some() {
                        0xeef4ff
                    } else {
                        p.muted
                    };
                    if selected {
                        w.paint_quad(fill(rect, rgba((p.primary << 8) | 0x1a)))
                    }
                    w.paint_quad(
                        outline(rect, rgb(tone), BorderStyle::Solid)
                            .border_widths(px(if selected { 3. } else { 1. })),
                    );
                }
            },
        )
        .size_full();
        let mut view = panel(p)
            .flex_1()
            .child(
                row()
                    .child(heading(l.t("区域概览", "Region overview")))
                    .child(muted(
                        p,
                        format!(
                            "{} × {} m",
                            meters(&a.draft, "sideMeters"),
                            meters(&a.draft, "sideMeters")
                        ),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .cursor_crosshair()
                    .child(drawing)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, e: &MouseDownEvent, w, cx| {
                            let Some(a) = s.shell.flow.cities.as_ref() else {
                                return;
                            };
                            let (origin, side) = a.plan.bounds.get();
                            if side > 0.
                                && let Some(i) =
                                    hit(&a.plan.plots, (xy(e.position) - origin) / side)
                            {
                                s.focus.focus(w);
                                s.city_tab(Tab::City(i), false, cx)
                            }
                        }),
                    ),
            );
        if self.pending {
            view = view.child(muted(p, l.t("正在加载地形…", "Loading terrain…")))
        } else if let Some(error) = &self.error {
            view = view.child(muted(
                p,
                format!(
                    "{} · {error}",
                    l.t("地形预览不可用", "Terrain preview unavailable")
                ),
            ))
        } else {
            view = view.child(muted(
                p,
                l.t(
                    "点击地块选择城市。线条表示已保存的路线控制点连线。",
                    "Select a city by clicking its plot. Lines connect saved route controls.",
                ),
            ))
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::{Plot, hit, relief, to_plan};
    use serde_json::json;
    #[test]
    fn rectangular_city_bounds_and_hits_match_world_axes() {
        let a = Plot::new(
            &json!({"x":-2048,"y":2048,"width":2048,"height":1024,"size":8192}),
            8192.,
        );
        let b = Plot::new(&json!({"x":2048,"y":-2048,"size":2048}), 8192.);
        let q = |x, y| to_plan(x, y, 8192.);
        assert_eq!(a.center.to_array(), [0.25, 0.25]);
        assert_eq!(hit(&[a, b], q(-1200., 2300.)), Some(0));
        assert_eq!(hit(&[a, b], q(-2048., 2600.)), None);
        assert_eq!(hit(&[a, b], q(2000., -1600.)), Some(1));
        assert_eq!(hit(&[a, b], q(0., 0.)), None);
        let region = Plot::new(&json!({"x":0,"y":0,"size":8192}), 8192.);
        assert_eq!(hit(&[region, a], a.center), Some(1))
    }
    #[test]
    #[ignore = "Read-only project from OPENSCP_NATIVE_PROJECT"]
    fn native_region_preview() {
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_NATIVE_PROJECT").unwrap());
        for pass in 1..=2 {
            let now = std::time::Instant::now();
            let image = relief(root.clone()).unwrap();
            assert_eq!(image.size(0).width.0, 512);
            eprintln!("Native city plan {pass}: {:?}", now.elapsed())
        }
    }
}
