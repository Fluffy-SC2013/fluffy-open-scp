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
}
type InstallTask = std::sync::Arc<
    dyn Fn(&Services, dist::InstallReview) -> Result<Value, CommandError> + Send + Sync,
>;
struct Candidate {
    path: String,
    preview: Result<Value, String>,
}
enum Receipt {
    Installed(String),
    Created(String),
}
pub(super) struct Library {
    tab: PageTab,
    narrow: bool,
    loaded: bool,
    dragging: bool,
    installed: Vec<Value>,
    candidates: Vec<Candidate>,
    confirmed: HashSet<String>,
    warnings: Vec<String>,
    directory: String,
    selected: Option<usize>,
    last_save_root: String,
    save_roots: BTreeMap<String, Entity<InputState>>,
    details: gpui::ListState,
    message: Option<Receipt>,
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
    let Some(stamp) = chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|v| v.to_utc())
        .or_else(|| {
            raw.trim()
                .parse::<i64>()
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
        })
    else {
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
fn installed_version(doc: &Value, l: Locale) -> String {
    [&doc["manifest"]["version"], &doc["version"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(|v| !v.trim().is_empty())
        .map(|v| format!("v{v}"))
        .unwrap_or_else(|| l.t("版本未知", "Unknown version").to_owned())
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
        "dependency_unsatisfiable" => l.t(
            "缺少兼容依赖或版本冲突。请先导入需要的 SCMOD。",
            "A dependency is missing or incompatible. Import the required SCMOD files first.",
        ),
        "game_incompatible:" => l.t(
            "游戏版本或已安装的资料片不满足模组要求。",
            "Your game build or installed expansions do not meet this mod’s requirements.",
        ),
        "instance_busy" | "instance_busy:" => l.t(
            "正在安装其他内容，请稍后重试。",
            "Another installation is in progress. Try again shortly.",
        ),
        "archive_changed" | "scmod_hash_mismatch" => l.t(
            "所选文件已变更，请重新导入。",
            "The selected file changed. Import it again.",
        ),
        "graphics_file_changed" | "graphics_backup_changed" => l.t(
            "图形插件或备份已变化，已停止安装。",
            "The graphics plug-in or backup changed. Installation stopped.",
        ),
        "installed_integrity:" => l.t(
            "已安装文件与记录不一致，请核对安装目录。",
            "Installed files no longer match their receipts. Check the installation folder.",
        ),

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
        .block_on(dist::import_candidate(&a.state, path.clone()))
        .and_then(|v| serde_json::to_value(v).map_err(invalid))
        .map_err(error_text);
    Candidate { path, preview }
}
impl Library {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            tab: PageTab::Library,
            narrow: false,
            loaded: false,
            dragging: false,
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
        d.loaded = true;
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
        self.scmod_card(true, p, cx)
    }
    // ScmodLibraryCard.vue and forms.css. Both routes mount this same card.
    fn scmod_card(&self, embedded: bool, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.support.library;
        let l = p.language;
        let busy = self.shell.working;
        let convert = d.tab == PageTab::Convert;
        let mut head=row().flex_none().flex_wrap().justify_between().p(px(16.)).gap(px(16.))
            .border_b_1().border_color(rgb(p.line))
            .child(row().flex_1().min_w(px(196.)).gap(px(12.))
                .child(row().size(px(28.)).flex_none().justify_center().rounded(crate::ui::control_radius())
                    .bg(Hsla::from(rgb(p.primary)).opacity(0.12)).border_1().border_color(Hsla::from(rgb(p.primary)).opacity(0.25))
                    .child(glyph("Package",18.,p.primary)))
                .child(stack().flex_1().gap(px(4.)).child(heading("SCMOD").line_height(px(18.)))
                    .child(muted(p,l.t("安装 .scmod，或把社区现存的 .package / .egb 打包为 SCMOD。","Install .scmod archives, or package existing community .package / .egb files as SCMOD.")).line_height(px(18.)))));
        if !convert {
            head = head.child(
                ctl(
                    "dist-refresh",
                    l.t("刷新", "Refresh"),
                    false,
                    cx,
                    |s, _, cx| {
                        if !s.shell.working {
                            s.inventory(cx)
                        }
                    },
                )
                .debug_selector(|| "scmod-refresh".into())
                .flex_row_reverse()
                .gap(px(6.))
                .px(px(9.))
                .text_size(px(11.))
                .bg(rgb(if p.dark { 0x182640 } else { p.surface }))
                .child(glyph("RefreshCw", 13., p.ink))
                .when(busy, |d| d.cursor_default().opacity(0.45)),
            );
        }
        let mut tabs = row()
            .flex_none()
            .gap(px(2.))
            .px(px(12.))
            .border_b_1()
            .border_color(rgb(p.line))
            .flex_wrap();
        for (id, tab, label) in [
            (
                "scmod-install-tab",
                PageTab::Library,
                l.t("安装 SCMOD", "Install SCMOD"),
            ),
            (
                "scmod-convert-tab",
                PageTab::Convert,
                l.t("转换旧版模组", "Convert legacy mods"),
            ),
        ] {
            let selected = d.tab == tab;
            tabs = tabs.child(
                row()
                    .id(id)
                    .debug_selector(move || id.into())
                    .flex_none()
                    .h(px(29.))
                    .px(px(12.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .text_size(px(13.))
                    .text_color(rgb(p.muted))
                    .hover(move |v| v.text_color(rgb(p.ink)))
                    .when(selected, |v| {
                        v.text_color(rgb(p.ink))
                            .font_weight(FontWeight::SEMIBOLD)
                            .border_b_2()
                            .border_color(rgb(p.primary))
                    })
                    .child(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.shell.working {
                            library(s).tab = tab;
                            cx.notify()
                        }
                    })),
            );
        }
        let owner = cx.weak_entity();
        let narrow = d.narrow;
        let measure = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let next = w.viewport_size().width <= px(760.) || bounds.size.width < px(560.);
                if next != narrow {
                    let _ = owner.update(cx, |s, cx| {
                        library(s).narrow = next;
                        cx.notify();
                    });
                }
            },
        )
        .absolute()
        .inset_0();
        let mut card = stack()
            .relative()
            .w_full()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .when(embedded || !convert, |v| v.flex_none())
            .when(!embedded && convert, |v| v.flex_1())
            .debug_selector(|| "studio-library".into())
            .child(measure)
            .child(head)
            .child(tabs);
        if let Some(message) = &d.message {
            let (label, path) = match message {
                Receipt::Installed(path) => (l.t("已安装到", "Installed in"), path),
                Receipt::Created(path) => (l.t("已生成并校验", "Created and verified"), path),
            };
            card = card.child(
                row().flex_none().px(px(16.)).pt(px(12.))
                    .child(muted(p, label).flex_none())
                    .child(path_text(p, "scmod-result-path", path).text_color(rgb(p.muted))),
            );
        }
        if convert {
            card.child(
                stack()
                    .p(px(16.))
                    .gap(px(16.))
                    .when(embedded, |v| v.h(px(690.)))
                    .when(!embedded, |v| v.flex_1())
                    .child(d.dropzone(true, p, busy, cx))
                    .child(d.convert.view(p, busy, cx)),
            )
        } else {
            card.child(d.browser(p, busy, cx))
        }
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
        self.shell.read_only_job = false;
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
    fn reviewed_install(
        &mut self,
        operation: InstallTask,
        review: dist::InstallReview,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let execute = operation.clone();
        let approvals = review.clone();
        self.distribution_job(w, cx, move |app| Ok(execute(app, approvals)), move |s, outcome, w, cx| {
            let l = s.language;
            let err = match outcome {
                Ok(result) => {
                    let d=library(s);
                    if let Some(hash)=result["archive"].as_str(){
                        d.confirmed.insert(hash.to_owned());
                    }
                    d.message=Some(Receipt::Installed(string(&result["directory"]).to_owned()));
                    s.inventory(cx);
                    return;
                }
                Err(e)=>e,
            };
            let mut review=review;
            let (prompt,release)=match err.code.as_str() {
                "scmod_release_review" => {
                    let Ok(request)=serde_json::from_str::<Value>(&err.message) else {
                        s.failed=Some(localized_error(&error_text(err),l));return;
                    };
                    let contract=string(&request["contract"]).to_owned();
                    let sha=string(&request["sha"]).to_owned();
                    if review.approved.contains_key(&contract) || sha.len()!=64 {
                        s.failed=Some(localized_error(&error_text(err),l));return;
                    }
                    let detail=format!("{}\n{contract}\nSHA-256  {sha}",string(&request["id"]));
                    (w.prompt(PromptLevel::Warning,
                        l.t("该地图包含新版原生运行库。仅在信任来源时允许加载此版本。","This map includes a new native runtime. Approve it only if you trust its source."),
                        Some(&detail),&[l.t("取消","Cancel"),l.t("仅本次允许","Allow once")],cx),Some((contract,sha)))
                }
                "scmod_graphics_review" if review.preserve.is_none() && review.replace.is_none() => {
                    let detail=format!("SimCity/d3d9.dll\nSHA-256  {}",err.message);
                    (w.prompt(PromptLevel::Warning,
                        l.t("检测到已有图形插件，如何处理？","An existing graphics plug-in was found. How should it be handled?"),
                        Some(&detail),&[l.t("取消","Cancel"),l.t("保留现有文件","Keep existing"),l.t("备份并替换","Back up and replace")],cx),None)
                }
                _=>{s.failed=Some(localized_error(&error_text(err),l));return;}
            };
            cx.spawn_in(w,async move |this,cx|{
                match (prompt.await,release) {
                    (Ok(1),Some((key,sha)))=>{review.approved.insert(key,sha);}
                    (Ok(1),None)=>review.preserve=Some(err.message),
                    (Ok(2),None)=>review.replace=Some(err.message),
                    _=>return,
                }
                let _=this.update_in(cx,|s,w,cx|s.reviewed_install(operation,review,w,cx));
            }).detach();
        })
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
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    let d = library(s);
                    if d.directory != directory
                        || save.as_ref().is_some_and(|p| *p != d.saves_for(i, cx))
                        || !d.candidates.get(i).is_some_and(|c| {
                            c.path == path && c.preview.as_ref().is_ok_and(|v| v["sha256"] == hash)
                        })
                    {
                        return;
                    }
                    s.reviewed_install(
                        std::sync::Arc::new(move |a, review| {
                            a.block_on(dist::install_file_reviewed(
                                &a.state,
                                path.clone(),
                                hash.clone(),
                                directory.clone(),
                                save.clone(),
                                review,
                            ))
                        }),
                        Default::default(),
                        w,
                        cx,
                    );
                });
            }
        })
        .detach()
    }
    pub(in crate::ui::shell) fn distribution_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let card = self.scmod_card(false, p, cx);
        if self.shell.support.library.tab == PageTab::Convert {
            card
        } else {
            stack().flex_1().child(scroll("scmod-page").child(card))
        }
    }
}
fn glyph(name: &str, side: f32, color: u32) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(side))
        .text_color(rgb(color))
}
fn package_count(n: usize, l: Locale) -> String {
    if !l.0 {
        format!("{n} 个资源包")
    } else if n == 1 {
        "1 package".into()
    } else {
        format!("{n} packages")
    }
}
fn detail(p: Palette, title: &'static str) -> Div {
    row()
        .w_full()
        .min_w_0()
        .flex_none()
        .items_start()
        .gap(px(12.))
        .child(muted(p, title).w(px(112.)).flex_none())
}
fn path_detail(p: Palette, title: &'static str, id: &'static str, value: &str) -> Div {
    let line = detail(p, title);
    if value.contains(['/', '\\']) {
        line.child(path_text(p, id, value))
    } else {
        line.child(div().flex_1().min_w_0().child(value.to_owned()))
    }
}
impl Library {
    fn dropzone(&self, legacy: bool, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let dragging = self.dragging && cx.has_active_drag();
        let title = match (legacy, dragging) {
            (true, true) => l.t("松开以加入待打包列表", "Release to add to the package"),
            (false, true) => l.t("松开以读取 SCMOD", "Release to inspect SCMOD"),
            (true, false) => l.t("拖入 .package / .egb 文件", "Drop .package / .egb files"),
            (false, false) => l.t(
                "拖入 .scmod 文件开始安装",
                "Drop .scmod files to get started",
            ),
        };
        let hint = if legacy {
            l.t("可加入多个文件，或扫描文件夹；原文件保持不变，打包时逐字节复用。","Add several files or scan a folder. Sources stay untouched and are packaged byte for byte.")
        } else {
            l.t(
                "支持选择文件，或扫描文件夹后逐个确认安装。",
                "Choose files or scan a folder, then review each installation.",
            )
        };
        let stroke = if dragging {
            p.primary
        } else if p.dark {
            0x18509b
        } else {
            0x89b9fc
        };
        let dashed = canvas(
            |_, _, _| (),
            move |area, _, w, _| {
                let width = f32::from(area.size.width);
                let height = f32::from(area.size.height);
                for (extent, vertical) in [(width, false), (height, true)] {
                    let mut x = 2.;
                    while x < extent - 1. {
                        let n = (extent - x - 1.).min(2.);
                        for edge in [0., if vertical { width - 1. } else { height - 1. }] {
                            let (a, b, dx, dy) = if vertical {
                                (edge, x, 1., n)
                            } else {
                                (x, edge, n, 1.)
                            };
                            w.paint_quad(fill(
                                Bounds::new(
                                    area.origin + point(px(a), px(b)),
                                    gpui::size(px(dx), px(dy)),
                                ),
                                rgb(stroke),
                            ));
                        }
                        x += 4.;
                    }
                }
            },
        )
        .absolute()
        .inset_0();
        let mut actions = row().flex_wrap().gap(px(8.));
        for (folder, id, icon, label) in [
            (
                true,
                if legacy {
                    "dist-legacy-scan"
                } else {
                    "dist-folder"
                },
                "FolderOpen",
                l.t("扫描文件夹", "Scan folder"),
            ),
            (
                false,
                if legacy {
                    "dist-legacy-add"
                } else {
                    "dist-open"
                },
                "Plus",
                l.t("选择文件", "Choose files"),
            ),
        ] {
            actions = actions.child(
                ctl(id, label, !folder, cx, move |s, w, cx| {
                    s.select_scmod(folder, legacy, w, cx)
                })
                .debug_selector(move || id.into())
                .flex_row_reverse()
                .gap(px(6.))
                .px(px(12.))
                .text_size(px(12.))
                .when(folder, |v| {
                    v.bg(rgb(if p.dark { 0x182640 } else { p.surface }))
                        .font_weight(FontWeight::NORMAL)
                })
                .when(!folder, |v| v.font_weight(FontWeight::SEMIBOLD))
                .child(glyph(icon, 14., if folder { p.ink } else { 0xffffff }))
                .when(busy, |v| v.opacity(0.45).cursor_default()),
            );
        }
        row()
            .relative()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .gap(px(12.))
            .rounded(px(4.))
            .p(px(17.))
            .bg(Hsla::from(rgb(p.primary)).opacity(if dragging { 0.13 } else { 0.04 }))
            .debug_selector(|| "scmod-dropzone".into())
            .on_drag_move::<gpui::ExternalPaths>(cx.listener(
                |s, e: &DragMoveEvent<gpui::ExternalPaths>, _, cx| {
                    let inside = e.bounds.contains(&e.event.position);
                    if library(s).dragging != inside {
                        library(s).dragging = inside;
                        cx.notify()
                    }
                },
            ))
            .on_drop(cx.listener(move |s, paths: &gpui::ExternalPaths, w, cx| {
                library(s).dragging = false;
                if !s.shell.working {
                    s.add_files(paths.paths().to_vec(), legacy, w, cx)
                }
            }))
            .child(dashed)
            .child(glyph(
                if legacy { "Package" } else { "Download" },
                22.,
                p.primary,
            ))
            .child(
                stack()
                    .flex_basis(px(240.))
                    .flex_grow()
                    .gap(px(4.))
                    .child(heading(title).text_size(px(13.)).line_height(px(18.)))
                    .child(muted(p, hint).line_height(px(18.))),
            )
            .child(actions)
    }
    fn browser(&self, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let icon = |name: &str| glyph(name, 17., p.primary);
        let directory = if self.directory.is_empty() {
            l.t(
                "请先在设置中配置 SimCityData 文件夹。",
                "Configure the SimCityData folder in Settings first.",
            )
        } else {
            self.directory.as_str()
        };
        let mut body = stack()
            .flex_none()
            .gap(px(12.))
            .p(px(if self.narrow { 12. } else { 16. }))
            .child(self.dropzone(false, p, busy, cx))
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .gap(px(7.))
                    .child(glyph("FolderOpen", 13., p.muted))
                    .child(
                        muted(p, l.t("默认部署目录", "Default deployment folder"))
                            .flex_none()
                            .whitespace_nowrap(),
                    )
                    .child(
                        path_text(p, "scmod-deployment-path", directory)
                            .debug_selector(|| "scmod-deployment-path".into())
                            .font_family("Consolas"),
                    ),
            );
        for (i, warning) in self.warnings.iter().enumerate() {
            let label = l.t("此目录未能完整读取：", "This folder could not be fully read: ");
            // distribution::library::overview reports "<location>: <reason>".
            // Keep the diagnostic visible when a long location is clipped.
            if let Some((path, reason)) = warning.split_once(": ") {
                body = body.child(
                    row().flex_none()
                        .child(muted(p, label).flex_none().text_color(rgb(p.danger)))
                        .child(path_text(p, ("scmod-warning-path", i), path).text_color(rgb(p.danger))),
                ).child(crate::ui::feedback::banner(p, &reason));
            } else {
                body = body.child(muted(p, format!("{label}{warning}")).text_color(rgb(p.danger)));
            }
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
                .rounded(crate::ui::control_radius())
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
                        if !l.0 {
                            format!("{n} 个存档文件")
                        } else if n == 1 {
                            "1 save file".into()
                        } else {
                            format!("{n} save files")
                        }
                    } else {
                        package_count(v["packageCount"].as_u64().unwrap_or_default() as usize, l)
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
                l.t("安装", "Install")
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
                .flex_wrap()
                .pt(px(4.))
                .justify_between()
                .gap(px(8.))
                .child(
                    row()
                        .gap(px(8.))
                        .child(heading(l.t("已安装模组", "Installed mods")).text_size(px(13.)))
                        .child(
                            muted(p, self.installed.len().to_string())
                                .text_size(px(11.))
                                .border_1()
                                .border_color(rgb(p.line))
                                .rounded(gpui::px(2.))
                                .px(px(7.))
                                .py(px(1.)),
                        ),
                )
                .child(muted(
                    p,
                    l.t(
                        "来自安装记录 · 文件存在状态",
                        "Installation records · File presence",
                    ),
                )),
        );
        if self.installed.is_empty() {
            let empty = stack()
                .border_1()
                .rounded(px(4.))
                .border_color(rgb(p.line))
                .py(px(30.))
                .px(px(16.))
                .gap(px(8.))
                .items_center();
            return body.child(if busy && !self.loaded {
                empty.child(muted(
                    p,
                    l.t("正在读取安装记录…", "Reading installation records…"),
                ))
            } else {
                empty
                    .child(glyph("Package", 24., p.muted))
                    .child(
                        heading(l.t("尚未安装 SCMOD", "No SCMOD installed yet")).text_size(px(12.)),
                    )
                    .child(muted(
                        p,
                        l.t(
                            "拖入文件或选择 .scmod，校验后即可安装。",
                            "Drop or choose .scmod files to verify and install them.",
                        ),
                    ))
            });
        }
        let mut list = scroll("scmod-library")
            .flex_none()
            .gap_0()
            .w_full()
            .max_h(px(if self.narrow { 260. } else { 430. }));
        for (i, m) in self.installed.iter().enumerate() {
            let active = self.selected == Some(i);
            let version = installed_version(m, l);
            let missing = array(&m["files"]).iter().any(|v| v["present"] == false);
            list = list.child(
                row()
                    .id(("installed", i))
                    .relative()
                    .flex_none()
                    .w_full()
                    .min_h(px(92.))
                    .p(px(15.))
                    .gap(px(11.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .debug_selector(move || format!("scmod-installed-{i}"))
                    .when(i > 0, |v| v.border_t_1().border_color(rgb(p.line)))
                    .hover(move |v| v.bg(rgb(p.hover)))
                    .when(active, |v| {
                        v.bg(Hsla::from(rgb(p.primary)).opacity(0.1)).child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(px(3.))
                                .bg(rgb(p.primary)),
                        )
                    })
                    .child(glyph("Package", 17., p.ink))
                    .child(
                        stack()
                            .flex_1()
                            .gap(px(4.))
                            .line_height(px(18.))
                            .child(heading(heading_for(m, l)).text_size(px(13.)))
                            .child(muted(
                                p,
                                format!(
                                    "{version} · {}",
                                    package_count(array(&m["files"]).len(), l)
                                ),
                            ))
                            .child(muted(p, string(&m["id"]).to_owned()).font_family("Consolas")),
                    )
                    .when(missing, |v| {
                        v.child(
                            muted(p, l.t("文件缺失", "File missing"))
                                .flex_none()
                                .text_color(rgb(p.danger)),
                        )
                    })
                    .when(!missing, |v| v.child(glyph("ChevronRight", 14., p.ink)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let d = library(s);
                        d.selected = (d.selected != Some(i)).then_some(i);
                        d.reset_details();
                        cx.notify();
                    })),
            );
        }
        let sidebar = stack()
            .flex_none()
            .border_color(rgb(p.line))
            .debug_selector(|| "scmod-installed-list".into())
            .when(self.narrow, |v| v.w_full().border_b_1())
            .when(!self.narrow, |v| {
                v.w(relative(0.4)).min_w(px(240.)).border_r_1()
            })
            .child(list);
        let mut details = stack()
            .debug_selector(|| "scmod-installed-details".into())
            .when(self.narrow, |v| v.w_full().flex_none())
            .when(!self.narrow, |v| v.flex_1());
        if self.selected.and_then(|i| self.installed.get(i)).is_some() {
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
            details = details.p(px(16.)).h(px(430.)).child(
                stack()
                    .flex_1()
                    .debug_selector(|| "scmod-document".into())
                    .child(document),
            );
        } else {
            details = details
                .items_center()
                .justify_center()
                .p(px(30.))
                .child(muted(
                    p,
                    l.t(
                        "选择一个模组，查看安装详情。",
                        "Select a mod to view installation details.",
                    ),
                ));
        }
        body.child(
            div()
                .flex()
                .flex_none()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .border_1()
                .rounded(px(4.))
                .border_color(rgb(p.line))
                .debug_selector(|| "scmod-installed-layout".into())
                .when(self.narrow, |v| v.flex_col())
                .child(sidebar)
                .child(details),
        )
    }

    fn installed_metadata(v: &Value, p: Palette) -> Div {
        let l = p.language;
        let manifest = &v["manifest"];
        let version = installed_version(v, l);
        let mut meta = stack().w_full().gap_2().pb_2().text_size(px(12.)).child(
            row()
                .flex_wrap()
                .pb(px(8.))
                .child(heading(heading_for(v, l)))
                .child(muted(p, version)),
        );
        if !manifest.is_object() {
            let hint = l.t(
                "旧版安装记录缺少模组清单，仅显示已保存的信息。",
                "This legacy installation has no manifest. Only recorded details are available.",
            );
            meta = meta.child(muted(p, hint).debug_selector(|| "scmod-legacy-metadata".into()));
        }
        let authors = array(&manifest["authors"])
            .iter()
            .map(|a| string(&a["name"]))
            .collect::<Vec<_>>()
            .join(", ");
        let unknown = l.t("未知", "Unknown");
        let hash = string(&v["archiveSha256"]);
        for (name, text) in [
            (l.t("模组 ID", "Mod ID"), string(&v["id"]).to_string()),
            (
                l.t("作者", "Authors"),
                if authors.is_empty() {
                    unknown.to_string()
                } else {
                    authors
                },
            ),
            (
                l.t("安装时间", "Installed"),
                installed_at(string(&v["installedAt"]), l),
            ),
        ] {
            if !text.is_empty() {
                meta = meta.child(detail(p, name).child(div().flex_1().min_w_0().child(text)))
            }
        }
        for (name, key) in [
            (l.t("本机试装 SimCityData", "Local test SimCityData"), "directory"),
            (l.t("来源文件", "Source archive"), "sourceArchive"),
        ] {
            if let Some(path) = v[key].as_str().filter(|s| !s.is_empty()) {
                meta = meta.child(path_detail(p, name, key, path))
            }
        }
        for (name, text) in [
            (
                l.t("容器 SHA-256", "Archive SHA-256"),
                if hash.is_empty() { unknown } else { hash }.to_owned(),
            ),
            (
                l.t("声明的游戏构建", "Declared game builds"),
                array(&manifest["runtime"]["game"]["build_ids"])
                    .iter()
                    .map(string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                l.t("声明的依赖", "Declared dependencies"),
                array(&manifest["runtime"]["requires"])
                    .iter()
                    .map(|a| format!("{} {}", string(&a["id"]), string(&a["version"])))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ] {
            if !text.is_empty() {
                meta = meta.child(detail(p, name).child(div().flex_1().min_w_0().child(text)))
            }
        }
        let count = array(&v["files"]).len();
        meta.child(
            muted(
                p,
                if l.0 {
                    format!("Deployed files ({count})")
                } else {
                    format!("已部署文件（{count}）")
                },
            )
            .pt(px(12.)),
        )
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
                                        l.t("文件缺失", "File missing")
                                    } else {
                                        l.t("存在", "Present")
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
