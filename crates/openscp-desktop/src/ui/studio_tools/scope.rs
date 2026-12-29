//! EditorPackagesBar + useEditorPackages. The editor handles are temporary;
//! the explorer always owns its own aliases, and interactive actions reopen
//! a path only after all temporary handles have been returned.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    tooltip::Tooltip,
};
use serde::Deserialize;
use service::editor_packages::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Alias {
    pub package_id: u64,
    pub path: String,
}
#[derive(Deserialize, Default)]
pub(super) struct Scope {
    pub packages: Vec<Alias>,
    pub missing: Vec<String>,
    #[serde(default)]
    pub directory: String,
}
pub(super) fn acquire<T>(
    a: &Services,
    directory: String,
    map: bool,
    read: impl FnOnce(&Scope) -> Result<T, CommandError>,
) -> Result<T, CommandError> {
    let request = serde_json::from_value(
        serde_json::json!({"directory":directory,"kind":if map{"terrain"}else{"assets"}}),
    )
    .map_err(support::invalid)?;
    let sources = a.block_on(acquire_editor_packages(&a.state, request))?;
    let mut scope: Scope =
        serde_json::from_value(serde_json::to_value(sources).map_err(support::invalid)?)
            .map_err(support::invalid)?;
    scope.directory = scope
        .packages
        .first()
        .and_then(|s| Path::new(&s.path).parent())
        .map(|p| p.display().to_string())
        .unwrap_or(directory);
    let result = read(&scope);
    let ids = scope.packages.into_iter().map(|v| v.package_id).collect();
    a.block_on(release_editor_packages(&a.state, ids))?;
    result
}
#[derive(Default)]
pub(super) struct Sources {
    pub directory: String,
    pub paths: Vec<String>,
    pub missing: Vec<String>,
    pub selected: usize,
}
impl Sources {
    pub fn current(&self) -> Option<String> {
        self.paths.get(self.selected).cloned()
    }
}
fn load(a: &Services, dir: Option<String>, map: bool) -> Result<Sources, CommandError> {
    let directory = match dir {
        Some(v) => v,
        None => a
            .block_on(settings_get(&a.state))?
            .game_data_path
            .unwrap_or_default(),
    };
    if directory.is_empty() {
        return Ok(Sources::default());
    }
    acquire(a, directory, map, |scope| {
        Ok(Sources {
            directory: scope.directory.clone(),
            paths: scope.packages.iter().map(|v| v.path.clone()).collect(),
            missing: scope.missing.clone(),
            selected: 0,
        })
    })
}
pub(super) fn name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}
pub(super) fn menu(
    id: &'static str,
    values: Vec<String>,
    selected: Option<usize>,
    placeholder: &'static str,
    cx: &Context<Studio>,
    callback: fn(&mut Studio, usize, &mut Window, &mut Context<Studio>),
) -> AnyElement {
    let label = selected
        .and_then(|i| values.get(i))
        .cloned()
        .unwrap_or_else(|| placeholder.into());
    if values.is_empty() {
        return div()
            .opacity(0.48)
            .child(Button::new(id).small().label(label).dropdown_caret(true))
            .into_any_element();
    }
    let owner = cx.weak_entity();
    Button::new(id)
        .label(label)
        .small()
        .dropdown_caret(true)
        .dropdown_menu(move |mut menu, _, _| {
            for (i, name) in values.iter().enumerate() {
                let owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(selected == Some(i))
                        .on_click(move |_, w, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                if !s.shell.working {
                                    callback(s, i, w, cx)
                                }
                            });
                        }),
                );
            }
            menu
        })
        .into_any_element()
}

