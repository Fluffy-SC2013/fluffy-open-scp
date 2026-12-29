//! EffectDirectory.vue: resolve the directory lazily and keep selection
//! scoped to the package. Unavailable emitter types are reported separately.
use super::*;
use gpui_component::Sizable;
use service::effect_service::{
    EffectDefinition,
    directory::{DirectoryPreview, read_effect_directory},
};
use std::time::Instant;
#[derive(serde::Deserialize)]
struct Visual {
    index: usize,
    names: Vec<u32>,
    blocks: usize,
    emitters: usize,
}
impl Visual {
    fn label(&self) -> String {
        let mut s = format!("#{}", self.index);
        for n in &self.names {
            s.push_str(&format!(" · 0x{n:08X}"))
        }
        s
    }
}
pub(super) struct Directory {
    items: Vec<Visual>,
    imports: usize,
    exports: usize,
    partial: bool,
    selected: Option<usize>,
    effect: Option<Arc<EffectDefinition>>,
    since: Instant,
    paused: Option<Duration>,
}
fn read_visual(
    a: &Services,
    id: u64,
    tgi: Tgi,
    n: usize,
) -> Result<Arc<EffectDefinition>, CommandError> {
    let DirectoryPreview::Selection(v) =
        a.block_on(read_effect_directory(&a.state, id, tgi, Some(n)))?
    else {
        return Err(support::invalid("effect.selection"));
    };
    Ok(Arc::new(v))
}
impl Directory {
    pub(super) fn read(a: &Services, id: u64, tgi: Tgi) -> Result<Self, CommandError> {
        let DirectoryPreview::Index {
            visuals,
            imports,
            exports,
            partial,
        } = a.block_on(read_effect_directory(&a.state, id, tgi.clone(), None))?
        else {
            return Err(support::invalid("effect.index"));
        };
        let items: Vec<Visual> =
            serde_json::from_value(serde_json::to_value(visuals).map_err(support::invalid)?)
                .map_err(support::invalid)?;
        let selected = items
            .iter()
            .find(|v| v.emitters > 0 && !v.names.is_empty())
            .or_else(|| items.iter().find(|v| v.emitters > 0))
            .or_else(|| items.first())
            .map(|v| v.index);
        let effect = selected.and_then(|n| read_visual(a, id, tgi, n).ok());
        Ok(Self {
            items,
            imports,
            exports,
            partial,
            selected,
            effect,
            since: Instant::now(),
            paused: None,
        })
    }
    pub(super) fn display(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        query: &Entity<InputState>,
    ) -> Div {
        let l = p.language;
        let paused = self.paused.is_some();
        let q = val(query, cx).to_lowercase();
        let mut pane = stack().flex_1().child(
            deck::toolbar(p)
                .child(deck::title(
                    p,
                    format!("{} · {}", l.t("特效", "Effects"), self.items.len()),
                ))
                .child(muted(
                    p,
                    format!(
                        "{} {} · {} {}",
                        l.t("导入", "Imports"),
                        self.imports,
                        l.t("导出", "Exports"),
                        self.exports
                    ),
                ))
                .when(self.partial, |d| {
                    d.child(muted(p, l.t("部分解析", "Partial index")))
                }),
        );
        if let Some(effect) = self.effect.as_ref().filter(|v| !v.emitters.is_empty()) {
            let effect = effect.clone();
            let since = self.since;
            let stop = self.paused;
            pane = pane
                .child(
                    deck::toolbar(p)
                        .child(ctl(
                            "effect-pause",
                            if paused {
                                l.t("继续", "Resume")
                            } else {
                                l.t("暂停", "Pause")
                            },
                            false,
                            cx,
                            |s, _, cx| {
                                if let Some(deck::ContentView::Effect(e)) =
                                    &mut s.shell.browser.deck.content
                                {
                                    if let Some(elapsed) = e.paused.take() {
                                        e.since = Instant::now() - elapsed
                                    } else {
                                        e.paused = Some(e.since.elapsed())
                                    }
                                    cx.notify()
                                }
                            },
                        ))
                        .child(muted(
                            p,
                            format!("{} · {}", l.t("发射器", "Emitters"), effect.emitters.len()),
                        ))
                        .when(
                            effect.unsupported_blocks > 0
                                || effect.emitters.iter().any(|e| e.fallback),
                            |d| {
                                d.child(muted(p, l.t("部分特效不可用", "Some effects unavailable")))
                            },
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(relative(0.35))
                        .overflow_hidden()
                        .bg(rgb(p.bg))
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |area, _, w, _| {
                                    let t = stop.unwrap_or_else(|| since.elapsed()).as_secs_f32();
                                    draw(&effect, t, area, w);
                                    if !paused {
                                        w.request_animation_frame()
                                    }
                                },
                            )
                            .size_full(),
                        ),
                );
        } else {
            pane = pane.child(muted(p, l.t("没有可预览的发射器", "No previewable emitters")).p_2())
        }
        let owner = cx.weak_entity();
        let selected = self.selected;
        let rows = self
            .items
            .iter()
            .filter_map(|v| {
                let name = v.label();
                if !name.to_lowercase().contains(q.trim()) {
                    return None;
                }
                Some((v.index, name, v.blocks, v.emitters))
            })
            .collect::<Vec<_>>();
        pane.child(
            div().px_2().py_1().child(
                Input::new(query)
                    .cleanable(true)
                    .prefix(Icon::new(IconName::Search))
                    .small(),
            ),
        )
        .child(
            uniform_list("effect-directory", rows.len(), move |range, _, _| {
                range
                    .map(|i| {
                        let (id, name, blocks, emitters) = rows[i].clone();
                        let owner = owner.clone();
                        row()
                            .id(("effect", id))
                            .px_2()
                            .h(px(34.))
                            .when(selected == Some(id), |d| d.bg(rgb(p.active)))
                            .cursor_pointer()
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .child(muted(p, format!("{emitters} / {blocks}")))
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    let Some((package_id, tgi)) = s.shell.browser.selected() else {
                                        return;
                                    };
                                    s.service(
                                        cx,
                                        move |a| read_visual(a, package_id, tgi, id),
                                        move |s, e, _| {
                                            if let Some(deck::ContentView::Effect(d)) =
                                                &mut s.shell.browser.deck.content
                                            {
                                                d.selected = Some(id);
                                                d.effect = Some(e);
                                                d.since = Instant::now();
                                                d.paused = None;
                                            }
                                        },
                                    )
                                });
                            })
                    })
                    .collect()
            })
            .w_full()
            .flex_1()
            .min_h_0(),
        )
    }
}
fn draw(effect: &EffectDefinition, time: f32, area: Bounds<Pixels>, w: &mut Window) {
    let origin = area.center();
    let radius = f32::from(area.size.width.min(area.size.height)) * 0.38;
    let mut particles = Vec::new();
    let mut extent = 0.01f32;
    for emitter in effect.emitters.iter().take(64) {
        let p = &emitter.particle;
        let tr = &emitter.transform;
        let lifetime = ((p.life[0] + p.life[1]) * 0.5).clamp(0.01, 120.);
        let count = (p.rate.first().copied().unwrap_or(1.) * lifetime)
            .ceil()
            .clamp(1., 60.) as usize;
        for i in 0..count {
            let f = i as f32 / count as f32;
            let t = (time / lifetime + f).fract();
            let a = t * lifetime;
            let sample = |v: &[f32], fallback: f32| {
                v.get(((v.len().saturating_sub(1)) as f32 * t).round() as usize)
                    .copied()
                    .unwrap_or(fallback)
            };
            let q = Vec3::new((f * 7.).fract(), (f * 13.).fract(), (f * 17.).fract());
            let mix = |lo: [f32; 3], hi: [f32; 3]| {
                Vec3::from_array(lo) + (Vec3::from_array(hi) - Vec3::from_array(lo)) * q
            };
            let dir = mix(p.emit_direction_min, p.emit_direction_max).normalize_or_zero();
            let vel = dir * (p.emit_speed[0] + (p.emit_speed[1] - p.emit_speed[0]) * q.x);
            let acc = Vec3::from_array(p.direction_force) - Vec3::Z * p.gravity_strength;
            let xyz = mix(p.emit_volume_min, p.emit_volume_max) + vel * a + acc * a * a * 0.5;
            let world = Vec3::from_array(tr.offset)
                + glam::Mat3::from_cols_array(&tr.rotation) * xyz * tr.scale;
            let size = sample(&p.size, 0.1).abs() * tr.scale.abs();
            let alpha = sample(&p.alpha, 1.);
            let [r, g, b] = p
                .color
                .get(((p.color.len().saturating_sub(1)) as f32 * t).round() as usize)
                .copied()
                .unwrap_or([1.; 3]);
            let color = [r, g, b, alpha]
                .iter()
                .fold(0u32, |n, v| (n << 8) | ((*v).clamp(0., 1.) * 255.) as u32);
            if !world.is_finite() || !size.is_finite() {
                continue;
            }
            let pos = Vec2::new(world.x, world.y * 0.3 - world.z);
            extent = extent.max(pos.length() + size);
            particles.push((pos, size, color));
        }
    }
    for (pos, diameter, color) in particles {
        let r = (diameter * radius / extent * 0.5).clamp(0.75, 64.);
        let x = origin.x + px(pos.x * radius / extent - r);
        let y = origin.y + px(pos.y * radius / extent - r);
        w.paint_quad(
            fill(
                Bounds::new(point(x, y), gpui::size(px(2. * r), px(2. * r))),
                rgba(color),
            )
            .corner_radii(px(r)),
        );
    }
}
