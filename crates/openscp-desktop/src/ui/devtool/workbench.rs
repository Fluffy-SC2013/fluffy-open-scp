//! DiagnosticWorkbench and LocalFilePicker.
use super::*;
impl Studio {
    pub(super) fn diagnostic_view(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let a = &self.shell.devtool.analysis;
        let ready = a.session.is_some() && !a.busy;
        let controls = panel(p)
            .flex_none()
            .gap_2()
            .child(heading(msg(l, "d.title")))
            .child(muted(p, msg(l, "d.hint")))
            .child(muted(p, msg(l, "d.deltaHint")))
            .child(
                row()
                    .flex_wrap()
                    .child(msg(l, "d.import"))
                    .child(command(
                        "dev-import",
                        msg(l, "d.chooseFile"),
                        !a.busy,
                        false,
                        cx,
                        |s, _, cx| s.pick_trace(0, cx),
                    ))
                    .child(muted(
                        p,
                        if a.names[0].is_empty() {
                            msg(l, "d.noFile").to_owned()
                        } else {
                            a.names[0].clone()
                        },
                    ))
                    .when(a.busy, |d| d.child(muted(p, msg(l, "d.loading"))))
                    .child(command(
                        "dev-export",
                        msg(l, "d.export"),
                        ready,
                        false,
                        cx,
                        |s, _, cx| s.export_trace(cx),
                    ))
                    .child(command(
                        "dev-clear",
                        msg(l, "d.clear"),
                        ready,
                        false,
                        cx,
                        |s, _, cx| {
                            s.shell.devtool.analysis.session = None;
                            cx.notify()
                        },
                    )),
            )
            .when_some(a.error.clone(), |d, err| {
                d.child(div().text_color(rgb(p.danger)).child(err))
            })
            .when(a.session.is_none() && a.error.is_none(), |d| {
                d.child(muted(p, msg(l, "d.empty")))
            });
        let mut list = scroll("dev-diagnostics").gap_3().child(controls);
        if let Some(session) = &a.session {
            list = list.child(self.trace_results(p, session, cx));
        }
        stack().flex_1().child(list)
    }
    pub(super) fn pick_trace(&mut self, kind: usize, cx: &mut Context<Self>) {
        let l = self.language;
        let prompt = msg(l, ["d.import", "d.importStatus", "m.import"][kind]);
        let extensions: &'static [&'static str] = match kind {
            0 => &["jsonl", "ndjson", "mfs"],
            1 => &["json"],
            _ => &["json", "jsonl", "ndjson"],
        };
        let pick = path_dialog::pick_with_extensions(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(prompt.into()),
            },
            extensions,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut files))) = pick.await
                && let Some(path) = files.pop()
            {
                let _ = this.update(cx, |s, cx| s.load_trace(kind, path, cx));
            }
        })
        .detach()
    }
    fn export_trace(&self, cx: &mut Context<Self>) {
        let Some(session) = self.shell.devtool.analysis.session.clone() else {
            return;
        };
        let save = path_dialog::save(cx, Path::new("."), Some("diagnostic-session.jsonl"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(file))) = save.await {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        std::fs::File::create(file)
                            .and_then(|f| session.write(std::io::BufWriter::new(f)))
                    })
                    .await;
                if let Err(e) = result {
                    let _ = this.update(cx, |s, cx| {
                        s.shell.devtool.analysis.error =
                            Some(format!("{} · {e}", msg(s.language, "r.exportFailed")));
                        cx.notify()
                    });
                }
            }
        })
        .detach();
    }
    fn load_trace(&mut self, kind: usize, path: PathBuf, cx: &mut Context<Self>) {
        let l = self.language;
        let d = &mut self.shell.devtool;
        if d.analysis.busy {
            return;
        }
        d.analysis.busy = true;
        d.analysis.error = None;
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        d.analysis.names[kind] = name.clone();
        enum Data {
            Trace(Session),
            Status(Value),
            Stories(Vec<Value>),
        }
        let task = cx.background_executor().spawn(async move {
            match kind {
                0 => Session::from_file(&path, l).map(Data::Trace),
                1 => trace::status(&path, l).map(Data::Status),
                _ => {
                    if path.metadata().is_ok_and(|m| m.len() > 32 * 1024 * 1024) {
                        return Err(msg(l, "m.size").to_owned());
                    }
                    let fail = || msg(l, "m.invalid").to_owned();
                    let raw = std::fs::read_to_string(path).map_err(|_| fail())?;
                    let input = raw.trim_start_matches('\u{feff}').trim();
                    let rows = if input.starts_with('[') {
                        serde_json::from_str::<Vec<Value>>(input)
                            .ok()
                            .filter(|v| v.iter().all(Value::is_object))
                            .ok_or_else(fail)?
                    } else {
                        let session = Session::parse(input, String::new());
                        if !session.invalid.is_empty() {
                            return Err(fail());
                        }
                        session.rows.into_iter().map(|v| v.raw).collect()
                    };
                    Ok(Data::Stories(rows))
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let data = task.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.devtool;
                let a = &mut d.analysis;
                a.busy = false;
                match data {
                    Ok(Data::Trace(session)) => {
                        a.session = Some(Arc::new(session));
                        a.page = 0;
                        a.details.clear();
                    }
                    Ok(Data::Status(status)) => {
                        if let Some(session) = a.session.as_mut().map(Arc::make_mut) {
                            session.status = Some(status);
                            a.page = 0;
                        }
                    }
                    Ok(Data::Stories(rows)) => {
                        d.live.frozen = Some(rows);
                        d.live.filename = name;
                        d.live.page = 0;
                        d.live.story = None;
                        d.live.step_page = 0;
                        d.live.error = None;
                    }
                    Err(e) if kind == 2 => d.live.error = Some(e),
                    Err(e) => {
                        a.error = Some(format!(
                            "{} {e}",
                            message(l, "d.fileError", &[("file", name)])
                        ))
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    fn trace_results(&self, p: Palette, session: &Session, cx: &Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.devtool;
        let a = &d.analysis;
        let query = val(&d.search, cx);
        let filtered = session.filtered(a.source, a.category, &query);
        let pages = filtered.len().div_ceil(100).max(1);
        let pairs = session
            .rows
            .iter()
            .filter(|r| r.raw["channel"] == "result" && r.pair.is_some())
            .count();
        let mut result = panel(p)
            .flex_none()
            .gap_2()
            .child(heading(msg(l, "d.results")))
            .when(
                session.rows.iter().any(|r| r.raw["idRegressed"] == true),
                |v| v.child(muted(p, msg(l, "d.idRegression"))),
            )
            .child(muted(
                p,
                format!(
                    "{} · {}",
                    session.name,
                    message(
                        l,
                        "d.stats",
                        &[
                            ("count", session.rows.len().to_string()),
                            ("invalid", session.invalid.len().to_string()),
                            ("pairs", pairs.to_string())
                        ]
                    )
                ),
            ));
        if !session.invalid.is_empty() {
            result = result.child(evidence::invalid(p, session, a, cx));
        }
        result = result.child(command(
            "dev-quality",
            msg(l, "d.captureQuality"),
            true,
            false,
            cx,
            |s, _, cx| {
                let a = &mut s.shell.devtool.analysis;
                if !a.details.remove("quality") {
                    a.details.insert("quality".into());
                }
                cx.notify()
            },
        ));
        if a.details.contains("quality") {
            result = result.child(evidence::quality(p, session, a, cx));
        }
        let mut sources = row().flex_wrap();
        for (i, key) in trace::SOURCES.iter().enumerate() {
            sources = sources.child(
                ctl(
                    ("dev-source", i),
                    msg(l, &format!("d.{key}")),
                    a.source == i,
                    cx,
                    move |s, _, cx| {
                        let a = &mut s.shell.devtool.analysis;
                        a.source = i;
                        a.page = 0;
                        cx.notify()
                    },
                )
                .debug_selector(move || format!("dev-source-{i}")),
            )
        }
        result = result.child(sources).child(
            row()
                .child(
                    div()
                        .flex_1()
                        .debug_selector(|| "dev-query".into())
                        .child(Input::new(&d.search).small()),
                )
                .child(muted(p, msg(l, "d.categoryFilter")))
                .child(menu(
                    "dev-category",
                    trace::CATEGORIES
                        .iter()
                        .map(|k| msg(l, &format!("d.category.{k}")).to_owned())
                        .collect(),
                    Some(a.category),
                    "",
                    cx,
                    |s, i, _, cx| {
                        let a = &mut s.shell.devtool.analysis;
                        a.category = i;
                        a.page = 0;
                        cx.notify()
                    },
                )),
        );
        if let Some(key) = match a.source {
            0 | 3 => Some("boundary"),
            1 => Some("resourceHint"),
            4 => Some("engineHint"),
            _ => None,
        } {
            result = result.child(muted(p, msg(l, &format!("d.{key}"))))
        }
        result = result
            .child(
                row()
                    .child(
                        div()
                            .debug_selector(|| "dev-marker".into())
                            .flex_1()
                            .child(Input::new(&d.marker).small())
                            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, w, cx| {
                                if ev.keystroke.key == "enter" {
                                    s.add_marker(w, cx);
                                    cx.stop_propagation()
                                }
                            })),
                    )
                    .child(command(
                        "dev-mark",
                        msg(l, "d.addMarker"),
                        !a.busy && !val(&d.marker, cx).trim().is_empty(),
                        false,
                        cx,
                        |s, w, cx| s.add_marker(w, cx),
                    )),
            )
            .child(muted(p, msg(l, "d.markerHint")));
        for &i in filtered.iter().skip(100 * a.page).take(100) {
            let r = &session.rows[i];
            let seq = r
                .raw
                .get("sequence")
                .map(string)
                .unwrap_or_else(|| i.to_string());
            result = result.child(
                panel(p)
                    .flex_none()
                    .gap_1()
                    .child(heading(format!(
                        "{} · {} · #{seq}    {}",
                        msg(l, &format!("d.{}", r.source)),
                        r.stage,
                        msg(l, &format!("d.category.{}", r.category))
                    )))
                    .child(evidence::fields(p, session, i, a, &query, cx)),
            );
        }
        result.child(
            row()
                .justify_center()
                .child(command(
                    "dev-prev",
                    msg(l, "d.previous"),
                    a.page > 0,
                    false,
                    cx,
                    |s, _, cx| {
                        s.shell.devtool.analysis.page -= 1;
                        cx.notify()
                    },
                ))
                .child(message(
                    l,
                    "d.page",
                    &[
                        ("page", (a.page + 1).to_string()),
                        ("total", pages.to_string()),
                        ("count", filtered.len().to_string()),
                    ],
                ))
                .child(command(
                    "dev-next",
                    msg(l, "d.next"),
                    a.page + 1 < pages,
                    false,
                    cx,
                    |s, _, cx| {
                        s.shell.devtool.analysis.page += 1;
                        cx.notify()
                    },
                )),
        )
    }
    pub(super) fn add_marker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let d = &mut self.shell.devtool;
        let a = &mut d.analysis;
        let v = val(&d.marker, cx);
        if a.busy || v.trim().is_empty() {
            return;
        }
        if let Some(s) = a.session.as_mut().map(Arc::make_mut) {
            s.mark(&v);
            a.page = 0;
            a.source = 5;
            d.marker.update(cx, |v, cx| v.set_value("", w, cx));
            cx.notify()
        }
    }
}
