//! Mirrors workspace/notes-model.ts. Build indices on data and query changes
//! so that hovering a row never reparses all of its siblings.
use super::*;
use gpui::{Animation, AnimationExt};
use gpui_component::tooltip::Tooltip;
use sc_store::EffectAnnotation;
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Notes {
    pub(super) query: Option<Entity<InputState>>,
    pub(super) effects: Vec<EffectAnnotation>,
    pub(super) effect: bool,
    pub(super) expanded: Option<i64>,
    selection: [String; 2],
    index: [Index; 2],
    feedback: Option<u64>,
    revision: u64,
    placeholder_en: Option<bool>,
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
    fn time(self, l: Locale) -> String {
        let timestamp = match self {
            Self::Property(n) => {
                if n.updated_at == 0 {
                    n.created_at
                } else {
                    n.updated_at
                }
            }
            Self::Effect(n) => {
                if n.updated_at == 0 {
                    n.created_at
                } else {
                    n.updated_at
                }
            }
        };
        chrono::DateTime::from_timestamp_millis(timestamp)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format(if l.0 {
                        "%-m/%-d/%y, %-I:%M:%S %p"
                    } else {
                        "%Y/%-m/%-d %H:%M:%S"
                    })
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

#[derive(Default)]
struct Index {
    topics: usize,
    total: usize,
    resources: usize,
    groups: Vec<Group>,
}
struct Group {
    label: String,
    // Indices point into the corresponding immutable desk result set.
    original: Vec<usize>,
    shown: Vec<usize>,
    package: Option<String>,
    resources: usize,
}
impl Index {
    fn build<'a>(items: impl Iterator<Item = Annotation<'a>>, query: &str) -> Self {
        let needle = query.trim().to_lowercase();
        let mut buckets = BTreeMap::<&str, Vec<(usize, Annotation<'a>)>>::new();
        let mut keys = HashSet::new();
        let mut total = 0;
        for (i, item) in items.enumerate() {
            total += 1;
            keys.insert(item.key());
            buckets.entry(item.topic()).or_default().push((i, item));
        }
        let topics = buckets.len();
        let mut groups = Vec::new();
        for (label, entries) in buckets {
            let package = entries[0].1.package();
            let uniform =
                !package.is_empty() && entries.iter().all(|(_, n)| n.package() == package);
            let mut visible = HashSet::new();
            let shown: Vec<_> = entries
                .iter()
                .filter_map(|(i, n)| {
                    if !n.matches(&needle) {
                        return None;
                    }
                    visible.insert(n.key());
                    Some(*i)
                })
                .collect();
            if !shown.is_empty() {
                groups.push(Group {
                    label: label.into(),
                    original: entries.iter().map(|(i, _)| *i).collect(),
                    shown,
                    package: uniform.then(|| package.to_owned()),
                    resources: visible.len(),
                });
            }
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.original.len()));
        Self {
            groups,
            total,
            topics,
            resources: keys.len(),
        }
    }
    fn summary(&self, effect: bool, l: Locale) -> String {
        let (total, count, resources) = (self.total, self.topics, self.resources);
        match (effect, l.0) {
            (false, false) => format!("{count} 个分类 · {total} 条批注 · 覆盖 {resources} 个资源"),
            (false, true) => format!("{count} topics · {total} notes · {resources} resources"),
            (true, false) => format!("{count} 个标签 · {total} 条批注 · 覆盖 {resources} 个效果"),
            (true, true) => format!("{count} tags · {total} notes · {resources} effects"),
        }
    }
    fn empty_text(&self, effect: bool, l: Locale) -> &'static str {
        if self.total > 0 {
            l.t(
                "没有匹配的批注——换个关键词试试",
                "No matching notes — try another keyword",
            )
        } else if effect {
            l.t(
                "还没有效果标签——在属性查看器中选中效果并创建",
                "No effect tags yet — select an effect in the property viewer and create one",
            )
        } else {
            l.t(
                "还没有批注——在源文件解析页右键任意资源行开始",
                "No notes yet — right-click any resource row in the package browser",
            )
        }
    }
}
impl Notes {
    pub(super) fn reindex(&mut self, items: &[ResourceAnnotation], cx: &App) {
        let q = self
            .query
            .as_ref()
            .map(|e| e.read(cx).value())
            .unwrap_or_default();
        self.index = [
            Index::build(items.iter().map(Annotation::Property), &q),
            Index::build(self.effects.iter().map(Annotation::Effect), &q),
        ];
        for (i, index) in self.index.iter().enumerate() {
            if !index.groups.iter().any(|g| self.selection[i] == g.label) {
                self.selection[i] = index
                    .groups
                    .first()
                    .map(|g| g.label.clone())
                    .unwrap_or_default();
            }
        }
        self.revision = self.revision.wrapping_add(1);
    }
    fn groups(&self) -> &[Group] {
        &self.index[self.effect as usize].groups
    }
    fn selected(&self) -> Option<usize> {
        self.groups()
            .iter()
            .position(|g| g.label == self.selection[self.effect as usize])
    }
    fn select(&mut self, i: usize) {
        if let Some(group) = self.groups().get(i) {
            self.selection[self.effect as usize] = group.label.clone();
            self.expanded = None;
        }
    }
    pub(super) fn setup(&mut self, l: Locale, w: &mut Window, cx: &mut Context<Studio>) {
        if self.query.is_none() {
            let q = field(w, cx, "");
            cx.subscribe(&q, |s, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    let d = &mut s.shell.desk;
                    d.annotations.reindex(&d.notes, cx);
                    cx.notify();
                }
            })
            .detach();
            self.query = Some(q);
        }
        if self.placeholder_en != Some(l.0) {
            self.placeholder_en = Some(l.0);
            if let Some(q) = &self.query {
                q.update(cx, |v, cx| {
                    v.set_placeholder(
                        l.t(
                            "搜索标题 / TGI / 笔记内容…",
                            "Search title / TGI / note text…",
                        ),
                        w,
                        cx,
                    )
                });
            }
        }
    }
}

