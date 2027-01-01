use super::*;
use std::io::Read;
pub(super) struct Analysis {
    log_filter: Entity<InputState>,
    pub(super) units: Vec<u32>,
    pub(super) picker: Option<&'static str>,
    pub(super) inventory: workbench::capture::Inventory,
    sample_cache: Option<(std::sync::Weak<Vec<String>>, Vec<u32>)>,
    pub(super) metric: &'static str,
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
        let log_filter = field(w, cx, "");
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
            log_filter,
            units: Vec::new(),
            picker: None,
            inventory: Default::default(),
            sample_cache: None,
            metric: "",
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
        self.units.clear();
        self.metric = "";
        self.saved = Arc::new(
            events
                .iter()
                .filter(|v| v.topic == "runtime.key_event")
                .map(|v| serde_json::to_string(v).unwrap_or_else(|_| v.message.clone()))
                .collect(),
        );
        self.filter_logs(cx)
    }
    fn lines(&self) -> &Arc<Vec<String>> {
        self.log.as_ref().map(|v| &v.1).unwrap_or(&self.saved)
    }
    // A 32 MiB JSONL log should not be normalized or parsed on every hover.
    pub(super) fn filter_logs(&mut self, cx: &mut Context<Studio>) {
        self.log_page = 0;
        self.picker = None;
        if !self.sample_cache.as_ref().is_some_and(|(last, ids)| {
            ids == &self.units && std::ptr::eq(last.as_ptr(), Arc::as_ptr(self.lines()))
        }) {
            self.sample_cache = Some((Arc::downgrade(self.lines()), self.units.clone()));
            self.inventory = workbench::capture::Inventory::read(self.lines(), &self.units);
        }
        self.selected_line = None;
        self.log_generation += 1;
        let generation = self.log_generation;
        let query = val(&self.log_filter, cx).trim().to_lowercase();
        self.log_matches.clear();
        let metric = self.metric.to_ascii_lowercase();
        let ids = self
            .units
            .iter()
            .map(|x| (format!("{x:08x}"), x.to_string()))
            .collect::<Vec<_>>();
        self.filtering = !query.is_empty() || !ids.is_empty() || !metric.is_empty();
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
                            let line = line.to_lowercase();
                            (line.contains(&query)
                                && line.contains(&metric)
                                && (ids.is_empty()
                                    || ids.iter().any(|(hex, num)| {
                                        line.contains(hex)
                                            || line
                                                .split(|c: char| !c.is_ascii_digit())
                                                .any(|v| v == num)
                                    })))
                            .then_some(idx)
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
}
const PAGE: usize = 40;
fn pager(p: Palette, cx: &Context<Studio>, page: usize, count: usize) -> Div {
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
                    a.log_page = page - 1;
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
                    a.log_page = page + 1;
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
    pub(super) fn open_log(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.read_service(
            cx,
            move |_| read_log(path),
            |s, (path, lines), cx| {
                s.shell.analysis.log = Some((path, Arc::new(lines)));
                s.shell.analysis.filter_logs(cx)
            },
        )
    }
    fn export_log(&mut self, cx: &mut Context<Self>) {
        let data = &self.shell.analysis;
        let filtered = !val(&data.log_filter, cx).trim().is_empty()
            || !data.units.is_empty()
            || !data.metric.is_empty();
        if data.filtering {
            return;
        }
        let indices = filtered.then(|| data.log_matches.clone());
        let lines = data.lines().clone();
        let folder = data
            .log
            .as_ref()
            .and_then(|(p, _)| p.parent().map(|p| p.to_owned()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let prompt = crate::ui::path_dialog::save(cx, &folder, Some("OpenSCP.jsonl"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let task = cx.background_executor().spawn(async move {
                use std::io::Write;
                let mut file = std::io::BufWriter::new(std::fs::File::create(&path)?);
                if let Some(indices) = indices {
                    for i in indices {
                        if let Some(text) = lines.get(i) {
                            writeln!(file, "{text}")?;
                        }
                    }
                } else {
                    for text in lines.iter() {
                        writeln!(file, "{text}")?;
                    }
                }
                file.flush()
            });
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(()) => s.toast(toast::Notice::Success("已导出日志", "Log exported"), cx),
                    Err(e) => s.failed = Some(e.to_string()),
                }
                cx.notify()
            });
        })
        .detach();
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
                    let q = crate::ui::path_dialog::pick(
                        cx,
                        PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some(s.language.t("读取日志", "Read log").into()),
                        },
                    );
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
        let filtered = !val(&a.log_filter, cx).trim().is_empty()
            || !a.units.is_empty()
            || !a.metric.is_empty();
        let lines = a.lines();
        let count = if filtered {
            a.log_matches.len()
        } else {
            lines.len()
        };
        let source = || {
            if let Some((path, _)) = &a.log {
                path_text(p, "log-source-path", &path.to_string_lossy())
                    .text_color(rgb(p.muted))
                    .into_any_element()
            } else {
                muted(p, l.t("已保存的游戏事件", "Saved game events"))
                    .truncate()
                    .flex_1()
                    .into_any_element()
            }
        };
        let mut list = scroll("log-file").gap_0();
        let project = self.repo_active();
        let console = if p.dark { 0x090a0c } else { p.surface };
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
        if project {
            let mut logs = stack().flex_1().gap_2().bg(rgb(console)).p_3().child(
                row()
                    .flex_none()
                    .gap_2()
                    .child(Icon::default().path("lucide/Terminal.svg").size(px(15.)))
                    .child(source())
                    .child(muted(p, format!("{count} {}", l.t("条记录", "records"))))
                    .when(count > 0, |d| {
                        d.child(ctl(
                            "export-log",
                            l.t("导出日志", "Export log"),
                            false,
                            cx,
                            |s, _, cx| s.export_log(cx),
                        ))
                    }),
            );
            if count == 0 {
                return stack()
                    .flex_1()
                    .gap_2()
                    .child(tools)
                    .child(logs.child(muted(
                        p,
                        if a.filtering {
                            l.t("筛选中…", "Filtering…")
                        } else if filtered {
                            l.t("无匹配事件", "No matching events")
                        } else {
                            l.t(
                                "打开已有的日志文件后，记录会出现在这里。",
                                "Open an existing log to see its records here.",
                            )
                        },
                    )));
            }
            logs = logs.child(pager(p, cx, a.log_page, count)).child(list);
            return stack().flex_1().gap_2().child(tools).child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(logs)
                    .when(selected.is_some(), |d| d.child(details)),
            );
        }
        let view = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                panel(p)
                    .flex_1()
                    .child(pager(p, cx, a.log_page, count))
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
                    .child(source()),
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
