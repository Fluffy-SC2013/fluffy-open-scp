//! Read existing sessions only. Native trace probes are not started here.
use super::*;
impl Studio {
    pub(super) fn network_view(&self, p: Palette, w: &Window, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let d = &self.shell.devtool;
        let n = &d.live;
        let status = &n.status;
        let narrow = w.viewport_size().width <= px(1000.);
        let tiny = w.viewport_size().width <= px(600.);
        let running_tint = if status["gamePaused"] == true || status["clockAdvancing"] == false {
            Some(0xd6a85e)
        } else if status["gamePaused"] == false || status["clockAdvancing"] == true {
            Some(0x72c7a0)
        } else {
            None
        };
        let strip = row()
            .gap(px(8.))
            .flex_wrap()
            .child(muted(
                p,
                msg(
                    l,
                    if status["running"] == true
                        || status["records"].as_u64().unwrap_or_default() == 0
                    {
                        "r.runtimeStatus"
                    } else {
                        "r.lastGameStatus"
                    },
                ),
            ))
            .child(
                row()
                    .h(px(24.))
                    .rounded(gpui::px(2.))
                    .px_2()
                    .gap_1()
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .when_some(running_tint, |v, c| {
                        v.text_color(rgb(c)).border_color(rgb(c))
                    })
                    .child(
                        div()
                            .size(px(6.))
                            .rounded(gpui::px(2.))
                            .bg(rgb(running_tint.unwrap_or(p.muted))),
                    )
                    .child(n.game_state(l)),
            )
            .child(
                row()
                    .flex_none()
                    .h(px(24.))
                    .gap(px(4.))
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .px(px(8.))
                    .rounded(gpui::px(2.))
                    .child(muted(
                        p,
                        msg(
                            l,
                            if status["gameClockSeconds"].is_number() {
                                if status["running"] == true {
                                    "r.gameClock"
                                } else {
                                    "r.lastGameClock"
                                }
                            } else {
                                "r.gameTime"
                            },
                        ),
                    ))
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(n.clock()),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(4.))
                    .child(
                        div().debug_selector(|| "dev-frames-toggle".into()).child(
                            Switch::new("dev-frames")
                                .checked(n.frames)
                                .on_click(cx.listener(|s, on: &bool, _, cx| {
                                    s.shell.devtool.live.frames = *on;
                                    cx.notify()
                                })),
                        ),
                    )
                    .child(muted(p, msg(l, "r.captureFrame"))),
            )
            .child(
                row()
                    .ml_auto()
                    .gap(px(6.))
                    .max_w_full()
                    .flex_wrap()
                    .child(d.process(true, l, cx))
                    .child(command(
                        "dev-rescan",
                        msg(l, "r.scan"),
                        !status["running"].as_bool().unwrap_or(false),
                        false,
                        cx,
                        |s, _, cx| s.activate_devtool(cx),
                    )),
            );
        let preview = row()
            .flex_none()
            .w(px(if narrow { 280. } else { 320. }))
            .h(px(180.))
            .justify_center()
            .bg(rgb(p.bg))
            .map(|v| {
                if let Some(image) = n.frame.clone().filter(|_| n.frames) {
                    v.child(img(image).size_full().object_fit(ObjectFit::Contain))
                } else {
                    v.child(muted(p, msg(l, "r.previewUnavailable")))
                }
            });
        let session = stack()
            .when(!tiny, |v| v.flex_1())
            .gap(px(6.))
            .p(px(12.))
            .child(strip.pb_2().border_b_1().border_color(rgb(p.line)))
            .child(
                heading(msg(l, "d.liveTitle"))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(muted(p, msg(l, "d.liveHint")));
        let mut metrics = row()
            .flex_wrap()
            .when(!narrow, |v| v.w(px(240.)))
            .flex_none()
            .border_l_1()
            .border_color(rgb(p.line))
            .p(px(8.))
            .gap_0();
        let counts = &status["eventCounts"];
        let total = counts
            .as_object()
            .map(|o| o.values().filter_map(Value::as_u64).sum::<u64>())
            .unwrap_or_default();
        let camera =
            counts["205419630"].as_u64().unwrap_or(0) + counts["205419631"].as_u64().unwrap_or(0);
        for (k, v) in [
            ("records", status["records"].as_u64().unwrap_or(0)),
            ("eventTotal", total),
            ("eventCamera", camera),
            ("synced", status["synced"].as_u64().unwrap_or(0)),
        ] {
            metrics = metrics.child(
                stack()
                    .w(if narrow && !tiny {
                        relative(0.25)
                    } else {
                        relative(0.5)
                    })
                    .p(px(4.))
                    .child(
                        stack()
                            .gap(px(4.))
                            .py(px(9.))
                            .px(px(8.))
                            .bg(rgb(if p.dark { 0x16233b } else { p.surface }))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(p.line))
                            .child(muted(p, msg(l, &format!("r.{k}"))))
                            .child(
                                heading(v.to_string())
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    ),
            );
        }
        let summary = panel(p)
            .debug_selector(|| "dev-summary".into())
            .p_0()
            .gap_0()
            .flex_none()
            .when(!narrow, |v| v.flex_row())
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .min_h_0()
                    .when(!narrow, |v| v.flex_1())
                    .when(tiny, |v| v.flex_col())
                    .when(narrow, |v| v.flex_none())
                    .child(preview)
                    .child(session),
            )
            .child(
                stack()
                    .flex_none()
                    .justify_center()
                    .child(metrics.debug_selector(|| "dev-metrics".into())),
            );
        let toolbar = filters(n, p, cx);
        let lines = n.filtered(l, &val(&d.logs, cx));
        let logs = self.log_stream(p, &lines, f32::from(w.viewport_size().height), cx);
        let stories = self.stories(p, &lines, cx);
        stack().flex_1().child(
            scroll("dev-network-scroll")
                .gap_3()
                .when_some(n.error.clone(), |v, err| {
                    v.child(div().text_color(rgb(p.danger)).child(err))
                })
                .child(summary)
                .child(toolbar)
                .child(logs)
                .child(stories),
        )
    }
}

