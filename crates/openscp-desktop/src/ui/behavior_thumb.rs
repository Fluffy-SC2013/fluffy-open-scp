//! lodPreview.ts uses a plain double-sided surface and an orthographic
//! 512 x 256 view. Use a depth buffer here so a grid of 16 cards never
//! holds 16 complete sets of original scene textures on the device.
use super::*;
use glam::Vec3;
use std::path::Path;

pub(in super::super) struct Preview {
    pub(in super::super) size: Vec3,
    pub(in super::super) triangles: usize,
    pic: Arc<gpui::Image>,
}
pub(in super::super) fn render(root: &Path, path: &str) -> Option<Preview> {
    let model = workflow::project_model(root, path).ok()?;
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = -low;
    for pt in model.meshes.iter().flat_map(|(mesh, _)| &mesh.positions) {
        let v = Vec3::from(*pt);
        low = low.min(v);
        high = high.max(v);
    }
    let size = high - low;
    if !size.is_finite() || size.length_squared() == 0. {
        return None;
    }
    let center = (high + low) * 0.5;
    let eye = Vec3::new(1., -1.5, 0.85).normalize();
    let x = Vec3::Z.cross(eye).normalize();
    let y = eye.cross(x);
    let zoom = 0.9 * 256. / (size.dot(x.abs()) / 2.).max(size.dot(y.abs()));
    let project = |v: Vec3| {
        let v = v - center;
        Vec3::new(256. + zoom * v.dot(x), 128. - zoom * v.dot(y), v.dot(eye))
    };
    let sun = Vec3::new(-2., -4., 6.).normalize();
    let mut rgba = image::RgbaImage::new(512, 256);
    let mut depth = vec![f32::NEG_INFINITY; 512 * 256];
    let mut triangles = 0;
    for (mesh, _) in &model.meshes {
        for face in mesh.indices.chunks_exact(3) {
            triangles += 1;
            let [a, b, c] =
                [face[0], face[1], face[2]].map(|i| Vec3::from(mesh.positions[i as usize]));
            let Some(mut normal) = (b - a).cross(c - a).try_normalize() else {
                continue;
            };
            if normal.dot(eye) < 0. {
                normal = -normal;
            }
            let [a, b, c] = [a, b, c].map(project);
            let (u, v) = ((b - a).truncate(), (c - a).truncate());
            let area = u.perp_dot(v);
            if area.abs() < 1e-7 {
                continue;
            }
            let min = a.min(b).min(c).max(Vec3::ZERO).as_uvec3();
            let max = a
                .max(b)
                .max(c)
                .ceil()
                .min(Vec3::new(512., 256., f32::INFINITY))
                .as_uvec3();
            let hemi = Vec3::new(0x73 as f32, 0x81 as f32, 0x94 as f32) / 255.;
            let sky = hemi.lerp(Vec3::ONE, (normal.z + 1.) * 0.5) * 1.6;
            let sun = Vec3::new(255., 247., 235.) / 255. * 2.4 * sun.dot(normal).max(0.);
            let light = ((sky + sun) / std::f32::consts::PI).powf(1. / 2.2);
            let rgb = (light * Vec3::new(184., 201., 221.))
                .to_array()
                .map(|c| c as u8);
            let shade = image::Rgba([rgb[0], rgb[1], rgb[2], 255]);
            for j in min.y..max.y {
                for i in min.x..max.x {
                    let q = Vec2::new(i as f32 + 0.5, j as f32 + 0.5) - a.truncate();
                    let l = q.perp_dot(v) / area;
                    let r = u.perp_dot(q) / area;
                    if l < 0. || r < 0. || l + r > 1. {
                        continue;
                    }
                    let z = a.z + (b.z - a.z) * l + (c.z - a.z) * r;
                    let slot = &mut depth[(j * 512 + i) as usize];
                    if z > *slot {
                        *slot = z;
                        rgba.put_pixel(i, j, shade);
                    }
                }
            }
        }
    }
    if !depth.iter().any(|x| x.is_finite()) {
        return None;
    }
    let mut buf = std::io::Cursor::new(vec![]);
    rgba.write_to(&mut buf, image::ImageFormat::Png).ok()?;
    Some(Preview {
        size,
        triangles,
        pic: variant::image(buf.into_inner())?,
    })
}
pub(in super::super) fn view(
    b: &Behaviors,
    item: &Value,
    index: usize,
    p: Palette,
    cx: &Context<Studio>,
) -> impl IntoElement + use<> {
    let l = p.language;
    let path = item["model"].as_str().unwrap_or_default().to_owned();
    let key = item["project"].as_str().map(str::to_string);
    let mut card = div()
        .id(("annex-thumbnail", index))
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .bg(rgb(p.bg));
    if let Some(id) = key.clone() {
        card = card
            .cursor_pointer().map(crate::ui::pressable)
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.open_asset_target(Some(id.clone()), Section::Model, cx)
            }));
    }
    match b.assets.planner.thumbs.get(&path) {
        Some(Some(v)) if item["overview"] == true => card.child(
            img(v.pic.clone())
                .w_full()
                .h(px(150.))
                .object_fit(ObjectFit::Contain),
        ),
        Some(Some(v)) => card
            .child(
                img(v.pic.clone())
                    .w_full()
                    .h(px(150.))
                    .object_fit(ObjectFit::Contain),
            )
            .child(muted(
                p,
                format!(
                    "{:.1} × {:.1} × {:.1} m   ·   {} {}",
                    v.size.x,
                    v.size.y,
                    v.size.z,
                    v.triangles,
                    l.t("三角面", "triangles")
                ),
            )),
        Some(None) => card.child(muted(p, l.t("无法读取模型预览", "Preview unavailable"))),
        None => {
            let mut root = b
                .base
                .path
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .to_path_buf();
            if let Some(key) = key {
                if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return card.child(muted(p, l.t("附楼项目无效", "Invalid child project")));
                }
                root = root.join("annexes").join(key);
            }
            let owner = cx.weak_entity();
            let project = b.project.clone();
            card.child(muted(p, l.t("正在读取预览…", "Loading preview…")))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, _, cx| {
                            cx.defer(move |cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    let Some(b) = s.shell.flow.behavior.as_mut() else {
                                        return;
                                    };
                                    let plan = &mut b.assets.planner;
                                    if project != b.project
                                        || plan.loading
                                        || plan.thumbs.contains_key(&path)
                                    {
                                        return;
                                    }
                                    plan.loading = true;
                                    let task = cx.background_executor().spawn(async move {
                                        let value = render(&root, &path);
                                        (path, value)
                                    });
                                    cx.spawn(async move |this, cx| {
                                        let (path, value) = task.await;
                                        let _ = this.update(cx, |s, cx| {
                                            let Some(b) = s.shell.flow.behavior.as_mut() else {
                                                return;
                                            };
                                            if b.project == project {
                                                let plan = &mut b.assets.planner;
                                                plan.loading = false;
                                                plan.thumbs.insert(path, value);
                                                cx.notify();
                                            }
                                        });
                                    })
                                    .detach();
                                });
                            })
                        },
                    )
                    .size(px(1.)),
                )
        }
    }
}
