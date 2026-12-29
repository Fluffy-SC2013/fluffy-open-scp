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
    caret: usize,
}
fn transform(text: &str, range: Range<usize>, key: &str, l: Locale) -> Option<Change> {
    let mut r = range;
    let selected = &text[r.clone()];
    let start = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[r.end..].find('\n').map_or(text.len(), |i| i + r.end);
    let lead = if start == r.start { "" } else { "\n" };
    let mut caret = None;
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
            if !selected.is_empty()
                && text[..r.start].ends_with(key)
                && text[r.end..].starts_with(key)
            {
                r = r.start - n..r.end + n;
                selected.into()
            } else {
                let body = if selected.is_empty() {
                    l.t("文字", "text")
                } else {
                    selected
                };
                caret = Some(n + body.len());
                format!("{key}{body}{key}")
            }
        }
        "link" => {
            let title = if selected.is_empty() {
                l.t("链接", "Link")
            } else {
                selected
            };
            caret = Some(title.len() + 11);
            format!("[{title}](https://)")
        }
        "table" => {
            let col = l.t("列", "Column");
            caret = Some(lead.len() + 2 + col.len() + 2);
            format!("{lead}| {col} 1 | {col} 2 | {col} 3 |\n| --- | --- | --- |\n|  |  |  |\n")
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
                caret = Some(0);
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
                caret = Some(lead.len() + 4 + selected.len());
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
                        let title = if (1..=6).contains(&n) && line[n..].starts_with(' ') {
                            line[n..].trim_start()
                        } else {
                            line
                        };
                        return if n == key.len() && title != *line {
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
    Some(Change {
        caret: r.start + caret.unwrap_or(payload.len()),
        range: r,
        text: payload,
    })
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
            let range = text[..change.range.start].encode_utf16().count()
                ..text[..change.range.end].encode_utf16().count();
            state.replace_text_in_range(Some(range), &change.text, w, cx);
            let position = state.text().offset_to_position(change.caret);
            state.set_cursor_position(position, w, cx);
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
        ("**", "Bold", l.t("粗体", "Bold")),
        ("*", "Italic", l.t("斜体", "Italic")),
        ("`", "CodeXml", l.t("行内代码", "Inline code")),
        ("block", "Braces", l.t("代码块", "Code block")),
        ("quote", "Quote", l.t("引用", "Quote")),
        ("bullet", "List", l.t("无序列表", "Bullet list")),
        ("ordered", "ListOrdered", l.t("有序列表", "Numbered list")),
        ("task", "ListTodo", l.t("任务列表", "Task list")),
        ("link", "Link", l.t("插入链接", "Insert link")),
        ("table", "Table2", l.t("插入表格", "Insert table")),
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
                .child(format!(
                    "{} {line}",
                    l.t("代码块未闭合，起始行", "Unclosed code block at line")
                )),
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
}
