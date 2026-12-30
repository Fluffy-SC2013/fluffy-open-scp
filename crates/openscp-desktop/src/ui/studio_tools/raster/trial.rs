//! DecalBuildingPreview.vue. Keep the trial camera, hit point and animated
//! sample outside the saved scene. Reuse the building's mesh hit and GPU stage.
use super::*;
use crate::ui::shell::{
    packages::studio_scene::{BuildingDisplay, Source, Stage, View},
    slider::{Slider, SliderEvent, SliderState},
};
use glam::Vec3;

pub(super) struct Trial {
    stage: Stage,
    view: View,
    height: Entity<SliderState>,
    hit: Option<[Vec3; 2]>,
    missed: bool,
    night: bool,
    powered: bool,
    playing: bool,
    down: Option<(Point<Pixels>, Point<Pixels>)>,
    scene: RefCell<Option<(u64, f32, Option<[Vec3; 2]>, bool, Source)>>,
}
impl Studio {
    fn trial_mut(&mut self) -> Option<&mut Trial> {
        self.shell.tools.drawing.as_mut()?.trial.as_mut()
    }
    pub(super) fn toggle_decal_trial(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.shell.tools.drawing else {
            return;
        };
        if sheet.trial.take().is_none() {
            let height = cx.new(|_| {
                SliderState::new()
                    .min(0.5)
                    .max(20.)
                    .step(0.5)
                    .default_value(4.)
            });
            cx.subscribe(&height, |_, _, _: &SliderEvent, cx| cx.notify())
                .detach();
            sheet.trial = Some(Trial {
                stage: Stage::default(),
                view: View::default(),
                height,
                hit: None,
                missed: false,
                night: false,
                powered: true,
                playing: true,
                down: None,
                scene: RefCell::new(None),
            });
            self.shell.tools.raster.desk.fold[0] = true;
        }
        cx.notify()
    }
    pub(in crate::ui::shell::studio_tools::raster) fn decal_trial(
        &self,
        p: Palette,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let sheet = self.shell.tools.drawing.as_ref()?;
        let trial = sheet.trial.as_ref()?;
        let desk = &self.shell.tools.raster.desk;
        let art = desk.art.as_ref()?;
        let l = p.language;
        let height = trial.height.read(cx).value().start();
        let key = art
            .revision
            .wrapping_add(desk.counter.wrapping_mul(1_000_003));
        let mut cache = trial.scene.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|(v, h, hit, _, _)| *v == key && *h == height && *hit == trial.hit)
        {
            let drawn = art.export().iter().any(|v| *v != 0);
            let schema = (drawn && trial.hit.is_some()).then(|| files::schema(art, true));
            *cache = Some((
                key,
                height,
                trial.hit,
                drawn,
                self.decal_trial_source(schema, trial.hit, height)?,
            ));
        }
        let (_, _, _, drawn, source) = cache.as_ref()?;
        let display = BuildingDisplay {
            refined: true,
            hour: if trial.night { 0. } else { 12. },
            powered: trial.powered,
            neon: trial.playing,
            ..Default::default()
        };
        let stage = trial
            .stage
            .show_with_display(source.clone(), trial.view, Some(display), p, cx);
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let read = bounds.clone();
        let area = div()
            .id("decal-trial")
            .relative()
            .overflow_hidden()
            .w_full()
            .h(px(280.))
            .flex_none()
            .child(stage)
            .child(
                canvas(|_, _, _| (), move |area, _, _, _| bounds.set(area))
                    .absolute()
                    .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    if let Some(t) = s.trial_mut() {
                        t.down = Some((e.position, e.position))
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(t) = s.trial_mut()
                    && let Some((start, last)) = t.down
                    && e.dragging()
                {
                    let delta = e.position - last;
                    t.view.yaw += f32::from(delta.x) * 0.01;
                    t.view.pitch = (t.view.pitch - f32::from(delta.y) * 0.01).clamp(-1.45, 1.45);
                    t.down = Some((start, e.position));
                    cx.notify()
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                    if let Some(t) = s.trial_mut()
                        && let Some((start, _)) = t.down.take()
                    {
                        let dist = e.position - start;
                        if f32::from(dist.x).hypot(f32::from(dist.y)) > 4. {
                            return;
                        }
                        let area = read.get();
                        let q = e.position - area.origin;
                        let ndc = Vec2::new(
                            2. * f32::from(q.x) / f32::from(area.size.width) - 1.,
                            1. - 2. * f32::from(q.y) / f32::from(area.size.height),
                        );
                        let hit = t.stage.building_hit(ndc);
                        t.missed = hit.is_none();
                        if hit.is_some() {
                            t.hit = hit
                        }
                        cx.notify();
                    }
                }),
            );
        let hint = if trial.missed {
            l.t("请点击建筑表面。", "Click the building surface.")
        } else if !drawn {
            l.t(
                "先绘制或生成图案，再点击建筑表面。",
                "Draw or generate a design, then click the building.",
            )
        } else {
            l.t(
                "点击墙面试贴，拖动旋转。试贴位置不保存。",
                "Click a wall to preview. Drag to rotate. The trial position is not saved.",
            )
        };
        let mut panel = stack()
            .gap_2()
            .flex_none()
            .child(area)
            .child(muted(p, hint))
            .child(
                row()
                    .child(muted(p, format!("{} {height} m", l.t("高度", "Height"))))
                    .child(div().flex_1().child(Slider::new(&trial.height))),
            );
        for (i, id, label, on) in [
            (0, "trial-night", l.t("夜晚", "Night"), trial.night),
            (1, "trial-power", l.t("通电", "Powered"), trial.powered),
            (
                2,
                "trial-play",
                l.t("霓虹灯动画", "Neon animation"),
                trial.playing,
            ),
        ] {
            panel = panel.child(
                Switch::new(id)
                    .label(label)
                    .checked(on)
                    .on_click(cx.listener(move |s, v: &bool, _, cx| {
                        if let Some(t) = s.trial_mut() {
                            match i {
                                0 => t.night = *v,
                                1 => t.powered = *v,
                                _ => t.playing = *v,
                            }
                            cx.notify()
                        }
                    })),
            );
        }
        Some(panel)
    }
}
