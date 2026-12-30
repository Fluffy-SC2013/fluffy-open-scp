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
#[derive(Clone, Copy, PartialEq)]
enum Selected {
    Installed(usize),
    Candidate(usize),
}
struct Candidate {
    path: String,
    preview: Result<Value, String>,
}
pub(super) struct Library {
    tab: PageTab,
    installed: Vec<Value>,
    candidates: Vec<Candidate>,
    warnings: Vec<String>,
    directory: String,
    selected: Option<Selected>,
    save_root: String,
    save_roots: BTreeMap<String, String>,
    file_page: usize,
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
        .or_else(|| {
            v.as_object()?
                .values()
                .find_map(|v| v.as_str().filter(|s| !s.trim().is_empty()))
        })
        .unwrap_or_default()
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
            warnings: vec![],
            directory: String::new(),
            selected: None,
            save_root: String::new(),
            save_roots: BTreeMap::new(),
            file_page: 0,
            message: None,
            convert: form::Conversion::new(w, cx),
            project: None,
        }
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.project.as_ref().is_some_and(|p| p.changed(cx)) || self.convert.changed(cx)
    }
    fn include(&mut self, items: Vec<Candidate>) {
        let mut first = None;
        for item in items {
            let i = if let Some(i) = self
                .candidates
                .iter()
                .position(|c| c.path.eq_ignore_ascii_case(&item.path))
            {
                self.candidates[i] = item;
                i
            } else {
                self.candidates.push(item);
                self.candidates.len() - 1
            };
            first.get_or_insert(i);
        }
        self.tab = PageTab::Library;
        if let Some(i) = first {
            self.selected = Some(Selected::Candidate(i));
            self.file_page = 0;
        }
    }
    fn saves_for(&self) -> &str {
        self.candidate()
            .and_then(|c| self.save_roots.get(&c.path))
            .map(String::as_str)
            .unwrap_or(&self.save_root)
    }
    fn candidate(&self) -> Option<&Candidate> {
        let Selected::Candidate(i) = self.selected? else {
            return None;
        };
        self.candidates.get(i)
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
        if let Some(Selected::Installed(i)) = d.selected {
            d.selected = d
                .installed
                .get(i)
                .and_then(|old| {
                    files
                        .iter()
                        .position(|v| v["id"] == old["id"] && v["directory"] == old["directory"])
                })
                .map(Selected::Installed);
        }
        d.installed = files;
        d.warnings = warnings;
        d.directory = directory;
        if d.selected.is_none() && !d.installed.is_empty() {
            d.selected = Some(Selected::Installed(0));
        }
    }
    pub(in crate::ui::shell) fn inventory(&mut self, cx: &mut Context<Self>) {
        self.service(cx, Self::inventory_data, |s, inventory, _| {
            s.apply_inventory(inventory)
        })
    }
    pub(in crate::ui::shell) fn project_mods(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.support.library;
        stack()
            .h(px(340.))
            .flex_none()
            .gap_2()
            .debug_selector(|| "studio-library".into())
            .when_some(d.message.clone(), |v, m| v.child(muted(p, m)))
            .on_drop(cx.listener(|s, paths: &gpui::ExternalPaths, w, cx| {
                if !s.shell.working {
                    s.add_files(paths.paths().to_vec(), false, w, cx)
                }
            }))
            .child(d.browser(p, cx))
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
        let q = crate::ui::path_dialog::pick(cx, PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: !folder,
            prompt: Some(prompt.into()),
        });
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
                for file in files {
                    let path = file.display().to_string();
                    let batch = if file.is_dir() {
                        if legacy {
                            a.block_on(convert::distribution_convert_scan(path))?
                        } else {
                            a.block_on(dist::distribution_scan_folder(path))?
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
                if paths.is_empty() {
                    return Err(invalid(
                        l.t("未找到匹配的文件。", "No matching files found."),
                    ));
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
                        paths.into_iter().map(|p| inspect(a, p)).collect::<Vec<_>>(),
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
                    d.include(archives)
                }
            },
        )
    }
    fn save_directory(&mut self, cx: &mut Context<Self>) {
        let l = self.language;
        let Some(archive) = library(self).candidate().map(|c| c.path.clone()) else {
            return;
        };
        let ask = crate::ui::path_dialog::pick(cx, PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(l.t("选择存档目录", "Choose save directory").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut files))) = ask.await
                && let Some(path) = files.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    let d = library(s);
                    d.save_root = path.display().to_string();
                    d.save_roots.insert(archive, d.save_root.clone());
                    cx.notify()
                });
            }
        })
        .detach()
    }
    fn install_scmod(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = library(self);
        let Some(item) = d.candidate() else { return };
        let Ok(v) = &item.preview else { return };
        let path = item.path.clone();
        let hash = string(&v["sha256"]).to_owned();
        let directory = d.directory.clone();
        let save = save_required(v).then(|| d.saves_for().to_owned());
        if directory.is_empty() || save.as_deref() == Some("") || hash.is_empty() {
            return;
        }
        let message = format!(
            "{} · {}\n{}\n{}  {}\n{}  {}\nSHA-256  {hash}",
            heading_for(v, l),
            string(&v["manifest"]["version"]),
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
                        || save.as_ref().is_some_and(|p| p != d.saves_for())
                        || !d.candidate().is_some_and(|c| {
                            c.path == path && c.preview.as_ref().is_ok_and(|v| v["sha256"] == hash)
                        })
                    {
                        return;
                    }
                    s.service(
                        cx,
                        move |a| {
                            a.block_on(dist::distribution_install_file(
                                &a.state, path, hash, directory, save,
                            ))
                        },
                        |s, result, cx| {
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
            PageTab::Library => d.browser(p, cx),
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
    fn browser(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut list = scroll("scmod-library");
        for e in &self.warnings {
            list = list.child(muted(p, e.clone()).text_color(rgb(p.danger)))
        }
        for (i, m) in self.installed.iter().enumerate() {
            let selection = Selected::Installed(i);
            list = list.child(
                item(
                    ("installed", i),
                    self.selected == Some(selection),
                    cx,
                    move |s, _, cx| {
                        let d = library(s);
                        d.selected = Some(selection);
                        d.file_page = 0;
                        cx.notify()
                    },
                )
                .child(div().truncate().flex_1().child(heading_for(m, l)))
                .child(muted(p, string(&m["manifest"]["version"]).to_owned())),
            )
        }
        if self.installed.is_empty() {
            list = list.child(muted(p, l.t("尚无已安装模组。", "No installed mods.")))
        }
        if !self.candidates.is_empty() {
            list = list.child(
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
                            let d = library(s);
                            d.save_roots.clear();
                            d.candidates.clear();
                            d.selected =
                                (!d.installed.is_empty()).then_some(Selected::Installed(0));
                            d.file_page = 0;
                            cx.notify()
                        },
                    )),
            )
        }
        for (i, file) in self.candidates.iter().enumerate() {
            let selection = Selected::Candidate(i);
            let label = file
                .preview
                .as_ref()
                .map(|v| heading_for(v, l))
                .unwrap_or_else(|_| filename(&file.path).into());
            list = list.child(
                item(
                    ("archive", i),
                    self.selected == Some(selection),
                    cx,
                    move |s, _, cx| {
                        let d = library(s);
                        d.selected = Some(selection);
                        d.file_page = 0;
                        cx.notify()
                    },
                )
                .child(div().flex_1().truncate().child(label))
                .child(muted(
                    p,
                    if file.preview.is_ok() {
                        l.t("已校验", "Verified")
                    } else {
                        l.t("失败", "Failed")
                    },
                )),
            )
        }
        let sidebar = panel(p)
            .p_2()
            .w(px(292.))
            .flex_none()
            .child(
                row()
                    .flex_wrap()
                    .child(ctl(
                        "dist-open",
                        l.t("导入 .scmod", "Open .scmod"),
                        true,
                        cx,
                        |s, w, cx| s.select_scmod(false, false, w, cx),
                    ))
                    .child(ctl(
                        "dist-folder",
                        l.t("扫描目录", "Scan folder"),
                        false,
                        cx,
                        |s, w, cx| s.select_scmod(true, false, w, cx),
                    )),
            )
            .child(heading(format!(
                "{}  {}",
                l.t("已安装", "Installed"),
                self.installed.len()
            )))
            .child(list);
        let mut details = panel(p).flex_1();
        let selected = match self.selected {
            Some(Selected::Installed(i)) => self.installed.get(i).map(|v| (v, false)),
            Some(Selected::Candidate(i)) => self
                .candidates
                .get(i)
                .and_then(|f| f.preview.as_ref().ok().map(|v| (v, true))),
            _ => None,
        };
        if let Some((v, candidate)) = selected {
            let manifest = &v["manifest"];
            let mut actions = row()
                .flex_wrap()
                .flex_none()
                .child(heading(heading_for(v, l)))
                .child(muted(p, string(&manifest["version"]).to_owned()));
            if candidate {
                if self.directory.is_empty() {
                    actions = actions.child(ctl(
                        "dist-game-directory",
                        l.t("设置游戏目录", "Set game directory"),
                        false,
                        cx,
                        |s, w, cx| s.go(Page::Settings, w, cx),
                    ))
                }
                if save_required(v) {
                    actions = actions.child(ctl(
                        "dist-save-directory",
                        l.t("选择存档目录", "Select save directory"),
                        false,
                        cx,
                        |s, _, cx| s.save_directory(cx),
                    ))
                }
                if !self.directory.is_empty() && (!save_required(v) || !self.saves_for().is_empty())
                {
                    actions = actions.child(ctl(
                        "dist-install",
                        l.t("安装…", "Install…"),
                        true,
                        cx,
                        |s, w, cx| s.install_scmod(w, cx),
                    ))
                }
            } else if let Some(source) = v["sourceArchive"].as_str().filter(|s| !s.is_empty()) {
                let path = PathBuf::from(source);
                actions = actions.child(ctl(
                    "dist-verify",
                    l.t("复核来源", "Check source"),
                    false,
                    cx,
                    move |s, w, cx| s.add_files(vec![path.clone()], false, w, cx),
                ))
            }
            let stamp = if candidate { "sha256" } else { "archiveSha256" };
            let hash = string(&v[stamp]).to_owned();
            actions = actions.child(ctl("dist-copy", "SHA-256", false, cx, move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()))
            }));
            let mut meta = scroll("scmod-metadata").gap_2();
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
                    destination(if candidate {
                        string(&v["path"])
                    } else {
                        string(&v["sourceArchive"])
                    }),
                ),
                (
                    l.t("安装位置", "Install location"),
                    if candidate {
                        self.directory.clone()
                    } else {
                        string(&v["directory"]).to_owned()
                    },
                ),
                (
                    l.t("存档目录", "Save directory"),
                    if candidate && save_required(v) {
                        self.saves_for().to_owned()
                    } else {
                        String::new()
                    },
                ),
                (
                    l.t("安装时间", "Installed"),
                    string(&v["installedAt"]).to_owned(),
                ),
                ("SHA-256", string(&v[stamp]).to_owned()),
            ] {
                if !s.is_empty() {
                    meta = meta.child(detail(p, name, s))
                }
            }
            if candidate {
                meta = meta
                    .child(detail(
                        p,
                        l.t("文件大小", "Archive size"),
                        size(v["size"].as_u64().unwrap_or(0)),
                    ))
                    .child(detail(
                        p,
                        l.t("资源包", "Packages"),
                        v["packageCount"].to_string(),
                    ))
            }
            let files = if candidate {
                array(&manifest["files"])
            } else {
                array(&v["files"])
            };
            let page = self.file_page.min(files.len().saturating_sub(1) / 40);
            let mut bar = row().flex_none().child(heading(format!(
                "{}  {}",
                l.t("文件", "Files"),
                files.len()
            )));
            if page > 0 {
                bar = bar.child(ctl("dist-prev", "‹", false, cx, move |s, _, cx| {
                    library(s).file_page = page - 1;
                    cx.notify()
                }))
            }
            if (page + 1) * 40 < files.len() {
                bar = bar.child(ctl("dist-next", "›", false, cx, move |s, _, cx| {
                    library(s).file_page = page + 1;
                    cx.notify()
                }))
            }
            meta = meta.child(bar);
            for file in files.iter().skip(page * 40).take(40) {
                let name = if candidate { "path" } else { "name" };
                let missing = file["present"] == false;
                meta = meta.child(
                    stack()
                        .flex_none()
                        .py_1()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .child(
                            row()
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .child(string(&file[name]).to_owned()),
                                )
                                .child(muted(p, string(&file["target"]).to_owned()))
                                .child(
                                    muted(
                                        p,
                                        if missing {
                                            l.t("文件缺失", "Missing").to_owned()
                                        } else {
                                            size(file["size"].as_u64().unwrap_or(0))
                                        },
                                    )
                                    .when(missing, |d| d.text_color(rgb(p.danger))),
                                ),
                        )
                        .child(muted(p, string(&file["sha256"]).to_owned()).truncate()),
                )
            }
            details = details.child(actions).child(meta)
        } else if let Some(item) = self.candidate()
            && let Err(error) = &item.preview
        {
            details = details
                .child(heading(filename(&item.path).to_owned()))
                .child(
                    div()
                        .text_color(rgb(p.danger))
                        .child(localized_error(error, l)),
                )
        } else {
            details = details
                .child(heading(l.t("模组详情", "Mod details")))
                .child(muted(
                p,
                l.t(
                    "选择已安装的模组，或导入压缩包以校验文件和版本。",
                    "Choose an installed mod or open an archive to verify its files and version.",
                ),
            ))
        }
        div()
            .flex()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(sidebar)
            .child(details)
    }
}
