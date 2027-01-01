//! Project-locked RasterEditor. A separate panel keeps the standalone
//! document, brush history, palette and unsaved edits intact while drawing.
use super::*;
use gpui_component::tooltip::Tooltip;
#[path = "trial.rs"]
mod trial;
use openscp_project::lot::Ground;
use serde_json::Value;
use std::sync::Mutex;

#[derive(Clone)]
pub(in crate::ui::shell) enum Target {
    Ground {
        document: Arc<Mutex<Ground>>,
        replace: bool,
        copy: bool,
    },
    Decal {
        instance: Option<u32>,
        copy: bool,
    },
}
pub(in crate::ui::shell) struct Sheet {
    trial: Option<trial::Trial>,
    previous: Panel,
    mips: bool,
    target: Target,
}
pub(in crate::ui::shell) fn lot_schema(meta: &Value, pixels: &[u8]) -> Value {
    let size = [
        meta["width"].as_u64().unwrap_or_default() as u32,
        meta["height"].as_u64().unwrap_or_default() as u32,
    ];
    let mut schema = snapshot(
        0,
        meta["name"].as_str().unwrap_or("Lot").to_owned(),
        size,
        pixels,
        true,
    );
    schema["lot"] = meta.clone();
    schema["sampling"]["metersPerPixel"] = meta["metersPerPixel"].clone();
    schema
}
pub(in crate::ui::shell) fn design_thumbnail(value: &Value, l: Locale) -> Option<Bitmap> {
    let art = files::unpack(value.clone(), l).ok()?;
    let [w, h] = art.size.map(|v| v as usize);
    if w > 1024 || h > 1024 || art.profile == 0 {
        return None;
    }
    let factor = 192. / w.max(h) as f64;
    let [tw, th] = [w, h].map(|v| (v as f64 * factor).round().max(1.) as usize);
    Some(board::bitmap(
        tw,
        th,
        |x, y| {
            let x = ((2 * x + 1) * w) / (2 * tw);
            let y = ((2 * y + 1) * h) / (2 * th);
            let pixel = art.sample(y * w + x);
            let Some(layer) = paint::winner(pixel) else {
                return [0; 4];
            };
            let [_, r, g, b] = art.style.colors[layer].to_be_bytes();
            [b, g, r, if art.profile == 2 { pixel[layer] } else { 255 }]
        },
        1,
    ))
}
impl Studio {
    pub(in crate::ui::shell) fn project_drawing_open(&self) -> bool {
        self.shell.tools.drawing.is_some()
    }
    pub(in crate::ui::shell) fn start_project_drawing(
        &mut self,
        profile: usize,
        initial: Option<Value>,
        target: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project_drawing_open() {
            return;
        }
        let mut art = if let Some(schema) = initial {
            match files::unpack(schema, self.language) {
                Ok(art) if art.profile == profile => art,
                Ok(_) => return,
                Err(e) => {
                    self.failed = Some(error_text(e));
                    cx.notify();
                    return;
                }
            }
        } else {
            let size = if profile == 1 { SIGN[0] } else { GRAFFITI[0] };
            Art::new(profile, size, vec![0; (size[0] * size[1] * 4) as usize])
        };
        art.saved = art.revision;
        let mut panel = Panel::new(w, cx);
        panel.generation = self.shell.tools.raster.generation.wrapping_add(1);
        panel.profile = Some(profile);
        panel.desk.tiles.borrow_mut().north_up = profile == 0;
        let previous = std::mem::replace(&mut self.shell.tools.raster, panel);
        self.shell.tools.drawing = Some(Sheet {
            trial: None,
            previous,
            mips: self.shell.tools.mips,
            target,
        });
        self.raster_install(profile, Some(art), w, cx);
        if profile == 0 {
            set(
                &self.shell.tools.raster.desk.name,
                self.shell.tools.raster.desk.style().name.clone(),
                w,
                cx,
            );
            if let Some(app) = self.shell.services.clone() {
                let generation = self.shell.tools.raster.generation;
                let directory = self.editor_directory();
                let task = cx.background_executor().spawn(async move {
                    if let Some(path) = directory {
                        return scope::acquire(&app, path, false, |_| {
                            Ok(ground::Sheet::load(&app))
                        })
                        .ok()
                        .flatten();
                    }
                    ground::Sheet::load(&app)
                });
                cx.spawn(async move |this, cx| {
                    let sheet = task.await;
                    let _ = this.update(cx, |s, cx| {
                        if s.project_drawing_open() && s.shell.tools.raster.generation == generation
                        {
                            s.shell.tools.raster.desk.lot.bind(sheet.as_ref());
                            s.shell.tools.raster.desk.planner.bind(sheet.as_ref());
                            s.shell.tools.raster.desk.sheet = sheet;
                            s.shell.tools.raster.desk.refresh();
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
    }
    pub(in crate::ui::shell) fn close_project_drawing(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = self.shell.tools.drawing.take() {
            self.shell.tools.raster = sheet.previous;
            self.shell.tools.mips = sheet.mips;
            self.failed = None;
            cx.notify();
        }
    }
    fn abandon_drawing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        self.shell.tools.raster.desk.planner.save_requested = false;
        if !self.shell.tools.raster_dirty() {
            return self.close_project_drawing(cx);
        }
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t("放弃未保存的绘制？", "Discard unsaved drawing changes?"),
            None,
            &[l.t("取消", "Cancel"), l.t("丢弃", "Discard")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| s.close_project_drawing(cx));
            }
        })
        .detach();
    }
    fn save_project_drawing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(sheet) = &self.shell.tools.drawing else {
            return;
        };
        if self.shell.tools.raster.desk.planner.save_requested {
            return;
        }
        if matches!(sheet.target, Target::Ground { replace: true, .. }) {
            let l = self.language;
            let answer = w.prompt(
                PromptLevel::Warning,
                l.t(
                    "替换项目现有的地块绘制？",
                    "Replace the current lot drawing?",
                ),
                None,
                &[l.t("取消", "Cancel"), l.t("替换", "Replace")],
                cx,
            );
            cx.spawn(async move |this, cx| {
                let confirmed = matches!(answer.await, Ok(1));
                let _ = this.update(cx, |s, cx| {
                    if confirmed {
                        s.commit_project_drawing(cx)
                    }
                });
            })
            .detach();
        } else {
            self.commit_project_drawing(cx)
        }
    }
    pub(super) fn commit_project_drawing(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &self.shell.tools.drawing else {
            return;
        };
        let target = sheet.target.clone();
        let d = &mut self.shell.tools.raster.desk;
        let Some(art) = d.art.as_ref() else {
            return;
        };
        let planning = matches!(target, Target::Ground { .. }) && d.planner.enabled;
        let changed = planning || art.dirty();
        if !changed
            && let Target::Ground {
                document,
                copy: false,
                replace: false,
            } = &target
            && document.lock().is_ok_and(|g| !g.fresh)
        {
            return self.close_project_drawing(cx);
        }
        if !changed
            && matches!(
                target,
                Target::Decal {
                    instance: Some(_),
                    ..
                }
            )
        {
            return self.close_project_drawing(cx);
        }
        let mips = self.shell.tools.mips;
        let schema = if planning {
            match d.planner.project_schema(art, mips) {
                Ok(Some(schema)) => schema,
                Ok(None) => {
                    d.planner.save_requested = true;
                    cx.notify();
                    return;
                }
                Err((zh, en)) => {
                    self.toast(crate::ui::shell::toast::Notice::Warning(zh, en), cx);
                    return;
                }
            }
        } else {
            files::schema(art, mips)
        };
        self.persist_project_drawing(target, schema, cx)
    }
    pub(in crate::ui::shell) fn project_drawing(
        &self,
        p: Palette,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        stack()
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .bg(rgb(p.bg))
            .debug_selector(|| "project-drawing".into())
            .child(self.raster_source(p, w, cx))
    }
    pub(in crate::ui::shell) fn project_drawing_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (e.keystroke.modifiers.control || e.keystroke.modifiers.platform)
            && e.keystroke.key == "s"
        {
            self.save_project_drawing(w, cx);
        } else if !self.raster_key(e, w, cx) {
            if e.keystroke.key != "escape" {
                return;
            }
            self.abandon_drawing(w, cx);
        }
        w.prevent_default();
        cx.stop_propagation()
    }
    pub(super) fn drawing_header(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let sheet = self.shell.tools.drawing.as_ref().unwrap();
        let (title, apply) = match sheet.target {
            Target::Ground { .. } => {
                let planner = &self.shell.tools.raster.desk.planner;
                let caption = if planner.save_requested {
                    l.t("生成后保存…", "Saving after generation…")
                } else if planner.enabled {
                    l.t("保存当前布局", "Save current layout")
                } else {
                    l.t("保存绘制", "Save drawing")
                };
                (l.t("地块绘制", "Draw lot"), caption)
            }
            Target::Decal { copy, .. } => (
                l.t("项目贴花", "Project decals"),
                if copy {
                    l.t("另存副本", "Save a copy")
                } else {
                    l.t("保存贴花", "Save decal")
                },
            ),
        };
        row()
            .flex_none()
            .gap_2()
            .px_4()
            .py_2()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(heading(title))
            .when_some(self.failed.as_ref(), |d, reason| {
                d.child(crate::ui::feedback::banner(p, &reason).flex_1())
            })
            .child(div().flex_1())
            .when(
                matches!(sheet.target, Target::Decal { .. }) && self.decal_trial_available(),
                |d| {
                    d.child(ctl(
                        "decal-building-preview",
                        if sheet.trial.is_some() {
                            l.t("返回墙面预览", "Back to wall preview")
                        } else {
                            l.t("在建筑上试贴", "Try on building")
                        },
                        false,
                        cx,
                        |s, _, cx| s.toggle_decal_trial(cx),
                    ))
                },
            )
            .when(matches!(sheet.target, Target::Decal { .. }), |d| {
                d.child(ctl(
                    "project-raster-props",
                    l.t("属性", "Properties"),
                    false,
                    cx,
                    |s, _, cx| {
                        let d = &mut s.shell.tools.raster.desk;
                        d.fold[0] = !d.fold[0];
                        cx.notify()
                    },
                ))
            })
            .child(
                ctl(
                    "project-raster-discard",
                    l.t("丢弃", "Discard"),
                    false,
                    cx,
                    Studio::abandon_drawing,
                )
                .debug_selector(|| "project-raster-discard".into()),
            )
            .child(
                ctl(
                    "project-raster-finish",
                    apply,
                    true,
                    cx,
                    Studio::save_project_drawing,
                )
                .debug_selector(|| "project-raster-finish".into()),
            )
            .child(
                ctl(
                    "project-raster-close",
                    "",
                    false,
                    cx,
                    Studio::abandon_drawing,
                )
                .debug_selector(|| "project-raster-close".into())
                .w(px(28.))
                .gap_0()
                .px_0()
                .child(board::glyph("X"))
                .tooltip(move |w, cx| Tooltip::new(l.t("关闭", "Close")).rounded(crate::ui::control_radius()).build(w, cx)),
            )
    }
}