impl Studio {
    pub(in crate::ui::shell) fn list_sources(&mut self, cx: &mut Context<Self>) {
        let map = self.shell.page == Page::Maps;
        let current = if map {
            &self.shell.tools.map.sources
        } else {
            &self.shell.tools.raster.sources
        };
        if current.directory.is_empty() {
            self.load_sources(map, None, cx);
        }
    }
    fn load_sources(&mut self, map: bool, path: Option<String>, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |a| {
                let files = load(a, path, map)?;
                let regions = if map && let Some(path) = files.current() {
                    service::map_panel::map_panel_list_regions(path).map_err(support::invalid)?
                } else {
                    vec![]
                };
                Ok((files, regions))
            },
            move |s, (files, regions), cx| {
                if map {
                    let m = &mut s.shell.tools.map;
                    m.reset(cx);
                    m.sources = files;
                    m.regions = regions;
                } else {
                    let r = &mut s.shell.tools.raster;
                    r.sources = files;
                    r.clear(cx);
                    s.raster_list(cx);
                }
            },
        )
    }
    fn select_sources(&self, map: bool, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.language
                    .t("SimCityData 文件夹", "SimCityData folder")
                    .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    s.load_sources(map, Some(path.display().to_string()), cx)
                });
            }
        })
        .detach();
    }
    pub(in crate::ui::shell) fn source_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let map = self.shell.page == Page::Maps;
        let l = self.language;
        let t = &self.shell.tools;
        let sources = if map {
            &t.map.sources
        } else {
            &t.raster.sources
        };
        let directory = sources.directory.clone();
        let path = if directory.is_empty() {
            l.t(
                "请选择 SimCityData 目录，以加载游戏资源。",
                "Choose your SimCityData folder to load game resources.",
            )
            .to_owned()
        } else if let Some(s) = directory.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{s}")
        } else {
            directory.trim_start_matches(r"\\?\").to_owned()
        };
        let count = sources.paths.len();
        let status = if self.shell.working {
            l.t("正在加载游戏资源…", "Loading game resources…")
                .to_string()
        } else if l.0 {
            format!("{count} resource packages loaded")
        } else {
            format!("已加载 {count} 个资源包")
        };
        let bar = row()
            .px_3()
            .py_2()
            .flex_none()
            .overflow_hidden()
            .child(
                muted(p, path.clone())
                    .id("editor-directory")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
            )
            .child(muted(p, status).flex_none())
            .child(ctl(
                "editor-select",
                l.t("选择 SimCityData", "Choose SimCityData"),
                false,
                cx,
                move |s, _, cx| s.select_sources(map, cx),
            ))
            .child(
                ctl(
                    "editor-retry",
                    l.t("重新加载", "Reload"),
                    false,
                    cx,
                    move |s, _, cx| {
                        s.load_sources(map, (!directory.is_empty()).then(|| directory.clone()), cx)
                    },
                )
                .border_0()
                .bg(rgb(p.bg)),
            );
        stack()
            .flex_1()
            .overflow_hidden()
            .when(map, |d| d.px_4().py_2())
            .child(
                stack()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(bar)
                    .when(!sources.missing.is_empty(), |d| {
                        d.child(
                            muted(
                                p,
                                format!(
                                    "{} {} · {}",
                                    l.t("未找到或无法读取", "Not found or unreadable"),
                                    sources.missing.join(", "),
                                    l.t(
                                        "其余可用资源仍可使用。",
                                        "Available resources remain usable."
                                    )
                                ),
                            )
                            .px_3()
                            .pb_2()
                            .truncate(),
                        )
                    }),
            )
            .child(if map {
                self.map_source(p, cx)
            } else {
                self.raster_source(p, cx)
            })
    }
}

impl Studio {
    pub(super) fn source_actions(&self, map: bool, _p: Palette, cx: &Context<Self>) -> AnyElement {
        let l = self.language;
        let owner = cx.weak_entity();
        let can_resume = self.editor.is_some();
        let labels = [
            l.t("打开 package", "Open package"),
            if map {
                l.t("导入高度图", "Import heightmap")
            } else {
                l.t("导入贴图", "Import texture")
            },
            if map {
                l.t("新建地形", "New terrain")
            } else {
                l.t("新建贴图", "New texture")
            },
            l.t("地图项目", "Map projects"),
            l.t("返回编辑器", "Resume editing"),
        ];
        Button::new("studio-files")
            .small()
            .icon(IconName::Ellipsis)
            .dropdown_menu(move |mut menu, _, _| {
                for (i, name) in labels.iter().copied().enumerate() {
                    if i == 3 && !map || i == 4 && !can_resume {
                        continue;
                    }
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(name).on_click(move |_, w, cx| {
                        let _ = owner.update(cx, |s, cx| match i {
                            0 => s.pick_package(cx),
                            1 => s.action(
                                Action::Open(if map { Open::Height } else { Open::Texture }),
                                w,
                                cx,
                            ),
                            2 => s.action(Action::New(map), w, cx),
                            3 => s.go(Page::Projects, w, cx),
                            _ => s.go(Page::Editor, w, cx),
                        });
                    }));
                }
                menu
            })
            .into_any_element()
    }
}
