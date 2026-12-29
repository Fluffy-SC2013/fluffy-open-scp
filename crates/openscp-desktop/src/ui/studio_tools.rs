use super::*;
use gpui_component::switch::Switch;
use service::raster_edit::{RasterOverlay, save_raster_pixels};
pub(super) const RASTER: u32 = 0x2f4e681c;
pub(super) struct Tools {
    pub files: Vec<PackageFile>,
    pub group: Entity<InputState>,
    pub instance: Entity<InputState>,
    mips: bool,
}
impl Tools {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            files: vec![],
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
    pub(super) fn list_sources(&mut self, cx: &mut Context<Self>) {
        let map = self.shell.page == Page::Maps;
        self.shell.tools.files.clear();
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let Some(root) = settings_get(&a.state).await?.game_data_path else {
                        return Ok(vec![]);
                    };
                    let mut list = list_package_files(DirectoryRequest { root }).await?;
                    list.sort_by_key(|v| {
                        let name = v.name.to_ascii_lowercase();
                        (
                            !name.contains(if map { "regionterrain" } else { "graphics" }),
                            name,
                        )
                    });
                    Ok(list)
                })
            },
            |s, v, _| s.shell.tools.files = v,
        )
    }
    pub(super) fn source_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let map = self.shell.page == Page::Maps;
        let mut recent = scroll("source-files");
        for (i, v) in self.shell.tools.files.iter().enumerate() {
            let path = v.path.clone();
            recent = recent.child(
                item(("source", i), false, cx, move |s, _, cx| {
                    s.browse(path.clone(), cx)
                })
                .child(Icon::new(IconName::Inbox))
                .child(div().flex_1().truncate().child(v.name.clone()))
                .child(muted(p, dashboard::bytes(v.size))),
            );
        }
        stack().flex_1().gap_3().child(panel(p).flex_none()
 .child(heading(if map{l.t("区域地形与高度图","Region terrain and heightmaps")}else{l.t("Raster 资源与贴图","Raster resources and textures")}))
 .child(muted(p,if map{l.t("从区域包打开地形，或继续编辑已保存的地图项目。","Open a terrain package or continue working on a saved map project.")}else{l.t("从包中选择 Raster 资源或导入图片，编辑后另存为新包。","Select a Raster entry or import an image and export edits to a new package.")}))
 .child(row().flex_wrap()
 .child(ctl("open-source",l.t("打开 package","Open package"),true,cx,|s,_,cx|s.pick_package(cx)))
 .child(ctl("import",if map{l.t("导入高度图","Import heightmap")}else{l.t("导入贴图","Import texture")},false,cx,move|s,w,cx|s.action(Action::Open(if map{Open::Height}else{Open::Texture}),w,cx)))
 .child(ctl("new",if map{l.t("新建地形","New terrain")}else{l.t("新建贴图","New texture")},false,cx,move|s,w,cx|s.action(Action::New(map),w,cx)))
 .when(map,|d|d.child(ctl("projects",l.t("地图项目","Map projects"),false,cx,|s,w,cx|s.go(Page::Projects,w,cx))))
 .when(self.editor.is_some(),|d|d.child(ctl("continue",l.t("返回编辑器","Resume editing"),false,cx,|s,w,cx|s.go(Page::Editor,w,cx))))))
 .child(panel(p).flex_1().child(heading(l.t("游戏资源包","Game packages"))).when(self.shell.tools.files.is_empty()&&!self.shell.working,|d|d.child(muted(p,l.t("没有可用的包。请在设置中选择游戏数据目录，或直接打开文件。","No packages found. Choose a game data folder in Settings or open a file.")))).child(recent))
    }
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
            |s, _, cx| {
                if s.busy || s.raster_target(cx).is_none() {
                    return;
                }
                let path = cx.prompt_for_new_path(
                    &std::env::current_dir().unwrap_or_default(),
                    Some("Raster.package"),
                );
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(path))) = path.await {
                        let _ = this.update(cx, |s, cx| s.write_raster(path, cx));
                    }
                })
                .detach()
            },
        ))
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
