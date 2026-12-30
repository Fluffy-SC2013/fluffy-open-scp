//! MechanismAnalysis.vue and mechanismAnalysis.ts.
//! Same tick does not identify a single invocation. Preserve subject, stage,
//! unit stamp, rule index and thread boundaries even when labels coincide.
use super::*;
static INDEX: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../src/components/runtime-observer/hv-rule-index.json"
    ))
    .unwrap()
});
static IDS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    INDEX
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (text(v, "name").to_lowercase(), k.clone()))
        .collect()
});
pub(super) const STAGES: [&str; 6] = [
    "condition",
    "execution",
    "effect",
    "transaction",
    "inventory",
    "bridge",
];
type Step = (usize, usize);
#[derive(Default)]
pub(super) struct Story {
    key: String,
    subject: String,
    unit: Option<String>,
    pub steps: Vec<Step>,
    last: usize,
}
impl Story {
    fn stage(&self) -> usize {
        self.steps[0].1
    }
    fn title(&self, l: Locale) -> String {
        let key = format!("a.resource.{}", self.subject);
        if self.stage() == 4 && LABELS.contains_key(&key) {
            return msg(l, &key).into();
        }
        INDEX[&self.subject]["name"]
            .as_str()
            .unwrap_or(&self.subject)
            .to_owned()
    }
}
fn hex(v: &Value) -> Option<String> {
    let n = if let Some(s) = v.as_str() {
        let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
        if s.len() > 8 {
            return None;
        }
        u32::from_str_radix(s, 16).ok()?
    } else {
        u32::try_from(v.as_u64()?).ok()?
    };
    Some(format!("0x{n:08X}"))
}
fn tx_key(v: &Value) -> Option<String> {
    if !["unitSlot", "unitStamp", "simTicks", "buildingEntryId"]
        .iter()
        .all(|k| v[*k].is_number())
    {
        return None;
    }
    Some(
        json!([
            v["game"],
            v["buildingEntryId"],
            v["unitSlot"],
            v["unitStamp"],
            v["simTicks"]
        ])
        .to_string(),
    )
}
#[derive(Default)]
pub(super) struct Groups {
    pub stories: Vec<Story>,
    transactions: HashMap<String, Vec<usize>>,
    ignored: usize,
}
pub(super) fn group(rows: &[Value]) -> Groups {
    let mut g = Groups::default();
    let mut buckets = HashMap::<String, Story>::new();
    let bridge = trace::analyze(
        rows.iter()
            .filter(|r| {
                matches!(text(r, "channel"), "invoke" | "result" | "event")
                    && !matches!(
                        logs::request(r).split('/').next(),
                        Some("gamespeed" | "periodTimes" | "totalElapsedGameTime")
                    )
                    && r["eventID"] != 182429322
            })
            .cloned()
            .collect(),
    );
    let mut cursor = 0;
    for (i, v) in rows.iter().enumerate() {
        let unit = (v["unitSlot"].is_number() && v["unitStamp"].is_number())
            .then(|| format!("{}/{}", v["unitSlot"], v["unitStamp"]));
        let owner = unit.as_ref().map(|x| json!(x)).unwrap_or(json!(i));
        let (identity, subject, stage) = match text(v, "channel") {
            "asset.resource" => {
                let name = v["name"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| hex(&v["resourceId"]))
                    .unwrap_or("—".into());
                (
                    json!([
                        "inventory",
                        v["buildingEntryId"],
                        v["unitEntryId"],
                        owner,
                        v.get("resourceId")
                            .filter(|v| !v.is_null())
                            .cloned()
                            .unwrap_or(json!(name))
                    ]),
                    name,
                    4,
                )
            }
            "asset.transaction" => {
                if let Some(key) = tx_key(v)
                    && v["phase"] != "unobserved"
                {
                    g.transactions.entry(key).or_default().push(i)
                }
                let subject =
                    if v["transactionSlot"].is_number() && v["transactionStamp"].is_number() {
                        format!("{}/{}", v["transactionSlot"], v["transactionStamp"])
                    } else {
                        "—".into()
                    };
                (
                    json!([
                        "transaction",
                        v["buildingEntryId"],
                        owner,
                        if subject == "—" {
                            json!(i)
                        } else {
                            json!(subject)
                        },
                        v["role"]
                    ]),
                    subject,
                    3,
                )
            }
            t @ ("simulation.condition" | "simulation.rule" | "simulation.effect") => {
                let m = &v["mapping"];
                let rule = hex(v
                    .get("ruleId")
                    .or_else(|| m.get("ruleIdHex"))
                    .unwrap_or(&m["ruleId"]));
                let rule_index = v.get("ruleIndex").unwrap_or(&m["ruleIndex"]);
                let owner = if unit.is_none()
                    && (v["scope"] == "global" || text(v, "phase").starts_with("global-"))
                {
                    json!("global")
                } else {
                    owner
                };
                let key = json!([
                    "rule",
                    owner,
                    rule.as_ref().map(|s| json!(s)).unwrap_or(json!(i)),
                    rule_index,
                    v["threadId"],
                    if v["simTicks"].is_number() {
                        v["simTicks"].clone()
                    } else {
                        json!(format!("row-{i}"))
                    }
                ]);
                let subject = rule.unwrap_or_else(|| {
                    if rule_index.is_number() {
                        format!("#{rule_index}")
                    } else {
                        "—".into()
                    }
                });
                (
                    key,
                    subject,
                    if t == "simulation.condition" {
                        0
                    } else if t == "simulation.rule" {
                        1
                    } else {
                        2
                    },
                )
            }
            _ if bridge.get(cursor).is_some_and(|r| r.raw == *v) => {
                let peer = bridge[cursor].pair.unwrap_or(cursor).min(cursor);
                cursor += 1;
                let req = logs::request(v);
                let subject = if !req.is_empty() {
                    req.into()
                } else {
                    v.get("name")
                        .or_else(|| v.get("eventID"))
                        .map(string)
                        .unwrap_or("—".into())
                };
                (json!(["bridge", peer]), subject, 5)
            }
            _ => {
                g.ignored += 1;
                continue;
            }
        };
        let key = json!([v["game"], identity]).to_string();
        let entry = buckets.entry(key.clone()).or_insert_with(|| Story {
            key,
            subject,
            unit,
            ..Default::default()
        });
        entry.steps.push((i, stage));
        entry.last = i;
    }
    g.stories = buckets.into_values().collect();
    for story in &mut g.stories {
        story.steps.sort_by(|&(i, a), &(j, b)| {
            match (rows[i]["simTicks"].as_f64(), rows[j]["simTicks"].as_f64()) {
                (Some(x), Some(y)) => x.total_cmp(&y).then(a.cmp(&b)).then(i.cmp(&j)),
                _ => i.cmp(&j),
            }
        });
    }
    let tick = |s: &Story| rows[s.steps.last().unwrap().0]["simTicks"].as_f64();
    let timed = g.stories.iter().all(|s| tick(s).is_some());
    g.stories.sort_by(|a, b| {
        if timed {
            tick(b)
                .unwrap()
                .total_cmp(&tick(a).unwrap())
                .then(b.last.cmp(&a.last))
        } else {
            b.last.cmp(&a.last)
        }
    });
    g
}
fn later(g: &Groups, rows: &[Value], s: &Story, target: &str) -> Option<usize> {
    let first = &rows[s.steps[0].0];
    let start = first["simTicks"].as_f64()?;
    if s.unit.is_none()
        && first["scope"] != "global"
        && !text(first, "phase").starts_with("global-")
    {
        return None;
    }
    g.stories
        .iter()
        .filter(|t| t.subject == target && t.unit == s.unit)
        .flat_map(|t| &t.steps)
        .filter_map(|&(i, k)| {
            let v = &rows[i];
            let tick = v["simTicks"].as_f64()?;
            (k == 1
                && v["game"] == first["game"]
                && tick >= start
                && (s.unit.is_some() || v["scope"] == "global")
                && (tick != start || i > s.last))
                .then_some((i, tick))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}
fn at(row: &Value, i: usize) -> String {
    let mut out = format!(
        "#{}",
        row.get("sequence")
            .map(string)
            .unwrap_or_else(|| (i + 1).to_string())
    );
    if row["simTicks"].is_number() {
        out.push_str(&format!(" · tick {}", row["simTicks"]))
    }
    if let t = logs::stamp(row)
        && t != "—"
    {
        out.push_str(&format!(" · {t}"))
    }
    out
}
fn reading(l: Locale, v: &Value) -> String {
    if v.is_null() {
        return msg(l, "m.noReading").into();
    }
    if v["amount"].is_number() {
        if v["capacity"].is_number() {
            return format!("{} / {}", v["amount"], v["capacity"]);
        }
        return string(&v["amount"]);
    }
    if v["actual"].is_number() {
        return format!("{}%", v["actual"]);
    }
    "—".into()
}
fn inventory(l: Locale, v: &Value) -> String {
    let a = &v["before"];
    let b = &v["after"];
    if a.is_null() {
        return message(l, "m.first", &[("value", reading(l, b))]);
    }
    if b.is_null() {
        return message(l, "m.lost", &[("value", reading(l, a))]);
    }
    let key = match (a["amount"].as_f64(), b["amount"].as_f64()) {
        (Some(a), Some(b)) if b > a => "m.increase",
        (Some(a), Some(b)) if b < a => "m.decrease",
        _ => "m.updated",
    };
    message(
        l,
        key,
        &[("before", reading(l, a)), ("after", reading(l, b))],
    )
}
fn transaction(l: Locale, v: &Value) -> String {
    let role = msg(
        l,
        if v["role"] == "creator" {
            "a.creator"
        } else {
            "a.sourceUnit"
        },
    );
    let stage = match text(v, "phase") {
        s @ ("changed" | "unobserved") => s,
        _ => "observed",
    };
    let mut result = format!(
        "{} · {role}",
        msg(l, &format!("a.transactionPhase.{stage}"))
    );
    let cargo = logs::cargo(v);
    if !cargo.is_empty() {
        result.push_str(&message(l, "a.transactionCargo", &[("cargo", cargo)]))
    }
    if let Some(rule) = hex(&v["transportRuleId"]) {
        result.push_str(&message(
            l,
            "m.transportRule",
            &[(
                "rule",
                INDEX[&rule]["name"].as_str().unwrap_or(&rule).to_owned(),
            )],
        ))
    }
    result
}
fn detail(
    p: Palette,
    rows: &[Value],
    g: &Groups,
    story: &Story,
    step_page: usize,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let mut body = stack().flex_1().gap_2().child(
        row()
            .flex_wrap()
            .child(heading(story.title(l)))
            .when_some(story.unit.clone(), |r, u| {
                r.child(muted(p, message(l, "m.instance", &[("unit", u)])))
            }),
    );
    let reference = &INDEX[&story.subject];
    if story.stage() <= 2 && reference.is_object() {
        body = body.child(muted(
            p,
            message(
                l,
                "m.source",
                &[
                    ("file", string(&reference["file"])),
                    ("line", string(&reference["line"])),
                ],
            ),
        ));
        for edge in reference["edges"].as_array().into_iter().flatten() {
            let name = string(&edge[1]);
            let match_text = IDS
                .get(&name.to_lowercase())
                .and_then(|target| later(g, rows, story, target))
                .map(|i| message(l, "m.targetSeen", &[("at", at(&rows[i], i))]))
                .unwrap_or_else(|| msg(l, "m.targetUnseen").into());
            body = body.child(muted(
                p,
                format!("{} → {name} · {match_text}", string(&edge[0])),
            ));
        }
    }
    if let Some(key) = match story.stage() {
        4 => Some("m.sampleHint"),
        3 => Some("m.txHint"),
        0..=2 => Some("m.correlation"),
        _ => None,
    } {
        body = body.child(muted(p, msg(l, key)))
    }
    let pages = story.steps.len().div_ceil(12);
    let page = step_page.min(pages - 1);
    for &(i, stage) in story.steps.iter().skip(page * 12).take(12) {
        let v = &rows[i];
        let mut card = stack()
            .flex_none()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(rgb(p.line))
            .child(muted(
                p,
                format!("{} · {}", at(v, i), msg(l, &format!("m.{}", STAGES[stage]))),
            ));
        match stage {
            0 => {
                if let Some(allowed) = v["nativeAllowed"].as_bool() {
                    card = card.child(msg(l, if allowed { "m.allowed" } else { "m.blocked" }));
                }
                card = card.child(evidence::eligibility(p, v, ""));
            }
            1 => {
                card = card.child(message(
                    l,
                    "m.ruleEntry",
                    &[(
                        "count",
                        v.get("applyCount").map(string).unwrap_or("—".into()),
                    )],
                ))
            }
            2 => card = card.child(evidence::resource_effects(p, &v["operations"], "")),
            3 => card = card.child(transaction(l, v)),
            4 => {
                card = card.child(inventory(l, v));
                let a = &v["after"];
                if a["amount"] == 0 {
                    card = card.child(msg(l, "m.depleted"))
                } else if a["amount"].is_number() && a["amount"] == a["capacity"] {
                    card = card.child(msg(l, "m.full"))
                }
                if let Some(txs) = tx_key(v).and_then(|key| g.transactions.get(&key)) {
                    for &j in txs.iter().take(3) {
                        let tx = &rows[j];
                        let cargo = logs::cargo(tx);
                        card = card.child(message(
                            l,
                            "m.nearby",
                            &[
                                (
                                    "tx",
                                    format!("{}/{}", tx["transactionSlot"], tx["transactionStamp"]),
                                ),
                                (
                                    "cargo",
                                    if cargo.is_empty() {
                                        msg(l, "m.unknown").into()
                                    } else {
                                        cargo
                                    },
                                ),
                            ],
                        ));
                    }
                }
                let ex = &v["staticRuleExample"];
                if ex["rule"].is_string() {
                    card = card.child(muted(
                        p,
                        format!(
                            "{} · {} · {}:{}",
                            msg(l, "a.staticExample"),
                            text(ex, "rule"),
                            text(ex, "file"),
                            ex["line"]
                        ),
                    ))
                }
            }
            _ => {
                card = card.child(match text(v, "channel") {
                    "invoke" => msg(l, "m.bridgeRequest").to_owned(),
                    "event" => message(
                        l,
                        "m.bridgeEvent",
                        &[
                            ("id", string(&v["eventID"])),
                            ("values", logs::bridge_fields(v)),
                        ],
                    ),
                    _ => message(
                        l,
                        "m.bridgeResult",
                        &[(
                            "value",
                            v["result"]
                                .get("value")
                                .map(string)
                                .unwrap_or_else(|| msg(l, "m.unknown").into()),
                        )],
                    ),
                })
            }
        }
        body = body.child(card)
    }
    body.when(pages > 1, |v| v.child(pager(true, page, pages, cx)))
}
fn pager(steps: bool, page: usize, pages: usize, cx: &Context<Studio>) -> Div {
    let go = move |s: &mut Studio, page: usize, cx: &mut Context<Studio>| {
        let n = &mut s.shell.devtool.live;
        if steps {
            n.step_page = page
        } else {
            n.page = page;
            n.story = None;
            n.step_page = 0
        }
        cx.notify()
    };
    row()
        .justify_center()
        .child(command(
            if steps {
                "dev-step-back"
            } else {
                "dev-story-back"
            },
            "‹",
            page > 0,
            false,
            cx,
            move |s, _, cx| go(s, page.saturating_sub(1), cx),
        ))
        .child(format!("{} / {pages}", page + 1))
        .child(command(
            if steps {
                "dev-step-next"
            } else {
                "dev-story-next"
            },
            "›",
            page + 1 < pages,
            false,
            cx,
            move |s, _, cx| go(s, page + 1, cx),
        ))
}
impl Studio {
    pub(super) fn stories(&self, p: Palette, lines: &[Value], cx: &Context<Self>) -> Div {
        let d = &self.shell.devtool;
        let n = &d.live;
        let l = p.language;
        let frozen = n.frozen.is_some();
        let rows = n.frozen.as_deref().unwrap_or(lines);
        let g = group(rows);
        let status = if n.filename.is_empty() {
            msg(l, if frozen { "m.paused" } else { "m.live" }).to_owned()
        } else {
            n.filename.clone()
        };
        let tools = row()
            .flex_wrap()
            .child(heading(msg(l, "m.title")))
            .child(muted(p, status))
            .child(command(
                "dev-freeze",
                msg(l, if frozen { "m.resume" } else { "m.freeze" }),
                !d.analysis.busy,
                false,
                cx,
                |s, _, cx| {
                    let d = &mut s.shell.devtool;
                    let n = &mut d.live;
                    n.frozen = if n.frozen.is_some() {
                        None
                    } else {
                        Some(n.filtered(s.language, &val(&d.logs, cx)))
                    };
                    n.page = 0;
                    n.step_page = 0;
                    n.story = None;
                    n.filename.clear();
                    n.error = None;
                    cx.notify()
                },
            ))
            .child(msg(l, "m.import"))
            .child(command(
                "dev-stories",
                msg(l, "d.chooseFile"),
                !d.analysis.busy,
                false,
                cx,
                |s, _, cx| s.pick_trace(2, cx),
            ))
            .child(muted(
                p,
                if d.analysis.names[2].is_empty() {
                    msg(l, "d.noFile").to_owned()
                } else {
                    d.analysis.names[2].clone()
                },
            ));
        let mut view = panel(p).gap_2().flex_none().child(tools);
        if !g.stories.is_empty() {
            view = view.child(Input::new(&d.mechanisms).small())
        }
        let q = val(&d.mechanisms, cx).trim().to_lowercase();
        let stories = g
            .stories
            .iter()
            .filter(|s| {
                q.is_empty()
                    || format!(
                        "{} {} {} {}",
                        s.title(l),
                        s.unit.as_deref().unwrap_or_default(),
                        s.subject,
                        msg(l, &format!("m.{}", STAGES[s.stage()]))
                    )
                    .to_lowercase()
                    .contains(&q)
            })
            .collect::<Vec<_>>();
        let pages = stories.len().div_ceil(8).max(1);
        let page = n.page.min(pages - 1);
        let selected = stories
            .iter()
            .find(|s| n.story.as_ref() == Some(&s.key))
            .copied()
            .or_else(|| stories.get(page * 8).copied());
        if let Some(selected) = selected {
            let mut choices = stack()
                .flex_none()
                .w(relative(0.28))
                .gap_1()
                .child(muted(p, msg(l, "m.subjects")));
            for (i, s) in stories.iter().skip(page * 8).take(8).enumerate() {
                let key = s.key.clone();
                choices = choices.child(
                    item(
                        ("dev-story", i),
                        s.key == selected.key,
                        cx,
                        move |s, _, cx| {
                            let n = &mut s.shell.devtool.live;
                            n.story = Some(key.clone());
                            n.step_page = 0;
                            cx.notify()
                        },
                    )
                    .h(px(48.))
                    .child(
                        stack()
                            .child(div().truncate().child(s.title(l)))
                            .child(muted(
                                p,
                                format!(
                                    "{} · {} · {}",
                                    msg(l, &format!("m.{}", STAGES[s.stage()])),
                                    s.unit.as_deref().unwrap_or("—"),
                                    s.steps.len()
                                ),
                            )),
                    ),
                );
            }
            if pages > 1 {
                choices = choices.child(pager(false, page, pages, cx))
            }
            view = view
                .child(muted(
                    p,
                    message(
                        l,
                        "m.coverage",
                        &[
                            ("groups", g.stories.len().to_string()),
                            ("ignored", g.ignored.to_string()),
                        ],
                    ),
                ))
                .child(div().flex().gap_3().child(choices).child(detail(
                    p,
                    rows,
                    &g,
                    selected,
                    n.step_page,
                    cx,
                )));
        } else {
            view = view.child(muted(
                p,
                msg(
                    l,
                    if !g.stories.is_empty() {
                        "a.noMatches"
                    } else if g.ignored > 0 {
                        "m.bridgeOnly"
                    } else {
                        "m.empty"
                    },
                ),
            ));
        }
        stack()
            .flex_none()
            .gap_3()
            .child(charts::hourly(p, &g, rows))
            .child(view)
    }
}
