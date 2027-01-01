//! EvidenceValue, EvidenceDetail, CaptureQuality, ResourceEffects, RuleEligibility.
use super::*;
fn caption(l: Locale, name: &str) -> &'static str {
    msg(l, &format!("d.{name}"))
}
fn number(l: Locale, v: &Value) -> String {
    if v.is_number() {
        string(v)
    } else {
        caption(l, "notKnown").to_owned()
    }
}
fn marked(p: Palette, v: &Value, query: &str) -> StyledText {
    let s = string(v);
    let q = query.trim().to_lowercase();
    let mut spans = Vec::new();
    if !q.is_empty() {
        let hay = s.to_lowercase();
        for (offset, _) in hay.match_indices(&q) {
            let end = offset + q.len();
            if s.is_char_boundary(offset) && s.is_char_boundary(end) {
                spans.push((
                    offset..end,
                    HighlightStyle {
                        color: Some(rgb(p.ink).into()),
                        background_color: Some(rgb(p.active).into()),
                        underline: Some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(rgb(p.brand).into()),
                            wavy: false,
                        }),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    StyledText::new(s).with_highlights(spans)
}
fn table_row(p: Palette, cells: impl IntoIterator<Item = String>, header: bool) -> Div {
    let mut r = row()
        .gap_0()
        .w_full()
        .flex_none()
        .border_b_1()
        .border_color(rgb(p.line))
        .text_size(px(12.))
        .when(header, |r| {
            r.bg(rgb(p.side)).font_weight(FontWeight::SEMIBOLD)
        });
    for cell in cells {
        r = r.child(div().flex_1().min_w_0().px_1().py_2().child(cell))
    }
    r
}
pub(super) fn resource_effects(p: Palette, operations: &Value, q: &str) -> Div {
    let l = p.language;
    let mut table = stack().flex_none().gap_0().child(table_row(
        p,
        [
            "effectResource",
            "effectBefore",
            "effectAfter",
            "effectDelta",
            "effectCapacityBefore",
            "effectCapacityAfter",
            "effectStatus",
            "effectCheck",
        ]
        .map(|key| caption(l, key).into()),
        true,
    ));
    for op in operations.as_array().into_iter().flatten() {
        let status = match text(op, "status") {
            "observed" => "effectObserved",
            "read-error" => "effectReadError",
            "bin-not-found" => "effectBinMissing",
            "not-reached" => "effectNotReached",
            "not-mutated-range-condition" => "effectRange",
            "pending" => "effectPending",
            _ => "notKnown",
        };
        let check = match op["matchesInt32"].as_bool() {
            Some(true) => "effectMatch",
            Some(false) => "effectMismatch",
            None => "notKnown",
        };
        let mut line = row()
            .gap_0()
            .flex_none()
            .text_size(px(12.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .p_1()
                    .child(marked(p, &op["resourceId"], q)),
            );
        for cell in [
            number(l, &op["before"]["amount"]),
            number(l, &op["after"]["amount"]),
            number(l, &op["delta"]),
            number(l, &op["before"]["capacity"]),
            number(l, &op["after"]["capacity"]),
            caption(l, status).into(),
            caption(l, check).into(),
        ] {
            line = line.child(div().min_w_0().flex_1().p_1().child(cell))
        }
        table = table.child(line);
    }
    table
}
pub(super) fn eligibility(p: Palette, d: &Value, q: &str) -> Div {
    let l = p.language;
    let diag = &d["diagnosis"];
    let label = match text(diag, "reason") {
        "allowed" => "conditionAllowed",
        "control-flags" => "conditionControl",
        "input-shortfall" => "conditionInput",
        "capacity-shortfall" => "conditionCapacity",
        "range-below" => "conditionRangeBelow",
        "range-above" => "conditionRangeAbove",
        "minimum-apply" => "conditionMinimum",
        "bin-missing" => "conditionBinMissing",
        "read-error" => "effectReadError",
        _ => "conditionUnresolved",
    };
    let mut body = stack().gap_1().child(heading(caption(l, label)));
    if let Some(op) = diag["ordinal"]
        .as_u64()
        .and_then(|i| d["operations"].get(i as usize))
    {
        if let Some(resource) = op.get("resourceId") {
            body = body.child(
                row()
                    .child(caption(l, "effectResource"))
                    .child(marked(p, resource, q)),
            )
        }
        if op["status"] == "observed" {
            body = body.child(message(
                l,
                "d.conditionSnapshot",
                &[
                    ("amount", number(l, &op["bin"]["amount"])),
                    ("capacity", number(l, &op["bin"]["capacity"])),
                    ("input", number(l, &op["input"])),
                    ("output", number(l, &op["output"])),
                ],
            ));
        }
    }
    if d["countCapture"] == "captured" {
        body = body.child(message(
            l,
            "d.conditionCounts",
            &[
                (
                    "count",
                    if d["resourceCount"] == -1 {
                        caption(l, "conditionUnbounded").into()
                    } else {
                        number(l, &d["resourceCount"])
                    },
                ),
                ("minimum", number(l, &d["minApply"])),
                ("final", number(l, &d["finalApplyCount"])),
            ],
        ));
    }
    body.child(muted(p, caption(l, "conditionHint")))
}
fn disclose(
    key: String,
    label: String,
    p: Palette,
    a: &Analysis,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let open = a.details.contains(&key);
    let debug = key.clone();
    row()
        .id(SharedString::from(format!("dev-disclosure-{key}")))
        .debug_selector(move || format!("dev-detail-{debug}"))
        .flex_none()
        .h(px(26.))
        .gap_1()
        .cursor_pointer().map(crate::ui::pressable)
        .text_color(rgb(p.brand))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(px(13.)),
        )
        .child(label)
        .on_click(cx.listener(move |s, _, _, cx| {
            let a = &mut s.shell.devtool.analysis;
            if !a.details.remove(&key) {
                a.details.insert(key.clone());
            }
            cx.notify()
        }))
}
// Share the Markdown reader's FCode component, including syntax theme,
// selection, three collapse toggles and temporary copy confirmation.
#[derive(IntoElement)]
struct JsonBlock(Palette, SharedString, SharedString);
impl RenderOnce for JsonBlock {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        crate::ui::shell::library::preview::body(self.0, self.1, self.2, w, cx)
    }
}
fn code(
    p: Palette,
    key: String,
    title: String,
    v: &Value,
    a: &Analysis,
    cx: &Context<Studio>,
) -> Div {
    let out = stack()
        .flex_none()
        .gap_1()
        .child(disclose(key.clone(), title, p, a, cx));
    if !a.details.contains(&key) {
        return out;
    }
    let data = serde_json::to_string_pretty(v).unwrap_or_default();
    // A serialized JSON string has no literal line break, so it cannot
    // open or close this fenced code block.
    let source = format!("```json\n{data}\n```");
    out.child(
        div()
            .id(SharedString::from(format!("dev-raw-{key}")))
            .max_h(px(320.))
            .overflow_y_scroll()
            .child(JsonBlock(
                p,
                format!("dev-code-{key}").into(),
                source.into(),
            )),
    )
}
pub(super) fn quality(p: Palette, s: &Session, a: &Analysis, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut body = panel(p)
        .gap_2()
        .flex_none()
        .child(
            row()
                .flex_wrap()
                .child(caption(l, "importStatus"))
                .child(command(
                    "dev-status",
                    caption(l, "chooseFile"),
                    !a.busy,
                    false,
                    cx,
                    |s, _, cx| s.pick_trace(1, cx),
                ))
                .child(muted(
                    p,
                    if a.names[1].is_empty() {
                        caption(l, "noFile").to_string()
                    } else {
                        a.names[1].clone()
                    },
                )),
        )
        .child(muted(p, caption(l, "quality")))
        .child(muted(p, caption(l, "statusAssociation")));
    let Some(status) = &s.status else {
        return body.child(muted(p, caption(l, "notKnown")));
    };
    let counts = trace::counters(status);
    let records = s.rows.iter().filter(|r| r.source != "marker").count() as u64;
    let show = |c: Option<u64>| {
        c.map(|v| v.to_string())
            .unwrap_or_else(|| caption(l, "notKnown").to_owned())
    };
    let mut counters = row().flex_wrap().gap_3();
    for (name, count) in [
        "reported",
        "dropped",
        "decodeErrors",
        "errors",
        "hostErrors",
        "incompleteRequests",
    ]
    .into_iter()
    .zip(counts)
    {
        counters = counters.child(
            stack()
                .gap_1()
                .child(muted(p, caption(l, name)))
                .child(show(count)),
        );
    }
    let detached = match status["detached"].as_bool() {
        Some(true) => "yes",
        Some(false) => "no",
        None => "notKnown",
    };
    body = body
        .child(
            counters.child(
                stack()
                    .gap_1()
                    .child(muted(p, caption(l, "detached")))
                    .child(caption(l, detached)),
            ),
        )
        .when(counts[0].is_some_and(|c| c != records), |v| {
            v.child(
                div()
                    .text_color(rgb(p.danger))
                    .child(caption(l, "countMismatch")),
            )
        });
    if let Some(channels) = status["channels"].as_object().filter(|v| !v.is_empty()) {
        let columns = ["hits", "accepted", "filtered", "dropped", "queued"];
        body = body.child(table_row(
            p,
            std::iter::once("channel")
                .chain(columns)
                .map(|s| caption(l, s).to_owned()),
            true,
        ));
        for (channel, c) in channels {
            body = body.child(table_row(
                p,
                std::iter::once(channel.clone()).chain(columns.map(|k| show(trace::count(&c[k])))),
                false,
            ));
        }
    }
    body.child(code(
        p,
        "status".into(),
        caption(l, "rawStatus").into(),
        status,
        a,
        cx,
    ))
}
pub(super) fn invalid(p: Palette, s: &Session, a: &Analysis, cx: &Context<Studio>) -> Div {
    stack()
        .flex_none()
        .child(disclose(
            "invalid".into(),
            caption(p.language, "invalid").into(),
            p,
            a,
            cx,
        ))
        .when(a.details.contains("invalid"), |v| {
            v.child(muted(
                p,
                s.invalid
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ))
        })
}
pub(super) fn fields(
    p: Palette,
    session: &Session,
    i: usize,
    a: &Analysis,
    q: &str,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let r = &session.rows[i];
    let mut body = stack().gap_1().flex_none().text_size(px(12.));
    let mut scalar = row().flex_wrap().gap_3();
    for (k, v) in r.fields.as_object().into_iter().flatten() {
        let key = match k.as_str() {
            "ruleDefinition" | "resourceEffects" | "nativeSuccess" | "eligibility" | "unitSlot"
            | "unitPointer" | "unitStamp" | "resourceOwner" => caption(l, k).to_owned(),
            _ => k.clone(),
        };
        let cell = stack().gap_1().child(muted(p, key));
        if k == "path"
            && let Some(path) = v.as_str()
            && path.contains(['/', '\\'])
        {
            body = body.child(cell.w_full().child(row().child(
                path_text_with(p, ("dev-resource-path", i), path, marked(p, v, q)),
            )));
            continue;
        }
        match k.as_str() {
            "resourceEffects" => body = body.child(cell.child(resource_effects(p, v, q))),
            "eligibility" => body = body.child(cell.child(eligibility(p, v, q))),
            "resourceOwner" if v == "unit-local" => {
                scalar = scalar.child(cell.child(caption(l, "unitLocalOwner")))
            }
            _ if v.is_object() || v.is_array() => body = body.child(cell.child(marked(p, v, q))),
            _ => scalar = scalar.child(cell.child(marked(p, v, q))),
        }
    }
    body = stack().flex_none().gap_2().child(scalar).child(body);
    for (key, show) in [
        (
            "ruleDefinitionHint",
            r.fields.get("ruleDefinition").is_some(),
        ),
        (
            "resourceEffectsHint",
            r.fields.get("resourceEffects").is_some(),
        ),
        ("unitEffectsHint", r.fields["resourceOwner"] == "unit-local"),
    ] {
        if show {
            body = body.child(muted(p, caption(l, key)))
        }
    }
    if let Some(issue) = r.issue {
        body = body.child(muted(p, caption(l, issue)))
    }
    if !r.changes.is_empty() {
        body = body.child(
            row()
                .child(caption(l, "changes"))
                .child(div().bg(rgb(p.active)).child(r.changes.join(", "))),
        )
    }
    body = body.child(code(
        p,
        format!("raw-{i}"),
        caption(l, "detail").into(),
        &r.raw,
        a,
        cx,
    ));
    if let Some(peer) = r.pair {
        let raw = &session.rows[peer].raw;
        body = body.child(code(
            p,
            format!("pair-{i}"),
            format!("{} #{}", caption(l, "pair"), string(&raw["sequence"])),
            raw,
            a,
            cx,
        ))
    }
    body
}