impl Desk {
    fn annotation(&self, i: usize) -> Option<Annotation<'_>> {
        if self.annotations.effect {
            self.annotations.effects.get(i).map(Annotation::Effect)
        } else {
            self.notes.get(i).map(Annotation::Property)
        }
    }
    fn copy_group(&self) -> Option<String> {
        let state = &self.annotations;
        let group = state.groups().get(state.selected()?)?;
        Some(
            group
                .original
                .iter()
                .filter_map(|&i| self.annotation(i))
                .map(|n| format!("{} {}", n.title(), n.tgi()))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}

struct Interaction {
    rail: FocusHandle,
    scroll: ScrollHandle,
}
fn nav_key(key: &str, index: usize, count: usize) -> Option<usize> {
    let end = count.checked_sub(1)?;
    Some(match key {
        "up" => index.saturating_sub(1),
        "down" => (index + 1).min(end),
        "home" => 0,
        "end" => end,
        _ => return None,
    })
}
fn mode_tabs(state: &Notes, p: Palette, cx: &Context<Studio>) -> Div {
    let mut tabs = row()
        .flex_none()
        .w_full()
        .gap(px(3.))
        .p(px(3.))
        .rounded(crate::ui::control_radius())
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line));
    for (i, caption) in [
        p.language.t("Property", "Property"),
        p.language.t("Effect", "Effect"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = state.effect == (i == 1);
        tabs = tabs.child(
            row()
                .id(("notes-mode", i))
                .debug_selector(move || format!("notes-mode-{i}"))
                .flex_1()
                .min_w_0()
                .h(px(26.))
                .rounded(px(4.))
                .text_size(px(12.))
                .text_color(rgb(p.muted))
                .justify_center()
                .cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.text_color(rgb(p.ink)))
                .when(active, move |d| {
                    d.bg(rgb(p.active))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.ink))
                })
                .child(caption)
                .on_click(cx.listener(move |s, _, _, cx| {
                    let state = &mut s.shell.desk.annotations;
                    if state.effect != (i == 1) {
                        state.effect = i == 1;
                        state.expanded = None;
                        cx.notify()
                    }
                })),
        );
    }
    tabs
}
impl Studio {
    fn delete_effect_note(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "删除这条批注？此操作不可恢复。",
                "Delete this note? This can't be undone.",
            ),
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
}
#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "note_headless.rs"]
mod headless;
#[path = "note_pane.rs"]
mod pane;
#[cfg(test)]
mod tests {
    use super::{Annotation, Desk, EffectAnnotation, Index, Locale, nav_key};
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

        let mut d = Desk::default();
        let state = &mut d.annotations;
        state.effect = true;
        state.effects = data.to_vec();
        state.index[1] = Index::build(state.effects.iter().map(Annotation::Effect), " test ");
        state.select(0);
        let list = state.groups();
        assert_eq!(list[0].label, "z");
        assert_eq!(list[0].resources, 1);
        let copy = d.copy_group().unwrap();
        assert_eq!(copy.lines().count(), 2);
        assert!(copy.contains("00000001:00000002:00000007"));
    }
    #[test]
    fn package_header_and_global_counts_do_not_depend_on_the_filtered_subset() {
        let a = super::ResourceAnnotation {
            id: 1,
            type_id: 0x12,
            group_id: 3,
            instance: 0xabc,
            topic: "p".into(),
            title: "Plan".into(),
            package_path: "D:/one.package".into(),
            content: "水".into(),
            created_at: 10,
            updated_at: 20,
        };
        let b = super::ResourceAnnotation {
            id: 2,
            title: "other".into(),
            content: String::new(),
            package_path: "D:/two.package".into(),
            ..a.clone()
        };
        let idx = Index::build([&a, &b].into_iter().map(Annotation::Property), " plan ");
        assert_eq!(idx.groups[0].shown, [0]);
        assert_eq!(idx.groups[0].package, None);
        assert_eq!(
            idx.summary(false, Locale(false)),
            "1 个分类 · 2 条批注 · 覆盖 1 个资源"
        );
        assert_eq!(
            idx.summary(false, Locale(true)),
            "1 topics · 2 notes · 1 resources"
        );
        assert_eq!(
            Index::build([&a].into_iter().map(Annotation::Property), "00000ABC").groups[0]
                .package
                .as_deref(),
            Some("one.package")
        );
        assert_eq!(nav_key("end", 0, 4), Some(3));
        assert_eq!(nav_key("down", 3, 4), Some(3));
        assert_eq!(nav_key("up", 0, 4), Some(0));
        assert_eq!(nav_key("home", 2, 4), Some(0));
        assert_eq!(nav_key("end", 0, 0), None);
    }
}
