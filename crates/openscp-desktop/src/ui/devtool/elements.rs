//! ElementsPanel and ElementTreeNode.
use super::*;
impl Studio {
    pub(super) fn element_view(&self, p: Palette, w: &Window, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let d = &self.shell.devtool;
        let e = &d.elements;
        let locked = d.live.status["running"] == true;
        let title = if e.connected {
            "e.disconnect"
        } else {
            "e.connect"
        };
        let toolbar = row()
            .w_full()
            .flex_none()
            .flex_wrap()
            .gap(px(10.))
            .px(px(10.))
            .py(px(6.))
            .bg(rgb(if p.dark { 0x192642 } else { p.side }))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(tool(
                "dev-pick",
                "MousePointer2",
                msg(l, "e.pick"),
                e.image.is_some() || (e.connected && e.frame.is_some()),
                e.picking,
                p,
                cx,
                |s, _, cx| s.toggle_pick(cx),
            ))
            .child(row().gap_1().child(d.process(false, l, cx)).child(tool(
                "dev-scan",
                "ScanLine",
                msg(l, "r.scan"),
                !locked,
                false,
                p,
                cx,
                |s, _, cx| s.activate_devtool(cx),
            )))
            .child(tool(
                "dev-profile-import",
                "FolderInput",
                msg(l, "e.importCapture"),
                !e.busy,
                false,
                p,
                cx,
                |s, _, cx| s.import_capture(cx),
            ))
            .child(tool(
                "dev-connect",
                "Monitor",
                msg(l, title),
                d.pid.is_some() && !e.busy,
                e.connected,
                p,
                cx,
                |s, _, cx| s.connect_elements(cx),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(140.))
                    .debug_selector(|| "dev-element-query".into())
                    .child(
                        Input::new(&d.query)
                            .small()
                            .h(px(30.))
                            .prefix(pictogram("Search", 14.)),
                    ),
            )
            .child(
                command(
                    "dev-snapshot",
                    msg(l, if e.busy { "e.loading" } else { "e.refresh" }),
                    d.pid.is_some() && !e.busy,
                    false,
                    cx,
                    |s, _, cx| s.snapshot(true, cx),
                )
                .child(pictogram("RefreshCw", 14.))
                .flex_row_reverse(),
            );
        let height = f32::from(w.viewport_size().height);
        let mut panel = stack()
            .flex_none()
            .min_h(px(height * 0.65))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(crate::ui::control_radius())
            .overflow_hidden()
            .child(toolbar);
        if let Some((key, err)) = &e.error {
            panel = panel.child(
                div()
                    .p_2()
                    .text_color(rgb(p.danger))
                    .child(format!("{} · {err}", msg(l, key))),
            )
        }
        if e.frame.as_ref().is_some_and(|f| f["truncated"] == true) {
            panel = panel.child(muted(p, msg(l, "e.partial")).p_2())
        }
        if e.frame.is_none() {
            panel = panel.child(
                row()
                    .h(px(height * 0.55))
                    .justify_center()
                    .text_color(rgb(p.muted))
                    .debug_selector(|| "dev-element-empty".into())
                    .child(msg(
                        l,
                        if d.pid.is_some() {
                            "e.empty"
                        } else {
                            "e.choose"
                        },
                    )),
            )
        } else {
            panel = panel.child(self.element_split(p, w, cx));
        }
        stack()
            .flex_1()
            .child(scroll("dev-elements-page").child(panel))
    }
    pub(in crate::ui::shell) fn devtool_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.shell.page != Page::Runtime || self.shell.devtool.network {
            return false;
        }
        let key = &event.keystroke;
        let d = &mut self.shell.devtool;
        if key.key == "escape" && (d.elements.picking || d.elements.hovered.is_some()) {
            d.elements.picking = false;
            d.elements.hovered = None;
            d.elements.control(d.pid, "clear", None);
        } else if key.modifiers.control && key.modifiers.shift && key.key.eq_ignore_ascii_case("c")
        {
            self.toggle_pick(cx)
        } else if matches!(key.key.as_str(), "left" | "right")
            && !gpui_component::WindowExt::has_focused_input(w, cx)
            && let Some(i) = d.elements.selected
        {
            if key.key == "left" {
                d.elements.expanded.remove(&i);
            } else {
                d.elements.expanded.insert(i);
            }
        } else {
            return false;
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
        true
    }
}
#[cfg(all(feature = "shell-smoke", debug_assertions))]
impl Studio {
    pub(in crate::ui::shell) fn smoke_devtool(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Runtime, w, cx);
        let mode = std::env::var("OPENSCP_SMOKE_DEVTOOL").unwrap_or_default();
        self.shell.devtool.network = matches!(
            mode.as_str(),
            "network" | "static" | "trace" | "stories" | "detail"
        );
        self.shell.devtool.offline = matches!(mode.as_str(), "static" | "trace" | "detail");
        let d = &mut self.shell.devtool;
        match mode.as_str() {
            "trace" | "detail" => {
                if mode == "detail" {
                    d.analysis.details.insert("raw-0".into());
                }
                d.analysis.session = Some(Arc::new(checks::fixture()));
                d.analysis.names[0] = "trace.jsonl".into();
            }
            "dom" => {
                d.elements.accept(Some(checks::dom()), None);
                d.elements.reveal = Some(2);
            }
            "stories" => {
                let mut rows: Vec<_> = checks::fixture()
                    .rows
                    .into_iter()
                    .enumerate()
                    .map(|(i, e)| {
                        let mut raw = e.raw;
                        raw["sequence"] = json!(i);
                        raw["gameClockSeconds"] = json!(i * 900);
                        raw
                    })
                    .collect();
                d.live.history = std::mem::take(&mut rows);
            }
            "english" => self.change_language(cx),
            _ => {}
        }
        eprintln!("DEVTOOL READY {mode}");
        cx.notify();
    }
}

