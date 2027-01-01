//! Shared Markdown preview. Keep paragraphs selectable, and use the same FCode header,
//! language and copy payload as FMarkdown.vue and FCode.vue.
use super::*;
use ::markdown::{ParseOptions, mdast::Node, to_mdast};
use gpui_component::{
    text::{TextView, TextViewStyle},
    tooltip::Tooltip,
};
use std::time::Duration;

#[path = "preview_flow.rs"]
mod flow;

#[derive(Clone)]
struct Fence {
    language: SharedString,
    code: SharedString,
    collapsed: bool,
    copied: bool,
    last_copy: u64,
}
#[derive(Clone)]
struct Part {
    source: SharedString,
    fence: Option<Fence>,
    blocks: std::sync::Arc<[flow::Block]>,
}
struct Preview {
    source: SharedString,
    parts: Vec<Part>,
    generation: u64,
}
// FCode.vue uses github-dark / github-light. The component's default light
// theme paints numbers and keywords the same blue.
pub(in crate::ui::shell) fn syntax_theme(
    dark: bool,
) -> std::sync::Arc<gpui_component::highlighter::HighlightTheme> {
    use gpui_component::highlighter::{HighlightTheme, ThemeStyle};
    let mut theme = if dark {
        HighlightTheme::default_dark()
    } else {
        HighlightTheme::default_light()
    };
    let syntax = &mut std::sync::Arc::make_mut(&mut theme).style.syntax;
    let color = |night: u32, day: u32| -> Option<ThemeStyle> {
        let value = if dark { night } else { day };
        Some(
            serde_json::from_value(serde_json::json!({"color":format!("#{value:06x}")}))
                .expect("valid RGB syntax color"),
        )
    };
    syntax.keyword = color(0xf97583, 0xd73a49);
    syntax.operator = syntax.keyword;
    syntax.number = color(0x79b8ff, 0x005cc5);
    syntax.constant = syntax.number;
    syntax.boolean = syntax.number;
    syntax.string = color(0x9ecbff, 0x032f62);
    syntax.function = color(0xb392f0, 0x6f42c1);
    syntax.comment = color(0x6a737d, 0x6a737d);
    syntax.comment_doc = syntax.comment;
    syntax.tag = color(0x85e89d, 0x22863a);
    theme
}
fn prose(parts: &mut Vec<Part>, source: &str, nodes: &[Node], definitions: &str) {
    let blocks = flow::collect(source, nodes, 0, definitions);
    if !blocks.is_empty() {
        parts.push(Part {
            source: SharedString::default(),
            fence: None,
            blocks: blocks.into(),
        });
    }
}

