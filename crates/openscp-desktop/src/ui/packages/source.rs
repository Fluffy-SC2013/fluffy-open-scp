//! Read-only native counterpart of TextPreview.vue. Byte positions always
//! refer to the decoded source, including CRLF and hidden overflow breaks.
use super::*;
use gpui::transparent_black;
use gpui_component::{
    Sizable,
    highlighter::SyntaxHighlighter,
    input::{InputEvent, Rope},
};
use resource_preview::Preview;
use std::ops::Range;
#[path = "source_embed.rs"]
mod embed;
#[path = "source_stream.rs"]
mod stream;
#[path = "source_syntax.rs"]
mod syntax;
pub(in crate::ui::shell) use embed::CodePreview;
pub(super) use stream::read_large;

const ROW_BYTES: usize = 16384;
fn language(t: u32) -> &'static str {
    match t {
        0x08068aec => "er2",
        0x67771f5c => "javascript",
        0x2c978db6 => "css",
        0xdd6233d6 => "html",
        0x0a98eaf0 => "json",
        0x024a0e52 => "ini",
        _ => "text",
    }
}
pub(super) struct Source {
    pub(super) body: Arc<String>,
    encoding: &'static str,
    shader: Option<shader::Family>,
    lang: &'static str,
    starts: Vec<u32>,
    // A minified file can contain a single enormous line. Only its visual
    // continuations affect the virtual list, never the source or copy range.
    continuations: Vec<usize>,
    widest: usize,
    highlighter: Option<SyntaxHighlighter>,
    viewport_syntax: std::sync::Mutex<Option<SyntaxHighlighter>>,
    comment_depths: Vec<u32>,
    tail: Option<stream::Tail>,
}
#[derive(Default)]
pub(super) struct Reader {
    query: Option<Entity<InputState>>,
    matches: Vec<u32>,
    cursor: usize,
    width: usize,
    anchor: usize,
    head: usize,
    drag: bool,
    request: u64,
    pending: bool,
    loading_more: bool,
    load_error: Option<String>,
    copied: Option<bool>,
    last_copy: u64,
    scroll: UniformListScrollHandle,
}
fn reader_source(b: &Browser) -> Option<&Source> {
    match b.preview.as_ref()? {
        Preview::Text(s) => Some(s),
        _ => None,
    }
}
impl Source {
    pub(super) fn new(t: u32, body: String, encoding: &'static str) -> Self {
        Self::indexed(language(t), body, encoding, 0, true)
    }
    pub(super) fn shader(family: shader::Family, body: String) -> Self {
        let lang = if family == shader::Family::Fragments {
            "hlsl"
        } else {
            "text"
        };
        let mut source = Self::indexed(lang, body, "", 0, false);
        source.shader = Some(family);
        source
    }
    fn indexed(
        lang: &'static str,
        body: String,
        encoding: &'static str,
        mut depth: u32,
        tree: bool,
    ) -> Self {
        let mut starts = vec![0u32];
        let mut continuations = vec![];
        let (mut widest, mut columns) = (0, 0);
        let mut pos = 0;
        let mut comment_depths = vec![];
        for line in body.split('\n') {
            if pos != 0 {
                starts.push(pos as u32)
            }
            let mut tail = line;
            loop {
                let mut n = ROW_BYTES.min(tail.len());
                while !tail.is_char_boundary(n) {
                    n -= 1
                }
                let row = &tail[..n];
                // Conservative width estimate so a CJK row can win over ASCII.
                let len = row.len() + 3 * row.bytes().filter(|&b| b == b'\t').count();
                if len > columns {
                    widest = starts.len() - 1;
                    columns = len
                }
                if matches!(lang, "er2" | "hlsl") {
                    comment_depths.push(depth);
                    depth = if lang == "er2" {
                        syntax::er2(row, depth, |_, _| {})
                    } else {
                        syntax::hlsl(row, depth, |_, _| {})
                    };
                }
                pos += n;
                tail = &tail[n..];
                if tail.is_empty() {
                    break;
                }
                continuations.push(starts.len());
                starts.push(pos as u32);
            }
            pos += 1;
        }
        // Tree creation is off the UI thread. Very large inputs only parse
        // their visible slice, keeping search and copy on the decoded source.
        let highlighter = (tree
            && body.len() <= 2 * 1024 * 1024
            && starts.len() <= 50000
            && !matches!(lang, "er2" | "ini" | "text" | "hlsl")
            && !body.is_empty())
        .then(|| {
            let mut h = SyntaxHighlighter::new(lang);
            h.update(None, &Rope::from_str(&body));
            h
        });
        // Compile the grammar on the worker once, even if the file is too
        // large for a full tree. Scrolling only changes the parser input.
        let viewport_syntax = std::sync::Mutex::new(
            (tree && highlighter.is_none() && !matches!(lang, "er2" | "ini" | "text" | "hlsl"))
                .then(|| SyntaxHighlighter::new(lang)),
        );
        Self {
            body: Arc::new(body),
            encoding,
            shader: None,
            lang,
            starts,
            continuations,
            widest,
            highlighter,
            viewport_syntax,
            comment_depths,
            tail: None,
        }
    }
    fn row(&self, i: usize) -> Range<usize> {
        let start = self.starts[i] as usize;
        let next = self
            .starts
            .get(i + 1)
            .map_or(self.body.len(), |n| *n as usize);
        let line = &self.body[start..next];
        let line = line.strip_suffix('\n').unwrap_or(line);
        start..start + line.strip_suffix('\r').unwrap_or(line).len()
    }
    fn row_at(&self, pos: usize) -> usize {
        self.starts
            .partition_point(|v| (*v as usize) <= pos)
            .saturating_sub(1)
    }
    // Monaco's emptySelectionClipboard copies the full logical line. Forced
    // list breaks for long minified sources are not newline characters.
    fn line_for_copy(&self, pos: usize) -> &str {
        let pos = pos.min(self.body.len());
        let start = self.body[..pos].rfind('\n').map_or(0, |v| v + 1);
        let end = self.body[pos..]
            .find('\n')
            .map_or(self.body.len(), |v| pos + v + 1);
        &self.body[start..end]
    }
    fn line_number(&self, i: usize) -> String {
        match self.continuations.binary_search(&i) {
            Ok(_) => "↪".into(),
            Err(n) => (i + 1 - n).to_string(),
        }
    }
    fn rows(&self) -> usize {
        if self.body.is_empty() {
            0
        } else {
            self.starts.len() - self.continuations.len()
        }
    }
    fn display_row<T: Host>(
        &self,
        i: usize,
        p: Palette,
        reader: &Reader,
        focused: bool,
        owner: WeakEntity<T>,
        spans: &[(Range<usize>, HighlightStyle)],
    ) -> Stateful<Div> {
        let range = self.row(i);
        let text = &self.body[range.clone()];
        let mut styles = vec![];
        let left = spans.partition_point(|(r, _)| r.end <= range.start);
        for (r, style) in &spans[left..] {
            if r.start >= range.end {
                break;
            }
            let a = r.start.max(range.start) - range.start;
            let b = r.end.min(range.end) - range.start;
            if b > a {
                styles.push((a..b, *style))
            }
        }
        let pos = range.start;
        if matches!(self.lang, "er2" | "ini" | "hlsl") {
            styles = syntax::tokens(
                text,
                self.lang,
                self.comment_depths.get(i).copied().unwrap_or(0),
                p,
            );
        }
        if !reader.matches.is_empty() {
            let first = reader
                .matches
                .partition_point(|&at| at as usize + reader.width <= range.start);
            let last = reader
                .matches
                .partition_point(|&at| (at as usize) < range.end);
            if first < last {
                let hits = reader.matches[first..last].iter().map(|&at| {
                    let start = at as usize;
                    let end = (start + reader.width).min(range.end);
                    (
                        start.saturating_sub(pos)..end - pos,
                        HighlightStyle {
                            background_color: Some(
                                rgb(if p.dark { 0x614c24 } else { 0xffedaf }).into(),
                            ),
                            ..Default::default()
                        },
                    )
                });
                styles = gpui::combine_highlights(styles, hits).collect();
            }
        }
        let selected = reader.selection();
        if selected.start < range.end && selected.end > pos && !selected.is_empty() {
            let chosen = selected.start.saturating_sub(pos)..selected.end.min(range.end) - pos;
            styles = selection_styles(styles, chosen, p);
        }
        let run = StyledText::new(text.to_string()).with_highlights(styles);
        let hit = run.layout().clone();
        let caret = (focused && selected.is_empty() && self.row_at(reader.head) == i).then(|| {
            (
                hit.clone(),
                reader.head.saturating_sub(pos).min(range.len()),
            )
        });
        let empty = text.is_empty();
        let map = move |point| {
            pos + hit
                .index_for_position(point)
                .unwrap_or_else(|n| n)
                .min(range.len())
        };
        let down = map.clone();
        let target = owner.clone();
        row()
            .id(("pkg-code-row", i))
            .gap_0()
            .cursor_text()
            .h(px(20.))
            .line_height(px(20.))
            .text_size(px(12.))
            .font_family("Consolas")
            .whitespace_nowrap()
            .child(
                div()
                    .w(px(64.))
                    .flex_none()
                    .pr_3()
                    .text_right()
                    .text_color(rgb(p.muted))
                    .child(self.line_number(i)),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .pr_4()
                    .child(run)
                    .when_some(caret, |d, (layout, index)| {
                        d.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, w, _| {
                                    let at = if empty {
                                        bounds.origin
                                    } else {
                                        layout.position_for_index(index).unwrap_or(bounds.origin)
                                    };
                                    w.paint_quad(gpui::fill(
                                        Bounds::new(
                                            point(at.x, bounds.origin.y + px(2.)),
                                            gpui::size(px(1.), px(16.)),
                                        ),
                                        rgb(p.ink),
                                    ));
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                    }),
            )
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                let pos = down(e.position);
                let _ = target.update(cx, |s, cx| {
                    s.focus().focus(w);
                    let Some((src, state)) = s.edit() else { return };
                    let range = src.row(i);
                    match e.click_count {
                        2 => {
                            let token = word(&src.body, range, pos);
                            state.anchor = token.start;
                            state.head = token.end;
                        }
                        3.. => {
                            state.anchor = range.start;
                            state.head = range.end;
                        }
                        _ => {
                            if !e.modifiers.shift {
                                state.anchor = pos
                            }
                            state.head = pos;
                        }
                    }
                    state.drag = e.click_count == 1;
                    cx.notify()
                });
            })
            .on_mouse_move(move |e, w, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let _ = owner.update(cx, |s, cx| {
                    if s.focus().is_focused(w)
                        && let Some((_, state)) = s.edit()
                        && state.drag
                    {
                        let at = map(e.position);
                        if state.head != at {
                            state.head = at;
                            cx.notify()
                        }
                    }
                });
            })
    }
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>, b: &Browser) -> Div {
        self.view(p, cx, &b.deck.reader, &b.code_focus, "pkg-src".into())
    }
    fn view<T: Host>(
        &self,
        p: Palette,
        cx: &Context<T>,
        reader: &Reader,
        focus: &FocusHandle,
        id: SharedString,
    ) -> Div {
        let l = p.language;
        let finder = id.clone();
        let selection = id.clone();
        let copy = id.clone();
        let owner = cx.weak_entity();
        let mut bar = row()
            .flex_none()
            .flex_wrap()
            .gap(px(8.))
            .when(self.shader.is_some() || !self.encoding.is_empty(), |d| {
                d.child(muted(
                    p,
                    self.shader
                        .map(|family| family.label(l))
                        .unwrap_or(self.encoding),
                ))
            })
            .when(self.shader.is_none() && self.lang != "text", |d| {
                d.child(muted(p, self.lang))
            })
            .child(muted(
                p,
                format!("{} {}", workspace::number(self.rows()), l.t("行", "lines")),
            ));
        if self.tail.is_some() {
            bar = bar.child(muted(
                p,
                if reader.loading_more {
                    l.t("加载中…", "Loading…")
                } else {
                    l.t("已显示部分内容", "Partial preview")
                },
            ));
        }
        if let Some(error) = &reader.load_error {
            bar = bar.child(crate::ui::feedback::banner(p, &error));
        }
        if !self.body.is_empty() {
            bar = bar.child(div().flex_1());
            bar = bar.child(
                ctl(
                    "pkg-src-find",
                    l.t("查找", "Find"),
                    reader.query.is_some(),
                    cx,
                    |s, w, cx| s.toggle_source_find(w, cx),
                )
                .h(px(24.))
                .rounded(px(3.))
                .when(reader.query.is_none(), |d| {
                    d.bg(transparent_black()).text_color(rgb(p.muted))
                })
                .debug_selector(move || format!("{finder}-find")),
            );
            if !reader.selection().is_empty() {
                bar = bar.child(
                    ctl(
                        "pkg-src-selection",
                        if reader.copied == Some(false) {
                            l.t("已复制", "Copied")
                        } else {
                            l.t("复制选区", "Copy selection")
                        },
                        false,
                        cx,
                        |s, _, cx| s.copy_source(false, cx),
                    )
                    .h(px(24.))
                    .rounded(px(3.))
                    .bg(transparent_black())
                    .text_color(rgb(p.muted))
                    .debug_selector(move || format!("{selection}-selection")),
                );
            }
            bar = bar.child(
                ctl(
                    "pkg-src-copy",
                    if reader.copied == Some(true) {
                        l.t("已复制", "Copied")
                    } else {
                        l.t("复制", "Copy")
                    },
                    false,
                    cx,
                    |s, _, cx| s.copy_source(true, cx),
                )
                .h(px(24.))
                .rounded(px(3.))
                .bg(transparent_black())
                .text_color(rgb(p.muted))
                .debug_selector(move || format!("{copy}-copy")),
            );
        }
        let mut panel = stack()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .p(px(10.))
            .gap(px(8.))
            .child(bar);
        if let Some(query) = &reader.query {
            let total = reader.matches.len();
            let status = if reader.pending {
                "…".to_string()
            } else if total == 0 {
                l.t("无结果", "No matches").into()
            } else {
                format!("{}/{}", reader.cursor + 1, total)
            };
            panel = panel.child(
                deck::toolbar(p)
                    .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                        match e.keystroke.key.as_str() {
                            "escape" => s.toggle_source_find(w, cx),
                            "f3" | "enter" => {
                                s.step_source(if e.keystroke.modifiers.shift { -1 } else { 1 }, cx)
                            }
                            _ => return,
                        }
                        w.prevent_default();
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(100.))
                            .child(Input::new(query).small().cleanable(true)),
                    )
                    .when(!query.read(cx).value().is_empty(), |d| {
                        d.child(muted(p, status))
                    })
                    .when(total > 1, |d| {
                        d.child(ctl("src-prev", "↑", false, cx, |s, _, cx| {
                            s.step_source(-1, cx)
                        }))
                        .child(
                            ctl("src-next", "↓", false, cx, |s, _, cx| {
                                s.step_source(1, cx)
                            })
                            .debug_selector(|| "src-next".into()),
                        )
                    })
                    .child(
                        explorer::small_button(
                            "src-close-find",
                            IconName::Close,
                            l.t("关闭查找 (Esc)", "Close find (Esc)"),
                            p,
                            cx,
                            |s, w, cx| s.toggle_source_find(w, cx),
                        )
                        .debug_selector(|| "src-close-find".into()),
                    ),
            );
        }
        let count = self.starts.len();
        let list = uniform_list("pkg-src-lines", count, move |range, window, cx| {
            let Some(entity) = owner.upgrade() else {
                return vec![];
            };
            let host = entity.read(cx);
            let Some((src, reader)) = host.source() else {
                return vec![];
            };
            if range.is_empty() || range.end > src.starts.len() {
                return vec![];
            }
            let start = src.starts[range.start] as usize;
            let end = src.row(range.end - 1).end;
            // GPUI also invokes this callback for the one row used to
            // measure horizontal extent. That row can be at EOF off screen.
            let measuring = range.len() == 1 && range.start == src.widest;
            let more = (!measuring
                && src.tail.is_some()
                && !reader.loading_more
                && reader.load_error.is_none()
                && src.body.len().saturating_sub(end) < 40_000)
                .then_some(host.generation());
            let spans = if measuring {
                vec![]
            } else {
                src.visible_styles(start..end, p.dark)
            };
            let focused = host.focus().is_focused(window);
            let rows = range
                .map(|i| src.display_row(i, p, reader, focused, owner.clone(), &spans))
                .collect();
            if let Some(generation) = more {
                let owner = owner.clone();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| s.load_more(generation, cx));
                });
            }
            rows
        })
        .with_width_from_item(Some(self.widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .size_full()
        .track_scroll(reader.scroll.clone());
        panel.child(
            div()
                .id("package-text")
                .track_focus(focus)
                .debug_selector(move || format!("{id}-lines"))
                .bg(rgb(if p.dark { 0x111827 } else { 0xffffff }))
                .border_1()
                .border_color(rgb(p.line))
                .rounded(px(3.))
                .py(px(12.))
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                    let key = &e.keystroke;
                    if key.modifiers.control || key.modifiers.platform {
                        match key.key.as_str() {
                            "f" => {
                                if let Some(input) = s.query() {
                                    input.update(cx, |v, cx| v.focus(w, cx));
                                } else {
                                    s.toggle_source_find(w, cx)
                                }
                            }
                            "c" => s.copy_source(false, cx),
                            "a" => {
                                let Some((src, state)) = s.edit() else { return };
                                state.anchor = 0;
                                state.head = src.body.len();
                                cx.notify()
                            }
                            "home" | "end" => s.move_source_caret(e, cx),
                            _ => return,
                        }
                    } else {
                        match key.key.as_str() {
                            "escape" if s.query().is_some() => s.toggle_source_find(w, cx),
                            "f3" if s.query().is_some() => {
                                s.step_source(if key.modifiers.shift { -1 } else { 1 }, cx)
                            }
                            "left" | "right" | "up" | "down" | "home" | "end" => {
                                s.move_source_caret(e, cx)
                            }
                            _ => return,
                        }
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                }))
                .child(list),
        )
    }
}
fn word(s: &str, row: Range<usize>, position: usize) -> Range<usize> {
    let pos = position.clamp(row.start, row.end);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let start = s[row.start..pos]
        .rfind(|c: char| !is_word(c))
        .map_or(row.start, |n| {
            row.start + n + s[row.start + n..].chars().next().unwrap().len_utf8()
        });
    let end = s[pos..row.end]
        .find(|c: char| !is_word(c))
        .map_or(row.end, |n| pos + n);
    start..end
}
// GPUI text runs cannot overlap. Keep the token colours on each side.
fn selection_styles(
    styles: Vec<(Range<usize>, HighlightStyle)>,
    r: Range<usize>,
    p: Palette,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = vec![];
    for (span, style) in styles {
        if span.start < r.start {
            out.push((span.start..span.end.min(r.start), style))
        }
        if span.end > r.end {
            out.push((span.start.max(r.end)..span.end, style))
        }
    }
    let at = out.partition_point(|(s, _)| s.start < r.start);
    out.insert(
        at,
        (
            r,
            HighlightStyle {
                color: Some(rgb(p.ink).into()),
                background_color: Some(rgb(if p.dark { 0x264f78 } else { 0xb6dbff }).into()),
                ..Default::default()
            },
        ),
    );
    out
}
fn find(body: &str, q: &str) -> Vec<u32> {
    if q.is_empty() {
        return vec![];
    }
    let query = q.to_ascii_lowercase();
    body.to_ascii_lowercase()
        .match_indices(query.as_str())
        .map(|(n, _)| n as u32)
        .collect()
}
impl Reader {
    fn move_caret(&mut self, src: &Source, key: &str, ctrl: bool, shift: bool) {
        let at = self.head.min(src.body.len());
        let line = src.row_at(at);
        let row = src.row(line);
        let selection = self.selection();
        let next = match key {
            "home" if ctrl => 0,
            "end" if ctrl => src.body.len(),
            "home" => row.start,
            "end" => row.end,
            "left" if !shift && !selection.is_empty() => selection.start,
            "right" if !shift && !selection.is_empty() => selection.end,
            "left" if at > 0 => {
                let before = &src.body[..at];
                if before.ends_with("\r\n") {
                    at - 2
                } else {
                    at - before.chars().next_back().unwrap().len_utf8()
                }
            }
            "right" if at < src.body.len() => {
                let after = &src.body[at..];
                if after.starts_with("\r\n") {
                    at + 2
                } else {
                    at + after.chars().next().unwrap().len_utf8()
                }
            }
            "up" | "down" => {
                let destination = if key == "up" {
                    line.saturating_sub(1)
                } else {
                    (line + 1).min(src.starts.len() - 1)
                };
                let column = src.body[row.start..at].chars().count();
                let other = src.row(destination);
                src.body[other.clone()]
                    .char_indices()
                    .nth(column)
                    .map_or(other.end, |(offset, _)| other.start + offset)
            }
            _ => at,
        };
        self.head = next;
        if !shift {
            self.anchor = next;
        }
        self.drag = false;
        let line = src.row_at(next);
        self.scroll.scroll_to_item(line, ScrollStrategy::Center);
        let scroll = self.scroll.0.borrow().base_handle.clone();
        let offset = scroll.offset();
        let col = src.body[src.row(line).start..next].chars().count();
        let x = px(col as f32 * 6.6 + 64.);
        let right = scroll.bounds().size.width - px(16.);
        if x + offset.x > right {
            scroll.set_offset(point((right - x).min(px(0.)), offset.y));
        } else if x + offset.x < px(64.) {
            scroll.set_offset(point(px(64.) - x, offset.y));
        }
    }
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    fn jump(&mut self, src: &Source, step: isize) {
        if self.matches.is_empty() {
            return;
        }
        self.cursor =
            (self.cursor as isize + step).rem_euclid(self.matches.len() as isize) as usize;
        self.anchor = self.matches[self.cursor] as usize;
        self.head = self.anchor + self.width;
        self.drag = false;
        let line = src.row_at(self.anchor);
        self.scroll
            .scroll_to_item_strict(line, ScrollStrategy::Center);
        let base = self.scroll.0.borrow().base_handle.clone();
        let col = src.body[src.starts[line] as usize..self.anchor]
            .chars()
            .count();
        let x = px(col as f32 * 6.6 + 64.) - base.bounds().size.width / 3.;
        base.set_offset(point(-x.max(px(0.)), base.offset().y));
    }
}
// Both hosts use this exact reader and interaction path. Only the package
// browser can request another chunk from the archive.
impl Host for Studio {
    fn source(&self) -> Option<(&Source, &Reader)> {
        let b = &self.shell.browser;
        Some((reader_source(b)?, &b.deck.reader))
    }
    fn edit(&mut self) -> Option<(&Source, &mut Reader)> {
        let b = &mut self.shell.browser;
        let Preview::Text(src) = b.preview.as_ref()? else {
            return None;
        };
        Some((src, &mut b.deck.reader))
    }
    fn focus(&self) -> &FocusHandle {
        &self.shell.browser.code_focus
    }
    fn generation(&self) -> u64 {
        self.shell.browser.deck.generation
    }
    fn load_more(&mut self, generation: u64, cx: &mut Context<Self>) {
        self.load_source_tail(generation, cx);
    }
}

