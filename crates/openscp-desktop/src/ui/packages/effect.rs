//! EffectDirectory.vue: resolve the directory lazily and keep selection
//! scoped to the package. Unavailable emitter types are reported separately.
use super::*;
use gpui_component::Sizable;
use service::effect_service::{
    EffectDefinition,
    directory::{DirectoryPreview, read_effect_directory},
};
use std::time::Instant;
#[path = "particles.rs"]
mod particles;
pub(super) use particles::Effects;
struct Stage {
    effect: Arc<EffectDefinition>,
    engine: Option<particles::Stage>,
    frame: Option<Arc<RenderImage>>,
    last: Option<([u32; 2], Vec3, u32, Instant)>,
    orbit: Vec3,
    paused: bool,
    drag: Option<Point<Pixels>>,
}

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
    stage: Option<Stage>,
}
fn read_visual(a: &Services, id: u64, tgi: Tgi, n: usize) -> Result<Stage, CommandError> {
    let DirectoryPreview::Selection(v) =
        a.block_on(read_effect_directory(&a.state, id, tgi, Some(n)))?
    else {
        return Err(support::invalid("effect.selection"));
    };
    Ok(Stage {
        engine: Some(particles::Stage::new(&v)),
        effect: Arc::new(v),
        frame: None,
        last: None,
        orbit: Vec3::Z,
        paused: false,
        drag: None,
    })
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
        let stage = selected.and_then(|n| read_visual(a, id, tgi, n).ok());
        Ok(Self {
            items,
            imports,
            exports,
            partial,
            selected,
            stage,
        })
    }
    pub(super) fn display(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        query: &Entity<InputState>,
    ) -> Div {
        let l = p.language;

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

        if let Some(stage) = self
            .stage
            .as_ref()
            .filter(|stage| !stage.effect.emitters.is_empty())
        {
            let effect = &stage.effect;
            let paused = stage.paused;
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
                                if let Some(e) = active(s) {
                                    e.paused = !e.paused;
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
                .child(stage.display(p, cx));
        } else {
            pane = pane.child(muted(p, l.t("没有可预览的发射器", "No previewable emitters")).p_2())
        }
        if self.items.is_empty() {
            return pane;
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
        .when(rows.is_empty(), |d| {
            d.child(muted(p, l.t("没有匹配项", "No matches")).p_2())
        })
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
                                    let token = s.shell.browser.deck.generation;
                                    s.service(
                                        cx,
                                        move |a| read_visual(a, package_id, tgi, id),
                                        move |s, e, cx| {
                                            if s.shell.browser.deck.generation != token {
                                                return;
                                            }
                                            if let Some(deck::ContentView::Effect(d)) =
                                                &mut s.shell.browser.deck.content
                                            {
                                                d.selected = Some(id);
                                                d.release(cx);
                                                d.stage = Some(e);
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

fn active(s: &mut Studio) -> Option<&mut Stage> {
    let deck::ContentView::Effect(dir) = s.shell.browser.deck.content.as_mut()? else {
        return None;
    };
    dir.stage.as_mut()
}
impl Directory {
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some(frame) = self.stage.take().and_then(|s| s.frame) {
            resource_preview::release_image(frame, cx)
        }
    }
}
impl Stage {
    fn display(&self, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
        let owner = cx.weak_entity();
        let active_effect = self.effect.clone();
        let busy = self.engine.is_none();
        let last = self.last;
        let orbit = self.orbit;
        let paused = self.paused;
        let clock = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                if busy {
                    return;
                }
                let size = model::dimensions(
                    [bounds.size.width.into(), bounds.size.height.into()],
                    w.scale_factor().min(1.5),
                );
                if let Some((old, rotation, bg, _)) = last
                    && old == size
                    && rotation == orbit
                    && bg == p.bg
                    && paused
                {
                    return;
                }
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.shell.page != Page::Packages {
                            return;
                        }
                        let Some(stage) = active(s) else { return };
                        if !Arc::ptr_eq(&active_effect, &stage.effect) {
                            return;
                        }
                        let Some(mut engine) = stage.engine.take() else {
                            return;
                        };
                        let now = Instant::now();
                        let dt = if paused {
                            0.
                        } else {
                            last.map_or(0., |(_, _, _, then)| then.elapsed().as_secs_f64())
                        };
                        stage.last = Some((size, orbit, p.bg, now));
                        let target = active_effect.clone();
                        let task = cx.background_executor().spawn(async move {
                            let frame = engine.paint(&target, dt, size, orbit, p.bg);
                            (engine, frame)
                        });
                        cx.spawn(async move |this, cx| {
                            let (engine, frame) = task.await;
                            if !paused
                                && let Some(delay) =
                                    Duration::from_millis(30).checked_sub(now.elapsed())
                            {
                                cx.background_executor().timer(delay).await
                            }
                            let _ = this.update(cx, |s, cx| {
                                let Some(stage) = active(s) else { return };
                                if !Arc::ptr_eq(&active_effect, &stage.effect) {
                                    return;
                                }
                                stage.engine = Some(engine);
                                if let Some(old) = stage.frame.replace(frame) {
                                    resource_preview::release_image(old, cx)
                                }
                                cx.notify()
                            });
                        })
                        .detach();
                    });
                })
            },
        )
        .absolute()
        .size_full();
        div()
            .id("pkg-effect-stage")
            .w_full()
            .h(relative(0.35))
            .relative()
            .overflow_hidden()
            .bg(rgb(p.bg))
            .when_some(self.frame.clone(), |d, frame| {
                d.child(img(frame).size_full().object_fit(ObjectFit::Contain))
            })
            .child(clock)
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                if let Some(stage) = active(s) {
                    let dy: f32 = e.delta.pixel_delta(px(28.)).y.into();
                    stage.orbit.z = (stage.orbit.z * (-dy / 290.).exp()).clamp(0.05, 30.);
                    cx.stop_propagation();
                    cx.notify()
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if let Some(stage) = active(s) {
                        stage.drag = Some(e.position);
                        if e.click_count == 2 {
                            stage.orbit = Vec3::Z;
                            cx.notify()
                        }
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(stage) = active(s)
                    && e.pressed_button == Some(MouseButton::Left)
                    && let Some(prev) = stage.drag.replace(e.position)
                {
                    stage.orbit.x -= f32::from(e.position.x - prev.x) * 0.01;
                    stage.orbit.y =
                        (stage.orbit.y + f32::from(e.position.y - prev.y) * 0.01).clamp(-1.9, 1.2);
                    cx.notify()
                }
            }))
    }
}
