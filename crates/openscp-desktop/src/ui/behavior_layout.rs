//! Component placement in Lot coordinates and on the active scene mesh.
use super::*;
#[path = "behavior_auto_lights.rs"]
mod lights;
use glam::Vec3;

#[derive(Default)]
pub(super) struct Placement {
    status: Option<lights::Status>,
    lamp: usize,
    lighting: lights::Look,
    lighting_geometry: Option<Arc<lights::Prepared>>,
    pub(super) surface: bool,
    axis: usize,
    spacing: u32,
    extra: u32,
}
pub(super) fn snap(unit: &mut Value, [point, inward]: [Vec3; 2], z: f32) -> [f32; 3] {
    if unit["kind"] != "decal" {
        if solar(unit) {
            // Preserve the model's local X axis on a flat roof. On a slope
            // rotate the entire panel, including its frame, onto the hit plane.
            let normal = -inward;
            let x = Vec3::Y.cross(normal).try_normalize().unwrap_or(Vec3::X);
            let y = normal.cross(x);
            unit["transform"]["matrix"] =
                json!([x.x, x.y, x.z, y.x, y.y, y.z, normal.x, normal.y, normal.z]);
        } else if unit["kind"] == "light" && unit["lightType"] == "Spot" {
            let up = if inward.z.abs() > 0.9999 {
                Vec3::Y
            } else {
                Vec3::Z
            };
            let x = inward.cross(up).normalize();
            let local_z = x.cross(inward).normalize();
            unit["transform"]["matrix"] = json!([
                x.x, x.y, x.z, inward.x, inward.y, inward.z, local_z.x, local_z.y, local_z.z
            ]);
        }
        return (point - inward * z).to_array();
    }
    // decalSurface.ts surfaceOrigin and useWorkbenchAsset.placeDecal.
    let up = if inward.z.abs() > 0.9999 {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let x = up.cross(inward).normalize();
    let y = inward.cross(x).normalize();
    unit["transform"]["matrix"] =
        json!([x.x, x.y, x.z, y.x, y.y, y.z, inward.x, inward.y, inward.z]);
    unit["decalSource"]["surfaceAligned"] = json!(true);
    let depth = unit["depth"].as_f64().filter(|d| *d > 0.).unwrap_or(0.5);
    unit["depth"] = json!(depth);
    let half = (unit["scale"].as_f64().unwrap_or(1.) * depth * 0.5) as f32;
    let offset = half
        + if unit["_neon"] == true {
            0.01f32.min(half * 0.5)
        } else {
            0.
        };
    (point - inward * offset).to_array()
}
pub(in super::super) fn surface_click(b: &mut Behaviors, pointer: Vec2, shift: bool) -> bool {
    if b.assets.section != Section::Parts || b.assets.locked {
        return false;
    }
    let Some(unit) = b.assets.parts.selected.clone() else {
        return false;
    };
    if !b.assets.parts.mode.surface && !solar(&unit) {
        return false;
    }
    place_at(b, unit, pointer, shift);
    true
}
pub(super) fn place_at(b: &mut Behaviors, mut source: Value, pointer: Vec2, shift: bool) {
    if b.assets.locked || b.assets.native.is_some() {
        return;
    }
    let decal = source["kind"] == "decal";
    let lib = &b.assets.parts;
    let roof = solar(&source);
    let z = if roof {
        0.
    } else {
        lib.elevation(source["kind"] == "light") as f32
    };
    let at = if roof || !shift && (decal || lib.mode.surface) {
        let Some(hit) = b.assets.stage.building_hit(pointer) else {
            b.assets.parts.missed = true;
            return;
        };
        if roof && hit[1].z >= 0. {
            b.assets.parts.missed = true;
            return;
        }
        snap(&mut source, hit, z)
    } else {
        let Some(point) = viewport::ground(&b.assets.stage, pointer) else {
            return;
        };
        if decal && source["decalSource"]["artwork"].is_object() {
            snap(&mut source, [point, -Vec3::Z], 0.)
        } else {
            (point + Vec3::Z * z).to_array()
        }
    };
    b.assets.parts.missed = false;
    if decal || roof {
        b.assets.render.refined = true;
    }
    let first = array(&b.draft.data["pendingScene"]["units"]).len();
    b.mutate(|d| place(&mut d.data, source, at));
    if array(&b.draft.data["pendingScene"]["units"]).len() > first {
        b.assets.inspector.select_only(Some(inspector::Unit::Pending(first)));
        b.assets.model_selected = false;
        b.assets.inspector.tab = 0;
    }
}
impl Placement {
    fn positions(&self, origin: Vec2, size: Vec2) -> Vec<Vec2> {
        let (nx, ny) = match self.axis {
            1 => (self.extra + 1, 1),
            2 => (1, self.extra + 1),
            3 => (self.extra + 1, self.extra + 1),
            _ => (1, 1),
        };
        let center = Vec2::new((nx - 1) as f32, (ny - 1) as f32) * 0.5;
        let mut result = Vec::new();
        for i in 0..nx {
            for j in 0..ny {
                let at =
                    origin + (Vec2::new(i as f32, j as f32) - center) * (self.spacing + 1) as f32;
                if (at.abs() - size * 0.5).max_element() <= 0. {
                    result.push(at);
                }
            }
        }
        result
    }
}
pub(super) fn batch(lib: &Library, pt: Vec2, size: Vec2) -> Vec<Vec2> {
    lib.mode.positions(pt, size)
}
pub(super) fn tools(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mode = &b.assets.parts.mode;
    let mut bar = row().flex_wrap();
    for (i, label) in [
        l.t("单个", "Single"),
        l.t("横排", "Row"),
        l.t("纵排", "Column"),
        l.t("网格", "Grid"),
    ]
    .into_iter()
    .enumerate()
    {
        bar = bar.child(
            ctl(
                ("parts-mode", i),
                label,
                i == mode.axis,
                cx,
                move |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        let mode = &mut b.assets.parts.mode;
                        mode.axis = i;
                        if i != 0 {
                            mode.extra = mode.extra.max(2);
                        }
                    })
                },
            )
            .debug_selector(move || format!("parts-mode-{i}")),
        );
    }
    let mut card = div().flex().flex_col().gap_1();
    if b.draft.data["assetPath"].is_string() || b.draft.data["nativeLotm"].is_string() {
        card = card.child(
            Switch::new("parts-surface")
                .checked(mode.surface)
                .label(l.t("贴附模型表面", "Snap to model surface"))
                .on_click(cx.listener(|s, on: &bool, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        b.assets.parts.mode.surface = *on;
                        b.assets.parts.missed = false;
                    })
                })),
        );
        if mode.surface {
            card = card.child(muted(
                p,
                l.t(
                    "单击左侧三维模型放置，拖动旋转。",
                    "Click the 3D model to place a component. Drag to rotate.",
                ),
            ));
        }
        if b.assets.parts.missed {
            card = card.child(
                muted(
                    p,
                    l.t("未命中模型表面。", "No model surface at this point."),
                )
                .text_color(rgb(p.danger)),
            );
        }
    }
    if mode.axis != 0 {
        bar = bar
            .child(muted(
                p,
                format!("{} {}", l.t("每轴数量", "Count per axis"), mode.extra + 1),
            ))
            .child(ctl("parts-count-down", "−", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    let m = &mut b.assets.parts.mode;
                    m.extra = m.extra.saturating_sub(1).max(1)
                })
            }))
            .child(ctl("parts-count-up", "+", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    let m = &mut b.assets.parts.mode;
                    m.extra = (m.extra + 1).min(31)
                })
            }))
            .child(muted(
                p,
                format!("{} {} m", l.t("间距", "Spacing"), mode.spacing + 1),
            ))
            .child(ctl("parts-gap-down", "−", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    let m = &mut b.assets.parts.mode;
                    m.spacing = m.spacing.saturating_sub(1)
                })
            }))
            .child(ctl("parts-gap-up", "+", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    let m = &mut b.assets.parts.mode;
                    m.spacing = (m.spacing + 1).min(511)
                })
            }));
    }
    card.child(bar)
}
pub(super) fn auto_lights(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> impl IntoElement {
    lights::controls(b, p, cx)
}
#[cfg(test)]
mod tests {
    use super::{Placement, Vec2, Vec3, json, place, snap};
    #[test]
    fn studio_layout_solar_panel_on_flat_and_sloped_roofs() {
        let point = Vec3::new(2., 4., 10.);
        for normal in [Vec3::Z, Vec3::new(0.6, 0., 0.8), Vec3::new(0., -0.6, 0.8)] {
            let mut panel = super::prop(&json!({"resourceId":super::SOLAR_PANEL}));
            let at = snap(&mut panel, [point, -normal], 0.);
            assert_eq!(at, point.to_array());
            let m: [f32; 9] = serde_json::from_value(panel["transform"]["matrix"].clone()).unwrap();
            let axes = glam::Mat3::from_cols_array(&m);
            assert!(axes.z_axis.abs_diff_eq(normal, 1e-6));
            assert!((axes.determinant() - 1.).abs() < 1e-6);
            assert_eq!(panel["scale"], 0.91);
        }
    }
    #[test]
    fn studio_layout_spot_defaults_and_surface_direction() {
        let mut library = super::Library::default();
        assert_eq!(library.elevation(true), 4);
        library.adjust_height(-1);
        assert_eq!(library.elevation(true), 3);
        assert_eq!(library.elevation(false), 0);
        let mut light = super::light("Spot");
        assert_eq!(light["transform"]["matrix"][5], -1);
        let position = snap(&mut light, [Vec3::ZERO, Vec3::X], 3.);
        assert_eq!(position, [-3., 0., 0.]);
        assert_eq!(light["transform"]["matrix"][3], 1.);
    }
    #[test]
    fn studio_layout_snap_decal_neon_and_clip_grid() {
        let mode = Placement {
            axis: 3,
            extra: 2,
            spacing: 1,
            surface: false,
            ..Default::default()
        };
        assert_eq!(mode.positions(Vec2::ZERO, Vec2::splat(4.)).len(), 9);
        assert_eq!(mode.positions(Vec2::splat(2.), Vec2::splat(4.)).len(), 4);
        let mut unit = json!({"kind":"decal","_neon":true,"depth":0,"scale":2,"decalSource":{}});
        let pos = snap(&mut unit, [Vec3::ZERO, Vec3::Y], 0.);
        assert_eq!(pos, [0., -0.51, 0.]);
        assert_eq!(unit["decalSource"]["surfaceAligned"], true);
        let mut data = json!({});
        place(&mut data, unit, pos);
        let row = &data["pendingScene"]["units"][0];
        assert!(row.get("_neon").is_none());
        assert_eq!(row["transform"]["matrix"][5], 1.);
        assert_eq!(row["transform"]["matrix"][7], 1.);
    }
}
