//! Application-owned path chooser. Keep the same completion contract as GPUI
//! so a canceled dialog never initiates an import, export or write.
use super::shell::{ctl, heading, muted, panel, path_text, stack};
use super::*;
use futures_channel::oneshot::{self, Receiver, Sender};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
};
use std::{path::Path, sync::Arc};

type Answer<T> = anyhow::Result<Option<T>>;
enum Request {
    Open(
        PathPromptOptions,
        Sender<Answer<Vec<PathBuf>>>,
        &'static [&'static str],
    ),
    Save(String, Sender<Answer<PathBuf>>),
}
impl Request {
    fn complete(self, paths: Option<Vec<PathBuf>>) {
        match self {
            Self::Open(_, tx, _) => {
                let _ = tx.send(Ok(paths));
            }
            Self::Save(_, tx) => {
                let _ = tx.send(Ok(paths.and_then(|mut v| v.pop())));
            }
        }
    }
    fn saving(&self) -> bool {
        matches!(self, Self::Save(..))
    }
    fn files(&self) -> bool {
        match self {
            Self::Open(opts, ..) => opts.files,
            _ => true,
        }
    }
    fn folders(&self) -> bool {
        matches!(self,Self::Open(opts,..) if opts.directories)
    }
    fn multiple(&self) -> bool {
        matches!(self,Self::Open(opts,..) if opts.multiple)
    }
}
struct Pending(Request, PathBuf);
impl Global for Pending {}
#[derive(Default)]
struct LastFolder(Option<PathBuf>);
impl Global for LastFolder {}
pub(super) fn active(cx: &App) -> bool {
    cx.has_global::<Pending>() || cx.has_global::<Picker>()
}
fn start(cx: &mut Context<Studio>, req: Request, dir: PathBuf) {
    if active(cx) {
        req.complete(None);
        return;
    }
    cx.set_global(Pending(req, dir));
    cx.notify();
}
pub(super) fn pick(
    cx: &mut Context<Studio>,
    opts: PathPromptOptions,
) -> Receiver<Answer<Vec<PathBuf>>> {
    pick_with_extensions(cx, opts, &[])
}
/// Native drops and the picker must use exactly the same import continuation.
/// A drop already has its files and must never open the dialog.
pub(super) fn pick_or_drop(
    cx: &mut Context<Studio>,
    dropped: Option<Vec<PathBuf>>,
    opts: PathPromptOptions,
    extensions: &'static [&'static str],
) -> Receiver<Answer<Vec<PathBuf>>> {
    if let Some(paths) = dropped {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Ok(Some(paths)));
        rx
    } else {
        pick_with_extensions(cx, opts, extensions)
    }
}
/// Match file-input accept hints. Folders are always visible for navigation.
/// A manually entered filename is still checked by the importing service.
pub(super) fn pick_with_extensions(
    cx: &mut Context<Studio>,
    opts: PathPromptOptions,
    extensions: &'static [&'static str],
) -> Receiver<Answer<Vec<PathBuf>>> {
    let (tx, rx) = oneshot::channel();
    let dir = cx
        .default_global::<LastFolder>()
        .0
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    start(cx, Request::Open(opts, tx, extensions), dir);
    rx
}
pub(super) fn save(
    cx: &mut Context<Studio>,
    dir: &Path,
    name: Option<&str>,
) -> Receiver<Answer<PathBuf>> {
    let (tx, rx) = oneshot::channel();
    start(
        cx,
        Request::Save(name.unwrap_or_default().to_owned(), tx),
        dir.to_path_buf(),
    );
    rx
}
#[derive(Clone)]
struct Entry {
    path: PathBuf,
    label: String,
    dir: bool,
}
fn scan(folder: &Path, files: bool, extensions: &[&str]) -> std::io::Result<Vec<Entry>> {
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let dir = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
        if !dir
            && (!files
                || (!extensions.is_empty()
                    && !entry
                        .path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|ext| {
                            extensions.iter().any(|want| ext.eq_ignore_ascii_case(want))
                        })))
        {
            continue;
        }
        rows.push(Entry {
            path: entry.path(),
            label: entry.file_name().to_string_lossy().into_owned(),
            dir,
        });
    }
    rows.sort_by_cached_key(|v| (!v.dir, v.label.to_lowercase()));
    Ok(rows)
}
struct Picker {
    req: Request,
    dir: PathBuf,
    address: Entity<InputState>,
    filename: Entity<InputState>,
    search: Entity<InputState>,
    rows: Arc<Vec<Entry>>,
    drives: Vec<PathBuf>,
    selected: Vec<PathBuf>,
    anchor: Option<PathBuf>,
    error: Option<String>,
    confirm: Option<PathBuf>,
    previous: Option<FocusHandle>,
    scan: Option<uuid::Uuid>,
    scroll: UniformListScrollHandle,
}
impl Global for Picker {}
fn replace(input: &Entity<InputState>, text: String, w: &mut Window, cx: &mut Context<Studio>) {
    input.update(cx, |v, cx| v.set_value(text, w, cx))
}
fn location(dir: &Path, raw: &str) -> PathBuf {
    let text = raw.trim().trim_matches('"');
    if text.is_empty() {
        dir.to_path_buf()
    } else {
        dir.join(text)
    }
}
fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}
impl Picker {
    fn new(Pending(req, dir): Pending, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let previous = w.focused(cx);
        let default = match &req {
            Request::Open(..) => String::new(),
            Request::Save(s, _) => s.clone(),
        };
        let filename = cx.new(|cx| InputState::new(w, cx).default_value(default));
        let address = cx.new(|cx| InputState::new(w, cx));
        let search = cx.new(|cx| InputState::new(w, cx));
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let mut v = Self {
            req,
            dir: dir.clone(),
            address,
            filename,
            search,
            rows: Default::default(),
            drives: vec![],
            selected: vec![],
            anchor: None,
            error: None,
            confirm: None,
            previous,
            scan: None,
            scroll: Default::default(),
        };
        v.open(dir, w, cx);
        let target = if v.req.saving() {
            &v.filename
        } else {
            &v.address
        };
        target.update(cx, |entry, cx| entry.focus(w, cx));
        v
    }
    fn open(&mut self, dir: PathBuf, w: &mut Window, cx: &mut Context<Studio>) {
        let id = uuid::Uuid::new_v4();
        self.scan = Some(id);
        self.dir = dir.clone();
        self.error = None;
        self.confirm = None;
        self.anchor = None;
        self.selected.clear();
        self.rows = Default::default();
        self.scroll = Default::default();
        replace(&self.address, dir.display().to_string(), w, cx);
        replace(&self.search, String::new(), w, cx);
        let files = self.req.files();
        let extensions = match &self.req {
            Request::Open(_, _, extensions) => *extensions,
            Request::Save(..) => &[][..],
        };
        let drives = self.drives.is_empty();
        let task = cx.background_executor().spawn(async move {
            let rows = scan(&dir, files, extensions);
            let roots = if drives && cfg!(windows) {
                ('A'..='Z')
                    .map(|letter| PathBuf::from(format!("{letter}:\\")))
                    .filter(|p| p.is_dir())
                    .collect()
            } else {
                vec![]
            };
            (rows, roots)
        });
        cx.spawn(async move |this, cx| {
            let (rows, roots) = task.await;
            let _ = this.update(cx, |s, cx| {
                if !cx
                    .try_global::<Picker>()
                    .is_some_and(|d| d.scan == Some(id))
                {
                    return;
                }
                let picker = cx.global_mut::<Picker>();
                picker.scan = None;
                if !roots.is_empty() {
                    picker.drives = roots;
                }
                match rows {
                    Ok(rows) => picker.rows = Arc::new(rows),
                    Err(e) => {
                        picker.error = Some(format!(
                            "{} · {e}",
                            s.language.t("无法读取目录", "Cannot read folder")
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn filtered(&self, cx: &App) -> Vec<usize> {
        let text = self.search.read(cx).value().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, v)| text.is_empty() || v.label.to_lowercase().contains(text.trim()))
            .map(|(i, _)| i)
            .collect()
    }
    fn select(&mut self, entry: &Entry, mods: Modifiers, w: &mut Window, cx: &mut Context<Studio>) {
        self.error = None;
        if self.req.multiple()
            && mods.shift
            && let Some(a) = self.anchor.as_ref()
        {
            let vis = self.filtered(cx);
            let at = |p: &Path| vis.iter().position(|&i| self.rows[i].path == p);
            if let (Some(i), Some(j)) = (at(a), at(&entry.path)) {
                self.selected = vis[i.min(j)..=i.max(j)]
                    .iter()
                    .map(|&k| &self.rows[k])
                    .filter(|e| !e.dir || self.req.folders())
                    .map(|e| e.path.clone())
                    .collect();
                return;
            }
        }
        self.anchor = Some(entry.path.clone());
        if self.req.multiple()
            && (mods.control || mods.platform)
            && (!entry.dir || self.req.folders())
        {
            self.selected.retain(|p| self.req.folders() || !p.is_dir());
            if let Some(i) = self.selected.iter().position(|v| v == &entry.path) {
                self.selected.remove(i);
            } else {
                self.selected.push(entry.path.clone());
            }
        } else {
            self.selected = vec![entry.path.clone()];
        }
        if self.req.saving() && !entry.dir {
            replace(&self.filename, entry.label.clone(), w, cx);
        }
    }
    fn resolve(
        &mut self,
        from_bar: bool,
        l: Locale,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) -> Option<Vec<PathBuf>> {
        self.error = None;
        let typed = location(&self.dir, &self.address.read(cx).value());
        let mut paths = if from_bar || typed != self.dir {
            if typed.is_dir() {
                self.open(typed, w, cx);
                return None;
            }
            vec![typed]
        } else if self.req.saving() {
            let name = self.filename.read(cx).value();
            if name.trim().is_empty() {
                self.error = Some(l.t("请输入文件名。", "Enter a filename.").into());
                return None;
            }
            vec![location(&self.dir, &name)]
        } else if self.selected.is_empty() && self.req.folders() {
            vec![self.dir.clone()]
        } else {
            self.selected.clone()
        };
        if paths.len() == 1 && paths[0].is_dir() && !self.req.folders() {
            self.open(paths.remove(0), w, cx);
            return None;
        }
        if self.req.saving() {
            let path = &paths[0];
            if path.file_name().is_none() || !path.parent().is_some_and(Path::is_dir) {
                self.error = Some(
                    l.t(
                        "请选择有效的保存目录。",
                        "Choose a valid destination folder.",
                    )
                    .into(),
                );
                return None;
            }
            if path.exists() {
                self.confirm = Some(path.clone());
                return None;
            }
        } else if paths.is_empty()
            || paths
                .iter()
                .any(|p| !((self.req.files() && p.is_file()) || (self.req.folders() && p.is_dir())))
        {
            self.error = Some(
                if self.req.folders() {
                    l.t("请选择有效的目录。", "Choose an existing folder.")
                } else {
                    l.t("请选择有效的文件。", "Choose an existing file.")
                }
                .into(),
            );
            return None;
        }
        Some(paths)
    }
}
enum Action {
    Confirm,
    Cancel,
    Replace,
    Back,
    Go,
    Open(PathBuf),
    Click(Entry, Modifiers, bool),
}
fn act(s: &mut Studio, what: Action, w: &mut Window, cx: &mut Context<Studio>) {
    if !cx.has_global::<Picker>() {
        return;
    }
    let mut dlg = cx.remove_global::<Picker>();
    let mut cancel = false;
    let result = match what {
        Action::Cancel => {
            cancel = true;
            None
        }
        Action::Back => {
            dlg.confirm = None;
            None
        }
        Action::Replace => dlg.confirm.take().map(|p| vec![p]),
        Action::Open(path) => {
            dlg.open(path, w, cx);
            None
        }
        Action::Confirm | Action::Go => dlg.resolve(matches!(what, Action::Go), s.language, w, cx),
        Action::Click(item, mods, twice) => {
            if twice && item.dir {
                dlg.open(item.path, w, cx);
                None
            } else {
                dlg.select(&item, mods, w, cx);
                if twice {
                    dlg.resolve(false, s.language, w, cx)
                } else {
                    None
                }
            }
        }
    };
    if cancel || result.is_some() {
        if result.is_some() {
            cx.default_global::<LastFolder>().0 = Some(dlg.dir);
        }
        if let Some(previous) = dlg.previous {
            previous.focus(w);
        } else {
            s.focus.focus(w);
        }
        dlg.req.complete(result);
    } else {
        cx.set_global(dlg);
    }
    cx.notify();
}
pub(super) fn key(
    s: &mut Studio,
    e: &KeyDownEvent,
    w: &mut Window,
    cx: &mut Context<Studio>,
) -> bool {
    let Some(dlg) = cx.try_global::<Picker>() else {
        return active(cx);
    };
    let confirm = dlg.confirm.is_some();
    let action = match e.keystroke.key.as_str() {
        "escape" if confirm => Action::Back,
        "escape" => Action::Cancel,
        "enter" if confirm => Action::Replace,
        "enter" if dlg.address.focus_handle(cx).is_focused(w) => Action::Go,
        "enter" => Action::Confirm,
        _ => return true,
    };
    w.prevent_default();
    cx.stop_propagation();
    act(s, action, w, cx);
    true
}
pub(super) fn show(s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>) -> Option<Div> {
    if cx.has_global::<Pending>() {
        let pending = cx.remove_global::<Pending>();
        let dlg = Picker::new(pending, w, cx);
        cx.set_global(dlg);
    }
    let dlg = cx.try_global::<Picker>()?;
    let p = *cx.global::<Palette>();
    let l = s.language;
    let modal = div()
        .absolute()
        .inset_0()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x0207139c))
        .p_4()
        .text_color(rgb(p.ink));
    if let Some(path) = &dlg.confirm {
        return Some(
            modal.child(
                panel(p)
                    .debug_selector(|| "replace-panel".into())
                    .w(px(460.))
                    .max_w_full()
                    .child(heading(l.t("替换现有文件？", "Replace existing file?")))
                    .child(row().flex_none().child(
                        path_text(p, "replace-target-path", &path.parent().unwrap_or(path).to_string_lossy())
                            .text_color(rgb(p.muted)),
                    ))
                    .when_some(path.file_name(), |pane, file| {
                        pane.child(div().text_size(px(13.)).child(file.to_string_lossy().into_owned()))
                    })
                    .child(muted(
                        p,
                        l.t(
                            "保存会覆盖此文件的内容。",
                            "Saving will overwrite this file.",
                        ),
                    ))
                    .child(
                        row()
                            .justify_end()
                            .child(
                                ctl("back", l.t("返回", "Back"), false, cx, |s, w, cx| {
                                    act(s, Action::Back, w, cx)
                                })
                                .debug_selector(|| "path-back".into()),
                            )
                            .child(
                                ctl("replace", l.t("替换", "Replace"), true, cx, |s, w, cx| {
                                    act(s, Action::Replace, w, cx)
                                })
                                .debug_selector(|| "path-replace".into()),
                            ),
                    ),
            ),
        );
    }
    let title: SharedString = match &dlg.req {
        Request::Open(opt, ..) => opt.prompt.clone().unwrap_or_else(|| {
            if opt.directories {
                l.t("选择目录", "Select folder")
            } else {
                l.t("打开文件", "Open file")
            }
            .into()
        }),
        Request::Save(..) => l.t("另存为", "Save as").into(),
    };
    let mut address = row().flex_none();
    if let Some(parent) = dlg.dir.parent() {
        let parent = parent.to_path_buf();
        address = address.child(
            ctl(
                "path-up",
                l.t("上一级", "Up"),
                false,
                cx,
                move |s, w, cx| act(s, Action::Open(parent.clone()), w, cx),
            )
            .debug_selector(|| "path-up".into()),
        );
    }
    if let Some(dir) = home() {
        address = address.child(ctl(
            "path-home",
            l.t("主目录", "Home"),
            false,
            cx,
            move |s, w, cx| act(s, Action::Open(dir.clone()), w, cx),
        ));
    }
    address = address
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&dlg.address))
                .debug_selector(|| "path-address".into()),
        )
        .child(
            ctl("go-folder", l.t("前往", "Go"), false, cx, |s, w, cx| {
                act(s, Action::Go, w, cx)
            })
            .debug_selector(|| "path-go".into()),
        );
    let mut nav = row().flex_none().flex_wrap();
    for (i, dir) in dlg.drives.iter().cloned().enumerate() {
        nav = nav.child(ctl(
            ("drive", i),
            dir.display().to_string(),
            dlg.dir.starts_with(&dir),
            cx,
            move |s, w, cx| act(s, Action::Open(dir.clone()), w, cx),
        ));
    }
    nav = nav.child(muted(p, l.t("筛选", "Filter"))).child(
        div()
            .flex_1()
            .min_w(px(110.))
            .child(Input::new(&dlg.search)),
    );
    let rows = dlg.rows.clone();
    let indices = dlg.filtered(cx);
    let selected = dlg.selected.clone();
    let owner = cx.weak_entity();
    let mut contents = stack()
        .flex_1()
        .bg(rgb(p.bg))
        .rounded(crate::ui::control_radius())
        .overflow_hidden();
    if dlg.scan.is_some() {
        contents = contents
            .p_3()
            .child(muted(p, l.t("正在读取目录…", "Reading folder…")));
    } else if indices.is_empty() {
        contents = contents.p_3().child(muted(
            p,
            l.t(
                "此目录中没有匹配的项目。",
                "No matching entries in this folder.",
            ),
        ));
    } else {
        contents = contents.child(
            uniform_list("path-results", indices.len(), move |range, _, _| {
                range
                    .map(|n| {
                        let i = indices[n];
                        let e = rows[i].clone();
                        let on = selected.contains(&e.path);
                        let owner = owner.clone();
                        row()
                            .id(("path-entry", i))
                            .w_full()
                            .h(px(30.))
                            .px_2()
                            .cursor_pointer().map(crate::ui::pressable)
                            .when(on, |d| d.bg(rgb(p.active)).text_color(rgb(p.brand)))
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .child(
                                Icon::default()
                                    .path(if e.dir {
                                        "lucide/FolderOpen.svg"
                                    } else {
                                        "lucide/FileText.svg"
                                    })
                                    .size(px(15.)),
                            )
                            .child(div().min_w_0().flex_1().truncate().child(e.label.clone()))
                            .child(muted(
                                p,
                                if e.dir {
                                    l.t("文件夹", "Folder")
                                } else {
                                    l.t("文件", "File")
                                },
                            ))
                            .debug_selector(move || format!("path-row-{n}"))
                            .on_mouse_down(MouseButton::Left, move |event, w, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    act(
                                        s,
                                        Action::Click(
                                            e.clone(),
                                            event.modifiers,
                                            event.click_count >= 2,
                                        ),
                                        w,
                                        cx,
                                    )
                                });
                            })
                    })
                    .collect()
            })
            .track_scroll(dlg.scroll.clone())
            .flex_1(),
        );
    }
    let mut pane = panel(p)
        .debug_selector(|| "path-panel".into())
        .w(px(820.))
        .h(px(590.))
        .max_w_full()
        .max_h_full()
        .child(heading(title))
        .when_some(dlg.error.as_deref(), |d, e| d.child(crate::ui::feedback::banner(p, e)))
        .child(address)
        .child(nav)
        .child(contents);
    if dlg.req.saving() {
        pane = pane.child(
            row()
                .flex_none()
                .child(muted(p, l.t("文件名", "Filename")))
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&dlg.filename))
                        .debug_selector(|| "path-name".into()),
                ),
        );
    } else {
        let summary = match dlg.selected.as_slice() {
            [] if dlg.req.folders() => dlg.dir.display().to_string(),
            [] if dlg.req.multiple() => l
                .t(
                    "按住 Ctrl 或 Shift 多选。",
                    "Hold Ctrl or Shift to select multiple items.",
                )
                .into(),
            [] => l
                .t(
                    "单击选择，双击打开。",
                    "Select with one click, open with two.",
                )
                .into(),
            [path] => path.display().to_string(),
            many => format!("{} {}", l.t("已选择", "Selected"), many.len()),
        };
        pane = if dlg.selected.len() == 1 || (dlg.selected.is_empty() && dlg.req.folders()) {
            pane.child(row().flex_none().child(
                path_text(p, "picker-selected-path", &summary).text_color(rgb(p.muted)),
            ))
        } else {
            pane.child(muted(p, summary).truncate().flex_none())
        };
    }
    let label = if dlg.req.saving() {
        l.t("保存", "Save")
    } else if dlg.req.folders() {
        l.t("选择", "Select")
    } else {
        l.t("打开", "Open")
    };
    let footer = row().flex_none().child(div().flex_1())
        .child(
            ctl(
                "path-cancel",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, w, cx| act(s, Action::Cancel, w, cx),
            )
            .debug_selector(|| "path-cancel".into()),
        )
        .child(
            ctl("path-confirm", label, true, cx, |s, w, cx| {
                act(s, Action::Confirm, w, cx)
            })
            .debug_selector(|| "path-confirm".into()),
        );
    Some(modal.child(pane.child(footer)))
}

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
mod tests {
    use super::{LastFolder, Picker, Studio, pick, replace, save};
    use gpui::{
        AppContext, Modifiers, PathPromptOptions, TestAppContext, VisualTestContext, px, size,
    };
    fn click(cx: &mut VisualTestContext, name: &'static str) {
        let b = cx.debug_bounds(name).expect(name);
        assert!(
            b.size.width > px(0.) && b.size.height > px(0.),
            "{name}: {b:?}"
        );
        cx.simulate_click(b.center(), Default::default());
        cx.run_until_parked();
    }
    #[test]
    fn studio_path_dialog_files_directories_multiselect_save_and_cancel() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/studio-map-edge-20261230")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(root.join("folder")).unwrap();
        let root = root.canonicalize().unwrap();
        for name in ["a.png", "b.png", "c.png"] {
            std::fs::write(root.join(name), b"existing").unwrap();
        }
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            crate::ui::init(cx);
            cx.set_global(LastFolder(Some(root.clone())));
        });
        let mut owner = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let s = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s
            });
            owner = Some(s.clone());
            gpui_component::Root::new(s, w, cx)
        });
        let owner = owner.unwrap();
        cx.simulate_resize(size(px(1240.), px(854.)));
        cx.run_until_parked();
        let opts = |files, multiple| PathPromptOptions {
            files,
            directories: !files,
            multiple,
            prompt: None,
        };
        let mut files = cx.update(|_, cx| owner.update(cx, |_, cx| pick(cx, opts(true, true))));
        cx.run_until_parked();
        let centered = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            let view = cx.update(|w, _| w.viewport_size());
            let panel = cx.debug_bounds(id).unwrap();
            eprintln!("{id} {view:?}: {panel:?}");
            assert!(
                (panel.center().x - view.width / 2.).abs() <= px(1.),
                "{panel:?}"
            );
            assert!(
                (panel.center().y - view.height / 2.).abs() <= px(1.),
                "{panel:?}"
            );
            assert!(panel.left() >= px(0.) && panel.top() >= px(0.));
        };
        centered(cx, "path-panel");
        click(cx, "path-row-1");
        let b = cx.debug_bounds("path-row-3").unwrap();
        cx.simulate_click(
            b.center(),
            Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        cx.run_until_parked();
        click(cx, "path-confirm");
        let answer = files.try_recv().unwrap().unwrap().unwrap().unwrap();
        assert_eq!(
            answer,
            [root.join("a.png"), root.join("b.png"), root.join("c.png")]
        );
        let mut directory =
            cx.update(|_, cx| owner.update(cx, |_, cx| pick(cx, opts(false, false))));
        cx.run_until_parked();
        cx.update(|w, cx| {
            owner.update(cx, |_, cx| {
                let input = cx.global::<Picker>().address.clone();
                replace(&input, "folder".into(), w, cx);
            })
        });
        click(cx, "path-go");
        click(cx, "path-confirm");
        assert_eq!(
            directory.try_recv().unwrap().unwrap().unwrap().unwrap(),
            [root.join("folder")]
        );
        let mut change =
            cx.update(|_, cx| owner.update(cx, |_, cx| save(cx, &root, Some("a.png"))));
        cx.run_until_parked();
        click(cx, "path-confirm");
        assert!(change.try_recv().unwrap().is_none());
        centered(cx, "replace-panel");
        click(cx, "path-back");
        click(cx, "path-confirm");
        click(cx, "path-replace");
        assert_eq!(
            change.try_recv().unwrap().unwrap().unwrap(),
            Some(root.join("a.png"))
        );
        assert_eq!(std::fs::read(root.join("a.png")).unwrap(), b"existing");
        cx.simulate_resize(size(px(800.), px(600.)));
        let mut cancel =
            cx.update(|_, cx| owner.update(cx, |_, cx| save(cx, &root, Some("new.png"))));
        cx.run_until_parked();
        centered(cx, "path-panel");
        click(cx, "path-cancel");
        assert_eq!(cancel.try_recv().unwrap().unwrap().unwrap(), None);
        assert!(!root.join("new.png").exists());
        let mut esc = cx.update(|_, cx| owner.update(cx, |_, cx| pick(cx, opts(true, false))));
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(esc.try_recv().unwrap().unwrap().unwrap(), None);
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn devtool_file_picker_filters_extensions_without_hiding_folders() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/studio-recheck-20261231/devtool")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("folder")).unwrap();
    for name in [
        "trace.JSONL",
        "delta.MFS",
        "second.ndjson",
        "status.json",
        "other.txt",
        "noext",
    ] {
        std::fs::write(root.join(name), b"").unwrap();
    }
    let names = |ext: &[&str]| {
        scan(&root, true, ext)
            .unwrap()
            .into_iter()
            .map(|row| row.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&["jsonl", "ndjson", "mfs"]),
        ["folder", "delta.MFS", "second.ndjson", "trace.JSONL"]
    );
    assert_eq!(names(&["json"]), ["folder", "status.json"]);
    assert_eq!(
        names(&["json", "jsonl", "ndjson"]),
        ["folder", "second.ndjson", "status.json", "trace.JSONL"]
    );
    assert_eq!(names(&[]).len(), 7);
}

/// Fill the application-owned chooser in a GPUI test window; callers still
/// click Confirm and exercise file validation and all asynchronous handlers.
#[cfg(all(test, feature = "overview-tests"))]
pub(super) fn test_address(path: &Path, w: &mut Window, cx: &mut Context<Studio>) {
    let address = cx.global::<Picker>().address.clone();
    replace(&address, path.display().to_string(), w, cx);
    cx.notify();
}
