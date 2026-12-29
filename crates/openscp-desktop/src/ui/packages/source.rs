//! Read-only native counterpart of TextPreview.vue. Byte positions always
//! refer to the decoded source, including CRLF and hidden overflow breaks.
use super::*;
use gpui_component::{
    Sizable,
    highlighter::SyntaxHighlighter,
    input::{InputEvent, Rope},
};
use resource_preview::Preview;
use std::ops::Range;
#[path = "source_syntax.rs"]
mod syntax;

const ROW_BYTES: usize = 16384;
fn language(t: u32) -> &'static str {
    match t {
        0x08068aec => "er2",
        0x67771f5c => "javascript",
        0x2c978db6 => "css",
        0xdd6233d6 => "html",
        0x0469a3f7 => "cpp",
        0x0a98eaf0 => "json",
        0x024a0e52 => "ini",
        _ => "text",
    }
}
pub(super) struct Source {
    pub(super) body: Arc<String>,
    encoding: &'static str,
    lang: &'static str,
    starts: Vec<u32>,
    // A minified file can contain a single enormous line. Only its visual
    // continuations affect the virtual list, never the source or copy range.
    continuations: Vec<usize>,
    widest: usize,
    highlighter: Option<SyntaxHighlighter>,
    er2_depths: Vec<u32>,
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
        let lang = language(t);
        let mut starts = vec![0u32];
        let mut continuations = vec![];
        let (mut widest, mut columns) = (0, 0);
        let mut pos = 0;
        let mut depth = 0;
        let mut er2_depths = vec![];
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
                if lang == "er2" {
                    er2_depths.push(depth);
                    depth = syntax::er2(row, depth, |_, _| {});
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
        // Tree creation is off the UI thread. Very large inputs get the same
        // plain-text fallback as the original viewer; search stays available.
        let highlighter = (body.len() <= 2 * 1024 * 1024
            && starts.len() <= 50000
            && !matches!(lang, "er2" | "ini" | "text")
            && !body.is_empty())
        .then(|| {
            let mut h = SyntaxHighlighter::new(lang);
            h.update(None, &Rope::from_str(&body));
            h
        });
        Self {
            body: Arc::new(body),
            encoding,
            lang,
            starts,
            continuations,
            widest,
            highlighter,
            er2_depths,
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
    fn display_row(
        &self,
        i: usize,
        p: Palette,
        reader: &Reader,
        owner: WeakEntity<Studio>,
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
        if self.lang == "er2" || self.lang == "ini" {
            styles = syntax::tokens(
                text,
                self.lang,
                self.er2_depths.get(i).copied().unwrap_or(0),
                p,
            );
        }
        let selected = reader.selection();
        if selected.start < range.end && selected.end > pos && !selected.is_empty() {
            let chosen = selected.start.saturating_sub(pos)..selected.end.min(range.end) - pos;
            styles = selection_styles(styles, chosen, p);
        }
        let run = StyledText::new(text.to_string()).with_highlights(styles);
        let hit = run.layout().clone();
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
            .text_size(px(13.))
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
            .child(div().flex_none().pr_4().child(run))
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                let pos = down(e.position);
                let _ = target.update(cx, |s, cx| {
                    let b = &mut s.shell.browser;
                    b.code_focus.focus(w);
                    let Some(Preview::Text(src)) = &b.preview else {
                        return;
                    };
                    let state = &mut b.deck.reader;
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
                    let b = &mut s.shell.browser;
                    let state = &mut b.deck.reader;
                    if state.drag && b.code_focus.is_focused(w) {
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
        let l = p.language;
        let reader = &b.deck.reader;
        let owner = cx.weak_entity();
        let mut bar = deck::toolbar(p)
            .child(muted(p, self.encoding))
            .when(self.lang != "text", |d| d.child(muted(p, self.lang)))
            .child(muted(
                p,
                format!("{} {}", workspace::number(self.rows()), l.t("行", "lines")),
            ));
        if !self.body.is_empty() {
            bar = bar.child(
                ctl(
                    "pkg-src-find",
                    l.t("查找", "Find"),
                    reader.query.is_some(),
                    cx,
                    |s, w, cx| s.toggle_source_find(w, cx),
                )
                .debug_selector(|| "pkg-src-find".into()),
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
                    .debug_selector(|| "pkg-src-selection".into()),
                );
            }
            bar = bar.child(
                ctl(
                    "pkg-src-copy",
                    if reader.copied == Some(true) {
                        l.t("已复制", "Copied")
                    } else {
                        l.t("全部复制", "Copy all")
                    },
                    false,
                    cx,
                    |s, _, cx| s.copy_source(true, cx),
                )
                .debug_selector(|| "pkg-src-copy".into()),
            );
        }
        let mut panel = stack().flex_1().min_h_0().min_w_0().child(bar);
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
                    }),
            );
        }
        let count = self.starts.len();
        let list = uniform_list("pkg-src-lines", count, move |range, _, cx| {
            let Some(entity) = owner.upgrade() else {
                return vec![];
            };
            let b = &entity.read(cx).shell.browser;
            let Some(src) = reader_source(b) else {
                return vec![];
            };
            if range.is_empty() || range.end > src.starts.len() {
                return vec![];
            }
            let start = src.starts[range.start] as usize;
            let end = src.row(range.end - 1).end;
            let spans = src
                .highlighter
                .as_ref()
                .filter(|_| start < end)
                .map(|h| h.styles(&(start..end), &library::syntax_theme(p.dark)))
                .unwrap_or_default();
            range
                .map(|i| src.display_row(i, p, &b.deck.reader, owner.clone(), &spans))
                .collect()
        })
        .with_width_from_item(Some(self.widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .size_full()
        .track_scroll(reader.scroll.clone());
        panel.child(
            div()
                .id("package-text")
                .track_focus(&b.code_focus)
                .debug_selector(|| "pkg-src-lines".into())
                .bg(rgb(p.bg))
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                    let key = &e.keystroke;
                    if key.modifiers.control || key.modifiers.platform {
                        match key.key.as_str() {
                            "f" => s.toggle_source_find(w, cx),
                            "c" => s.copy_source(false, cx),
                            "a" => {
                                let b = &mut s.shell.browser;
                                let len = reader_source(b).map_or(0, |s| s.body.len());
                                b.deck.reader.anchor = 0;
                                b.deck.reader.head = len;
                                cx.notify()
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }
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
        let x = px(col as f32 * 7.15 + 64.) - base.bounds().size.width / 3.;
        base.set_offset(point(-x.max(px(0.)), base.offset().y));
    }
}
impl Studio {
    fn toggle_source_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let state = &mut b.deck.reader;
        if state.query.take().is_some() {
            state.request = state.request.wrapping_add(1);
            state.matches.clear();
            state.pending = false;
            b.code_focus.focus(w);
        } else {
            let input = field(w, cx, "");
            cx.subscribe(&input, |s, input, e: &InputEvent, cx| {
                if s.shell.browser.deck.reader.query.as_ref() != Some(&input) {
                    return;
                }
                match e {
                    InputEvent::Change => s.search_source(val(&input, cx), cx),
                    InputEvent::PressEnter { .. } => s.step_source(1, cx),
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
        let b = &mut self.shell.browser;
        if let Some(Preview::Text(src)) = &b.preview {
            b.deck.reader.jump(src, n);
            cx.notify()
        }
    }
    fn search_source(&mut self, q: String, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some(Preview::Text(src)) = &b.preview else {
            return;
        };
        let state = &mut b.deck.reader;
        state.request = state.request.wrapping_add(1);
        state.matches.clear();
        state.cursor = 0;
        state.width = q.len();
        state.pending = !q.is_empty();
        state.drag = false;
        state.head = state.anchor;
        cx.notify();
        if q.is_empty() {
            return;
        }
        let token = (b.deck.generation, state.request);
        let body = src.body.clone();
        let task = cx
            .background_executor()
            .spawn(async move { find(&body, &q) });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.browser.deck;
                if (d.generation, d.reader.request) != token {
                    return;
                }
                d.reader.pending = false;
                d.reader.matches = results;
                s.step_source(0, cx)
            });
        })
        .detach()
    }
    fn copy_source(&mut self, all: bool, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some(Preview::Text(src)) = &b.preview else {
            return;
        };
        let state = &mut b.deck.reader;
        let text = if all {
            src.body.as_str()
        } else {
            &src.body[state.selection()]
        };
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        state.copied = Some(all);
        state.last_copy = state.last_copy.wrapping_add(1);
        let token = (b.deck.generation, state.last_copy);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.browser.deck;
                if (d.generation, d.reader.last_copy) == token {
                    d.reader.copied = None;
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
    fn package_source_languages_and_nested_er2_comments_are_stable() {
        for (id, name) in [
            (0x08068aec, "er2"),
            (0x67771f5c, "javascript"),
            (0x2c978db6, "css"),
            (0xdd6233d6, "html"),
            (0x0469a3f7, "cpp"),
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
        assert_eq!(src.er2_depths, vec![0, 2, 0]);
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
