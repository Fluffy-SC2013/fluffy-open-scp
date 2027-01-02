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
    labels: Vec<(String, String)>,
    pending: Option<Arc<()>>,
    error: Option<String>,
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
            .or_else(|| items.first());
        let (stage, error) = match selected
            .filter(|v| v.emitters > 0)
            .map(|v| read_visual(a, id, tgi, v.index))
        {
            Some(Ok(v)) => (Some(v), None),
            Some(Err(e)) => (None, Some(error_text(e))),
            None => (None, None),
        };
        let selected = selected.map(|v| v.index);
        // Animation redraws at ~30 Hz. Build and normalize directory labels
        // once on the reader thread, not once per effect per frame.
        let labels = items
            .iter()
            .map(|item| {
                let label = item.label();
                let searchable = label.to_ascii_lowercase();
                (label, searchable)
            })
            .collect();
        Ok(Self {
            items,
            imports,
            exports,
            partial,
            selected,
            stage,
            labels,
            pending: None,
            error,
        })
    }
    pub(super) fn display(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        query: &Entity<InputState>,
    ) -> Div {
        let l = p.language;
        let q = val(query, cx).trim().to_ascii_lowercase();
        let mut pane = stack().flex_1().gap(px(8.)).p(px(8.)).child(deck::title(
            p,
            format!(
                "{} {} · {} {} · {} {}",
                self.items.len(),
                l.t("个效果", "effects"),
                self.exports,
                l.t("个导出", "exports"),
                self.imports,
                l.t("个导入", "imports")
            ),
        ));
        let ready = self
            .stage
            .as_ref()
            .filter(|stage| !stage.effect.emitters.is_empty());
        let mut partial = self.partial;
        let mut view = stack()
            .relative()
            .h(relative(0.35))
            .min_h(px(180.))
            .max_h(px(360.))
            .flex_none()
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(4.))
            .overflow_hidden()
            .items_center()
            .justify_center();
        if let Some(stage) = ready {
            partial |= stage.effect.unsupported_blocks > 0
                || stage.effect.emitters.iter().any(|e| e.fallback);
            view = view.child(stage.display(p, cx)).child(
                ctl(
                    "effect-pause",
                    if stage.paused {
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
                )
                .absolute()
                .bottom(px(8.))
                .right(px(8.))
                .occlude(),
            );
        } else if self.pending.is_some() {
            view = view.child(muted(p, l.t("正在解析效果…", "Loading effect…")));
        } else if let Some(error) = &self.error {
            view = view
                .child(
                    muted(p, l.t("效果解析失败", "Failed to load effect"))
                        .text_color(rgb(p.danger)),
                )
                .child(crate::ui::feedback::banner(p, &error).px_2());
        } else {
            view = view.child(muted(
                p,
                l.t(
                    "该效果没有可预览的粒子组件",
                    "This effect has no previewable particle components.",
                ),
            ));
        }
        pane = pane.child(view);
        if partial {
            pane=pane.child(muted(p,l.t("部分组件或纹理无法还原，仅预览可解析的粒子。","Some components or textures could not be restored. Only supported particles are shown.")));
        }
        if self.items.is_empty() {
            return pane;
        }
        let owner = cx.weak_entity();
        let matches = (!q.is_empty()).then(|| {
            self.labels
                .iter()
                .enumerate()
                .filter_map(|(i, (_, text))| text.contains(&q).then_some(i))
                .collect::<Vec<_>>()
        });
        let count = matches.as_ref().map_or(self.items.len(), Vec::len);
        pane = pane.child(
            div()
                .flex_none()
                .child(
                    Input::new(query)
                        .cleanable(true)
                        .prefix(Icon::new(IconName::Search))
                        .small(),
                )
                .id("effect-search")
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(
                        l.t("搜索效果 ID 或序号", "Search by effect ID or index"),
                    ).rounded(crate::ui::control_radius())
                    .build(w, cx)
                }),
        );
        if count == 0 {
            return pane.child(muted(p, l.t("没有匹配的效果", "No matching effects")));
        }
        pane.child(
            uniform_list("effect-directory", count, move |range, _, cx| {
                let Some(entity) = owner.upgrade() else {
                    return vec![];
                };
                let Some(deck::ContentView::Effect(state)) =
                    &entity.read(cx).shell.browser.deck.content
                else {
                    return vec![];
                };
                range
                    .filter_map(|i| {
                        let index = matches
                            .as_ref()
                            .map_or(Some(i), |rows| rows.get(i).copied())?;
                        let visual = state.items.get(index)?;
                        let name = state.labels.get(index)?.0.clone();
                        let id = visual.index;
                        let active = state.selected == Some(id);
                        let owner = owner.clone();
                        Some(
                            div().h(px(42.)).pb(px(4.)).w_full().child(
                                row()
                                    .id(("effect", id))
                                    .w_full()
                                    .h_full()
                                    .px(px(8.))
                                    .gap(px(6.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(rgb(if active { p.primary } else { p.line }))
                                    .bg(rgb(if active { p.hover } else { p.surface }))
                                    .cursor_pointer().map(crate::ui::pressable)
                                    .hover(move |d| d.bg(rgb(p.hover)).border_color(rgb(p.primary)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family("Consolas")
                                            .text_size(px(12.))
                                            .child(name.clone()),
                                    )
                                    .tooltip(move |w, cx| {
                                        gpui_component::tooltip::Tooltip::new(name.clone()).rounded(crate::ui::control_radius())
                                            .build(w, cx)
                                    })
                                    .child(
                                        muted(
                                            p,
                                            format!(
                                                "{} {} · {} {}",
                                                visual.blocks,
                                                l.t("个块", "blocks"),
                                                visual.emitters,
                                                l.t("个发射器", "emitters")
                                            ),
                                        )
                                        .flex_none(),
                                    )
                                    .on_click(move |_, _, cx| {
                                        let _ =
                                            owner.update(cx, |s, cx| s.choose_effect(index, cx));
                                    }),
                            ),
                        )
                    })
                    .collect()
            })
            .w_full()
            .flex_1()
            .min_h_0(),
        )
    }
}
impl Studio {
    fn choose_effect(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((package_id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let Some(deck::ContentView::Effect(d)) = &mut self.shell.browser.deck.content else {
            return;
        };
        let Some(visual) = d.items.get(index) else {
            return;
        };
        let (id, emitters) = (visual.index, visual.emitters);
        d.release(cx);
        d.selected = Some(id);
        d.error = None;
        d.pending = None;
        cx.notify();
        if emitters == 0 {
            return;
        }
        let ticket = Arc::new(());
        let guard = Arc::downgrade(&ticket);
        d.pending = Some(ticket);
        // A new choice or a resource switch drops the ticket. Don't hold the
        // global mutation lock for a read-only emitter lookup.
        let weak = guard.clone();
        let job = preview_job::spawn(cx, preview_job::READ, self.shell.browser.selected.as_ref(), move || {
            if weak.strong_count() == 0 {
                return Ok(None);
            }
            read_visual(&app, package_id, tgi, id).map(Some)
        });
        cx.spawn(async move |this, cx| {
            let Some(result) = job.await.transpose() else { return };
            let _ = this.update(cx, |s, cx| {
                let Some(deck::ContentView::Effect(d)) = &mut s.shell.browser.deck.content else {
                    return;
                };
                if guard.strong_count() == 0 {
                    return;
                }
                d.pending = None;
                match result {
                    Ok(stage) => d.stage = Some(stage),
                    Err(e) => d.error = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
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
                            let frame = preview_job::run(preview_job::FRAME, None, || {
                                Ok(engine.paint(&target, dt, size, orbit, p.bg))
                            });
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
                                let frame = match frame {
                                    Ok(frame) => frame,
                                    Err(error) => {
                                        if let Some(deck::ContentView::Effect(d)) = &mut s.shell.browser.deck.content {
                                            d.release(cx);
                                            d.error = Some(error_text(error));
                                        }
                                        cx.notify();
                                        return;
                                    }
                                };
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
            .h_full()
            .relative()
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(p.language.t(
                    "粒子预览 · 拖动旋转，滚轮缩放",
                    "Particle preview · Drag to rotate, scroll to zoom",
                )).rounded(crate::ui::control_radius())
                .build(w, cx)
            })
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