trait Host: Sized + 'static {
    fn source(&self) -> Option<(&Source, &Reader)>;
    fn edit(&mut self) -> Option<(&Source, &mut Reader)>;
    fn focus(&self) -> &FocusHandle;
    fn generation(&self) -> u64;
    fn load_more(&mut self, _generation: u64, _cx: &mut Context<Self>) {}
    fn query(&self) -> Option<&Entity<InputState>> {
        self.source()?.1.query.as_ref()
    }
    fn move_source_caret(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        if let Some((src, state)) = self.edit() {
            let mods = e.keystroke.modifiers;
            state.move_caret(
                src,
                &e.keystroke.key,
                mods.control || mods.platform,
                mods.shift,
            );
            cx.notify();
        }
    }
    fn toggle_source_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, state)) = self.edit() else {
            return;
        };
        if state.query.take().is_some() {
            state.request = state.request.wrapping_add(1);
            state.matches.clear();
            state.pending = false;
            self.focus().focus(w);
        } else {
            let input = field(w, cx, "");
            cx.subscribe(&input, |s, input, e: &InputEvent, cx| {
                if s.query() != Some(&input) {
                    return;
                }
                match e {
                    InputEvent::Change => s.search_source(val(&input, cx), cx),
                    _ => {}
                }
            })
            .detach();
            input.update(cx, |v, cx| v.focus(w, cx));
            state.query = Some(input);
        }
        cx.notify()
    }
    fn step_source(&mut self, n: isize, cx: &mut Context<Self>) {
        if let Some((src, state)) = self.edit() {
            state.jump(src, n);
            cx.notify()
        }
    }
    fn search_source(&mut self, q: String, cx: &mut Context<Self>) {
        self.find_source(q, false, cx);
    }
    fn find_source(&mut self, q: String, append: bool, cx: &mut Context<Self>) {
        let generation = self.generation();
        let Some((src, state)) = self.edit() else {
            return;
        };
        state.request = state.request.wrapping_add(1);
        if !append {
            state.matches.clear();
            state.cursor = 0;
            state.head = state.anchor;
        }
        state.width = q.len();
        state.pending = !q.is_empty();
        state.drag = false;
        cx.notify();
        if q.is_empty() {
            return;
        }
        let token = (generation, state.request);
        let body = src.body.clone();
        let task = cx
            .background_executor()
            .spawn(async move { find(&body, &q) });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.generation() != token.0 {
                    return;
                }
                let Some((_, reader)) = s.edit() else { return };
                if reader.request != token.1 {
                    return;
                }
                reader.pending = false;
                reader.matches = results;
                if append {
                    reader.cursor = reader.cursor.min(reader.matches.len().saturating_sub(1));
                    cx.notify();
                } else {
                    s.step_source(0, cx)
                }
            });
        })
        .detach()
    }
    fn copy_source(&mut self, all: bool, cx: &mut Context<Self>) {
        let generation = self.generation();
        let Some((src, state)) = self.edit() else {
            return;
        };
        let text = if all {
            src.body.as_str()
        } else if state.selection().is_empty() {
            src.line_for_copy(state.head)
        } else {
            &src.body[state.selection()]
        };
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        state.copied = Some(all);
        state.last_copy = state.last_copy.wrapping_add(1);
        let token = (generation, state.last_copy);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.generation() != token.0 {
                    return;
                }
                let Some((_, reader)) = s.edit() else { return };
                if reader.last_copy == token.1 {
                    reader.copied = None;
                    cx.notify()
                }
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HighlightStyle, Locale, Palette, ROW_BYTES, Reader, Source, find, language,
        selection_styles,
        syntax::{self, Kind},
        word,
    };
    #[test]
    fn package_source_multibyte_long_rows_keep_byte_ranges_and_cross_row_matches() {
        let value = format!("a\r\n{}地图🎨\r\n地图库\n", "b".repeat(ROW_BYTES - 1));
        let src = Source::new(0, value.clone(), "UTF-8");
        assert_eq!(src.rows(), 4);
        assert_eq!(src.starts.len(), 5);
        assert_eq!(&src.body[src.row(0)], "a");
        assert_eq!(src.line_number(2), "↪");
        assert_eq!(src.line_number(3), "3");
        assert_eq!(src.body.as_str(), value);
        let mut state = Reader {
            matches: find(&src.body, "B地"),
            width: "B地".len(),
            ..Default::default()
        };
        state.jump(&src, 0);
        assert_eq!(&src.body[state.selection()], "b地");
        state.matches = find(&src.body, "地图");
        state.width = "地图".len();
        state.jump(&src, -1);
        assert_eq!(state.cursor, 1);
        assert_eq!(src.row_at(state.anchor), 3);
        assert_eq!(&src.body[word(&src.body, src.row(3), state.head)], "地图库");
        state.jump(&src, 1);
        assert_eq!(src.row_at(state.anchor), 2);
        assert!(find(&src.body, "").is_empty());
    }
    #[test]
    fn package_source_shift_arrows_preserve_unicode_and_crlf() {
        let src = Source::new(0, "地🗺\r\n图B\n".into(), "UTF-8");
        let mut state = Reader::default();
        assert_eq!(src.line_for_copy(3), "地🗺\r\n");
        assert_eq!(src.line_for_copy(src.row(1).start), "图B\n");
        for _ in 0..3 {
            state.move_caret(&src, "right", false, true);
        }
        assert_eq!(&src.body[state.selection()], "地🗺\r\n");
        state.move_caret(&src, "left", false, true);
        assert_eq!(&src.body[state.selection()], "地🗺");
        state.move_caret(&src, "down", false, false);
        assert_eq!(state.head, src.row(1).end);
        state.move_caret(&src, "home", false, true);
        assert_eq!(&src.body[state.selection()], "图B");
        state.move_caret(&src, "end", true, false);
        assert_eq!(state.head, src.body.len());
    }
    #[test]
    fn package_source_languages_and_nested_er2_comments_are_stable() {
        for (id, name) in [
            (0x08068aec, "er2"),
            (0x67771f5c, "javascript"),
            (0x2c978db6, "css"),
            (0xdd6233d6, "html"),
            (0x0a98eaf0, "json"),
            (0x024a0e52, "ini"),
        ] {
            assert_eq!(language(id), name);
            assert!(super::rows::text_type(id));
        }
        let src = Source::new(
            0x08068aec,
            "unitRule test #< 嵌套 #<\n#> 子注释 #>\nend".into(),
            "UTF-8",
        );
        assert_eq!(src.comment_depths, vec![0, 2, 0]);
        let row = "UnitRule x -id 12 true foo@bar \"$tag 中文\" # note";
        let mut got = vec![];
        assert_eq!(syntax::er2(row, 0, |r, k| got.push((&row[r], k))), 0);
        for expected in [
            ("UnitRule", Kind::Keyword),
            ("-id", Kind::Attribute),
            ("12", Kind::Number),
            ("true", Kind::Operand),
            ("foo@bar", Kind::Variable),
            ("$tag", Kind::Variable),
            ("# note", Kind::Comment),
        ] {
            assert!(got.contains(&expected), "{got:?}");
        }
        for dark in [false, true] {
            let p = Palette::new(Locale(false), dark);
            let styles = syntax::tokens(row, "er2", 0, p);
            let selected = selection_styles(styles, 4..17, p);
            assert!(selected.windows(2).all(|v| v[0].0.end <= v[1].0.start));
            assert!(
                selected
                    .iter()
                    .any(|(r, s)| *r == (4..17) && s.background_color.is_some())
            );
            assert_eq!(
                selection_styles(vec![(0..9, HighlightStyle::default())], 1..3, p).len(),
                3
            );
        }
    }
}
