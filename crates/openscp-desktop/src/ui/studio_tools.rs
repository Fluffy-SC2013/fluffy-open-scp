use super::*;
use std::path::Path;
#[path = "studio_tools/editor_packages.rs"]
mod editor_packages;
#[path = "studio_tools/raster.rs"]
pub(super) mod raster;
pub(in crate::ui) use raster::lettering::mask as text_mask;
#[path = "studio_tools/region.rs"]
pub(super) mod region;
pub(crate) use region::MapScene;
#[path = "studio_tools/scope.rs"]
pub(super) mod scope;
use gpui_component::switch::Switch;
use service::raster_edit::{RasterOverlay, save_raster_pixels};
pub(super) const RASTER: u32 = 0x2f4e681c;
pub(super) struct Tools {
    #[cfg(any(test, all(feature = "shell-smoke", debug_assertions)))]
    pub(super) decal_scroll: ScrollHandle,
    pub(super) studio_viewer: Option<Box<packages::Browser>>,
    project_packages: editor_packages::Packages,
    map: region::Panel,
    raster: raster::Panel,
    drawing: Option<raster::project::Sheet>,
    pub group: Entity<InputState>,
    pub instance: Entity<InputState>,
    mips: bool,
}
impl Tools {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            #[cfg(any(test, all(feature = "shell-smoke", debug_assertions)))]
            decal_scroll: ScrollHandle::new(),
            studio_viewer: None,
            project_packages: Default::default(),
            map: region::Panel::new(cx),
            raster: raster::Panel::new(w, cx),
            drawing: None,
            group: field(w, cx, "00000000"),
            instance: field(w, cx, ""),
            mips: true,
        }
    }
}
fn hex(value: &str) -> Option<u32> {
    let s = value.trim();
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    (s.len() <= 8 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(s, 16).ok())
        .flatten()
}
pub(super) fn overlay_destination(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("package"))
        && !path.exists()
        && path
            .parent()
            .and_then(|dir| dir.canonicalize().ok())
            .is_some_and(|dir| {
                !dir.components()
                    .any(|v| v.as_os_str().eq_ignore_ascii_case("SimCityData"))
            })
}
impl Studio {
    pub(crate) fn raster_controls(&self, ed: &Editor, cx: &Context<Self>) -> Div {
        let t = &self.shell.tools;
        let l = self.language;
        let mut bar = row().flex_none().px_4().py_1();
        if let Some(id) = ed.doc.raster_id {
            bar = bar.child(id.to_string())
        } else {
            bar = bar
                .child(l.t("组 ID", "Group ID"))
                .child(div().w(px(110.)).child(Input::new(&t.group)))
                .child(l.t("实例 ID", "Instance ID"))
                .child(div().w(px(110.)).child(Input::new(&t.instance)))
        }
        bar.child(
            Switch::new("mips")
                .checked(t.mips)
                .label(l.t("生成 mip 层级", "Generate mipmaps"))
                .on_click(cx.listener(|s, v: &bool, _, cx| {
                    s.shell.tools.mips = *v;
                    cx.notify()
                })),
        )
        .child(ctl(
            "export-raster",
            l.t("导出 Raster 包", "Export Raster package"),
            true,
            cx,
            |s, _, cx| s.prompt_raster_export(cx),
        ))
    }
    fn prompt_raster_export(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.raster_target(cx).is_none() {
            return;
        }
        let path = crate::ui::path_dialog::save(
            cx,
            &std::env::current_dir().unwrap_or_default(),
            Some("Raster.package"),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = path.await {
                let _ = this.update(cx, |s, cx| s.write_raster(path, cx));
            }
        })
        .detach()
    }
    fn raster_target(&mut self, cx: &mut Context<Self>) -> Option<package::TgiDto> {
        let ed = self.editor.as_ref()?;
        if !matches!(ed.doc.content, Content::Texture(_)) {
            return None;
        }
        if let Some(t) = ed.doc.raster_id {
            return Some(t.into());
        }
        let tools = &self.shell.tools;
        let (Some(group), Some(instance)) =
            (hex(&val(&tools.group, cx)), hex(&val(&tools.instance, cx)))
        else {
            self.failed = Some(
                self.language
                    .t(
                        "请为组 ID 和实例 ID 分别输入 1 至 8 位十六进制数。",
                        "Enter 1–8 hexadecimal digits for both group and instance IDs.",
                    )
                    .into(),
            );
            cx.notify();
            return None;
        };
        Some(package::TgiDto {
            type_id: RASTER,
            group,
            instance,
        })
    }
    pub(super) fn write_raster(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(tgi) = self.raster_target(cx) else {
            return;
        };
        if !overlay_destination(&path) {
            self.failed = Some(
                self.language
                    .t(
                        "请另存为游戏数据目录外的新 .package 文件。",
                        "Save a new .package file outside SimCityData.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let Some(mut ed) = self.editor.take() else {
            return;
        };
        ed.finish();
        self.busy = true;
        self.saved = false;
        self.failed = None;
        let generate_mips = self.shell.tools.mips;
        let task = cx.background_executor().spawn(async move {
            let [width, height] = ed.doc.size;
            let Content::Texture(rgba) = &ed.doc.content else {
                unreachable!()
            };
            let status = save_raster_pixels(
                None,
                RasterOverlay {
                    width,
                    height,
                    rgba,
                    tgi,
                    generate_mips,
                    companion_property: None,
                    output_path: path.display().to_string(),
                },
            );
            (ed, status)
        });
        cx.spawn(async move |this, cx| {
            let (mut ed, status) = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match status {
                    Ok(_) => {
                        ed.mark_saved();
                        s.saved = true
                    }
                    Err(e) => s.failed = Some(error_text(e)),
                }
                s.editor = Some(ed);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn raster_id_fields_are_u32_hex() {
        for (s, v) in [
            (" 0XFf ", Some(255)),
            ("ffffffff", Some(u32::MAX)),
            ("0", Some(0)),
            ("000000000", None),
            ("-1", None),
            ("", None),
            ("+1", None),
        ] {
            assert_eq!(super::hex(s), v)
        }
    }
}