fn split(source: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut start = 0;
    // The parser supplies byte offsets. Never split nested lists, quotes,
    // indented code or a shorter fence inside a longer one.
    if let Ok(Node::Root(root)) = to_mdast(source, &ParseOptions::gfm()) {
        let definitions = flow::definitions(source, &root.children);
        for (i, node) in root.children.iter().enumerate() {
            let Node::Code(block) = node else { continue };
            let Some(pos) = &block.position else { continue };
            let raw = &source[pos.start.offset..pos.end.offset];
            if !raw.starts_with("```") && !raw.starts_with("~~~") {
                continue;
            }
            prose(&mut parts, source, &root.children[start..i], &definitions);
            let language = block.lang.clone().unwrap_or_default();
            let normalized = if language.is_empty() {
                raw.to_owned()
            } else {
                raw.replacen(&language, &language.to_ascii_lowercase(), 1)
            };
            parts.push(Part {
                source: normalized.into(),
                blocks: Default::default(),
                fence: Some(Fence {
                    language: language.into(),
                    code: block.value.clone().into(),
                    collapsed: false,
                    copied: false,
                    last_copy: 0,
                }),
            });
            start = i + 1;
        }
        prose(&mut parts, source, &root.children[start..], &definitions);
    } else {
        parts.push(Part {
            source: SharedString::default(),
            fence: None,
            blocks: vec![flow::Block::Text(source.to_owned().into())].into(),
        });
    }
    parts
}
impl Preview {
    fn copy(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(f) = self.parts.get_mut(i).and_then(|v| v.fence.as_mut()) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(f.code.to_string()));
        f.copied = true;
        self.generation += 1;
        let generation = self.generation;
        f.last_copy = generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Some(f) = s.parts.get_mut(i).and_then(|p| p.fence.as_mut())
                    && f.last_copy == generation
                {
                    f.copied = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn header(p: Palette, i: usize, f: &Fence, state: &Entity<Preview>) -> Div {
    let l = p.language;
    let title = if f.collapsed {
        l.t("展开代码", "Expand code")
    } else {
        l.t("折叠代码", "Collapse code")
    };
    let mut lights = row().gap(px(7.)).flex_none();
    for (j, tint) in [0xff5f57, 0xfebc2e, 0x28c840].into_iter().enumerate() {
        let toggle = state.clone();
        lights = lights.child(
            div()
                .id(("fcode-light", i * 3 + j))
                .debug_selector(move || format!("doc-light-{i}-{j}"))
                .size(px(11.))
                .rounded(gpui::px(2.))
                .bg(rgb(tint))
                .cursor_pointer().map(crate::ui::pressable)
                .hover(|s| s.opacity(0.85))
                .tooltip(move |w, cx| Tooltip::new(title).rounded(crate::ui::control_radius()).build(w, cx))
                .on_click(move |_, _, cx| {
                    toggle.update(cx, |s, cx| {
                        if let Some(f) = s.parts[i].fence.as_mut() {
                            f.collapsed = !f.collapsed;
                            cx.notify()
                        }
                    })
                }),
        );
    }
    let copy = state.clone();
    row()
        .w_full()
        .px(px(12.))
        .py(px(8.))
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(rgb(p.muted))
        .child(lights)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family("Consolas")
                .truncate()
                .child(f.language.clone()),
        )
        .child(
            row()
                .id(("fcode-copy", i))
                .debug_selector(move || format!("doc-copy-{i}"))
                .gap(px(5.))
                .px(px(7.))
                .py(px(4.))
                .rounded(px(3.))
                .cursor_pointer().map(crate::ui::pressable)
                .hover(move |s| s.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(lucide(if f.copied { "Check" } else { "Copy" }).size(px(13.)))
                .child(if f.copied {
                    l.t("已复制", "Copied")
                } else {
                    l.t("复制", "Copy")
                })
                .on_click(move |_, _, cx| copy.update(cx, |s, cx| s.copy(i, cx))),
        )
}

/// The reader owns vertical scrolling. Embedded notes use just the body
/// because the note list already scrolls and measures variable-height rows.
pub(in crate::ui::shell) fn reader(id: impl Into<ElementId>, content: Div) -> Stateful<Div> {
    stack()
        .id(id)
        .debug_selector(|| "doc-preview".into())
        .w_full()
        .flex_1()
        .items_center()
        .overflow_y_scroll()
        .child(content)
}

pub(in crate::ui::shell) fn column() -> Div {
    stack()
        .debug_selector(|| "markdown-column".into())
        .w_full()
        .max_w(px(880.))
        .flex_none()
        .p(px(16.))
        .pb(px(24.))
        .gap(px(14.))
        .text_size(px(14.))
        .line_height(px(22.4))
}

pub(in crate::ui::shell) fn render(
    p: Palette,
    path: &str,
    text: SharedString,
    w: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let key = SharedString::from(format!("markdown-{path}"));
    reader(key.clone(), column().child(body(p, key, text, w, cx)))
}

pub(in crate::ui::shell) fn body(
    p: Palette,
    id: impl Into<ElementId>,
    text: SharedString,
    w: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    // Several notes, or the sections around the file-type table, can be
    // mounted at once. Scope both the parser state and each TextView by body.
    let id = id.into();
    w.with_id(id.clone(), |w| {
        let state = w.use_keyed_state("markdown-parts", cx, |_, _| Preview {
            source: text.clone(),
            parts: split(&text),
            generation: 0,
        });
        if state.read(cx).source != text {
            state.update(cx, |s, _| {
                s.parts = split(&text);
                s.source = text;
            });
        }
        parts(p, &state, w, cx).id(id)
    })
}

fn parts(p: Palette, state: &Entity<Preview>, w: &mut Window, cx: &mut App) -> Div {
    let mut content = stack()
        .debug_selector(|| "markdown-body".into())
        .w_full()
        .flex_none()
        .gap(px(14.))
        .text_size(px(14.))
        .line_height(px(23.))
        .whitespace_normal();
    let elevated = rgb(if p.dark { 0x182542 } else { 0xfbfcfe });
    let style = TextViewStyle::default()
        .heading_font_size(|level, base| {
            base * match level {
                1 => 1.7,
                2 => 1.35,
                3 => 1.15,
                _ => 1.0,
            }
        })
        .paragraph_gap(rems(14. / 13.))
        .code_block(
            StyleRefinement::default()
                .bg(elevated)
                .rounded_none()
                .px(px(16.))
                .py(px(12.))
                .font_family("Consolas")
                .text_size(px(12.))
                .line_height(px(19.2))
                .whitespace_nowrap(),
        );
    let mut index = 0;
    for (i, part) in state.read(cx).parts.clone().into_iter().enumerate() {
        let id = SharedString::from(format!("md-{}-{i}", p.dark));
        if let Some(f) = part.fence {
            let mut block = stack()
                .debug_selector(move || format!("doc-block-{i}"))
                .w_full()
                .flex_none()
                .rounded(px(4.))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(p.line))
                .bg(elevated)
                .child(header(p, i, &f, state));
            if !f.collapsed {
                block = block.child(
                    div()
                        .id(("fcode-scroll", i))
                        .debug_selector(move || format!("doc-code-{i}"))
                        .w_full()
                        .overflow_x_scroll()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .child(
                            TextView::markdown(id, part.source, w, cx)
                                .style(style.clone())
                                .selectable(true),
                        ),
                );
            }
            content = content.child(block);
        } else {
            let mut layout = flow::Layout {
                palette: p,
                style: &style,
                window: w,
                cx,
                index,
            };
            content = content.child(layout.flow(&part.blocks, 12.));
            index = layout.index;
        }
    }
    content
}

#[cfg(test)]
mod tests {
    use super::split;
    use gpui_component::{highlighter::SyntaxHighlighter, input::Rope};
    #[test]
    fn keeps_nested_list_markers_soft_wraps_and_explicit_breaks() {
        use super::flow::Block;
        let parts =
            split("> 8. **条目**\n>    续行  \n>    换行\n>    - child\n>      text\n> 9. 完成");
        let [Block::Quote(body)] = parts[0].blocks.as_ref() else {
            panic!()
        };
        let [Block::List(items)] = body.as_slice() else {
            panic!()
        };
        assert_eq!((&*items[0].0, &*items[1].0), ("8.", "9."));
        let [Block::Text(text), Block::List(nested)] = items[0].1.as_slice() else {
            panic!()
        };
        assert_eq!(text.as_str(), "**条目** 续行\n换行");
        let [Block::Text(child)] = nested[0].1.as_slice() else {
            panic!()
        };
        assert_eq!(child.as_str(), "child text");
    }

