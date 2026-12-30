//! Use markdown-rs for the document structure and GPUI's selectable TextView
//! for individual rich text blocks. The compound TextView in gpui-component
//! 0.5.1 puts list content in a flex_1 row and gives every root child the
//! last-child spacing. Neither is appropriate for a variable-height reader.
use super::*;

#[derive(Clone)]
pub(super) enum Block {
    Text(SharedString),
    Heading(u8, SharedString),
    Table(usize, SharedString),
    List(Vec<(String, Vec<Block>)>),
    Quote(Vec<Block>),
}

fn source_of<'a>(source: &'a str, node: &Node) -> &'a str {
    node.position()
        .and_then(|pos| source.get(pos.start.offset..pos.end.offset))
        .unwrap_or_default()
}

// A paragraph starts *after* the list marker or quote prefix. Its subsequent
// lines still carry those container prefixes in the original byte range.
fn unindent(raw: &str, quotes: usize, indent: usize) -> String {
    let mut result = String::with_capacity(raw.len());
    for (i, mut line) in raw.lines().enumerate() {
        if i > 0 {
            result.push('\n');
            for _ in 0..quotes {
                let Some(rest) = line.trim_start().strip_prefix('>') else {
                    break;
                };
                line = rest.strip_prefix(' ').unwrap_or(rest);
            }
            let trim = (line.len() - line.trim_start_matches(' ').len()).min(indent);
            line = &line[trim..];
        }
        result.push_str(line);
    }
    result
}

fn paragraph(raw: &str) -> String {
    // GFM soft wraps are spaces, not forced line breaks. Preserve explicit
    // breaks and avoid inserting extra spaces into Chinese prose.
    let mut text = String::with_capacity(raw.len());
    for line in raw.lines() {
        if !text.is_empty() {
            if text.ends_with("  ") || text.ends_with('\\') {
                // TextView keeps a literal line feed but drops mdast::Break.
                text.truncate(text.trim_end_matches(' ').len());
                if text.ends_with('\\') {
                    text.pop();
                }
                text.push('\n');
            } else if text.ends_with(|c: char| c.is_ascii())
                || line.trim_start().starts_with(|c: char| c.is_ascii())
            {
                text.push(' ');
            }
        }
        text.push_str(line.trim_start());
    }
    text
}

pub(super) fn definitions(source: &str, nodes: &[Node]) -> String {
    nodes
        .iter()
        .filter(|n| matches!(n, Node::Definition(_)))
        .map(|n| source_of(source, n))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn collect(
    source: &str,
    nodes: &[Node],
    quotes: usize,
    definitions: &str,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    for node in nodes {
        let block = match node {
            Node::Definition(_) => continue,
            Node::Blockquote(q) => {
                Block::Quote(collect(source, &q.children, quotes + 1, definitions))
            }
            Node::List(list) => {
                let mut items = Vec::new();
                for (index, item) in list.children.iter().enumerate() {
                    let Node::ListItem(item) = item else { continue };
                    let marker = match item.checked {
                        Some(true) => "☑".to_string(),
                        Some(false) => "☐".to_string(),
                        None if list.ordered => {
                            format!("{}.", list.start.unwrap_or(1) as usize + index)
                        }
                        None => "•".to_string(),
                    };
                    items.push((marker, collect(source, &item.children, quotes, definitions)));
                }
                Block::List(items)
            }
            _ => {
                let indent = node
                    .position()
                    .map_or(0, |p| p.start.column.saturating_sub(1 + quotes * 2));
                let mut raw = unindent(source_of(source, node), quotes, indent);
                if matches!(node, Node::Paragraph(_)) {
                    raw = paragraph(&raw);
                }
                if !definitions.is_empty() && raw.contains('[') {
                    raw.push_str("\n\n");
                    raw.push_str(definitions);
                }
                match node {
                    Node::Heading(h) => Block::Heading(h.depth, raw.into()),
                    Node::Table(t) => Block::Table(t.align.len(), raw.into()),
                    Node::Code(c) if !raw.starts_with("~~~") && !raw.starts_with("```") => {
                        // Restore indentation consumed by a containing list.
                        Block::Text(
                            c.value
                                .lines()
                                .map(|s| format!("    {s}\n"))
                                .collect::<String>()
                                .into(),
                        )
                    }
                    _ => Block::Text(raw.into()),
                }
            }
        };
        blocks.push(block);
    }
    blocks
}

pub(super) struct Layout<'a> {
    pub palette: Palette,
    pub style: &'a TextViewStyle,
    pub window: &'a mut Window,
    pub cx: &'a mut App,
    pub index: usize,
}

impl Layout<'_> {
    fn rich_text(&mut self, index: usize, raw: &SharedString) -> TextView {
        TextView::markdown(
            SharedString::from(format!("md-text-{}-{index}", self.palette.dark)),
            raw.clone(),
            self.window,
            self.cx,
        )
        .style(self.style.clone())
        .selectable(true)
        .w_full()
        .h_auto()
        .min_w_0()
        .whitespace_normal()
    }

    pub fn flow(&mut self, blocks: &[Block], gap: f32) -> Div {
        let mut column = stack().w_full().flex_none().gap(px(gap));
        for (pos, block) in blocks.iter().enumerate() {
            let i = self.index;
            self.index += 1;
            let wrapper = stack()
                .w_full()
                .flex_none()
                .debug_selector(move || format!("md-block-{i}"));
            let element = match block {
                Block::Text(text) => wrapper.child(self.rich_text(i, text)),
                Block::Heading(level, text) => wrapper
                    .when(pos > 0, |v| v.pt(px(8.)))
                    .line_height(px(match level {
                        1 => 33.,
                        2 => 28.,
                        3 => 25.,
                        _ => 23.,
                    }))
                    .child(self.rich_text(i, text)),
                Block::Quote(body) => wrapper
                    .border_l_3()
                    .border_color(rgb(self.palette.brand))
                    .bg(rgb(self.palette.surface))
                    .text_color(rgb(self.palette.muted))
                    .px(px(14.))
                    .py(px(10.))
                    .child(self.flow(body, 10.)),
                Block::Table(columns, text) => wrapper.child(
                    div()
                        .id(("md-table", i))
                        .w_full()
                        .overflow_x_scroll()
                        .child(
                            div()
                                .w_full()
                                .min_w(px(*columns as f32 * 132.))
                                .child(self.rich_text(i, text)),
                        ),
                ),
                Block::List(items) => {
                    let mut list = wrapper.gap(px(6.));
                    let width = items
                        .iter()
                        .map(|(m, _)| m.chars().count())
                        .max()
                        .unwrap_or(1);
                    for (j, (marker, children)) in items.iter().enumerate() {
                        // Measure the text with the *remaining* width. Keep the
                        // height intrinsic at every depth, even in narrow notes.
                        let body = self.flow(children, 6.).w_auto().flex_1().min_w_0();
                        list = list.child(
                            div()
                                .flex()
                                .items_start()
                                .w_full()
                                .flex_none()
                                .debug_selector(move || format!("md-item-{i}-{j}"))
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(9. * width as f32 + 10.))
                                        .pr(px(8.))
                                        .text_right()
                                        .child(marker.clone()),
                                )
                                .child(body),
                        );
                    }
                    list
                }
            };
            column = column.child(element);
        }
        column
    }
}
