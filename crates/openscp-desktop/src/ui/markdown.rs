//! Pure Markdown operations operate in UTF-8 bytes. The native input API
//! accepts UTF-16 ranges, including for selections containing CJK and emoji.
use super::*;
use gpui::EntityInputHandler;
use gpui_component::input::RopeExt;
use std::ops::Range;
pub(super) fn counts(text: &str) -> (usize, usize) {
    let mut words = 0;
    let mut chars = 0;
    let mut in_word = false;
    let latin = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c,'_'|'\''|'’'|'\u{1100}'..='\u{11ff}'|'\u{ac00}'..='\u{d7af}'|'\u{3131}'..='\u{318e}')
    };
    let mut iter = text.chars().peekable();
    while let Some(c) = iter.next() {
        if !c.is_whitespace() {
            chars += c.len_utf16()
        }
        if matches!(c,'\u{3400}'..='\u{4dbf}'|'\u{4e00}'..='\u{9fff}'|'\u{3041}'..='\u{3096}'|'\u{30a1}'..='\u{30fa}'|'\u{f900}'..='\u{faff}'|'\u{20000}'..='\u{323af}')
        {
            words += 1;
            in_word = false
        } else if latin(c) {
            if !in_word {
                words += 1
            }
            in_word = true
        } else if c != '-' || !iter.peek().is_some_and(|c| latin(*c)) {
            in_word = false
        }
    }
    (words, chars)
}
fn fence(line: &str) -> Option<(char, usize, bool)> {
    let line = line.trim();
    let first = line.chars().next()?;
    if !matches!(first, '`' | '~') {
        return None;
    }
    let n = line.chars().take_while(|c| *c == first).count();
    (n >= 3).then_some((first, n, n == line.len()))
}
fn open(text: &str) -> Option<(usize, char, usize)> {
    let mut start = None;
    for (i, line) in text.split('\n').enumerate() {
        if let Some((c, n, empty)) = fence(line) {
            match start {
                None => start = Some((i, c, n)),
                Some((_, chr, count)) if chr == c && n >= count && empty => start = None,
                _ => {}
            }
        }
    }
    start
}
pub(super) fn unclosed(text: &str) -> Option<usize> {
    open(text).map(|(i, _, _)| i + 1)
}
fn list_marker(line: &str) -> Option<(&'static str, usize, String)> {
    let trimmed = line.trim_start();
    let prefix = line.len() - trimmed.len();
    if matches!(trimmed.as_bytes().first(), Some(b'-' | b'+' | b'*'))
        && trimmed.as_bytes().get(1) == Some(&b' ')
    {
        let task = matches!(trimmed.get(2..6), Some("[ ] " | "[x] " | "[X] "));
        let n = if task { 6 } else { 2 };
        return Some((
            if task { "task" } else { "bullet" },
            prefix + n,
            format!("{}{}", &line[..prefix + 2], if task { "[ ] " } else { "" }),
        ));
    }
    let n = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&n) && matches!(trimmed.get(n..n + 2), Some(". " | ") ")) {
        return Some((
            "ordered",
            prefix + n + 2,
            format!(
                "{}{}{}",
                &line[..prefix],
                trimmed[..n].parse::<u32>().ok()? + 1,
                &trimmed[n..n + 2]
            ),
        ));
    }
    None
}
fn strip<'a>(line: &'a str, k: &str) -> Option<&'a str> {
    if k == "quote" {
        let rest = line.trim_start().strip_prefix('>')?;
        return Some(rest.strip_prefix(' ').unwrap_or(rest));
    }
    let (kind, n, _) = list_marker(line)?;
    (kind == k || kind == "task" && k == "bullet").then(|| &line[n..])
}
fn byte(text: &str, utf16: usize) -> usize {
    let mut len = 0;
    for (i, c) in text.char_indices() {
        if len >= utf16 {
            return i;
        }
        len += c.len_utf16()
    }
    text.len()
}
struct Change {
    range: Range<usize>,
    text: String,
    selection: Range<usize>,
}
fn transform(text: &str, range: Range<usize>, key: &str, l: Locale) -> Option<Change> {
    let mut r = range;
    let selected = &text[r.clone()];
    let start = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[r.end..].find('\n').map_or(text.len(), |i| i + r.end);
    let lead = if start == r.start { "" } else { "\n" };
    let mut selection = None;
    let payload = match key {
        "enter" => {
            if !selected.is_empty() || open(&text[..end]).is_some() {
                return None;
            }
            let line = &text[start..r.start];
            let (_, size, marker) = list_marker(line)?;
            if line[size..].trim().is_empty() {
                r = start..end;
                line[..line.len() - line.trim_start().len()].to_string()
            } else {
                format!("\n{marker}")
            }
        }
        "**" | "*" | "`" | "~~" => {
            let n = key.len();
            if text[..r.start].ends_with(key) && text[r.end..].starts_with(key) {
                r = r.start - n..r.end + n;
                selection = Some(0..selected.len());
                selected.into()
            } else {
                let body = if !selected.is_empty() {
                    selected
                } else {
                    match key {
                        "**" => l.t("加粗文字", "bold text"),
                        "*" => l.t("斜体文字", "italic text"),
                        "`" => l.t("代码", "code"),
                        _ => l.t("文字", "text"),
                    }
                };
                selection = Some(n..n + body.len());
                format!("{key}{body}{key}")
            }
        }
        "link" => {
            let title = if selected.is_empty() {
                l.t("链接文字", "link text")
            } else {
                selected
            };
            let url = "https://example.com";
            let offset = title.len() + 3;
            selection = Some(offset..offset + url.len());
            format!("[{title}]({url})")
        }
        "table" => {
            let col = l.t("列标题", "Column");
            let offset = lead.len() + 2;
            selection = Some(offset..offset + col.len());
            format!("{lead}| {col} | {col} | {col} |\n| --- | --- | --- |\n| | | |\n")
        }
        "block" => {
            let line_end = text[r.start..]
                .find('\n')
                .map_or(text.len(), |i| r.start + i);
            if let Some((i, chr, n)) = open(&text[..line_end]) {
                let lines = text.split('\n').collect::<Vec<_>>();
                let offset = |until: usize| {
                    lines
                        .iter()
                        .take(until)
                        .map(|s| s.len() + 1)
                        .sum::<usize>()
                        .min(text.len())
                };
                let last = (i + 1..lines.len()).find(|j| {
                    fence(lines[*j]).is_some_and(|(c, k, empty)| c == chr && k >= n && empty)
                });
                r = offset(i)..offset(last.map_or(i + 1, |j| j + 1));
                selection = Some(0..0);
                if let Some(j) = last {
                    let mut body = lines[i + 1..j].join("\n");
                    if j + 1 < lines.len() {
                        body.push('\n')
                    }
                    body
                } else {
                    String::new()
                }
            } else {
                if selected.lines().any(|line| fence(line).is_some()) {
                    return None;
                }
                let body = lead.len() + 4;
                selection = Some(body..body + selected.len());
                format!("{lead}```\n{selected}\n```\n")
            }
        }
        "indent" if selected.is_empty() => "  ".into(),
        _ => {
            r = start..end;
            let lines = text[r.clone()].split('\n').collect::<Vec<_>>();
            let remove = lines.iter().all(|line| strip(line, key).is_some());
            lines
                .iter()
                .map(|line| {
                    if key == "indent" {
                        return format!("  {line}");
                    }
                    if key == "outdent" {
                        return line
                            .strip_prefix("  ")
                            .or_else(|| line.strip_prefix([' ', '\t']))
                            .unwrap_or(line)
                            .to_string();
                    }
                    if key.starts_with('#') {
                        let n = line.bytes().take_while(|c| *c == b'#').count();
                        let title =
                            if (1..=6).contains(&n) && line[n..].starts_with(char::is_whitespace) {
                                line[n..].trim_start()
                            } else {
                                line
                            };
                        return if line.strip_prefix(key).and_then(|s| s.strip_prefix(' '))
                            == Some(title)
                        {
                            title.to_string()
                        } else {
                            format!("{key} {title}")
                        };
                    }
                    let bare = strip(line, key)
                        .map(|body| {
                            format!("{}{body}", &line[..line.len() - line.trim_start().len()])
                        })
                        .unwrap_or_else(|| line.to_string());
                    if remove {
                        return bare;
                    }
                    let prefix = match key {
                        "quote" => "> ",
                        "task" => "- [ ] ",
                        "bullet" => "- ",
                        "ordered" => "1. ",
                        _ => "",
                    };
                    format!("{prefix}{bare}")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    };
    let selection = selection.unwrap_or_else(|| {
        let end = payload.len();
        if key == "enter" || (key == "indent" && selected.is_empty()) {
            end..end
        } else {
            0..end
        }
    });
    Some(Change {
        selection: r.start + selection.start..r.start + selection.end,
        range: r,
        text: payload,
    })
}
fn apply_change(
    state: &mut InputState,
    change: Change,
    w: &mut Window,
    cx: &mut Context<InputState>,
) {
    let text = state.value();
    let start = text[..change.range.start].encode_utf16().count();
    let end = start + text[change.range.clone()].encode_utf16().count();
    state.replace_text_in_range(Some(start..end), &change.text, w, cx);
    state.focus(w, cx);
    let selection = change.selection;
    let pos = state.text().offset_to_position(selection.end);
    state.set_cursor_position(pos, w, cx);
    if !selection.is_empty() {
        // gpui-component 0.5.1 has no public range setter. Its input handler
        // applies each endpoint relative to the corresponding end of the
        // replaced range. Reaffirm the selected bytes, then finish composing
        // immediately. The edit above remains the single Change notification.
        let head = selection.start - change.range.start;
        let body = &change.text[head..head + selection.len()];
        let a = start + change.text[..head].encode_utf16().count();
        let b = a + body.encode_utf16().count();
        state.replace_and_mark_text_in_range(Some(a..b), body, Some(0..0), w, cx);
        state.unmark_text(w, cx);
    }
}

impl Studio {
    pub(super) fn format_markdown(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.shell.working {
            return false;
        }
        let Some(buffer) = self.shell.desk.tabs.current() else {
            return false;
        };
        let l = self.language;
        let applied = buffer.input.update(cx, |state, cx| {
            if state.marked_text_range(w, cx).is_some() {
                return false;
            }
            let Some(sel) = state.selected_text_range(false, w, cx) else {
                return false;
            };
            let text = state.value();
            let pos = byte(&text, sel.range.start)..byte(&text, sel.range.end);
            let Some(change) = transform(&text, pos, key, l) else {
                return false;
            };
            apply_change(state, change, w, cx);
            true
        });
        if applied {
            cx.notify()
        }
        applied
    }
    pub(super) fn markdown_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let e = &event.keystroke;
        let key = match (e.modifiers.control || e.modifiers.platform, e.key.as_str()) {
            (true, "b") => "**",
            (true, "i") => "*",
            (false, "enter") if !e.modifiers.shift => "enter",
            (false, "tab") if e.modifiers.shift => "outdent",
            (false, "tab") => "indent",
            _ => return,
        };
        if self.format_markdown(key, w, cx) {
            cx.stop_propagation();
            w.prevent_default()
        }
    }
}
pub(super) fn toolbar(p: Palette, warning: Option<usize>, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut bar = row()
        .px(px(8.))
        .py(px(4.))
        .gap(px(2.))
        .flex_wrap()
        .flex_none()
        .border_b_1()
        .border_color(rgb(p.line));
    for (i, (key, icon, tip)) in [
        ("#", "Heading1", l.t("一级标题", "Heading 1")),
        ("##", "Heading2", l.t("二级标题", "Heading 2")),
        ("**", "Bold", l.t("加粗（Ctrl+B）", "Bold (Ctrl+B)")),
        ("*", "Italic", l.t("斜体（Ctrl+I）", "Italic (Ctrl+I)")),
        ("`", "CodeXml", l.t("行内代码", "Inline code")),
        ("block", "Braces", l.t("代码块", "Code block")),
        ("quote", "Quote", l.t("引用", "Quote")),
        ("bullet", "List", l.t("无序列表", "Bullet list")),
        ("ordered", "ListOrdered", l.t("有序列表", "Numbered list")),
        ("task", "ListTodo", l.t("任务列表", "Task list")),
        ("link", "Link", l.t("链接", "Link")),
        ("table", "Table2", l.t("表格", "Table")),
    ]
    .into_iter()
    .enumerate()
    {
        bar = bar.child(
            tool(
                ("markdown-op", i),
                tip,
                lucide(icon),
                p,
                cx,
                move |s, w, cx| {
                    s.format_markdown(key, w, cx);
                },
            )
            .debug_selector(move || format!("doc-op-{key}"))
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default()),
        );
    }
    bar.when_some(warning, |d, line| {
        d.child(
            row()
                .ml_auto()
                .gap(px(5.))
                .text_size(px(12.))
                .text_color(rgb(0xe2b341))
                .child(lucide("Info").size(px(12.)))
                .child(if l.0 {format!("The code fence on line {line} is unclosed; the preview treats everything after it as code")}else{format!("第 {line} 行的代码围栏未闭合，预览会把它后面的内容都当作代码")}),
        )
    })
}
#[cfg(test)]
mod tests {
    use super::{Locale, byte, counts, transform, unclosed};
    #[test]
    fn counts_and_utf16_are_consistent() {
        assert_eq!(counts("你好 well-known 한글 編集"), (6, 16));
        assert_eq!(byte("中🌳abc", 3), "中🌳".len());
    }
    #[test]
    fn lists_and_fences() {
        let apply = |text: &str| {
            transform(text, text.len()..text.len(), "enter", Locale(false)).map(|v| v.text)
        };
        assert_eq!(apply("  - [X] test").unwrap(), "\n  - [ ] ");
        assert_eq!(apply("9. 句子").unwrap(), "\n10. ");
        assert_eq!(apply("- ").unwrap(), "");
        assert_eq!(apply("```rs\n- test"), None);
        assert_eq!(unclosed("\n~~~\n```\n"), Some(2));
        assert_eq!(unclosed("```rust\nfoo\n```\n"), None);
    }

    #[test]
    fn original_placeholders_and_ranges() {
        let zh = Locale(false);
        let prefix = "🌳中文";
        for (key, expected) in [
            ("**", "加粗文字"),
            ("*", "斜体文字"),
            ("`", "代码"),
            ("link", "https://example.com"),
            ("table", "列标题"),
        ] {
            let change = transform(prefix, prefix.len()..prefix.len(), key, zh).unwrap();
            let text = format!("{prefix}{}", change.text);
            assert_eq!(&text[change.selection], expected);
        }
        for key in ["**", "*", "`", "block"] {
            let x = transform(prefix, 0..prefix.len(), key, zh).unwrap();
            assert_eq!(&x.text[x.selection.clone()], prefix);
            let y = transform(&x.text, x.selection, key, zh).unwrap();
            assert_eq!(y.text.trim_end(), prefix);
        }
        for key in ["#", "##", "quote", "ordered", "task", "bullet", "indent"] {
            let text = "alpha\n乙";
            let x = transform(text, 1..text.len(), key, zh).unwrap();
            assert_eq!(x.selection, 0..x.text.len());
            let undo = if key == "indent" { "outdent" } else { key };
            assert_eq!(
                transform(&x.text, x.selection, undo, zh).unwrap().text,
                text
            );
        }
    }
    #[cfg(feature = "overview-tests")]
    #[test]
    fn input_selects_url_and_replaces_only_placeholder_after_unicode() {
        use super::{InputState, apply_change};
        use gpui::{AppContext, EntityInputHandler, TestAppContext};
        let mut app = TestAppContext::single();
        app.update(gpui_component::init);
        let (_, cx) = app.add_window_view(|w, cx| InputState::new(w, cx).multi_line(true));
        cx.update(|w, cx| {
            let text = "你好🌳标题";
            let input = cx.new(|cx| InputState::new(w, cx).multi_line(true).default_value(text));
            input.update(cx, |s, cx| {
                let change =
                    transform(text, "你好🌳".len()..text.len(), "link", Locale(false)).unwrap();
                apply_change(s, change, w, cx);
                assert!(s.marked_text_range(w, cx).is_none());
                let range = s.selected_text_range(false, w, cx).unwrap().range;
                assert_eq!(range, 9..28);
                s.replace_text_in_range(None, "test", w, cx);
                assert_eq!(s.value().as_str(), "你好🌳[标题](test)");
            });
        });
    }
}