    #[test]
    fn fences_preserve_code_and_do_not_break_markdown_containers() {
        let parts = split(
            "标题🌳\n\n````JS hl\nlet 文 = '```';\n````\n\n> ```rs\n> fn a(){}\n> ```\n\n~~~unknown\n🌳\n~~~",
        );
        assert_eq!(parts.len(), 4);
        let f = parts[1].fence.as_ref().unwrap();
        assert_eq!(f.language.as_str(), "JS");
        assert_eq!(f.code.as_str(), "let 文 = '```';");
        assert!(parts[1].source.starts_with("````js hl"));
        assert!(parts[2].fence.is_none());
        assert_eq!(parts[3].fence.as_ref().unwrap().code.as_str(), "🌳");
        assert_eq!(
            split("```js\nconst x = 0")[0]
                .fence
                .as_ref()
                .unwrap()
                .code
                .as_str(),
            "const x = 0"
        );
    }
    #[test]
    fn javascript_has_distinct_keyword_number_and_string_tokens_in_both_themes() {
        let code = "const val = 18\nconsole.log('hellow world', val)";
        for language in ["js", "javascript", "ts"] {
            let mut highlighter = SyntaxHighlighter::new(language);
            highlighter.update(None, &Rope::from_str(code));
            for theme in [super::syntax_theme(true), super::syntax_theme(false)] {
                let spans = highlighter.styles(&(0..code.len()), &theme);
                let color = |token: &str| {
                    spans
                        .iter()
                        .find_map(|(r, s)| {
                            r.contains(&code.find(token).unwrap())
                                .then_some(s.color)
                                .flatten()
                        })
                        .unwrap_or_else(|| panic!("{language} missing {token}"))
                };
                assert_ne!(color("const"), color("18"));
                assert_ne!(color("hellow"), color("18"));
                assert_ne!(color("hellow"), color("const"));
            }
        }
    }
}
