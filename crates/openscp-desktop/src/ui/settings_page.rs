//! Settings / SimCityDataSetup. A scan is advisory. Every selected path
//! goes through the same game-directory validator and persistent store.
use super::*;
use gpui_component::{input::InputEvent, tooltip::Tooltip};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Setup {
    pub ready: bool,
    pub loaded: bool,
    pub scan_failed: bool,
    pub error: Option<CommandError>,
    saved: bool,
    alternatives: bool,
    manual: Option<Entity<InputState>>,
    picking: bool,
}
fn usable(s: &GameDirectoryStatus) -> bool {
    s.is_directory && s.accessible && s.has_package_marker
}
pub(super) fn ready(s: &SettingsStatus) -> bool {
    s.game_data_path.as_ref().is_some_and(|p| !p.is_empty())
        && s.game_directory.as_ref().is_some_and(usable)
}
pub(super) fn candidates(items: Vec<GameDirectoryStatus>) -> Vec<GameDirectoryStatus> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|s| {
            let key = s
                .path
                .strip_prefix(r"\\?\")
                .unwrap_or(&s.path)
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_lowercase();
            !s.path.is_empty() && usable(s) && seen.insert(key)
        })
        .collect()
}
fn error(l: Locale, e: &CommandError) -> String {
    match e.code.as_str() {
        "simcity_data_required"
        | "not_found"
        | "invalid_type"
        | "path_forbidden"
        | "invalid_path" => l
            .t(
                "当前目录不可用，请选择包含游戏资源包的 SimCityData 文件夹。",
                "Choose an accessible SimCityData folder containing the game packages.",
            )
            .into(),
        _ => format!(
            "{} · {}",
            l.t("目录设置失败", "Could not update directory settings"),
            e.message
        ),
    }
}
fn icon(name: &str, n: f32) -> Icon {
    Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(n))
}
fn disclosure(
    id: &'static str,
    label: &'static str,
    open: bool,
    cx: &Context<Studio>,
    apply: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    row()
        .id(id)
        .gap_1()
        .py_1()
        .cursor_pointer()
        .hover(move |d| d.text_color(rgb(p.brand)))
        .child(icon(if open { "ChevronDown" } else { "ChevronRight" }, 15.))
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| apply(s, w, cx)))
}
fn path_text(p: Palette, id: impl Into<ElementId>, value: &str) -> Stateful<Div> {
    let full = value.to_owned();
    muted(p, full.clone())
        .id(id)
        .flex_1()
        .min_w_0()
        .truncate()
        .text_color(rgb(p.ink))
        .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
}
impl Studio {
    fn setup_busy(&self) -> bool {
        self.shell.working || self.shell.desk.setup.picking
    }
    fn begin_game_picker(&mut self, cx: &mut Context<Self>) {
        if self.setup_busy() {
            return;
        }
        let state = &mut self.shell.desk.setup;
        state.saved = false;
        state.error = None;
        state.picking = true;
        let picker = crate::ui::path_dialog::pick(cx, PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.language
                    .t(
                        "选择 SimCityData 文件夹（游戏资源）",
                        "Choose SimCityData folder (game resources)",
                    )
                    .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |s, cx| {
                s.shell.desk.setup.picking = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            s.submit_game(path.display().to_string(), cx);
                        }
                    }
                    Ok(Err(e)) => s.failed = Some(e.to_string()),
                    _ => {}
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    fn submit_game(&mut self, path: String, cx: &mut Context<Self>) {
        let path = path.trim().to_owned();
        if path.is_empty() || self.setup_busy() {
            return;
        }
        let state = &mut self.shell.desk.setup;
        state.error = None;
        state.saved = false;
        self.service(
            cx,
            move |a| {
                Ok(a.block_on(settings_set_game_directory(
                    &a.state,
                    GameDirectoryRequest { path },
                )))
            },
            |s, result, cx| {
                let d = &mut s.shell.desk;
                match result {
                    Ok(status) => {
                        d.setup.ready = ready(&status);
                        d.game = status.game_data_path;
                        d.setup.saved = true;
                        d.setup.manual = None;
                        d.setup.alternatives = false;
                        if let Some(chosen) = status.game_directory {
                            d.candidates = candidates(
                                std::iter::once(chosen)
                                    .chain(std::mem::take(&mut d.candidates))
                                    .collect(),
                            );
                        }
                        cx.notify()
                    }
                    Err(e) => d.setup.error = Some(e),
                }
            },
        )
    }
    fn toggle_manual(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.desk.setup.manual.take().is_none() {
            let value = self.shell.desk.game.clone().unwrap_or_default();
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(value)
                    .placeholder("D:/Games/SimCity/SimCityData")
            });
            cx.subscribe_in(&input, w, |s, input, event: &InputEvent, _, cx| {
                if s.shell.desk.setup.manual.as_ref() != Some(input) {
                    return;
                }
                match event {
                    InputEvent::PressEnter { .. } => s.submit_game(val(input, cx), cx),
                    InputEvent::Change => {
                        s.shell.desk.setup.saved = false;
                        cx.notify();
                    }
                    _ => {}
                }
            })
            .detach();
            self.shell.desk.setup.manual = Some(input.clone());
            input.update(cx, |entry, cx| entry.focus(w, cx));
        }
        cx.notify()
    }
    fn data_setup(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.desk;
        let l = p.language;
        let state = &d.setup;
        let busy = self.setup_busy();
        let mut current = stack()
            .p_2()
            .gap_1()
            .bg(rgb(p.bg))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .child(heading(if !state.loaded && busy {
                l.t("加载中…", "Loading…")
            } else if state.ready {
                l.t("当前使用的 SimCityData", "Current SimCityData")
            } else {
                l.t("还没有可用的 SimCityData", "No usable SimCityData yet")
            }));
        if let Some(path) = d.game.as_deref().filter(|p| !p.is_empty()) {
            current = current.child(row().child(path_text(p, "game-path", path)));
            if !state.ready {
                current = current.child(
                    muted(
                        p,
                        l.t(
                            "这个位置已无法读取游戏资源，请重新选择。",
                            "Game resources can no longer be read here. Choose SimCityData again.",
                        ),
                    )
                    .text_color(rgb(p.danger)),
                );
            }
        }
        let mut body=panel(p).flex_none().p_3().gap_2()
            .child(heading(l.t("SimCityData 文件夹（游戏资源）","SimCityData folder (game resources)")).text_size(px(16.)))
            .child(div().child(l.t("选择包含游戏资源包的 SimCityData 文件夹，供编辑器读取模型、贴图和地图。OpenSCP 会先验证所选位置是否正确。",
              "Choose the SimCityData folder containing the game packages. OpenSCP checks it before loading models, textures and maps.")))
            .child(muted(p,l.t("例如 D:/Games/SimCity/SimCityData。SimCityUserData 用于存放存档。",
              "For example, D:/Games/SimCity/SimCityData. SimCityUserData contains saved games."))).child(current);
        if state.saved {
            body = body.child(
                muted(
                    p,
                    l.t(
                        "已验证并保存 SimCityData，编辑器将使用这里的游戏资源。",
                        "SimCityData verified and saved. The editor will use these game resources.",
                    ),
                )
                .text_color(rgb(if p.dark { 0x4edf6a } else { 0x117533 })),
            );
        }
        if state.ready {
            body = body.child(disclosure(
                "other-installation",
                l.t(
                    "更换 SimCityData / 使用另一份游戏",
                    "Change SimCityData or choose another installation",
                ),
                state.alternatives,
                cx,
                |s, _, cx| {
                    let state = &mut s.shell.desk.setup;
                    state.alternatives = !state.alternatives;
                    cx.notify()
                },
            ));
        }
        if state.alternatives || !state.ready {
            body=body.child(muted(p,if state.ready{
                l.t("这里只更换本机资源来源和默认试装位置，已有项目的源文件副本保持不变。",
                  "This changes the local resource source and default test destination. Existing projects keep their source snapshots.")
            }else{
                l.t("已自动查找本机资源位置。有多个游戏副本时，选择本次要使用的一份。",
                  "OpenSCP looks for local game folders automatically. Choose the installation to use.")
            }));
            for (i, candidate) in d.candidates.iter().enumerate() {
                let path = candidate.path.clone();
                body = body.child(
                    row()
                        .py_1()
                        .child(path_text(p, ("game-candidate", i), &path))
                        .child(
                            ctl(
                                ("use-game", i),
                                l.t("使用此 SimCityData", "Use this SimCityData"),
                                false,
                                cx,
                                move |s, _, cx| s.submit_game(path.clone(), cx),
                            )
                            .h(px(36.))
                            .when(busy, |d| d.opacity(0.55).cursor_default()),
                        ),
                );
            }
            if !busy && !state.ready && d.candidates.is_empty() && !state.scan_failed {
                body = body.child(muted(
                    p,
                    l.t(
                        "没有找到可用位置。打开游戏所在文件夹，选择其中的 SimCityData。",
                        "No usable location found. Open the game folder and select SimCityData.",
                    ),
                ));
            }
            body = body.child(
                row()
                    .flex_wrap()
                    .when(busy, |d| d.opacity(0.55))
                    .child(
                        ctl(
                            "pick-game",
                            l.t("选择 SimCityData", "Choose SimCityData"),
                            false,
                            cx,
                            |s, _, cx| s.begin_game_picker(cx),
                        )
                        .h(px(36.))
                        .child(icon("FolderOpen", 16.))
                        .flex_row_reverse(),
                    )
                    .child(
                        ctl(
                            "detect",
                            l.t("重新查找", "Scan again"),
                            false,
                            cx,
                            |s, _, cx| {
                                if !s.setup_busy() {
                                    s.shell.desk.setup.saved = false;
                                    s.read_desk(cx)
                                }
                            },
                        )
                        .h(px(36.)),
                    ),
            );
        }
        if busy {
            body = body.child(muted(p, l.t("加载中…", "Loading…")));
        }
        if state.scan_failed {
            body = body.child(muted(
                p,
                l.t(
                    "自动查找未完成，仍可手动选择 SimCityData，或重新查找。",
                    "The scan could not finish. Select SimCityData manually or scan again.",
                ),
            ));
        }
        if let Some(e) = &state.error {
            body = body.child(muted(p, error(l, e)).text_color(rgb(p.danger)));
        }
        body = body.child(disclosure(
            "manual-game",
            l.t(
                "高级 · 手动输入 SimCityData 路径",
                "Advanced · Enter a SimCityData path",
            ),
            state.manual.is_some(),
            cx,
            |s, w, cx| s.toggle_manual(w, cx),
        ));
        if let Some(input) = &state.manual {
            let path = val(input, cx);
            let disabled = busy || path.trim().is_empty();
            body = body
                .child(muted(p, l.t("SimCityData 路径", "SimCityData path")))
                .child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(input).disabled(busy)),
                        )
                        .child(
                            ctl(
                                "validate-game",
                                l.t("验证并使用", "Verify and use"),
                                false,
                                cx,
                                move |s, _, cx| s.submit_game(path.clone(), cx),
                            )
                            .h(px(36.))
                            .when(disabled, |d| d.opacity(0.55).cursor_default()),
                        ),
                );
        }
        body.child(muted(p,l.t("这里只配置游戏资源。需要安装存档内容时，会另行要求选择存档 Games 文件夹。",
             "This configures game resources. Installing save content will prompt for the Games folder separately.")))
    }

    pub(super) fn settings_page(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.desk;
        let workspace = panel(p)
            .flex_none()
            .p_3()
            .child(
                row()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .text_color(rgb(p.primary))
                            .mt_1()
                            .child(icon("BookOpen", 18.)),
                    )
                    .child(
                        stack()
                            .flex_1()
                            .gap_1()
                            .child(
                                heading(l.t("文档工作区", "Document workspace")).text_size(px(16.)),
                            )
                            .child(muted(
                                p,
                                l.t(
                                    "按模组、资产和组件组织 Markdown 文档。",
                                    "Organize Markdown documents by mod, asset and component.",
                                ),
                            )),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .pt_3()
                    .child(path_text(
                        p,
                        "workspace-root",
                        d.workspace
                            .as_deref()
                            .unwrap_or(l.t("尚未选择文档工作区", "No document workspace selected")),
                    ))
                    .child(
                        ctl(
                            "workspace-picker",
                            l.t("选择目录", "Choose folder"),
                            false,
                            cx,
                            |s, w, cx| s.guard_root(w, cx, |s, _, cx| s.pick_folder(false, cx)),
                        )
                        .h(px(32.)),
                    )
                    .child(
                        ctl(
                            "workspace-open",
                            l.t("打开工作区", "Open workspace"),
                            false,
                            cx,
                            |s, w, cx| s.go(Page::Docs, w, cx),
                        )
                        .h(px(32.))
                        .child(icon("FolderOpen", 16.))
                        .flex_row_reverse(),
                    ),
            );
        let appearance = panel(p)
            .flex_none()
            .p_3()
            .child(heading(l.t("外观", "Appearance")))
            .child(
                row()
                    .child(muted(p, l.t("主题", "Theme")).w(px(108.)))
                    .child(ctl(
                        "light",
                        l.t("浅色", "Light"),
                        !p.dark,
                        cx,
                        |s, w, cx| s.theme(false, w, cx),
                    ))
                    .child(ctl(
                        "dark",
                        l.t("深色", "Dark"),
                        p.dark,
                        cx,
                        |s, w, cx| s.theme(true, w, cx),
                    )),
            )
            .child(
                row()
                    .child(muted(p, l.t("界面语言", "Language")).w(px(108.)))
                    .child(ctl("zh", "简体中文", !l.0, cx, |s, _, cx| {
                        if s.language.0 {
                            s.change_language(cx)
                        }
                    }))
                    .child(ctl("en", "English", l.0, cx, |s, _, cx| {
                        if !s.language.0 {
                            s.change_language(cx)
                        }
                    })),
            );
        let mut page = stack()
            .w_full()
            .max_w(px(820.))
            .flex_none()
            .gap_3()
            .child(
                stack()
                    .gap_1()
                    .child(heading(l.t("设置", "Settings")).text_size(px(18.)))
                    .child(muted(
                        p,
                        l.t("配置目录和工作区。", "Configure folders and workspace."),
                    )),
            )
            .child(self.data_setup(p, cx))
            .child(workspace)
            .child(appearance);
        // Keep the existing optional legacy import actions and dirty-buffer guard.
        if let Some((docs, mods)) = &d.sync {
            for (i, info) in [docs, mods].into_iter().enumerate() {
                if info.can_sync {
                    page = page.child(
                        panel(p)
                            .child(heading(format!(
                                "{} · {}",
                                l.t("历史目录", "Previous folder"),
                                info.pending_count
                            )))
                            .child(muted(p, info.legacy_dir.clone().unwrap_or_default()))
                            .child(ctl(
                                ("sync", i),
                                l.t("合并到内部目录", "Merge into managed folder"),
                                false,
                                cx,
                                move |s, w, cx| {
                                    s.guard_root(w, cx, move |s, _, cx| {
                                        s.service(
                                            cx,
                                            move |a| {
                                                a.block_on(async {
                                                    if i == 0 {
                                                        workspace_sync_legacy(&a.state).await
                                                    } else {
                                                        studio_sync_legacy(&a.state).await
                                                    }
                                                })
                                            },
                                            move |s, _, cx| {
                                                if i == 0 {
                                                    s.shell.desk.tabs = Default::default()
                                                }
                                                s.shell.buffer = None;
                                                s.read_desk(cx)
                                            },
                                        )
                                    })
                                },
                            )),
                    )
                }
            }
        }

        stack()
            .flex_1()
            .child(scroll("settings").px_4().py_3().child(page))
    }
}

#[cfg(test)]
mod tests {
    use super::{GameDirectoryStatus, SettingsStatus, candidates, ready};
    fn status(path: &str) -> GameDirectoryStatus {
        GameDirectoryStatus {
            path: path.into(),
            exists: true,
            is_directory: true,
            accessible: true,
            has_package_marker: true,
        }
    }
    #[test]
    fn game_setup_keeps_validator_paths_and_rejects_stale_locations() {
        let installed = status(r"\\?\D:\Games\SimCityData");
        let duplicate = status("d:/games/simcitydata/");
        let mut stale = status("A:/data");
        stale.accessible = false;
        let filtered = candidates(vec![
            installed.clone(),
            duplicate,
            stale.clone(),
            status(""),
        ]);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].path, installed.path);
        assert!(!ready(&SettingsStatus {
            game_data_path: Some(stale.path.clone()),
            game_directory: Some(stale)
        }));
        assert!(ready(&SettingsStatus {
            game_data_path: Some(installed.path.clone()),
            game_directory: Some(installed)
        }));
    }
}