impl Elements {
    pub(super) fn accept(&mut self, frame: Option<Value>, image: Option<Arc<gpui::Image>>) {
        self.busy = false;
        self.image = image;
        self.frame = frame;
        self.selected = None;
        self.hovered = None;
        self.picking = false;
        self.error = None;
        self.nodes.clear();
        self.children.clear();
        self.by_id.clear();
        self.expanded.clear();
        let Some(frame) = &self.frame else { return };
        let boxes = frame["boxes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let bounds: HashMap<_, _> = boxes
            .iter()
            .filter_map(|v| Some((v["i"].as_i64()?, v)))
            .collect();
        for n in frame["nodes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(boxes)
        {
            let Some(id) = n["i"].as_i64() else { continue };
            if id < 0 || self.by_id.contains_key(&id) {
                continue;
            }
            let mut v = n.clone();
            if let Some(b) = bounds.get(&id).and_then(|b| b.as_object()) {
                v.as_object_mut().unwrap().extend(b.clone());
            }
            self.by_id.insert(id, self.nodes.len());
            self.nodes.push(v);
        }
        for (i, n) in self.nodes.iter().enumerate() {
            let id = n["i"].as_i64().unwrap();
            let parent = n["parent"]
                .as_i64()
                .filter(|k| *k < id && self.by_id.contains_key(k))
                .unwrap_or(-1);
            self.children.entry(parent).or_default().push(i)
        }
    }
    pub(super) fn visible(&self, q: &str) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let mut stack = vec![];
        if q.is_empty() {
            stack.extend(
                self.children
                    .get(&-1)
                    .into_iter()
                    .flatten()
                    .rev()
                    .map(|&i| (i, 0)),
            )
        } else {
            let q = q.to_lowercase();
            stack.extend(
                self.nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| {
                        ["tag", "id", "text", "classes"]
                            .iter()
                            .any(|k| text(v, k).to_lowercase().contains(&q))
                    })
                    .take(200)
                    .map(|(i, _)| (i, 0)),
            );
            stack.reverse();
        }
        let mut shown = HashSet::new();
        while let Some((index, depth)) = stack.pop() {
            if !shown.insert(index) {
                continue;
            }
            out.push((index, depth));
            if self.expanded.contains(&index) {
                let id = self.nodes[index]["i"].as_i64().unwrap();
                stack.extend(
                    self.children
                        .get(&id)
                        .into_iter()
                        .flatten()
                        .rev()
                        .map(|&i| (i, depth + 1)),
                )
            }
        }
        out
    }
    pub(super) fn control(&mut self, pid: Option<u32>, action: &str, node: Option<usize>) {
        if !self.connected {
            return;
        }
        if let (Some(pid), Some(frame)) = (pid, &self.frame)
            && let Err(e) = bridge::devtool_control(
                &self.bridge,
                pid,
                action.into(),
                node.and_then(|i| self.nodes.get(i)?["i"].as_u64()),
                frame["sequence"].as_u64(),
                frame["time"].as_u64(),
            )
        {
            self.error = Some(("e.bridgeError", error_text(e)));
        }
    }
}
pub(super) fn shot(a: &Services, pid: u32) -> Result<Arc<gpui::Image>, CommandError> {
    let frame = a.block_on(observer::observer_frame(pid))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(frame.data_base64)
        .map_err(support::invalid)?;
    Ok(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes,
    )))
}
impl Studio {
    fn import_capture(&mut self, cx: &mut Context<Self>) {
        let pick = path_dialog::pick(
            cx,
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(msg(self.language, "e.importCapture").into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let Ok(Some((app, state, epoch))) = this.update(cx, |s, cx| {
                if s.shell.page != Page::Runtime {
                    return None;
                }
                let d = &mut s.shell.devtool;
                if let Some(pid) = d.pid {
                    let _ =
                        bridge::devtool_disconnect(&d.elements.bridge, &d.elements.receiver, pid);
                }
                let e = &mut d.elements;
                e.epoch += 1;
                e.session = None;
                e.busy = true;
                e.connected = false;
                e.picking = false;
                cx.notify();
                Some((
                    s.shell.services.as_ref()?.handle(),
                    e.receiver.clone(),
                    e.epoch,
                ))
            }) else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    runtime::devtool_import_capture(app, &state, path.display().to_string())
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let e = &mut s.shell.devtool.elements;
                if e.epoch == epoch {
                    e.busy = false;
                    e.error = result.err().map(|e| ("e.bridgeError", error_text(e)));
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn toggle_pick(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.shell.devtool;
        let e = &mut d.elements;
        if e.connected && e.frame.is_some() {
            e.control(d.pid, "pick", None)
        } else if e.image.is_some() {
            e.picking = !e.picking;
        }
        cx.notify()
    }
    fn snapshot(&mut self, image: bool, cx: &mut Context<Self>) {
        let d = &mut self.shell.devtool;
        let e = &mut d.elements;
        let (Some(pid), Some(a)) = (d.pid, self.shell.services.clone()) else {
            return;
        };
        if self.smoke {
            return;
        }
        e.busy = true;
        e.error = None;
        e.epoch += 1;
        let epoch = e.epoch;
        let receiver = e.receiver.clone();
        let task = cx.background_executor().spawn(async move {
            let frame = api::devtool_elements(&a.handle(), &receiver, pid)?;
            let photo = if image { Some(shot(&a, pid)) } else { None };
            Ok::<_, CommandError>((frame, photo))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let e = &mut s.shell.devtool.elements;
                if e.epoch != epoch {
                    return;
                }
                e.busy = false;
                match result {
                    Ok((frame, photo)) => match photo.transpose() {
                        Ok(image) => e.accept(frame, image),
                        Err(err) => {
                            e.accept(frame, None);
                            e.error = Some(("e.readError", error_text(err)));
                        }
                    },
                    Err(err) => e.error = Some(("e.readError", error_text(err))),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    fn connect_elements(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.shell.devtool;
        let e = &mut d.elements;
        let (Some(pid), Some(a)) = (d.pid, self.shell.services.clone()) else {
            return;
        };
        if self.smoke {
            return;
        }
        if e.session.take().is_some() {
            e.epoch += 1;
            e.busy = false;
            e.connected = false;
            e.picking = false;
            if let Err(err) = bridge::devtool_disconnect(&e.bridge, &e.receiver, pid) {
                e.error = Some(("e.bridgeError", error_text(err)))
            }
            cx.notify();
            return;
        }
        let session = uuid::Uuid::new_v4().to_string();
        e.session = Some(session.clone());
        e.busy = true;
        e.error = None;
        let (state, receiver, ticket) = (e.bridge.clone(), e.receiver.clone(), session.clone());
        let mut events = a.events();
        let connect = cx.background_executor().spawn(async move {
            bridge::devtool_connect(a.handle(), &state, &receiver, pid, ticket)
        });
        cx.spawn(async move |this, cx| {
            if let Err(err) = connect.await {
                let _ = this.update(cx, |s, cx| {
                    let e = &mut s.shell.devtool.elements;
                    if e.session.as_deref() == Some(&session) {
                        e.busy = false;
                        e.session = None;
                        e.error = Some(("e.bridgeError", error_text(err)));
                        cx.notify()
                    }
                });
                return;
            }
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                if this
                    .update(cx, |s, cx| {
                        let d = &mut s.shell.devtool;
                        if d.elements.session.as_deref() != Some(&session) || d.pid != Some(pid) {
                            return false;
                        }
                        while let Ok(ev) = events.try_recv() {
                            let v = &ev.payload;
                            if ev.topic.as_ref() != "devtool-event"
                                || v["session"] != session
                                || v["pid"] != pid
                            {
                                continue;
                            }
                            let e = &mut d.elements;
                            cx.notify();
                            match text(v, "kind") {
                                "ready" => {
                                    e.busy = false;
                                    e.connected = true;
                                }
                                "closed" => {
                                    e.busy = false;
                                    e.connected = false;
                                    e.session = None;
                                    e.picking = false;
                                    return false;
                                }
                                "picking" => e.picking = true,
                                "cancelled" | "cleared" => e.picking = false,
                                "snapshot" => {
                                    s.snapshot(false, cx);
                                    return true;
                                }
                                "selected" => {
                                    if let Some(frame) = e.frame.as_ref()
                                        && frame["sequence"] == v["sequence"]
                                        && frame["time"] == v["time"]
                                        && let Some(i) = v["node"]
                                            .as_i64()
                                            .and_then(|id| e.by_id.get(&id).copied())
                                    {
                                        e.picking = false;
                                        e.reveal = Some(i);
                                        e.hovered = Some(i);
                                    }
                                }
                                k @ ("read-error" | "command-error" | "stale" | "error") => {
                                    if k == "error" {
                                        e.busy = false;
                                        e.connected = false;
                                    }
                                    e.error = Some((
                                        "e.bridgeError",
                                        v["message"].as_str().unwrap_or(k).to_owned(),
                                    ))
                                }
                                _ => {}
                            }
                        }
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify()
    }
    pub(super) fn select_element(
        &mut self,
        i: usize,
        reveal: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = &mut self.shell.devtool;
        let e = &mut d.elements;
        let Some(n) = e.nodes.get(i) else { return };
        self.focus.focus(w);
        e.selected = Some(i);
        let raw = serde_json::to_string_pretty(n).unwrap_or_default();
        d.json.update(cx, |v, cx| v.set_value(raw, w, cx));
        if reveal {
            e.picking = false;
            d.query.update(cx, |v, cx| v.set_value("", w, cx));
            let mut id = n["parent"].as_i64();
            let mut seen = HashSet::new();
            while let Some(parent) = id.and_then(|key| e.by_id.get(&key)).copied() {
                if !seen.insert(parent) {
                    break;
                }
                e.expanded.insert(parent);
                id = e.nodes[parent]["parent"].as_i64();
            }
            if let Some(idx) = e.visible("").iter().position(|(k, _)| *k == i) {
                e.scroll.scroll_to_item(idx);
            }
        }
        cx.notify()
    }
    fn element_split(&self, p: Palette, w: &Window, cx: &Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.devtool;
        let e = &d.elements;
        let narrow = w.viewport_size().width < px(800.);
        let mut tree = scroll("dev-tree")
            .track_scroll(&e.scroll)
            .gap_0()
            .p_2()
            .bg(rgb(p.side));
        let nodes = e.visible(&val(&d.query, cx));
        if nodes.is_empty() {
            tree = tree.child(muted(p, msg(l, "e.noMatches")))
        }
        for (i, depth) in nodes {
            let n = &e.nodes[i];
            let branch = e.children.contains_key(&n["i"].as_i64().unwrap());
            let open = e.expanded.contains(&i);
            let mut label = row()
                .gap_0()
                .min_w_0()
                .overflow_hidden()
                .font_family("Consolas")
                .text_size(px(12.))
                .child(
                    div()
                        .text_color(rgb(p.brand))
                        .child(format!("<{}", text(n, "tag"))),
                );
            for (k, key) in [("id", "id"), ("classes", "class")] {
                if let Some(v) = n[k].as_str().filter(|v| !v.is_empty()) {
                    label = label.child(format!(" {key}=\"{v}\""))
                }
            }
            label = label
                .child(div().text_color(rgb(p.brand)).child(">"))
                .child(muted(p, text(n, "text").to_owned()).truncate());
            let mut gutter = row().w(px(18.)).flex_none().justify_center();
            if branch {
                gutter = gutter.child(
                    div()
                        .id(("dev-gutter", i))
                        .child(
                            Icon::new(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(px(13.)),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            let e = &mut s.shell.devtool.elements;
                            if !e.expanded.remove(&i) {
                                e.expanded.insert(i);
                            }
                            cx.notify()
                        })),
                );
            }
            tree = tree.child(
                item(
                    ("dev-node", i),
                    e.selected == Some(i),
                    cx,
                    move |s, w, cx| {
                        let e = &mut s.shell.devtool.elements;
                        if branch && !e.expanded.remove(&i) {
                            e.expanded.insert(i);
                        }
                        s.select_element(i, false, w, cx)
                    },
                )
                .debug_selector(move || format!("dev-node-{i}"))
                .pl(px(depth.min(64) as f32 * 14.))
                .gap_0()
                .h(px(25.))
                .child(gutter)
                .child(label)
                .on_hover(cx.listener(move |s, inside: &bool, _, cx| {
                    let d = &mut s.shell.devtool;
                    if *inside || d.elements.hovered == Some(i) {
                        let hovered = inside.then_some(i);
                        d.elements.hovered = hovered;
                        d.elements.control(
                            d.pid,
                            if *inside { "highlight" } else { "clear" },
                            hovered,
                        );
                        cx.notify()
                    }
                })),
            );
        }
        let mut detail = stack()
            .id("dev-detail")
            .overflow_y_scroll()
            .when(narrow, |v| v.flex_1())
            .p_3()
            .gap_2()
            .border_l_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .when(!narrow, |c| c.flex_none().w(relative(0.30)).min_w(px(260.)));
        if let Some(image) = &e.image {
            detail = detail
                .child(self.element_preview(p, image, e, cx))
                .child(muted(p, msg(l, "e.previewNotice")));
        }
        detail = detail.child(heading(msg(l, "e.details")));
        if e.selected.is_some() {
            detail = detail.child(
                div()
                    .h(px(360.))
                    .flex_none()
                    .child(Input::new(&d.json).h_full().disabled(true)),
            )
        } else {
            detail = detail.child(muted(p, msg(l, "e.noSelection")))
        }
        div()
            .flex()
            .flex_none()
            .when(narrow, |c| c.flex_col())
            .h(w.viewport_size().height * if narrow { 1.0 } else { 0.65 })
            .child(tree)
            .child(detail)
    }
}

fn rect(node: &Value) -> Option<[f32; 4]> {
    let r = &node["rect"];
    let [a, b, c, d] = [
        r[0].as_f64()? as f32,
        r[1].as_f64()? as f32,
        r[2].as_f64()? as f32,
        r[3].as_f64()? as f32,
    ];
    (c > a && d > b).then_some([a, b, c, d])
}
impl Elements {
    fn size(&self) -> (f32, f32) {
        let v = &self.frame.as_ref().unwrap_or(&Value::Null)["viewport"];
        (
            v[0].as_f64().unwrap_or(1.).max(1.) as f32,
            v[1].as_f64().unwrap_or(1.).max(1.) as f32,
        )
    }
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (width, height) = self.size();
        let (x, y) = (x * width, y * height);
        self.frame.as_ref()?["boxes"]
            .as_array()?
            .iter()
            .filter_map(|v| {
                let [a, b, c, d] = rect(v)?;
                if x < a || x >= c || y < b || y >= d {
                    return None;
                }
                Some((*self.by_id.get(&v["i"].as_i64()?)?, (c - a) * (d - b)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}
impl Studio {
    fn element_point(
        &mut self,
        pos: Point<Pixels>,
        choose: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let e = &mut self.shell.devtool.elements;
        if !e.picking {
            return;
        }
        let Some(b) = e.viewport.get() else { return };
        let hit = e.hit(
            (pos.x - b.origin.x) / b.size.width,
            (pos.y - b.origin.y) / b.size.height,
        );
        if e.hovered != hit {
            e.hovered = hit;
            cx.notify()
        }
        if choose && let Some(i) = hit {
            self.select_element(i, true, w, cx)
        }
    }
    fn element_preview(
        &self,
        p: Palette,
        shot: &Arc<gpui::Image>,
        e: &Elements,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let bounds = e.viewport.clone();
        let mut preview = div()
            .id("dev-photo")
            .relative()
            .debug_selector(|| "dev-photo".into())
            .flex_none()
            .cursor_crosshair()
            .w_full()
            .overflow_hidden()
            .child(img(shot.clone()).w_full())
            .child(
                canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_mouse_move(cx.listener(|s, event: &MouseMoveEvent, w, cx| {
                s.element_point(event.position, false, w, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, event: &MouseDownEvent, w, cx| {
                    s.element_point(event.position, true, w, cx)
                }),
            )
            .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                if !inside {
                    s.shell.devtool.elements.hovered = None;
                    cx.notify()
                }
            }));
        if let Some([a, b, c, d]) = e.hovered.and_then(|i| e.nodes.get(i)).and_then(rect) {
            let (width, height) = e.size();
            preview = preview.child(
                div()
                    .absolute()
                    .left(relative(a / width))
                    .top(relative(b / height))
                    .w(relative((c - a) / width))
                    .h(relative((d - b) / height))
                    .border_2()
                    .border_color(rgb(p.primary))
                    .bg(rgba((p.primary << 8) | 0x20)),
            );
        }
        preview
    }
}
