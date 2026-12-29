//! Property and effect annotations share a topic rail. Rank groups before
//! filtering and copy the complete group even when only a subset is shown.
use super::*;
use sc_store::EffectAnnotation;
use std::collections::{BTreeMap, HashSet};
#[derive(Default)]
pub(super) struct Notes {
    pub(super) query: Option<Entity<InputState>>,
    pub(super) effects: Vec<EffectAnnotation>,
    pub(super) effect: bool,
    pub(super) expanded: Option<i64>,
    topic: [String; 2],
}
#[derive(Clone, Copy)]
enum Annotation<'a> {
    Property(&'a ResourceAnnotation),
    Effect(&'a EffectAnnotation),
}
impl<'a> Annotation<'a> {
    fn id(self) -> i64 {
        match self {
            Self::Property(n) => n.id,
            Self::Effect(n) => n.id,
        }
    }
    fn topic(self) -> &'a str {
        match self {
            Self::Property(n) => &n.topic,
            Self::Effect(n) => &n.tag,
        }
    }
    fn title(self) -> &'a str {
        match self {
            Self::Property(n) => &n.title,
            Self::Effect(n) => &n.tag,
        }
    }
    fn body(self) -> &'a str {
        match self {
            Self::Property(n) => &n.content,
            Self::Effect(n) => &n.note,
        }
    }
    fn path(self) -> &'a str {
        match self {
            Self::Property(n) => &n.package_path,
            Self::Effect(_) => "",
        }
    }
    fn package(self) -> &'a str {
        self.path().rsplit(['/', '\\']).next().unwrap_or_default()
    }
    fn time(self) -> String {
        let timestamp = match self {
            Self::Property(n) => n.updated_at,
            Self::Effect(n) => n.updated_at,
        };
        chrono::DateTime::from_timestamp_millis(timestamp)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default()
    }
    fn key(self) -> (u32, u32, u32) {
        match self {
            Self::Property(n) => (n.type_id, n.group_id, n.instance),
            Self::Effect(n) => (n.type_id, n.group_id, n.instance),
        }
    }
    fn tgi(self) -> String {
        let (t, g, i) = self.key();
        format!("{t:08x}:{g:08x}:{i:08x}")
    }
    fn matches(self, q: &str) -> bool {
        q.is_empty()
            || [self.title(), self.body(), self.topic(), self.path()]
                .iter()
                .any(|s| s.to_lowercase().contains(q))
            || self.tgi().contains(q)
    }
}
struct Group<'a> {
    label: &'a str,
    original: Vec<Annotation<'a>>,
    shown: Vec<Annotation<'a>>,
}
impl Group<'_> {
    fn resources(&self) -> usize {
        self.shown
            .iter()
            .map(|n| n.key())
            .collect::<HashSet<_>>()
            .len()
    }
    fn copy(&self) -> String {
        self.original
            .iter()
            .map(|n| format!("{}  {}", n.title(), n.tgi()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
fn groups<'a>(items: impl Iterator<Item = Annotation<'a>>, q: &str) -> Vec<Group<'a>> {
    let needle = q.trim().to_lowercase();
    let mut map = BTreeMap::new();
    for item in items {
        map.entry(item.topic()).or_insert_with(Vec::new).push(item);
    }
    let mut groups: Vec<_> = map
        .into_iter()
        .filter_map(|(label, original)| {
            let shown: Vec<_> = original
                .iter()
                .copied()
                .filter(|n| n.matches(&needle))
                .collect();
            (!shown.is_empty()).then_some(Group {
                label,
                original,
                shown,
            })
        })
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.original.len()));
    groups
}
impl Studio {
    fn delete_effect_note(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t("删除这条特效批注？", "Delete this effect annotation?"),
            None,
            &[l.t("取消", "Cancel"), l.t("删除", "Delete")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| {
                            a.block_on(service::effect_annotations::effect_annotation_delete(
                                &a.state, id,
                            ))
                        },
                        |s, _, cx| s.read_desk(cx),
                    )
                });
            }
        })
        .detach()
    }
    pub(super) fn notes_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let d = &self.shell.desk;
        let state = &d.annotations;
        let l = p.language;
        let q = state.query.as_ref().map(|q| val(q, cx)).unwrap_or_default();
        let effect = state.effect;
        let list = if effect {
            groups(state.effects.iter().map(Annotation::Effect), &q)
        } else {
            groups(d.notes.iter().map(Annotation::Property), &q)
        };
        let current = list
            .iter()
            .find(|g| g.label == state.topic[effect as usize])
            .or_else(|| list.first());
        let total: usize = list.iter().map(|g| g.shown.len()).sum();
        let mut header = row()
            .flex_none()
            .h(px(54.))
            .px_4()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(heading(Page::Notes.title(l)).text_size(px(18.)))
            .child(
                muted(
                    p,
                    format!(
                        "{} {}   ·   {} {}",
                        list.len(),
                        if effect {
                            l.t("个标签", "tags")
                        } else {
                            l.t("个分类", "topics")
                        },
                        total,
                        l.t("条笔记", "notes")
                    ),
                )
                .flex_1(),
            );
        if let Some(query) = &state.query {
            header = header
                .child(muted(p, l.t("搜索标题、正文或 TGI", "Search notes or TGI")))
                .child(
                    div().w(px(270.)).child(
                        Input::new(query)
                            .prefix(Icon::new(IconName::Search).size(px(14.)))
                            .cleanable(true),
                    ),
                )
        }
        header = header.child(tool(
            "notes-refresh",
            l.t("刷新", "Refresh"),
            lucide("RefreshCw"),
            p,
            cx,
            |s, _, cx| s.read_desk(cx),
        ));
        let mut modes = row().p_2().gap_1().flex_none();
        for (i, title) in [l.t("资源", "Property"), l.t("特效", "Effect")]
            .into_iter()
            .enumerate()
        {
            modes = modes.child(
                ctl(("notes-mode", i), title, false, cx, move |s, _, cx| {
                    let notes = &mut s.shell.desk.annotations;
                    notes.effect = i == 1;
                    notes.expanded = None;
                    cx.notify()
                })
                .flex_1()
                .when(i == effect as usize, |d| {
                    d.bg(rgb(p.active)).text_color(rgb(p.brand))
                }),
            )
        }
        let mut rail = scroll("topics").px_2();
        for (i, g) in list.iter().enumerate() {
            let topic = g.label.to_string();
            rail = rail.child(
                item(
                    ("topic", i),
                    current.is_some_and(|a| a.label == g.label),
                    cx,
                    move |s, _, cx| {
                        let n = &mut s.shell.desk.annotations;
                        n.topic[effect as usize] = topic.clone();
                        n.expanded = None;
                        cx.notify()
                    },
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(g.label.to_string()),
                )
                .child(muted(p, g.shown.len().to_string())),
            )
        }
        let side = stack()
            .flex_none()
            .w(px(230.))
            .bg(rgb(p.side))
            .border_r_1()
            .border_color(rgb(p.line))
            .child(modes)
            .child(rail);
        let mut right = stack().flex_1();
        if !effect
            && self
                .shell
                .buffer
                .as_ref()
                .is_some_and(|b| matches!(b.original.file, File::Note(_)))
        {
            right = right
                .p_3()
                .gap_2()
                .child(row().child(ctl(
                    "notes-return",
                    l.t("返回笔记列表", "Back to notes"),
                    false,
                    cx,
                    |s, w, cx| {
                        s.guard(w, cx, |s, _, cx| {
                            s.shell.buffer = None;
                            cx.notify()
                        })
                    },
                )))
                .child(self.text_panel(p, w, cx));
        } else if let Some(group) = current {
            let shared = group.shown.first().map(|n| n.package()).filter(|path| {
                !path.is_empty() && group.shown.iter().all(|n| n.package() == *path)
            });
            let all = group.copy();
            right = right.child(
                row()
                    .px_4()
                    .h(px(46.))
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(heading(group.label.to_owned()).truncate())
                    .child(
                        muted(
                            p,
                            format!(
                                "{} {}   ·   {}",
                                group.resources(),
                                if effect {
                                    l.t("个特效", "effects")
                                } else {
                                    l.t("个资源", "resources")
                                },
                                shared.unwrap_or_default()
                            ),
                        )
                        .truncate()
                        .flex_1(),
                    )
                    .child(ctl(
                        "copy-topic",
                        l.t("复制全部 TGI", "Copy all TGIs"),
                        false,
                        cx,
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(all.clone()))
                        },
                    )),
            );
            let mut rows = scroll("note-list").gap_0();
            for (i, n) in group.shown.iter().copied().enumerate() {
                let id = n.id();
                let expanded = state.expanded == Some(id);
                let key = n.tgi();
                let mut line = row().gap_1().child(
                    item(("note-open", i), expanded, cx, move |s, _, cx| {
                        let state = &mut s.shell.desk.annotations;
                        state.expanded = if expanded { None } else { Some(id) };
                        cx.notify()
                    })
                    .flex_1()
                    .min_w_0()
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(13.)),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(n.title().to_owned()),
                    )
                    .child(muted(p, format!("{:08x}", n.key().2)))
                    .child(
                        muted(
                            p,
                            if shared.is_none() { n.package() } else { "" }.to_owned(),
                        )
                        .truncate()
                        .flex_1(),
                    )
                    .child(muted(p, n.time())),
                );
                if let Annotation::Property(note) = n {
                    let note = note.clone();
                    line = line.child(tool(
                        ("note-edit", i),
                        l.t("编辑笔记", "Edit note"),
                        lucide("FilePen"),
                        p,
                        cx,
                        move |s, w, cx| {
                            let note = note.clone();
                            s.guard(w, cx, move |s, _, cx| s.open_note(note, cx))
                        },
                    ))
                }
                line = line
                    .child(tool(
                        ("copy-note", i),
                        l.t("复制 TGI", "Copy TGI"),
                        Icon::new(IconName::Copy),
                        p,
                        cx,
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(key.clone()))
                        },
                    ))
                    .child(tool(
                        ("remove-note", i),
                        l.t("删除笔记", "Delete note"),
                        lucide("Trash2"),
                        p,
                        cx,
                        move |s, w, cx| {
                            if effect {
                                s.delete_effect_note(id, w, cx)
                            } else {
                                s.remove_note(id, w, cx)
                            }
                        },
                    ));
                let mut record = stack()
                    .flex_none()
                    .py_1()
                    .px_3()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(line);
                if expanded {
                    let mut body = stack()
                        .pl_6()
                        .pb_2()
                        .pt_1()
                        .gap_2()
                        .child(muted(p, format!("{}    {}", n.tgi(), n.path())));
                    if let Annotation::Effect(e) = n
                        && let Some(t) = e.source_type_id
                    {
                        body = body.child(muted(
                            p,
                            format!(
                                "{}  ·  {t:08x}:{:08x}:{:08x}",
                                l.t("来源", "Source"),
                                e.source_group_id.unwrap_or_default(),
                                e.source_instance.unwrap_or_default()
                            ),
                        ))
                    }
                    if !n.body().is_empty() {
                        body = body.child(
                            gpui_component::text::TextView::markdown(
                                ("note-markdown", i),
                                n.body().to_string(),
                                w,
                                cx,
                            )
                            .selectable(true),
                        )
                    } else {
                        body = body.child(muted(p, l.t("没有正文", "No note text")))
                    }
                    record = record.child(body)
                }
                rows = rows.child(record)
            }
            right = right.child(rows)
        } else {
            right = right
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(IconName::File).size(px(24.)))
                .child(heading(if q.trim().is_empty() {
                    l.t("暂无笔记", "No notes")
                } else {
                    l.t("没有匹配的笔记", "No matching notes")
                }))
                .child(muted(
                    p,
                    l.t(
                        "可在资源包浏览器中添加批注。",
                        "Add an annotation in the package browser.",
                    ),
                ))
        }
        stack()
            .flex_1()
            .child(header)
            .child(div().flex().min_h_0().flex_1().child(side).child(right))
    }
}
#[cfg(test)]
mod tests {
    use super::{Annotation, EffectAnnotation, groups};
    #[test]
    fn effects_rank_before_filter_and_copy_all() {
        let row = |id, topic: &str, body: &str| EffectAnnotation {
            id,
            type_id: 0x1,
            group_id: 2,
            instance: 7,
            tag: topic.into(),
            note: body.into(),
            source_instance: None,
            source_group_id: None,
            source_type_id: None,
            created_at: 0,
            updated_at: 0,
        };
        let data = [
            row(1, "a", "test"),
            row(2, "z", "TEST"),
            row(3, "z", "other"),
        ];
        let list = groups(data.iter().map(Annotation::Effect), " test ");
        assert_eq!(list[0].label, "z");
        assert_eq!(list[0].resources(), 1);
        assert_eq!(list[0].copy().lines().count(), 2);
        assert!(list[0].copy().contains("00000001:00000002:00000007"));
    }
}