type Categories = Vec<(String, Vec<(String, u32)>)>;
static CITIES: LazyLock<Vec<Categories>> =
    LazyLock::new(|| serde_json::from_str(include_str!("cities.json")).unwrap());
const AGENTS: [&str; 5] = ["police", "fire", "ambulance", "bus", "garbage"];
const PROFILES: [&str; 4] = [
    "balanced",
    "ui-events",
    "bridge-commands",
    "engine-messages",
];
impl Network {
    pub(super) fn observation(&self) -> String {
        match self.scope {
            1 => format!(
                "city:{}",
                CITIES[self.section][self.category].1[self.target].1
            ),
            2 => format!("agent:{}", AGENTS[self.target]),
            3 => "map:resources".into(),
            _ => "ui:all".into(),
        }
    }
    fn game_state(&self, l: Locale) -> &'static str {
        let s = &self.status;
        msg(
            l,
            if s["gamePaused"] == true {
                "r.paused"
            } else if s["clockAdvancing"] == false {
                "r.clockStopped"
            } else if s["gamePaused"] == false || s["clockAdvancing"] == true {
                "r.playing"
            } else {
                "r.unknownStatus"
            },
        )
    }
    fn clock(&self) -> String {
        let s = &self.status;
        s["gameClockSeconds"]
            .as_f64()
            .or_else(|| s["gameTimeSeconds"].as_f64())
            .or_else(|| {
                self.history.iter().rev().find(|r| {
                    r["requestName"] == "totalElapsedGameTime" && r["channel"] == "result"
                })?["result"]["value"]
                    .as_f64()
            })
            .map(logs::time)
            .unwrap_or_else(|| "—".into())
    }
}
fn options(
    id: &'static str,
    title: &str,
    labels: Vec<&'static str>,
    selected: usize,
    p: Palette,
    cx: &Context<Studio>,
    choose: fn(&mut Network, usize),
) -> Div {
    let mut bar = row()
        .flex_wrap()
        .child(muted(p, msg(p.language, title)).w(px(70.)));
    for (i, label) in labels.into_iter().enumerate() {
        bar = bar.child(
            ctl((id, i), label, selected == i, cx, move |s, _, cx| {
                let n = &mut s.shell.devtool.live;
                choose(n, i);
                n.instance = 0;
                n.page = 0;
                n.step_page = 0;
                n.story = None;
                cx.notify()
            })
            .debug_selector(move || format!("{id}-{i}"))
            .font_weight(FontWeight::NORMAL)
            .text_size(px(13.))
            .rounded(px(3.))
            .bg(rgb(if selected == i { p.active } else { p.surface }))
            .text_color(rgb(p.ink))
            .border_color(rgb(if selected == i { p.primary } else { p.surface })),
        )
    }
    bar
}
fn filters(n: &Network, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut view = stack().gap_1().flex_none().max_w_full().child(options(
        "dev-scope",
        "r.captureScope",
        [
            "r.scope.ui.label",
            "o.buildings",
            "r.scope.agent.label",
            "o.mapResources",
        ]
        .map(|k| msg(l, k))
        .to_vec(),
        n.scope,
        p,
        cx,
        |n, i| {
            n.scope = i;
            n.target = 0;
        },
    ));
    match n.scope {
        1 => {
            let groups = &CITIES[n.section];
            view = view
                .child(options(
                    "dev-section",
                    "o.menu",
                    vec![msg(l, "o.city"), msg(l, "o.development")],
                    n.section,
                    p,
                    cx,
                    |n, i| {
                        n.section = i;
                        n.category = 0;
                        n.target = 0;
                    },
                ))
                .child(options(
                    "dev-group",
                    "o.category",
                    groups
                        .iter()
                        .map(|(k, _)| msg(l, &format!("o.{k}")))
                        .collect(),
                    n.category,
                    p,
                    cx,
                    |n, i| {
                        n.category = i;
                        n.target = 0;
                    },
                ))
                .child(options(
                    "dev-unit",
                    "r.captureTarget",
                    groups[n.category]
                        .1
                        .iter()
                        .map(|(k, _)| msg(l, &format!("o.units.{k}")))
                        .collect(),
                    n.target,
                    p,
                    cx,
                    |n, i| n.target = i,
                ));
        }
        2 => {
            view = view.child(options(
                "dev-agent",
                "r.captureTarget",
                AGENTS.map(|k| msg(l, &format!("o.agents.{k}"))).to_vec(),
                n.target,
                p,
                cx,
                |n, i| n.target = i,
            ))
        }
        _ => {}
    }
    view = view.child(muted(
        p,
        msg(
            l,
            [
                "r.scope.ui.hint",
                "o.snapshotHint",
                "r.scope.agent.hint",
                "o.mapHint",
            ][n.scope],
        ),
    ));
    let mut view = panel(p)
        .px_3()
        .py_2()
        .gap_3()
        .flex_none()
        .flex_row()
        .items_center()
        .flex_wrap()
        .child(view);
    if matches!(n.scope, 0 | 2) {
        view = view.child(
            stack()
                .gap_1()
                .min_w(px(240.))
                .flex_1()
                .child(
                    row().child(muted(p, msg(l, "r.profileLabel"))).child(
                        div().w(px(150.)).child(menu(
                            "dev-profile",
                            PROFILES
                                .iter()
                                .map(|k| msg(l, &format!("r.profile.{k}.label")).to_owned())
                                .collect(),
                            Some(n.profile),
                            "",
                            cx,
                            |s, i, _, cx| {
                                s.shell.devtool.live.profile = i;
                                cx.notify()
                            },
                        )),
                    ),
                )
                .child(muted(
                    p,
                    msg(l, &format!("r.profile.{}.description", PROFILES[n.profile])),
                )),
        );
    }
    let status = &n.status["status"];
    let ready = status["ready"] == true;
    let running = n.status["running"] == true;
    let scope = n.observation();
    let mut panel = view.child(
        stack()
            .gap_1()
            .child(
                row()
                    .flex_wrap()
                    .child(command(
                        "dev-start",
                        msg(l, "r.start"),
                        n.paused && n.status["directory"].is_string(),
                        true,
                        cx,
                        |s, _, cx| {
                            s.shell.devtool.live.paused = false;
                            cx.notify()
                        },
                    ))
                    .child(command(
                        "dev-stop",
                        msg(l, "r.stop"),
                        !n.paused && n.status["directory"].is_string(),
                        false,
                        cx,
                        |s, _, cx| {
                            s.shell.devtool.live.paused = true;
                            cx.notify()
                        },
                    ))
                    .child(muted(
                        p,
                        msg(
                            l,
                            if n.paused {
                                "r.paused"
                            } else if running && ready {
                                "r.running"
                            } else if running {
                                "r.preparing"
                            } else {
                                "r.idle"
                            },
                        ),
                    ))
                    .child(div().flex_none()),
            )
            .child(muted(
                p,
                l.t(
                    "仅跟随已有会话，不启动游戏探针。",
                    "Only follows existing sessions. Game probes are disabled.",
                ),
            )),
    );
    if ready || running {
        let title = if scope.starts_with("city:") {
            if ready {
                "o.cityStatus"
            } else {
                "o.cityWaiting"
            }
        } else if scope == "map:resources" {
            if ready { "o.mapStatus" } else { "o.mapWaiting" }
        } else {
            return panel;
        };
        panel = panel.child(muted(
            p,
            message(
                l,
                title,
                &[
                    ("matched", string(&status["matched"])),
                    ("tracked", string(&status["tracked"])),
                ],
            ),
        ));
    }
    panel
}
impl Studio {
    pub(super) fn poll_observer(&self, app: Arc<Services>, version: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some((frames, paused))) = this.update(cx, |s, _| {
                    let d = &s.shell.devtool;
                    (s.shell.page == Page::Runtime && version == d.version)
                        .then_some((d.network && !d.offline && d.live.frames, d.live.paused))
                }) else {
                    break;
                };
                if !paused {
                    let a = app.clone();
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            let next = a.block_on(observer::observer_status(&a.state, None))?;
                            if next.directory.is_some() {
                                a.block_on(observer::observer_sync(&a.state))?;
                            }
                            let photo = if frames {
                                next.pid.and_then(|pid| elements::shot(&a, pid).ok())
                            } else {
                                None
                            };
                            Ok::<_, CommandError>((
                                serde_json::to_value(next).map_err(support::invalid)?,
                                photo,
                            ))
                        })
                        .await;
                    if this
                        .update(cx, |s, cx| {
                            let d = &mut s.shell.devtool;
                            if d.version != version || s.shell.page != Page::Runtime {
                                return false;
                            }
                            if d.live.paused {
                                return true;
                            }
                            match result {
                                Ok((next, photo)) => {
                                    if let Some(k) = next["status"]["error"].as_str() {
                                        let key = format!("r.errors.{k}");
                                        d.live.error = Some(if LABELS.contains_key(&key) {
                                            msg(s.language, &key).into()
                                        } else {
                                            k.into()
                                        });
                                    }
                                    let change = next != d.live.status;
                                    if change {
                                        d.live.merge(next);
                                    }
                                    let image = photo.is_some() && d.live.frames;
                                    if image {
                                        d.live.frame = photo;
                                    }
                                    if change || image {
                                        cx.notify()
                                    }
                                }
                                Err(e) => {
                                    d.live.error = Some(error_text(e));
                                    cx.notify()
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
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
    }
}
