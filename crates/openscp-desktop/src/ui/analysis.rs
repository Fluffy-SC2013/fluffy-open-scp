use super::*;
use service::overrides::{OverrideScanRequest, OverrideScanResponse, override_scan};
use std::io::Read;
pub(super) struct Analysis {
    pub game: Entity<InputState>,
    extra: Entity<InputState>,
    initial: Option<String>,
    picked: Option<(bool, String)>,
    pub scanning: bool,
    error: Option<String>,
    expanded: std::collections::HashSet<usize>,
    matches: Vec<usize>,
    initialized: bool,
    pub report: Option<OverrideScanResponse>,
    filter: Entity<InputState>,
    page: usize,
    packages: bool,
    log_filter: Entity<InputState>,
    pub log: Option<(PathBuf, Arc<Vec<String>>)>,
    saved: Arc<Vec<String>>,
    log_matches: Vec<usize>,
    selected_line: Option<usize>,
    log_generation: u64,
    filtering: bool,
    log_page: usize,
}
impl Analysis {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let filter = field(w, cx, "");
        let log_filter = field(w, cx, "");
        cx.subscribe(
            &filter,
            |s, _, _: &gpui_component::input::InputEvent, cx| {
                s.shell.analysis.reindex(cx);
                cx.notify()
            },
        )
        .detach();
        cx.subscribe(
            &log_filter,
            |s, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    s.shell.analysis.filter_logs(cx);
                }
            },
        )
        .detach();
        Self {
            game: field(w, cx, ""),
            extra: field(w, cx, ""),
            initial: None,
            picked: None,
            scanning: false,
            error: None,
            expanded: Default::default(),
            matches: vec![],
            initialized: false,
            report: None,
            filter,
            page: 0,
            packages: false,
            log_filter,
            log: None,
            saved: Default::default(),
            log_matches: vec![],
            selected_line: None,
            log_generation: 0,
            filtering: false,
            log_page: 0,
        }
    }
    pub(super) fn set_saved_events(
        &mut self,
        events: &[service::ActivityEvent],
        cx: &mut Context<Studio>,
    ) {
        self.saved = Arc::new(
            events
                .iter()
                .filter(|v| v.topic == "runtime.key_event")
                .map(|v| serde_json::to_string(v).unwrap_or_else(|_| v.message.clone()))
                .collect(),
        );
        if self.log.is_none() {
            self.filter_logs(cx)
        }
    }
    fn lines(&self) -> &Arc<Vec<String>> {
        self.log.as_ref().map(|v| &v.1).unwrap_or(&self.saved)
    }
    // A 32 MiB JSONL log should not be normalized or parsed on every hover.
    fn filter_logs(&mut self, cx: &mut Context<Studio>) {
        self.log_page = 0;
        self.selected_line = None;
        self.log_generation += 1;
        let generation = self.log_generation;
        let query = val(&self.log_filter, cx).trim().to_lowercase();
        self.log_matches.clear();
        self.filtering = !query.is_empty();
        cx.notify();
        if !self.filtering {
            return;
        }
        let lines = self.lines().clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            if this.update(cx, |s, _| s.shell.analysis.log_generation).ok() != Some(generation) {
                return;
            }
            let found = cx
                .background_executor()
                .spawn(async move {
                    lines
                        .iter()
                        .enumerate()
                        .filter_map(|(idx, line)| {
                            line.to_lowercase().contains(&query).then_some(idx)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let a = &mut s.shell.analysis;
                if a.log_generation == generation {
                    a.log_matches = found;
                    a.filtering = false;
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn reindex(&mut self, cx: &App) {
        self.page = 0;
        let q = val(&self.filter, cx).trim().to_lowercase();
        self.matches.clear();
        let Some(r) = &self.report else { return };
        if self.packages {
            self.matches
                .extend(r.packages.iter().enumerate().filter_map(|(i, f)| {
                    (q.is_empty() || f.path.to_lowercase().contains(&q)).then_some(i)
                }));
        } else {
            self.matches
                .extend(r.conflicts.iter().enumerate().filter_map(|(i, c)| {
                    (q.is_empty()
                        || c.ext.to_lowercase().contains(&q)
                        || format!("{:08x}:{:08x}:{:08x}", c.type_id, c.group_id, c.instance_id)
                            .contains(&q)
                        || c.chain.iter().any(|v| v.path.to_lowercase().contains(&q)))
                    .then_some(i)
                }));
        }
    }
}
fn split_roots(game: &str, extras: &str) -> Vec<String> {
    std::iter::once(game)
        .chain(extras.split(';'))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .collect()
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
            |s, p, cx| {
                let a = &mut s.shell.analysis;
                a.initialized = true;
                if val(&a.game, cx).is_empty()
                    && let Some(path) = p.game_data_path.filter(|v| !v.is_empty())
                {
                    a.initial = Some(path);
                }
            },
        )
    }
    pub(super) fn mount_override_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.shell.analysis.initial.take() {
            self.shell
                .analysis
                .game
                .update(cx, |input, cx| input.set_value(path, w, cx));
            self.scan_overrides(cx)
        }
    }
    fn pick_override_folder(&self, extra: bool, cx: &mut Context<Self>) {
        let l = self.language;
        let prompt = if extra {
            l.t("添加 mod 目录", "Add mod folder")
        } else {
            l.t("选择 SimCityData 文件夹", "Select SimCityData folder")
        };
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: extra,
            prompt: Some(prompt.into()),
        });
        let owner = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = pick.await {
                let _ = owner.update(cx, |s, cx| {
                    let a = &mut s.shell.analysis;
                    let mut roots = if extra {
                        split_roots("", &val(&a.extra, cx))
                    } else {
                        vec![]
                    };
                    for path in paths {
                        let path = path.display().to_string();
                        if !roots.iter().any(|v| v.eq_ignore_ascii_case(&path)) {
                            roots.push(path)
                        }
                    }
                    a.picked = Some((extra, roots.join(";")));
                    cx.notify()
                });
            }
        })
        .detach()
    }
    pub(super) fn mount_picked_root(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.shell.analysis;
        if let Some((extra, text)) = a.picked.take() {
            let target = if extra { &a.extra } else { &a.game };
            target.update(cx, |v, cx| v.set_value(text, w, cx));
        }
    }
    pub(super) fn scan_overrides(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let a = &mut self.shell.analysis;
        let roots = split_roots(&val(&a.game, cx), &val(&a.extra, cx));
        if a.scanning || roots.is_empty() {
            return;
        }
        a.scanning = true;
        a.error = None;
        let task = cx.background_executor().spawn(async move {
            app.block_on(override_scan(app.handle(), OverrideScanRequest { roots }))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let a = &mut s.shell.analysis;
                a.scanning = false;
                match result {
                    Ok(report) => {
                        a.report = Some(report);
                        a.expanded.clear();
                        a.reindex(cx);
                    }
                    Err(e) => a.error = Some(error_text(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn override_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let a = &self.shell.analysis;
        let l = p.language;
        let field = |extra: bool| {
            let (title, input) = if extra {
                (
                    l.t(
                        "附加 mod 目录（分号分隔，按加载顺序）",
                        "Additional mod folders (semicolon-separated, in load order)",
                    ),
                    &a.extra,
                )
            } else {
                (l.t("SimCityData 文件夹", "SimCityData folder"), &a.game)
            };
            stack().gap_1().flex_1().child(muted(p, title)).child(
                row()
                    .gap_1()
                    .child(div().min_w_0().flex_1().child(Input::new(input)))
                    .child(
                        row()
                            .id(if extra { "pick-extra" } else { "pick-game" })
                            .size(px(30.))
                            .justify_center()
                            .cursor_pointer()
                            .rounded(px(3.))
                            .border_1()
                            .border_color(rgb(p.line))
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(title).build(w, cx)
                            })
                            .child(
                                Icon::default()
                                    .path(if extra {
                                        "lucide/FolderPlus.svg"
                                    } else {
                                        "lucide/FolderOpen.svg"
                                    })
                                    .size(px(16.)),
                            )
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.pick_override_folder(extra, cx)),
                            ),
                    ),
            )
        };
        let no_dirs = val(&a.extra, cx).trim().is_empty() && val(&a.game, cx).trim().is_empty();
        let paths = row()
            .items_end()
            .gap(px(12.))
            .child(field(false))
            .child(field(true))
            .child(
                ctl(
                    "scan",
                    if a.scanning {
                        l.t("扫描中…", "Scanning…")
                    } else {
                        l.t("运行扫描", "Run scan")
                    },
                    true,
                    cx,
                    |s, _, cx| s.scan_overrides(cx),
                )
                .when(no_dirs || a.scanning, |d| d.opacity(0.55).cursor_default()),
            );
        let mut page=stack().flex_1().px(px(16.)).py(px(12.)).gap(px(20.))
            .child(row().id("back-studio").cursor_pointer().text_color(rgb(p.muted)).text_size(px(12.)).hover(move|d|d.text_color(rgb(p.ink)))
                .child(Icon::default().path("lucide/ArrowLeft.svg").size(px(14.))).child(l.t("返回开发工作台","Back to studio"))
                .on_click(cx.listener(|s,_,w,cx|s.go(Page::Projects,w,cx))))
            .child(row().gap(px(16.)).child(row().size(px(44.)).bg(rgb(p.surface)).rounded(px(4.)).border_1().border_color(rgb(p.line)).justify_center()
                .child(Icon::default().path("lucide/Shield.svg").size(px(20.)).text_color(rgb(p.brand))))
                .child(stack().child(heading(Page::Overrides.title(l)).text_size(px(18.)))
                    .child(muted(p,l.t("按加载顺序检测 package 中重复的 TGI 和最终生效的资源。","Find duplicate TGIs and the winning resource in package load order.")))))
            .child(panel(p).flex_none().child(paths));
        if let Some(e) = a.error.clone() {
            page = page.child(div().text_color(rgb(p.danger)).child(e))
        }
        if a.scanning {
            return page.child(muted(
                p,
                l.t("正在扫描资源包索引…", "Scanning package indexes…"),
            ));
        }
        let Some(report) = &a.report else { return page };
        let v = &report.stats;
        let stats = [
            (v.packages, l.t("扫描的 package", "Packages scanned")),
            (v.entries, l.t("资源总数", "Total resources")),
            (v.duplicated_tgis, l.t("重复 TGI", "Duplicate TGIs")),
            (
                v.overridden_entries,
                l.t("被覆盖条目", "Overridden entries"),
            ),
        ];
        page = page.child(row().gap_3().children(stats.into_iter().map(|(n, t)| {
            panel(p)
                .flex_1()
                .gap_1()
                .child(
                    heading(dashboard::number(n))
                        .text_size(px(24.))
                        .line_height(px(30.)),
                )
                .child(muted(p, t))
        })));
        if !report.failed.is_empty() {
            page = page.child(
                muted(
                    p,
                    format!(
                        "{} · {}",
                        l.t("无法读取的目录", "Unreadable folders"),
                        report.failed.join("; ")
                    ),
                )
                .text_color(rgb(p.danger)),
            )
        }
        let title = if a.packages {
            l.t("资源包", "Packages")
        } else {
            l.t("覆盖冲突", "Conflicts")
        };
        let header = row()
            .flex_none()
            .child(heading(title))
            .child(
                muted(p, a.matches.len().to_string())
                    .rounded_full()
                    .bg(rgb(p.hover))
                    .px_2(),
            )
            .child(div().flex_1())
            .child(ctl(
                "mode",
                if a.packages {
                    l.t("查看复写链", "Conflicts")
                } else {
                    l.t("按包查看", "By package")
                },
                false,
                cx,
                |s, _, cx| {
                    let a = &mut s.shell.analysis;
                    a.packages = !a.packages;
                    a.reindex(cx);
                    cx.notify()
                },
            ))
            .child(muted(
                p,
                l.t("筛选 TGI、类型或包名", "Filter by TGI, type or package"),
            ))
            .child(div().w(px(190.)).child(Input::new(&a.filter)));
        let mut rows = scroll("conflicts").gap_0();
        for &i in a.matches.iter().skip(a.page * PAGE).take(PAGE) {
            if a.packages {
                let f = &report.packages[i];
                let path = f.path.clone();
                rows = rows.child(
                    item(("package-stat", i), false, cx, move |s, _, cx| {
                        s.browse(path.clone(), cx)
                    })
                    .child(format!(
                        "{} / {}   ·   {}",
                        f.overrides, f.entry_count, f.path
                    )),
                );
                continue;
            }
            let c = &report.conflicts[i];
            let expanded = a.expanded.contains(&i);
            rows = rows.child(
                item(("expand", i), false, cx, move |s, _, cx| {
                    let set = &mut s.shell.analysis.expanded;
                    if !set.remove(&i) {
                        set.insert(i);
                    }
                    cx.notify()
                })
                .h(px(36.))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(
                    Icon::new(if expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(px(14.)),
                )
                .child(
                    div()
                        .w(px(100.))
                        .text_color(rgb(p.brand))
                        .child(c.ext.clone()),
                )
                .child(div().flex_1().font_family("Consolas").child(format!(
                    "{:08X}:{:08X}:{:08X}",
                    c.type_id, c.group_id, c.instance_id
                )))
                .child(muted(
                    p,
                    format!("{} {}", c.chain.len(), l.t("个版本", "versions")),
                )),
            );
            if expanded {
                for (j, v) in c.chain.iter().enumerate() {
                    let path = v.path.clone();
                    rows = rows.child(
                        item(
                            (SharedString::from(format!("chain-{i}")), j),
                            v.wins,
                            cx,
                            move |s, _, cx| s.browse(path.clone(), cx),
                        )
                        .pl(px(30.))
                        .child(muted(p, (j + 1).to_string()))
                        .child(div().flex_1().truncate().child(v.name.clone()))
                        .child(muted(p, dashboard::bytes(v.decompressed_size)))
                        .when(v.wins, |d| d.child(l.t("生效", "Winner"))),
                    )
                }
            }
        }
        if a.matches.is_empty() {
            rows =
                rows.child(muted(p, l.t("没有符合条件的覆盖冲突", "No matching conflicts")).py_3())
        }
        page.child(
            panel(p)
                .flex_1()
                .child(header)
                .child(rows)
                .when(a.matches.len() > PAGE, |d| {
                    d.child(pager(p, cx, a.page, a.matches.len(), false))
                }),
        )
    }
    pub(super) fn open_log(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |_| read_log(path),
            |s, (path, lines), cx| {
                s.shell.analysis.log = Some((path, Arc::new(lines)));
                s.shell.analysis.filter_logs(cx)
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
                    s.shell.analysis.filter_logs(cx)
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
        let filtered = !val(&a.log_filter, cx).trim().is_empty();
        let lines = a.lines();
        let count = if filtered {
            a.log_matches.len()
        } else {
            lines.len()
        };
        let source = if let Some((path, _)) = &a.log {
            path.display().to_string()
        } else {
            l.t("已保存的游戏事件", "Saved game events").to_owned()
        };
        let mut list = scroll("log-file").gap_0();
        let mut selected = None;
        for i in a.log_page * PAGE..count.min((a.log_page + 1) * PAGE) {
            let idx = if filtered { a.log_matches[i] } else { i };
            let line = &lines[idx];
            let current = a.selected_line == Some(idx);
            if current {
                selected = Some((idx, line));
            }
            list = list.child(
                item(("log-line", idx), current, cx, move |s, _, cx| {
                    s.shell.analysis.selected_line = Some(idx);
                    cx.notify()
                })
                .child(muted(p, format!("#{}", idx + 1)).w(px(55.)).flex_none())
                .child(
                    div()
                        .flex_1()
                        .font_family("Consolas")
                        .truncate()
                        .child(line.chars().take(240).collect::<String>()),
                ),
            );
        }
        let mut details = panel(p)
            .flex_1()
            .child(heading(l.t("事件详情", "Event details")));
        if let Some((idx, line)) = selected {
            let text = serde_json::from_str::<serde_json::Value>(line)
                .and_then(|v| serde_json::to_string_pretty(&v))
                .unwrap_or_else(|_| line.clone());
            let raw = lines.clone();
            details = details
                .child(row().child(muted(p, format!("#{}", idx + 1))).child(ctl(
                    "copy-log",
                    l.t("复制原文", "Copy raw event"),
                    false,
                    cx,
                    move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(raw[idx].clone()))
                    },
                )))
                .child(scroll("log-detail").child(div().font_family("Consolas").child(text)));
        } else {
            details = details.child(muted(
                p,
                l.t(
                    "选择一条事件查看原始记录。",
                    "Select an event to inspect its contents.",
                ),
            ));
        }
        let view = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                panel(p)
                    .flex_1()
                    .child(pager(p, cx, a.log_page, count, true))
                    .child(list),
            )
            .child(details);
        stack()
            .flex_1()
            .gap_3()
            .child(tools)
            .child(
                row()
                    .child(Icon::default().path("lucide/Activity.svg").size(px(16.)))
                    .child(muted(p, source).truncate()),
            )
            .when(count == 0, |d| {
                d.child(
                    panel(p)
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::default()
                                .path("lucide/Terminal.svg")
                                .size(px(24.))
                                .text_color(rgb(p.muted)),
                        )
                        .child(heading(if a.filtering {
                            l.t("筛选中…", "Filtering…")
                        } else if filtered {
                            l.t("无匹配事件", "No matching events")
                        } else {
                            l.t("还没有观测事件", "No observed events yet")
                        }))
                        .child(muted(
                            p,
                            l.t(
                                "打开已有的 JSONL 或文本日志，检查事件和原始数据。",
                                "Open a saved JSONL or text log to inspect events and raw data.",
                            ),
                        )),
                )
            })
            .when(count > 0, |d| d.child(view))
    }
}
