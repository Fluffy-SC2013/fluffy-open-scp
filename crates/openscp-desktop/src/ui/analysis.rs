use super::*;
use service::overrides::{OverrideScanRequest, OverrideScanResponse, override_scan};
use std::io::Read;
pub(super) struct Analysis {
    pub roots: Vec<String>,
    initialized: bool,
    pub report: Option<OverrideScanResponse>,
    filter: Entity<InputState>,
    page: usize,
    packages: bool,
    log_filter: Entity<InputState>,
    pub log: Option<(PathBuf, Vec<String>)>,
    log_page: usize,
}
impl Analysis {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let filter = field(w, cx, "");
        let log_filter = field(w, cx, "");
        cx.subscribe(
            &filter,
            |s, _, _: &gpui_component::input::InputEvent, cx| {
                s.shell.analysis.page = 0;
                cx.notify()
            },
        )
        .detach();
        cx.subscribe(
            &log_filter,
            |s, _, _: &gpui_component::input::InputEvent, cx| {
                s.shell.analysis.log_page = 0;
                cx.notify()
            },
        )
        .detach();
        Self {
            roots: vec![],
            initialized: false,
            report: None,
            filter,
            page: 0,
            packages: false,
            log_filter,
            log: None,
            log_page: 0,
        }
    }
    fn reset(&mut self) {
        self.report = None;
        self.page = 0
    }
}
const PAGE: usize = 40;
fn pager(p: Palette, cx: &Context<Studio>, page: usize, count: usize, logs: bool) -> Div {
    let l = p.language;
    row()
        .flex_none()
        .child(muted(
            p,
            format!(
                "{} / {}  ·  {}",
                page + 1,
                count.div_ceil(PAGE).max(1),
                count
            ),
        ))
        .when(page > 0, |d| {
            d.child(ctl(
                "prev",
                l.t("上一页", "Previous"),
                false,
                cx,
                move |s, _, cx| {
                    let a = &mut s.shell.analysis;
                    if logs {
                        a.log_page = page - 1
                    } else {
                        a.page = page - 1
                    };
                    cx.notify()
                },
            ))
        })
        .when((page + 1) * PAGE < count, |d| {
            d.child(ctl(
                "next",
                l.t("下一页", "Next"),
                false,
                cx,
                move |s, _, cx| {
                    let a = &mut s.shell.analysis;
                    if logs {
                        a.log_page = page + 1
                    } else {
                        a.page = page + 1
                    };
                    cx.notify()
                },
            ))
        })
}
fn read_log(path: PathBuf) -> Result<(PathBuf, Vec<String>), CommandError> {
    let file = std::fs::File::open(&path).map_err(support::invalid)?;
    let mut data = Vec::new();
    const LIMIT: u64 = 32 * 1024 * 1024;
    file.take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(support::invalid)?;
    if data.len() as u64 > LIMIT {
        return Err(support::invalid("log.size > 32 MiB"));
    }
    let text = String::from_utf8_lossy(&data);
    Ok((
        path,
        text.lines()
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect(),
    ))
}
impl Studio {
    pub(super) fn load_roots(&mut self, cx: &mut Context<Self>) {
        if self.shell.analysis.initialized {
            return;
        }
        self.service(
            cx,
            |a| a.block_on(settings_get(&a.state)),
            |s, p, _| {
                let a = &mut s.shell.analysis;
                a.initialized = true;
                a.roots = p.game_data_path.into_iter().collect();
            },
        )
    }
    fn pick_roots(&self, cx: &mut Context<Self>) {
        let q = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some(self.language.t("添加目录", "Add folders").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = q.await {
                let _ = this.update(cx, |s, cx| {
                    if s.shell.working {
                        return;
                    }
                    let a = &mut s.shell.analysis;
                    for path in paths {
                        let v = path.display().to_string();
                        if !a.roots.iter().any(|r| r.eq_ignore_ascii_case(&v)) {
                            a.roots.push(v);
                            a.reset()
                        }
                    }
                    cx.notify()
                });
            }
        })
        .detach()
    }
    pub(super) fn scan_overrides(&mut self, cx: &mut Context<Self>) {
        if self.shell.working || self.shell.analysis.roots.is_empty() {
            return;
        }
        let roots = self.shell.analysis.roots.clone();
        self.shell.analysis.reset();
        self.service(
            cx,
            move |a| a.block_on(override_scan(a.handle(), OverrideScanRequest { roots })),
            |s, r, _| s.shell.analysis.report = Some(r),
        )
    }
    pub(super) fn override_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let a = &self.shell.analysis;
        let l = self.language;
        let mut roots = panel(p).flex_none().max_h(px(222.)).child(
            row()
                .child(heading(l.t("加载顺序", "Load order")))
                .child(muted(
                    p,
                    l.t("后加载的资源生效", "Later entries take precedence"),
                ))
                .child(ctl(
                    "add-root",
                    l.t("添加目录", "Add folders"),
                    false,
                    cx,
                    |s, _, cx| s.pick_roots(cx),
                ))
                .when(!a.roots.is_empty(), |d| {
                    d.child(ctl(
                        "scan",
                        l.t("扫描复写", "Scan overrides"),
                        true,
                        cx,
                        |s, _, cx| s.scan_overrides(cx),
                    ))
                }),
        );
        let mut paths = stack().id("roots").overflow_y_scroll().gap_1();
        for (i, path) in a.roots.iter().enumerate() {
            paths = paths.child(
                row()
                    .flex_none()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(format!("{}   {}", i + 1, path)),
                    )
                    .when(i > 0, |d| {
                        d.child(ctl(
                            ("up", i),
                            l.t("上移", "Move up"),
                            false,
                            cx,
                            move |s, _, cx| {
                                if !s.shell.working {
                                    let a = &mut s.shell.analysis;
                                    a.roots.swap(i, i - 1);
                                    a.reset();
                                    cx.notify()
                                }
                            },
                        ))
                    })
                    .child(ctl(
                        ("remove", i),
                        l.t("移除", "Remove"),
                        false,
                        cx,
                        move |s, _, cx| {
                            if !s.shell.working {
                                let a = &mut s.shell.analysis;
                                a.roots.remove(i);
                                a.reset();
                                cx.notify()
                            }
                        },
                    )),
            );
        }
        roots = roots.child(paths);
        let mut out = stack().gap_3().flex_1().child(roots);
        let Some(r) = &a.report else { return out };
        let v = &r.stats;
        out = out
            .child(row().flex_none().child(heading(format!(
                "{} packages   ·   {} {}   ·   {} {}   ·   {} {}",
                v.packages,
                v.entries,
                l.t("资源", "resources"),
                v.duplicated_tgis,
                l.t("重复 TGI", "duplicate TGIs"),
                v.overridden_entries,
                l.t("被覆盖", "overridden")
            ))))
            .child(
                row()
                    .flex_none()
                    .child(ctl(
                        "mode",
                        if a.packages {
                            l.t("查看复写链", "View conflicts")
                        } else {
                            l.t("按包查看", "By package")
                        },
                        false,
                        cx,
                        |s, _, cx| {
                            let a = &mut s.shell.analysis;
                            a.packages = !a.packages;
                            a.page = 0;
                            cx.notify()
                        },
                    ))
                    .child(muted(p, l.t("搜索 TGI 或路径", "Filter by TGI or path")))
                    .child(div().flex_1().child(Input::new(&a.filter))),
            );
        let query = val(&a.filter, cx).trim().to_lowercase();
        let matches = |s: &str| query.is_empty() || s.to_lowercase().contains(&query);
        let mut list = scroll("conflicts");
        let mut count = 0;
        for path in &r.failed {
            list = list.child(div().text_color(rgb(p.danger)).child(format!(
                "{}  {}",
                l.t("读取失败", "Failed to read"),
                path
            )))
        }
        if a.packages {
            for (i, f) in r
                .packages
                .iter()
                .enumerate()
                .filter(|(_, v)| matches(&v.path))
            {
                if count / PAGE == a.page {
                    let path = f.path.clone();
                    list = list.child(
                        item(("stat", i), false, cx, move |s, _, cx| {
                            s.browse(path.clone(), cx)
                        })
                        .child(format!(
                            "{} / {}   ·   {}",
                            f.overrides, f.entry_count, f.path
                        )),
                    )
                }
                count += 1;
            }
        } else {
            for (i, c) in r.conflicts.iter().enumerate() {
                let id = format!(
                    "{:08X}-{:08X}-{:08X}   {}",
                    c.type_id, c.group_id, c.instance_id, c.ext
                );
                if !matches(&id) && !c.chain.iter().any(|v| matches(&v.path)) {
                    continue;
                }
                if count / PAGE == a.page {
                    let mut card = panel(p).flex_none().child(heading(id));
                    for (j, v) in c.chain.iter().enumerate() {
                        let path = v.path.clone();
                        card = card.child(
                            item(
                                (SharedString::from(format!("chain-{i}")), j),
                                v.wins,
                                cx,
                                move |s, _, cx| s.browse(path.clone(), cx),
                            )
                            .child(if v.wins {
                                l.t("生效", "Active")
                            } else {
                                l.t("被覆盖", "Overridden")
                            })
                            .child(muted(p, dashboard::bytes(v.decompressed_size)))
                            .child(v.path.clone()),
                        )
                    }
                    list = list.child(card)
                }
                count += 1;
            }
        }
        out.child(pager(p, cx, a.page, count, false)).child(list)
    }
    pub(super) fn open_log(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |_| read_log(path),
            |s, data, _| {
                s.shell.analysis.log = Some(data);
                s.shell.analysis.log_page = 0
            },
        )
    }
    pub(super) fn logs_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let a = &self.shell.analysis;
        let l = self.language;
        let tools = row()
            .flex_none()
            .child(ctl(
                "stored",
                l.t("已保存事件", "Saved events"),
                a.log.is_none(),
                cx,
                |s, _, cx| {
                    s.shell.analysis.log = None;
                    s.shell.analysis.log_page = 0;
                    cx.notify()
                },
            ))
            .child(ctl(
                "read-log",
                l.t("打开日志文件", "Open log file"),
                a.log.is_some(),
                cx,
                |s, _, cx| {
                    let q = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some(s.language.t("读取日志", "Read log").into()),
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(mut paths))) = q.await
                            && let Some(path) = paths.pop()
                        {
                            let _ = this.update(cx, |s, cx| s.open_log(path, cx));
                        }
                    })
                    .detach()
                },
            ))
            .child(muted(p, l.t("筛选", "Filter")))
            .child(div().flex_1().child(Input::new(&a.log_filter)));
        let query = val(&a.log_filter, cx).trim().to_lowercase();
        let saved: Vec<_> = self
            .shell
            .desk
            .events
            .iter()
            .filter(|v| v.topic == "runtime.key_event")
            .map(|v| serde_json::to_string(v).unwrap_or_else(|_| v.message.clone()))
            .collect();
        let (path, lines) = match &a.log {
            Some((path, lines)) => (path.display().to_string(), lines),
            None => ("runtime.key_event".to_string(), &saved),
        };
        let mut rows = scroll("log-file");
        let mut count = 0;
        for (i, line) in lines
            .iter()
            .enumerate()
            .filter(|(_, v)| query.is_empty() || v.to_lowercase().contains(&query))
        {
            if count / PAGE == a.log_page {
                let text = serde_json::from_str::<serde_json::Value>(line)
                    .and_then(|v| serde_json::to_string_pretty(&v))
                    .unwrap_or_else(|_| line.clone());
                rows = rows.child(
                    panel(p)
                        .flex_none()
                        .child(row().child(muted(p, format!("#{}", i + 1))).child(ctl(
                            ("copy", i),
                            l.t("复制", "Copy"),
                            false,
                            cx,
                            {
                                let v = line.clone();
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(v.clone()))
                                }
                            },
                        )))
                        .child(div().font_family("Consolas").child(text)),
                );
            }
            count += 1
        }
        stack()
            .flex_1()
            .gap_2()
            .child(tools)
            .child(muted(p, path))
            .child(pager(p, cx, a.log_page, count, true))
            .when(count == 0, |d| {
                d.child(muted(p, l.t("还没有观测事件", "No observed events yet")))
            })
            .child(rows)
    }
}
