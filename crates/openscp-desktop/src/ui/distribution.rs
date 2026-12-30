//! Local SCMOD library, package inspection and confirmed installation.
//! Only the application's distribution services are allowed to modify a project
//! or install files. Selecting a file or project never performs an install.
use super::*;
use dist::convert;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
#[path = "distribution_art.rs"]
mod art;
#[path = "distribution_form.rs"]
mod form;
#[cfg(test)]
#[path = "distribution_tests.rs"]
mod tests;
#[derive(Clone, Copy, PartialEq)]
enum PageTab {
    Library,
    Convert,
    Settings,
}
struct Candidate {
    path: String,
    preview: Result<Value, String>,
}
pub(super) struct Library {
    tab: PageTab,
    installed: Vec<Value>,
    candidates: Vec<Candidate>,
    confirmed: HashSet<String>,
    warnings: Vec<String>,
    directory: String,
    selected: Option<usize>,
    last_save_root: String,
    save_roots: BTreeMap<String, Entity<InputState>>,
    details: gpui::ListState,
    message: Option<String>,
    convert: form::Conversion,
    project: Option<form::Config>,
}
fn library(s: &mut Studio) -> &mut Library {
    &mut s.shell.support.library
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn locale(v: &Value, l: Locale) -> &str {
    let tag = l.t("zh-CN", "en-US");
    v[tag]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| v["en-US"].as_str().filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            v.as_object()?
                .values()
                .find_map(|v| v.as_str().filter(|s| !s.trim().is_empty()))
        })
        .unwrap_or_default()
}
fn installed_at(raw: &str, l: Locale) -> String {
    let Ok(stamp) = chrono::DateTime::parse_from_rfc3339(raw) else {
        return l.t("未知", "Unknown").to_string();
    };
    let local = stamp.with_timezone(&chrono::Local);
    local
        .format(if l.0 {
            "%b %-d, %Y, %-I:%M %p"
        } else {
            "%Y年%-m月%-d日 %H:%M"
        })
        .to_string()
}
fn filename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
fn destination(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}
fn save_required(doc: &Value) -> bool {
    array(&doc["manifest"]["files"])
        .iter()
        .any(|f| f["target"] == "save-family")
}
fn localized_error(raw: &str, l: Locale) -> String {
    let detail = raw.split(" · ").last().unwrap_or(raw);
    let key = detail.split_whitespace().next().unwrap_or_default();
    let reason = match key {
        "convert.invalidId" | "invalid_distribution_id" => l.t(
            "请使用有效的反向域名标识。",
            "Enter a valid reverse-domain mod ID.",
        ),
        "convert.nameRequired" => l.t(
            "请至少填写一种语言的名称。",
            "Enter a name in at least one language.",
        ),
        "convert.unsupportedFile" => l.t(
            "只支持 .package 和 .egb 文件。",
            "Only .package and .egb files are supported.",
        ),
        "convert.invalidPackage" => {
            l.t("无法读取 DBPF 资源包。", "Could not read the DBPF package.")
        }
        "convert.invalidSave" => l.t("无法解析 .egb 存档。", "Could not parse the .egb save."),
        "convert.outputDirectory" => l.t(
            "请指定可写入的本地目录。",
            "Choose a writable local directory.",
        ),
        "convert.outputExists" => l.t(
            "目标位置已有不同内容的文件。",
            "The output file contains different data.",
        ),
        "convert.invalidImage" | "convert.imageDimensions" | "convert.imageTooLarge" => l.t(
            "请选择不超过 8 MiB 和 4096 像素的图片。",
            "Use an image up to 8 MiB and 4096 pixels per side.",
        ),
        "scmod_file_required" => l.t("请选择 .scmod 文件。", "Choose a .scmod file."),
        "invalid_distribution_version" => l.t(
            "请输入语义化版本号，例如 1.0.0。",
            "Enter a semantic version such as 1.0.0.",
        ),
        "deployment_directory_absolute" => l.t("请使用绝对路径。", "Use an absolute path."),
        "project_changed" => l.t(
            "项目已在其他位置更改，请重新加载。",
            "The project changed elsewhere. Reload before saving.",
        ),
        _ => return raw.into(),
    };
    format!("{reason}  ·  {raw}")
}
fn size(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.2} MiB", bytes as f64 / 1048576.)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{bytes} B")
    }
}
fn heading_for(doc: &Value, l: Locale) -> String {
    let m = &doc["manifest"];
    let name = locale(&m["name"], l);
    if name.is_empty() {
        string(&doc["id"]).to_owned()
    } else {
        name.to_owned()
    }
}
fn inspect(a: &Services, path: String) -> Candidate {
    let preview = a
        .block_on(dist::distribution_inspect_file(path.clone()))
        .and_then(|v| serde_json::to_value(v).map_err(invalid))
        .map_err(error_text);
    Candidate { path, preview }
}
impl Library {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            tab: PageTab::Library,
            installed: vec![],
            candidates: vec![],
            confirmed: HashSet::new(),
            warnings: vec![],
            directory: String::new(),
            selected: None,
            last_save_root: String::new(),
            save_roots: BTreeMap::new(),
            details: gpui::ListState::new(0, gpui::ListAlignment::Top, px(160.)),
            message: None,
            convert: form::Conversion::new(w, cx),
            project: None,
        }
    }
    fn reset_details(&self) {
        let count = self
            .selected
            .and_then(|i| self.installed.get(i))
            .map_or(0, |v| 1 + array(&v["files"]).len());
        self.details.reset(count);
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.project.as_ref().is_some_and(|p| p.changed(cx)) || self.convert.changed(cx)
    }
    fn include(&mut self, items: Vec<Candidate>, w: &mut Window, cx: &mut Context<Studio>) {
        self.candidates.clear();
        self.save_roots.clear();
        self.confirmed.clear();
        let previous = self.last_save_root.clone();
        for item in items {
            if item.preview.as_ref().is_ok_and(save_required) {
                self.save_roots.entry(item.path.clone()).or_insert_with(|| {
                    let input = field(w, cx, previous.clone());
                    cx.subscribe(
                        &input,
                        |s, input, ev: &gpui_component::input::InputEvent, cx| {
                            if matches!(ev, gpui_component::input::InputEvent::Change) {
                                let text = val(&input, cx);
                                if !text.trim().is_empty() {
                                    library(s).last_save_root = text
                                }
                            }
                            cx.notify()
                        },
                    )
                    .detach();
                    input
                });
            }
            if let Some(i) = self
                .candidates
                .iter()
                .position(|c| c.path.eq_ignore_ascii_case(&item.path))
            {
                self.candidates[i] = item;
            } else {
                self.candidates.push(item)
            }
        }
        self.tab = PageTab::Library;
    }
    fn saves_for(&self, i: usize, cx: &App) -> String {
        self.candidates
            .get(i)
            .and_then(|c| self.save_roots.get(&c.path))
            .map(|input| val(input, cx).trim().to_owned())
            .unwrap_or_default()
    }
}
impl Studio {
    pub(in crate::ui::shell) fn inventory_data(
        a: &Services,
    ) -> Result<(Vec<Value>, Vec<String>, String), CommandError> {
        let overview = a.block_on(dist::distribution_library(&a.state))?;
        let installed = overview
            .installed
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(invalid)?;
        Ok((installed, overview.warnings, overview.directory))
    }
    pub(in crate::ui::shell) fn apply_inventory(
        &mut self,
        (files, warnings, directory): (Vec<Value>, Vec<String>, String),
    ) {
        let d = library(self);
        if let Some(i) = d.selected {
            d.selected = d.installed.get(i).and_then(|old| {
                files
                    .iter()
                    .position(|v| v["id"] == old["id"] && v["directory"] == old["directory"])
            });
        }
        d.installed = files;
        d.reset_details();
        d.warnings = warnings;
        if d.directory != directory {
            d.confirmed.clear();
        }
        d.directory = directory;
    }
    pub(in crate::ui::shell) fn inventory(&mut self, cx: &mut Context<Self>) {
        self.service(cx, Self::inventory_data, |s, inventory, _| {
            s.apply_inventory(inventory)
        })
    }
    pub(in crate::ui::shell) fn project_mods(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.support.library;
        let convert = d.tab == PageTab::Convert;
        let l = p.language;
        let mut tabs = row().flex_none().flex_wrap();
        for (id, tab, label) in [
            (
                "scmod-install-tab",
                PageTab::Library,
                l.t("安装模组", "Install mods"),
            ),
            (
                "scmod-convert-tab",
                PageTab::Convert,
                l.t("转换为 .scmod", "Convert to .scmod"),
            ),
        ] {
            tabs = tabs.child(
                ctl(
                    id,
                    label,
                    convert == (tab == PageTab::Convert),
                    cx,
                    move |s, _, cx| {
                        if !s.shell.working {
                            library(s).tab = tab;
                            cx.notify()
                        }
                    },
                )
                .debug_selector(move || id.into()),
            );
        }
        stack()
            .h(px(if convert { 630. } else { 375. }))
            .child(tabs)
            .flex_none()
            .gap_2()
            .debug_selector(|| "studio-library".into())
            .when_some(d.message.clone(), |v, m| v.child(muted(p, m)))
            .on_drop(cx.listener(|s, paths: &gpui::ExternalPaths, w, cx| {
                if !s.shell.working {
                    let legacy = library(s).tab == PageTab::Convert;
                    s.add_files(paths.paths().to_vec(), legacy, w, cx)
                }
            }))
            .child(if convert {
                d.convert.view(p, self.shell.working, cx)
            } else {
                d.browser(p, self.shell.working, cx)
            })
    }
    // Like Studio::service, but the result can mount inputs on the live window.
    fn distribution_job<T: Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&Services) -> Result<T, CommandError> + Send + 'static,
        apply: impl FnOnce(&mut Studio, T, &mut Window, &mut Context<Studio>) + 'static,
    ) {
        if self.shell.working {
            return;
        }
        let Some(app) = self.shell.services.clone() else {
            return self.start(cx);
        };
        self.shell.working = true;
        self.failed = None;
        self.saved = false;
        let work = cx.background_executor().spawn(async move { run(&app) });
        cx.spawn_in(w, async move |this, cx| {
            let outcome = work.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.shell.working = false;
                match outcome {
                    Ok(result) => apply(s, result, w, cx),
                    Err(e) => s.failed = Some(localized_error(&error_text(e), s.language)),
                }
                s.resume_refresh(cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn select_scmod(&mut self, folder: bool, legacy: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let prompt = if folder {
            l.t("选择文件夹", "Choose folder")
        } else if legacy {
            l.t("选择 .package 或 .egb", "Choose .package or .egb files")
        } else {
            l.t("选择 .scmod 文件", "Choose .scmod files")
        };
        let q = crate::ui::path_dialog::pick_with_extensions(
            cx,
            PathPromptOptions {
                files: !folder,
                directories: folder,
                multiple: !folder,
                prompt: Some(prompt.into()),
            },
            if legacy {
                &["package", "egb"]
            } else {
                &["scmod"]
            },
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(files))) = q.await {
                let _ = this.update_in(cx, |s, w, cx| s.add_files(files, legacy, w, cx));
            }
        })
        .detach()
    }
    fn add_files(
        &mut self,
        files: Vec<PathBuf>,
        legacy: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = self.language;
        self.distribution_job(
            w,
            cx,
            move |a| {
                let mut seen = HashSet::new();
                let mut paths = vec![];
                let mut failures = Vec::new();
                let too_many = || {
                    invalid(l.t(
                        "每批最多导入 32 个 .scmod 文件。",
                        "Import up to 32 .scmod files per batch.",
                    ))
                };
                if !legacy && files.iter().collect::<HashSet<_>>().len() > 32 {
                    return Err(too_many());
                }
                for file in files {
                    let path = file.display().to_string();
                    let batch = if file.is_dir() {
                        if legacy {
                            a.block_on(convert::distribution_convert_scan(path))?
                        } else {
                            match a.block_on(dist::distribution_scan_folder(path.clone())) {
                                Ok(found) => found,
                                Err(error) => {
                                    failures.push(Candidate {
                                        path,
                                        preview: Err(error_text(error)),
                                    });
                                    continue;
                                }
                            }
                        }
                    } else {
                        vec![path]
                    };
                    for name in batch {
                        let path = destination(&name);
                        if seen.insert(path.to_lowercase()) {
                            paths.push(path)
                        }
                    }
                }
                if paths.is_empty() && failures.is_empty() {
                    return Err(invalid(
                        l.t("未找到匹配的文件。", "No matching files found."),
                    ));
                }
                if !legacy && paths.len() > 32 {
                    return Err(too_many());
                }
                if paths.len() > 512 {
                    return Err(invalid(l.t(
                        "请每批选择至多 512 个文件。",
                        "Select up to 512 files at a time.",
                    )));
                }
                if legacy {
                    Ok((
                        paths
                            .into_iter()
                            .map(|p| form::source(a, p))
                            .collect::<Vec<_>>(),
                        vec![],
                    ))
                } else {
                    Ok((
                        vec![],
                        paths
                            .into_iter()
                            .map(|p| inspect(a, p))
                            .chain(failures)
                            .collect::<Vec<_>>(),
                    ))
                }
            },
            move |s, (sources, archives), w, cx| {
                let d = library(s);
                d.message = None;
                if legacy {
                    d.convert.add(sources, l, w, cx);
                    d.tab = PageTab::Convert
                } else {
                    d.include(archives, w, cx)
                }
            },
        )
    }
    fn save_directory(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let Some(archive) = library(self).candidates.get(i).map(|c| c.path.clone()) else {
            return;
        };
        let ask = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(l.t("选择存档目录", "Choose save directory").into()),
            },
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(mut files))) = ask.await
                && let Some(path) = files.pop()
            {
                let _ = this.update_in(cx, |s, w, cx| {
                    if let Some(input) = library(s).save_roots.get(&archive) {
                        input.update(cx, |it, cx| it.set_value(path.display().to_string(), w, cx));
                    }
                    cx.notify()
                });
            }
        })
        .detach()
    }
    fn install_scmod(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = library(self);
        let Some(item) = d.candidates.get(i) else {
            return;
        };
        let Ok(v) = &item.preview else { return };
        let path = item.path.clone();
        let hash = string(&v["sha256"]).to_owned();
        let directory = d.directory.clone();
        let save = save_required(v).then(|| d.saves_for(i, cx));
        if directory.is_empty()
            || save.as_deref() == Some("")
            || hash.is_empty()
            || d.confirmed.contains(&hash)
        {
            return;
        }
        let message = format!(
            "{} · {}\nID  {} · {} {}\n{}\n{}  {}\n{}  {}\nSHA-256  {hash}",
            heading_for(v, l),
            string(&v["manifest"]["version"]),
            string(&v["manifest"]["id"]),
            l.t("资源包", "Packages"),
            v["packageCount"],
            path,
            l.t("游戏目录", "Game directory"),
            directory,
            l.t("存档目录", "Save directory"),
            save.as_deref().unwrap_or("—")
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "安装到所列目录？同一模组的旧版本可能被替换。",
                "Install to the listed folders? An earlier version of this mod may be replaced.",
            ),
            Some(&message),
            &[l.t("取消", "Cancel"), l.t("确认安装", "Install")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    let d = library(s);
                    if d.directory != directory
                        || save.as_ref().is_some_and(|p| *p != d.saves_for(i, cx))
                        || !d.candidates.get(i).is_some_and(|c| {
                            c.path == path && c.preview.as_ref().is_ok_and(|v| v["sha256"] == hash)
                        })
                    {
                        return;
                    }
                    let completed = hash.clone();
                    s.service(
                        cx,
                        move |a| {
                            a.block_on(dist::distribution_install_file(
                                &a.state, path, hash, directory, save,
                            ))
                        },
                        move |s, result, cx| {
                            library(s).confirmed.insert(completed);
                            library(s).message = Some(format!(
                                "{}  {}",
                                s.language.t("已安装到", "Installed in"),
                                string(&result["directory"])
                            ));
                            s.inventory(cx)
                        },
                    );
                });
            }
        })
        .detach()
    }
    pub(in crate::ui::shell) fn distribution_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.support.library;
        let l = p.language;
        let mut top = row().flex_none().flex_wrap();
        for (i, tab, name) in [
            (0usize, PageTab::Library, l.t("本地模组", "Local mods")),
            (1, PageTab::Convert, l.t("打包 .scmod", "Create .scmod")),
            (
                2,
                PageTab::Settings,
                l.t("项目分发", "Project distribution"),
            ),
        ] {
            top = top.child(ctl(
                ("dist-tab", i),
                name,
                d.tab == tab,
                cx,
                move |s, w, cx| {
                    if s.shell.working {
                        return;
                    }
                    library(s).tab = tab;
                    if tab == PageTab::Settings {
                        s.load_distribution_config(false, w, cx)
                    }
                    cx.notify()
                },
            ))
        }
        let mut pane = stack().flex_1().gap_2().child(top);
        if let Some(message) = &d.message {
            pane = pane.child(muted(p, message.clone()).truncate())
        }
        pane.on_drop(cx.listener(|s, files: &gpui::ExternalPaths, w, cx| {
            if !s.shell.working {
                let legacy = library(s).tab == PageTab::Convert;
                s.add_files(files.paths().to_vec(), legacy, w, cx)
            }
        }))
        .child(match d.tab {
            PageTab::Library => d.browser(p, self.shell.working, cx),
            PageTab::Convert => d.convert.view(p, self.shell.working, cx),
            PageTab::Settings => self.project_distribution_view(p, cx),
        })
    }
}
fn detail(p: Palette, title: &'static str, text: impl Into<String>) -> Div {
    row()
        .flex_none()
        .items_start()
        .child(muted(p, title).w(px(105.)).flex_none())
        .child(div().flex_1().min_w_0().child(text.into()))
}
impl Library {
    fn browser(&self, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let icon = |name: &str| {
            gpui_component::Icon::default()
                .path(format!("lucide/{name}.svg"))
                .size(px(17.))
                .text_color(rgb(p.muted))
        };
        let zone = row()
            .debug_selector(|| "scmod-dropzone".into())
            .flex_none()
            .flex_wrap()
            .gap_3()
            .rounded_md()
            .p_3()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.hover))
            .child(icon("Download"))
            .child(
                stack()
                    .flex_1()
                    .min_w(px(155.))
                    .gap_1()
                    .child(heading(
                        l.t("将 .scmod 文件拖到这里", "Drop .scmod files here"),
                    ))
                    .child(muted(
                        p,
                        if busy {
                            l.t("正在检查压缩包…", "Checking archives…")
                        } else {
                            l.t(
                                "也可选择多个文件或扫描目录。",
                                "Choose multiple files or scan a folder.",
                            )
                        },
                    )),
            )
            .child(ctl(
                "dist-folder",
                l.t("扫描目录", "Scan folder"),
                false,
                cx,
                |s, w, cx| s.select_scmod(true, false, w, cx),
            ))
            .child(ctl(
                "dist-open",
                l.t("导入 .scmod", "Open .scmod"),
                true,
                cx,
                |s, w, cx| s.select_scmod(false, false, w, cx),
            ));
        let mut body = scroll("scmod-browser").gap_2().child(zone).child(
            row()
                .flex_none()
                .flex_wrap()
                .child(icon("FolderOpen"))
                .child(muted(p, l.t("默认安装目录", "Default installation folder")))
                .when(!self.directory.is_empty(), |v| {
                    v.child(div().flex_1().min_w_0().child(self.directory.clone()))
                })
                .when(self.directory.is_empty(), |v| {
                    v.child(ctl(
                        "dist-game-directory",
                        l.t("设置游戏目录", "Set game directory"),
                        false,
                        cx,
                        |s, w, cx| s.go(Page::Settings, w, cx),
                    ))
                })
                .child(div().flex_1())
                .child(ctl(
                    "dist-refresh",
                    l.t("刷新", "Refresh"),
                    false,
                    cx,
                    |s, _, cx| {
                        if !s.shell.working {
                            s.inventory(cx)
                        }
                    },
                )),
        );
        for e in &self.warnings {
            body = body.child(muted(p, e.clone()).text_color(rgb(p.danger)))
        }
        if !self.candidates.is_empty() {
            body = body.child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(heading(l.t("待安装", "Archives")))
                    .child(ctl(
                        "dist-dismiss",
                        l.t("清空列表", "Clear list"),
                        false,
                        cx,
                        |s, _, cx| {
                            if s.shell.working {
                                return;
                            }
                            let d = library(s);
                            d.save_roots.clear();
                            d.candidates.clear();
                            d.confirmed.clear();
                            cx.notify()
                        },
                    )),
            );
        }
        for (i, candidate) in self.candidates.iter().enumerate() {
            let name = filename(&candidate.path).to_owned();
            let mut text = stack().flex_1().min_w(px(190.)).gap_1();
            let mut line = row()
                .flex_none()
                .flex_wrap()
                .gap_3()
                .p_3()
                .border_1()
                .rounded_md()
                .border_color(rgb(p.line))
                .debug_selector(move || format!("scmod-candidate-{i}"));
            let mut ready = false;
            let mut installed = false;
            match &candidate.preview {
                Ok(v) => {
                    let manifest = &v["manifest"];
                    let saves = save_required(v);
                    let count = if saves {
                        let n = array(&manifest["files"])
                            .iter()
                            .filter(|f| f["target"] == "save-family")
                            .count();
                        format!("{} {n}", l.t("存档", "Saves"))
                    } else {
                        format!("{} {}", l.t("资源包", "Packages"), v["packageCount"])
                    };
                    let title = heading_for(v, l);
                    text = text
                        .child(heading(if title.is_empty() {
                            name.clone()
                        } else {
                            title
                        }))
                        .child(muted(
                            p,
                            format!(
                                "v{} · {count} · {}",
                                string(&manifest["version"]),
                                size(v["size"].as_u64().unwrap_or(0))
                            ),
                        ))
                        .child(muted(p, string(&manifest["id"]).to_string()))
                        .child(muted(p, name));
                    line = line.child(icon("Package")).child(text);
                    if saves && let Some(input) = self.save_roots.get(&candidate.path) {
                        line = line.child(
                            stack()
                                .flex_1()
                                .min_w(px(256.))
                                .gap_1()
                                .child(muted(p, l.t("存档目录", "Save directory")))
                                .child(
                                    row()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .debug_selector(move || {
                                                    format!("scmod-save-root-{i}")
                                                })
                                                .child(Input::new(input).disabled(busy)),
                                        )
                                        .child(ctl(
                                            ("dist-save-directory", i),
                                            l.t("浏览…", "Browse…"),
                                            false,
                                            cx,
                                            move |s, w, cx| {
                                                if !s.shell.working {
                                                    s.save_directory(i, w, cx)
                                                }
                                            },
                                        )),
                                )
                                .child(muted(
                                    p,
                                    l.t(
                                        "请选择要导入存档的目录。",
                                        "Choose where to import the saves.",
                                    ),
                                )),
                        );
                    }
                    let hash = string(&v["sha256"]);
                    installed = self.confirmed.contains(hash);
                    ready = !busy
                        && !installed
                        && !hash.is_empty()
                        && !self.directory.is_empty()
                        && (!saves || !self.saves_for(i, cx).is_empty());
                }
                Err(error) => {
                    line = line.child(icon("CircleAlert")).child(
                        text.child(heading(name))
                            .child(muted(p, localized_error(error, l)).text_color(rgb(p.danger))),
                    )
                }
            }
            let label = if installed {
                l.t("已安装", "Installed")
            } else {
                l.t("安装…", "Install…")
            };
            body = body.child(
                line.child(
                    ctl(("dist-install", i), label, ready, cx, move |s, w, cx| {
                        if ready {
                            s.install_scmod(i, w, cx)
                        }
                    })
                    .debug_selector(move || format!("scmod-install-{i}"))
                    .when(!ready, |v| v.opacity(0.45).cursor_default()),
                ),
            );
        }
        body = body.child(
            row()
                .flex_none()
                .child(heading(format!(
                    "{}  {}",
                    l.t("已安装", "Installed"),
                    self.installed.len()
                )))
                .child(muted(
                    p,
                    l.t(
                        "选择模组查看安装文件和版本。",
                        "Select a mod to see its files and version.",
                    ),
                )),
        );
        let mut list = scroll("scmod-library");
        for (i, m) in self.installed.iter().enumerate() {
            list = list.child(
                item(
                    ("installed", i),
                    self.selected == Some(i),
                    cx,
                    move |s, _, cx| {
                        let d = library(s);
                        d.selected = (d.selected != Some(i)).then_some(i);
                        d.reset_details();
                        cx.notify()
                    },
                )
                .debug_selector(move || format!("scmod-installed-{i}"))
                .h(px(84.))
                .gap_2()
                .child(icon("Package"))
                .child(
                    stack()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(heading(heading_for(m, l)).truncate())
                        .child(muted(
                            p,
                            format!(
                                "{} · {} {}",
                                m["manifest"]["version"]
                                    .as_str()
                                    .map(|v| format!("v{v}"))
                                    .unwrap_or_else(|| l.t("版本未知", "Unknown version").into()),
                                l.t("资源包", "Packages"),
                                array(&m["files"]).len()
                            ),
                        ))
                        .child(muted(p, string(&m["id"]).to_owned()).truncate()),
                )
                .map(|d| {
                    if array(&m["files"]).iter().any(|v| v["present"] == false) {
                        d.child(muted(p, l.t("文件缺失", "Missing")).text_color(rgb(p.danger)))
                    } else {
                        d.child(icon("ChevronRight"))
                    }
                }),
            )
        }
        if self.installed.is_empty() {
            return stack().flex_1().min_h_0().child(
                body.child(
                    panel(p)
                        .items_center()
                        .child(icon("Package"))
                        .child(heading(l.t("尚无已安装模组。", "No installed mods."))),
                ),
            );
        }
        let sidebar = panel(p).p_2().w(px(292.)).flex_none().child(list);
        let mut details = panel(p).flex_1().min_w_0();
        if let Some(v) = self.selected.and_then(|i| self.installed.get(i)) {
            let manifest = &v["manifest"];
            let mut actions = row()
                .flex_wrap()
                .flex_none()
                .child(heading(heading_for(v, l)))
                .child(muted(
                    p,
                    manifest["version"]
                        .as_str()
                        .map(|v| format!("v{v}"))
                        .unwrap_or_else(|| l.t("版本未知", "Unknown version").into()),
                ));
            if let Some(source) = v["sourceArchive"].as_str().filter(|s| !s.is_empty()) {
                let path = PathBuf::from(source);
                actions = actions.child(ctl(
                    "dist-verify",
                    l.t("复核来源", "Check source"),
                    false,
                    cx,
                    move |s, w, cx| s.add_files(vec![path.clone()], false, w, cx),
                ))
            }
            let stamp = "archiveSha256";
            let hash = string(&v[stamp]).to_owned();
            actions = actions.child(ctl("dist-copy", "SHA-256", false, cx, move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()))
            }));
            // InstalledScmodDetails.vue scrolls one document. Keep metadata as
            // row zero, then measure only visible file cards. Names and digests
            // may wrap to different heights at narrow widths.
            let owner = cx.weak_entity();
            let document = gpui::list(self.details.clone(), move |index, _, cx| {
                let Some(owner) = owner.upgrade() else {
                    return div().into_any_element();
                };
                let d = &owner.read(cx).shell.support.library;
                let Some(entry) = d.selected.and_then(|i| d.installed.get(i)) else {
                    return div().into_any_element();
                };
                if index == 0 {
                    Self::installed_metadata(entry, p).into_any_element()
                } else if let Some(file) = array(&entry["files"]).get(index - 1) {
                    Self::installed_file(file, index - 1, p).into_any_element()
                } else {
                    div().into_any_element()
                }
            })
            .flex_1()
            .w_full();
            details = details.child(actions).child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .debug_selector(|| "scmod-document".into())
                    .child(document),
            )
        } else {
            details = details
                .items_center()
                .justify_center()
                .child(icon("Package"))
                .child(muted(
                    p,
                    l.t(
                        "选择已安装的模组以查看详情。",
                        "Choose an installed mod to see details.",
                    ),
                ));
        }
        let installed = div()
            .flex()
            .gap_2()
            .flex_none()
            .h(px(385.))
            .child(sidebar)
            .child(details);
        stack().flex_1().min_h_0().child(body.child(installed))
    }

    fn installed_metadata(v: &Value, p: Palette) -> Div {
        let l = p.language;
        let manifest = &v["manifest"];
        let stamp = "archiveSha256";
        let mut meta = stack().w_full().gap_2().pb_2();
        if !manifest.is_object() {
            let hint = l.t(
                "旧版安装记录缺少模组清单，仅显示已保存的信息。",
                "This legacy installation has no manifest. Only recorded details are available.",
            );
            meta = meta.child(muted(p, hint).debug_selector(|| "scmod-legacy-metadata".into()));
        }
        for (name, s) in [
            (
                "ID",
                manifest["id"]
                    .as_str()
                    .unwrap_or(string(&v["id"]))
                    .to_owned(),
            ),
            (
                l.t("作者", "Authors"),
                array(&manifest["authors"])
                    .iter()
                    .map(|a| string(&a["name"]))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                l.t("说明", "Description"),
                locale(&manifest["description"], l).to_owned(),
            ),
            (
                l.t("内容", "Content"),
                array(&manifest["content_kinds"])
                    .iter()
                    .map(string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                l.t("游戏", "Game"),
                string(&manifest["runtime"]["game"]["id"]).to_owned(),
            ),
            (
                l.t("发行版本", "Builds"),
                array(&manifest["runtime"]["game"]["build_ids"])
                    .iter()
                    .map(string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                l.t("所需产品", "Products"),
                array(&manifest["runtime"]["game"]["required_products"])
                    .iter()
                    .map(string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                l.t("依赖", "Dependencies"),
                array(&manifest["runtime"]["requires"])
                    .iter()
                    .map(|a| format!("{} {}", string(&a["id"]), string(&a["version"])))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                l.t("来源", "Source"),
                destination(string(&v["sourceArchive"])),
            ),
            (
                l.t("安装位置", "Install location"),
                string(&v["directory"]).to_owned(),
            ),
            (
                l.t("安装时间", "Installed"),
                installed_at(string(&v["installedAt"]), l),
            ),
            ("SHA-256", string(&v[stamp]).to_owned()),
        ] {
            if !s.is_empty() {
                meta = meta.child(detail(p, name, s))
            } else if name == l.t("作者", "Authors") || name == "SHA-256" {
                meta = meta.child(detail(p, name, l.t("未知", "Unknown")))
            }
        }

        let count = array(&v["files"]).len();
        meta.child(heading(format!(
            "{}  {count}",
            l.t("已安装文件", "Installed files")
        )))
    }
    fn installed_file(file: &Value, i: usize, p: Palette) -> Div {
        let l = p.language;
        let missing = file["present"] == false;
        stack()
            .w_full()
            .pb_2()
            .debug_selector(move || format!("scmod-file-{i}"))
            .child(
                panel(p)
                    .p_3()
                    .gap_1()
                    .child(
                        row()
                            .items_start()
                            .child(
                                gpui_component::Icon::default()
                                    .path("lucide/Package.svg")
                                    .size(px(14.))
                                    .text_color(rgb(p.muted)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(string(&file["name"]).to_owned()),
                            )
                            .child(
                                muted(
                                    p,
                                    if missing {
                                        l.t("文件缺失", "Missing")
                                    } else {
                                        l.t("文件存在", "Present")
                                    },
                                )
                                .flex_none()
                                .when(missing, |v| v.text_color(rgb(p.danger))),
                            ),
                    )
                    .child(muted(
                        p,
                        format!(
                            "{} · {}",
                            size(file["size"].as_u64().unwrap_or(0)),
                            l.t("安装时 SHA-256", "SHA-256 at installation")
                        ),
                    ))
                    .child(muted(p, string(&file["sha256"]).to_owned())),
            )
    }
}
