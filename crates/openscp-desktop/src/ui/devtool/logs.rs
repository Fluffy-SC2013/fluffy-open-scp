//! LogStream.vue and bridgePresentation.ts.
use super::*;
pub(super) fn request(v: &Value) -> &str {
    v["requestPath"]
        .as_str()
        .or_else(|| v["arguments"][0]["text"].as_str())
        .or_else(|| v["requestName"].as_str())
        .unwrap_or_default()
}
pub(super) fn bridge_fields(v: &Value) -> String {
    v["event"]["items"][1]["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p["name"].as_str()?;
            let val = p["value"].get("value").or_else(|| p["value"].get("text"))?;
            (val.is_number() || val.is_boolean() || val.is_string())
                .then(|| format!("{name}={}", string(val)))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) fn time(seconds: f64) -> String {
    let t = seconds.max(0.) as u64;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
pub(super) fn stamp(v: &Value) -> String {
    v["gameClockSeconds"]
        .as_f64()
        .filter(|s| (0.0..86400.).contains(s))
        .map(time)
        .unwrap_or_else(|| "—".into())
}
pub(super) fn cargo(v: &Value) -> String {
    v["cargo"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            format!(
                "{} × {}",
                string(c.get("name").unwrap_or(&c["resourceId"])),
                string(&c["amount"])
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
pub(super) fn agent_matches(i: usize, v: &Value) -> bool {
    let terms: &[&str] = match i {
        0 => &["patrolcar", "policecar", "police", "警车"],
        1 => &["firetruck", "fireengine", "消防车"],
        2 => &["ambulance", "救护车"],
        3 => &[
            "schoolbus",
            "busstop",
            "citybus",
            "transitbus",
            "公交",
            "校车",
        ],
        _ => &["garbagetruck", "recyclingtruck", "垃圾车"],
    };
    let hay = json!([
        v["requestPath"],
        v["arguments"],
        v["result"],
        v["event"],
        v["message"],
        v["text"]
    ])
    .to_string()
    .to_lowercase()
    .replace([' ', '_', '-'], "");
    terms.iter().any(|s| hay.contains(s))
}
fn line_name(l: Locale, v: &Value) -> String {
    let channel = text(v, "channel");
    let name = text(v, "name");
    let key = match channel {
        "asset.transaction" => format!("a.transactionPhase.{}", text(v, "phase")),
        "map.resource" => format!("map.{name}"),
        "event" if v["eventID"] == 182429322 => "o.speedChanged".into(),
        "event" => return format!("{} {}", msg(l, "o.event"), string(&v["eventID"])),
        "invoke" | "result" => match request(v) {
            "periodTimes/0" => "o.clock",
            "totalElapsedGameTime" => "o.elapsed",
            "gamespeed" => "o.speed",
            _ if channel == "result" => "o.queryResult",
            _ if name == "RequestGameData" => "o.query",
            _ if name == "PostGameCommand" => "o.command",
            _ => "",
        }
        .into(),
        "asset.resource" if v["metric"] != "localBins" => format!("a.resource.{name}"),
        _ => String::new(),
    };
    if LABELS.contains_key(&key) {
        msg(l, &key).to_owned()
    } else if name.is_empty() {
        channel.into()
    } else {
        name.into()
    }
}
fn content(l: Locale, v: &Value) -> String {
    match text(v, "channel") {
        "asset.transaction" => {
            let mut s = message(
                l,
                "a.transactionReading",
                &[
                    (
                        "role",
                        msg(
                            l,
                            if v["role"] == "creator" {
                                "a.creator"
                            } else {
                                "a.sourceUnit"
                            },
                        )
                        .into(),
                    ),
                    ("slot", string(&v["unitSlot"])),
                    ("stamp", string(&v["unitStamp"])),
                    ("tx", string(&v["transactionSlot"])),
                    ("generation", string(&v["transactionStamp"])),
                    (
                        "handler",
                        format!("{:08X}", v["handlerId"].as_u64().unwrap_or_default()),
                    ),
                ],
            );
            let c = cargo(v);
            if !c.is_empty() {
                s.push_str(&message(l, "a.transactionCargo", &[("cargo", c)]))
            }
            return s;
        }
        "map.resource" => {
            return message(
                l,
                "o.mapChange",
                &[
                    ("count", string(&v["changedCells"])),
                    ("increased", string(&v["increased"])),
                    ("decreased", string(&v["decreased"])),
                    ("net", signed(&v["amountDelta"])),
                ],
            );
        }
        "asset.resource" => {
            let format = |x: &Value| {
                if v["source"] == "graphics-interiors" {
                    if x.is_null() {
                        return msg(l, "a.missingController").to_owned();
                    }
                    return message(
                        l,
                        "a.lightReading",
                        &["target", "actual", "intact"].map(|k| (k, string(&x[k]))),
                    );
                }
                if x.is_null() {
                    return msg(l, "a.missingBin").to_owned();
                }
                format!("{} / {}", string(&x["amount"]), string(&x["capacity"]))
            };
            let delta = v["amountDelta"].as_f64().unwrap_or(0.);
            let args = [
                ("slot", string(&v["unitSlot"])),
                ("stamp", string(&v["unitStamp"])),
                ("before", format(&v["before"])),
                ("after", format(&v["after"])),
                ("count", delta.abs().to_string()),
            ];
            if v["metric"] == "vehicles" && delta != 0. {
                return message(
                    l,
                    if delta > 0. {
                        "a.vehicleIncrease"
                    } else {
                        "a.vehicleDecrease"
                    },
                    &args,
                );
            }
            let mut s = message(l, "a.reading", &args);
            if delta != 0. {
                s.push_str(&message(
                    l,
                    "a.netChange",
                    &[("amount", signed(&v["amountDelta"]))],
                ))
            }
            return s;
        }
        "result" if !v["result"]["value"].is_null() => {
            let name = request(v);
            let r = string(&v["result"]["value"]);
            return if name.is_empty() {
                r
            } else {
                format!("{name} → {r}")
            };
        }
        "event" if v["eventID"] == 182429322 => {
            let payload = trace::decode(&v["event"], 0);
            if let Some(speed) = payload[1]["speed"].as_u64() {
                return match speed {
                    182362487 => msg(l, "r.paused"),
                    182362527 => "1×",
                    182362531 => "2×",
                    182362534 => "3×",
                    _ => return speed.to_string(),
                }
                .into();
            }
        }
        "event" if v["observationScope"] == "agent" => {
            let s = bridge_fields(v);
            if !s.is_empty() {
                return s;
            }
        }
        "invoke" if !request(v).is_empty() => return request(v).to_string(),
        _ => {}
    }
    v["message"]
        .as_str()
        .or_else(|| v["text"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            v.get("result")
                .or_else(|| v.get("event"))
                .unwrap_or(v)
                .to_string()
        })
}
fn signed(v: &Value) -> String {
    if v.as_f64().is_some_and(|n| n > 0.) {
        format!("+{v}")
    } else {
        string(v)
    }
}
// LogStream.vue:142–217. Semantic labels precede the channel fallback.
fn tone(l: Locale, v: &Value) -> (&'static str, u32) {
    let (key, color) = match text(v, "channel") {
        "asset.transaction" => ("simulation", 0x7bb6f0),
        "asset.resource"
            if matches!(
                text(v, "metric"),
                "workers" | "vehicles" | "utilities" | "lighting" | "tourists"
            ) =>
        {
            let metric = text(v, "metric");
            let color = match metric {
                "workers" => 0x8cdda4,
                "vehicles" => 0x78daf4,
                "tourists" => 0xc9a8ff,
                _ => 0xf8cf83,
            };
            return (msg(l, &format!("a.filter.{metric}")), color);
        }
        _ if v["semantic"] == "resource_change" => ("resource", 0xd6a85e),
        _ if v["semantic"] == "dispatch_event" => ("event", 0xb88ae6),
        "simulation.effect" | "resource.provenance" => ("resource", 0xd6a85e),
        "simulation.rule" | "simulation.condition" => ("simulation", 0x7bb6f0),
        x if x.starts_with("engine.") => ("engine", 0xe38b8b),
        "event" => ("event", 0xb88ae6),
        "invoke" | "result" => ("invoke", 0x72c7a0),
        "host.marker" => ("marker", 0xe7c875),
        _ => ("unknown", 0xbdc6d3),
    };
    (msg(l, &format!("r.category.{key}")), color)
}
fn detail_fields(l: Locale, kind: &'static str, v: &Value) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        (msg(l, "r.detailCategory"), kind.to_owned()),
        (
            msg(l, "r.detailChannel"),
            v["channel"]
                .as_str()
                .unwrap_or(msg(l, "r.unknownValue"))
                .to_owned(),
        ),
        (
            msg(l, "r.detailSequence"),
            v.get("sequence")
                .filter(|n| !n.is_null())
                .map(string)
                .unwrap_or_else(|| "—".into()),
        ),
    ];
    if v["channel"] == "asset.resource" {
        for (label, key) in [
            ("a.buildEntry", "buildingEntryId"),
            ("a.sampleEntry", "unitEntryId"),
            ("a.sampleResource", "resourceId"),
        ] {
            if let Some(id) = v[key].as_u64() {
                fields.push((msg(l, label), format!("0x{id:08X}")));
            }
        }
        if let Some(value) = v.get("source") {
            fields.push((msg(l, "a.sampleSource"), string(value)));
        }
        if let Some(ex) = v.get("staticRuleExample").filter(|x| x.is_object()) {
            fields.push((
                msg(l, "a.staticExample"),
                format!(
                    "{} · {}:{}",
                    text(ex, "rule"),
                    text(ex, "file"),
                    string(&ex["line"])
                ),
            ));
        }
        if let Some(tick) = v.get("simTicks") {
            fields.push(("tick", string(tick)));
        }
    } else {
        let transaction = v["channel"] == "asset.transaction";
        let keys = if transaction {
            "buildingEntryId unitEntryId creatorRef sourceRef transportEntryIndex ruleIndex simTicks source"
        } else {
            "phase ruleId ruleIndex unitSlot unitStamp simTicks gameClockSource resourceOwner operations diagnosis success name eventID"
        };
        fields.extend(
            keys.split_ascii_whitespace()
                .filter_map(|k| Some((k, string(v.get(k)?))))
                .take(if transaction { 8 } else { 6 }),
        );
    }
    for (_, value) in fields.iter_mut().skip(3) {
        if value.chars().count() > 180 {
            *value = value.chars().take(177).chain(['…']).collect();
        }
    }
    fields
}
fn instance(v: &Value) -> String {
    format!("{} / {}", string(&v["unitSlot"]), string(&v["unitStamp"]))
}
impl Network {
    pub(super) fn merge(&mut self, status: Value) {
        let selected = self
            .instance
            .checked_sub(1)
            .and_then(|index| self.instances().into_iter().nth(index));
        let mut rows = std::collections::BTreeMap::new();
        if let Some(recent) = status["recent"].as_array().filter(|a| !a.is_empty()) {
            for v in self.history.drain(..).chain(recent.iter().cloned()) {
                rows.insert(v["sequence"].as_u64().unwrap_or_default(), v);
            }
        }
        self.status = status;
        let first = rows.len().saturating_sub(1000);
        self.history = rows.into_values().skip(first).collect();
        self.instance = selected
            .and_then(|name| self.instances().iter().position(|n| *n == name))
            .map_or(0, |index| index + 1);
        if self.follow {
            self.scroll.scroll_to_bottom();
        }
    }
    fn instances(&self) -> Vec<String> {
        let mut result = vec![];
        for v in &self.history {
            if matches!(text(v, "channel"), "asset.resource" | "asset.transaction") {
                let name = instance(v);
                if !result.contains(&name) {
                    result.push(name)
                }
            }
        }
        result
    }
    pub(super) fn filtered(&self, l: Locale, q: &str) -> Vec<Value> {
        let names = self.instances();
        let target = self.instance.checked_sub(1).and_then(|n| names.get(n));
        let q = q.trim().to_lowercase();
        self.history
            .iter()
            .filter(|v| {
                if self.scope == 2 && !agent_matches(self.target, v) {
                    return false;
                }
                if let Some(t) = target
                    && *t != instance(v)
                {
                    return false;
                }
                q.is_empty()
                    || format!("{} {} {v}", content(l, v), line_name(l, v))
                        .to_lowercase()
                        .contains(&q)
            })
            .cloned()
            .collect()
    }
}
impl Studio {
    pub(super) fn log_stream(
        &self,
        p: Palette,
        lines: &[Value],
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let l = p.language;
        let d = &self.shell.devtool;
        let n = &d.live;
        let mut tools = row()
            .flex_wrap()
            .px_2()
            .py_1()
            .child(command(
                "dev-copy-logs",
                msg(l, "a.copy"),
                !lines.is_empty(),
                false,
                cx,
                |s, _, cx| {
                    let d = &s.shell.devtool;
                    let l = s.language;
                    let data = d
                        .live
                        .filtered(l, &val(&d.logs, cx))
                        .iter()
                        .map(|v| format!("{}  {}  {}", stamp(v), line_name(l, v), content(l, v)))
                        .collect::<Vec<_>>()
                        .join("\n");
                    cx.write_to_clipboard(ClipboardItem::new_string(data));
                    s.toast(
                        toast::Notice::Success(
                            msg(Locale(false), "a.copied"),
                            msg(Locale(true), "a.copied"),
                        ),
                        cx,
                    );
                },
            ))
            .child(heading(msg(l, "r.streamTitle")))
            .child(muted(
                p,
                format!("{} {}", lines.len(), msg(l, "r.recordsShort")),
            ));
        let mut names = n.instances();
        if names.len() > 1 {
            names.insert(0, msg(l, "a.allInstances").into());
            tools = tools.child(muted(p, msg(l, "a.instance"))).child(menu(
                "dev-instance",
                names,
                Some(n.instance),
                msg(l, "a.allInstances"),
                cx,
                |s, i, _, cx| {
                    s.shell.devtool.live.instance = i;
                    cx.notify()
                },
            ))
        }
        tools = tools
            .child(div().flex_1())
            .child(
                div().debug_selector(|| "dev-follow-toggle".into()).child(
                    Switch::new("dev-follow")
                        .checked(n.follow)
                        .on_click(cx.listener(|s, on: &bool, _, cx| {
                            let n = &mut s.shell.devtool.live;
                            n.follow = *on;
                            if *on {
                                n.scroll.scroll_to_bottom()
                            }
                            cx.notify()
                        })),
                ),
            )
            .child(msg(l, "r.follow"))
            .child(command(
                "dev-export-logs",
                msg(l, "r.exportLogs"),
                true,
                false,
                cx,
                |s, _, cx| s.save_logs(cx),
            ))
            .child(
                div()
                    .min_w(px(120.))
                    .w(px(190.))
                    .child(Input::new(&d.logs).small().h(px(28.))),
            );
        let mut list = stack()
            .id("dev-logs")
            .overflow_x_scroll()
            .overflow_y_scroll()
            .track_scroll(&n.scroll)
            .flex_none()
            .h(px((height * 0.48).clamp(300., 620.)))
            .gap_0()
            .bg(rgb(0x08090b))
            .text_color(rgb(0xf1f3f6))
            .on_scroll_wheel(cx.listener(|s, _, _, cx| {
                let n = &mut s.shell.devtool.live;
                n.follow = n.scroll.max_offset().height + n.scroll.offset().y < px(40.);
                cx.notify();
            }));
        if lines.is_empty() {
            list = list.child(
                muted(
                    p,
                    msg(
                        l,
                        if val(&d.logs, cx).is_empty() {
                            "r.noLogs"
                        } else {
                            "a.noMatches"
                        },
                    ),
                )
                .p_4(),
            )
        }
        for (i, v) in lines.iter().enumerate() {
            let (kind, color) = tone(l, v);
            let details = detail_fields(l, kind, v);
            let bg = match text(v, "channel") {
                "event" => 0x21182d,
                x if x.starts_with("engine.") => 0x2b1818,
                _ => 0x08090b,
            };
            list = list.child(
                row()
                    .id(("dev-line", i))
                    .flex_none()
                    .min_h(px(22.))
                    .gap(px(12.))
                    .px(px(12.))
                    .bg(rgb(bg))
                    .text_size(px(12.))
                    .font_family("Consolas")
                    .whitespace_nowrap()
                    .hover(|v| v.bg(rgb(0x1b2029)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(58.))
                            .text_color(rgb(0x9ca8b8))
                            .child(stamp(v)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(78.))
                            .text_color(rgb(color))
                            .child(kind),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(150.))
                            .text_color(rgb(0xbdc6d3))
                            .truncate()
                            .child(line_name(l, v)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(color))
                            .child(content(l, v)),
                    )
                    .tooltip(move |w, cx| {
                        let rows = details.clone();
                        let width = (f32::from(w.viewport_size().width) - 32.).clamp(120., 420.);
                        Tooltip::element(move |_, _| {
                            stack()
                                .w(px(width - 24.))
                                .py_1()
                                .gap_1()
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .children(rows.iter().map(|(key, value)| {
                                    div()
                                        .flex()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(relative(0.33))
                                                .text_color(rgb(p.muted))
                                                .child(*key),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_color(rgb(p.ink))
                                                .child(value.clone()),
                                        )
                                }))
                        })
                        .w(px(width)).rounded(crate::ui::control_radius())
                        .build(w, cx)
                    }),
            );
        }
        let skipped = n.status["status"]["skippedTransactionSamples"]
            .as_u64()
            .unwrap_or_default();
        panel(p)
            .p_0()
            .gap_0()
            .flex_none()
            .when(skipped > 0, |v| {
                v.child(muted(
                    p,
                    message(l, "a.transactionSkipped", &[("count", skipped.to_string())]),
                ))
            })
            .child(tools)
            .child(list)
    }
    fn save_logs(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.shell.devtool;
        let lines = d.live.filtered(self.language, &val(&d.logs, cx));
        if lines.is_empty() {
            d.live.error = Some(msg(self.language, "r.noLogsToExport").into());
            cx.notify();
            return;
        }
        let save = path_dialog::save(cx, Path::new("."), Some("openscp-runtime-log.json"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = save.await {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        std::fs::File::create(path).and_then(|out| {
                            serde_json::to_writer_pretty(out, &lines).map_err(std::io::Error::other)
                        })
                    })
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if result.is_ok() {
                        s.toast(
                            toast::Notice::Success(
                                msg(Locale(false), "r.exportSuccess"),
                                msg(Locale(true), "r.exportSuccess"),
                            ),
                            cx,
                        );
                    }
                    s.shell.devtool.live.error = result
                        .err()
                        .map(|e| format!("{} · {e}", msg(s.language, "r.exportFailed")));
                    cx.notify()
                });
            }
        })
        .detach()
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn devtool_log_line_details_and_evicted_selection() {
    let l = Locale(true);
    let entry = json!({"sequence":0,"channel":"asset.resource","resourceId":98,"metric":"vehicles","unitSlot":1,"unitStamp":4,"staticRuleExample":{"file":"rule.txt","line":7,"rule":"test"}});
    let (name, color) = tone(l, &entry);
    assert_eq!(color, 0x78daf4);
    let fields = detail_fields(l, name, &entry);
    assert_eq!(fields[3].1, "0x00000062");
    assert_eq!(fields[4].1, "test · rule.txt:7");
    let row = json!({"semantic":"resource_change","operations":"x".repeat(190)});
    let (kind, color) = tone(l, &row);
    assert_eq!(color, 0xd6a85e);
    let details = detail_fields(l, kind, &row);
    assert_eq!(details[2].1, "—");
    assert_eq!(details[3].1, format!("{}…", "x".repeat(177)));
    let mut n = Network::default();
    n.merge(json!({"recent":[entry,{"sequence":1,"channel":"asset.resource","unitSlot":3,"unitStamp":5}]}));
    n.instance = 2;
    let events: Vec<_> = (2..1001)
        .map(|sequence| json!({"sequence":sequence}))
        .collect();
    n.merge(json!({"recent":events}));
    assert_eq!(n.instance, 1);
    n.merge(json!({"recent":[{"sequence":1001}]}));
    assert_eq!(n.instance, 0);
}
