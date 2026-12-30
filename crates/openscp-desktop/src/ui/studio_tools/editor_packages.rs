//! EditorPackagesBar.vue + useEditorPackages.ts. Project lookups share
//! scope::load with the source browser, retaining paths after lease release.
use super::*;
use gpui_component::tooltip::Tooltip;

#[derive(Default)]
pub(super) struct Packages {
    key: Option<(String, bool)>,
    files: scope::Sources,
    loading: bool,
    failed: bool,
    generation: u64,
}

impl Studio {
    pub(in crate::ui::shell) fn editor_directory(&self) -> Option<String> {
        let path = &self.shell.tools.project_packages.files.directory;
        (!path.is_empty()).then(|| path.clone())
    }
    pub(in crate::ui::shell) fn editor_packages(&self) -> &[String] {
        &self.shell.tools.project_packages.files.paths
    }
    pub(in crate::ui::shell) fn mount_editor_packages(&mut self, cx: &mut Context<Self>) {
        if self.shell.services.is_none() {
            return;
        }
        let p = &self.shell.project;
        let map = match self.shell.page {
            Page::Camera => false,
            Page::Develop if p.kind_name == "assets" => false,
            Page::Editor if self.project_terrain && p.kind_name == "map" => true,
            Page::Develop if matches!(p.kind_name.as_str(), "map" | "map_resources") => true,
            _ => return,
        };
        let project = p
            .selected
            .as_ref()
            .map(|p| p.rel_path.clone())
            .unwrap_or_default();
        let state = &mut self.shell.tools.project_packages;
        if state
            .key
            .as_ref()
            .is_some_and(|(name, terrain)| name == &project && *terrain == map)
        {
            return;
        }
        state.key = Some((project, map));
        state.files = Default::default();
        self.reload_editor_packages(None, cx);
    }
    fn reload_editor_packages(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let state = &mut self.shell.tools.project_packages;
        let Some((_, map)) = &state.key else { return };
        let map = *map;
        state.generation += 1;
        let generation = state.generation;
        state.loading = true;
        state.failed = false;
        let requested = path.clone();
        let task = cx
            .background_executor()
            .spawn(async move { scope::load(&app, path, map) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.shell.tools.project_packages;
                if state.generation != generation {
                    return;
                }
                state.loading = false;
                match result {
                    Ok(files) => state.files = files,
                    Err(_) => {
                        state.files = scope::Sources {
                            directory: requested.clone().unwrap_or_default(),
                            ..Default::default()
                        };
                        state.failed = true;
                    }
                }
                if s.shell.page == Page::Camera && !map && requested.is_some() {
                    s.camera_packages_changed(cx);
                } else if s.shell.page == Page::Develop && !map && requested.is_some() {
                    s.refresh_project_decals(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn pick_editor_packages(&mut self, cx: &mut Context<Self>) {
        let generation = self.shell.tools.project_packages.generation;
        let paths = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(
                    self.language
                        .t("选择 SimCityData", "Choose SimCityData")
                        .into(),
                ),
            },
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.first()
            {
                let _ = this.update(cx, |s, cx| {
                    if generation == s.shell.tools.project_packages.generation {
                        s.reload_editor_packages(Some(path.display().to_string()), cx)
                    }
                });
            }
        })
        .detach()
    }
    pub(in crate::ui::shell) fn editor_packages_bar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let state = &self.shell.tools.project_packages;
        let l = p.language;
        let files = &state.files;
        let count = files.paths.len();
        let dir = files.directory.clone();
        let label = if dir.is_empty() {
            l.t(
                "请选择 SimCityData 目录，以加载游戏资源。",
                "Choose your SimCityData folder to load game resources.",
            )
            .to_owned()
        } else if let Some(unc) = dir.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            dir.trim_start_matches(r"\\?\").to_owned()
        };
        let status = if state.loading {
            l.t("正在加载游戏资源…", "Loading game resources…")
                .to_owned()
        } else if state.failed {
            l.t(
                "加载失败，请检查目录。",
                "Could not load resources. Check the folder.",
            )
            .to_owned()
        } else if l.0 {
            format!("{count} resource packages loaded")
        } else {
            format!("已加载 {count} 个资源包")
        };
        let message = if files.missing.is_empty() {
            status.clone()
        } else {
            format!(
                "{} {}",
                l.t("缺少资源包", "Missing packages"),
                files.missing.join(", ")
            )
        };
        row()
            .flex_none()
            .min_w_0()
            .border_b_1()
            .border_color(rgb(p.line))
            .pb_2()
            .child(
                muted(p, label.clone())
                    .id("studio-packages-path")
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx)),
            )
            .child(
                muted(p, status)
                    .id("studio-packages-status")
                    .flex_none()
                    .tooltip(move |w, cx| Tooltip::new(message.clone()).build(w, cx)),
            )
            .child(ctl(
                "studio-packages-pick",
                l.t("选择 SimCityData", "Choose SimCityData"),
                false,
                cx,
                |s, _, cx| s.pick_editor_packages(cx),
            ))
            .child(
                ctl(
                    "studio-packages-reload",
                    l.t("重新加载", "Reload"),
                    false,
                    cx,
                    |s, _, cx| s.reload_editor_packages(s.editor_directory(), cx),
                )
                .border_0()
                .bg(rgb(p.bg)),
            )
    }
}
