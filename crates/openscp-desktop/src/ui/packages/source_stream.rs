//! TextPreview.vue uses an 8 MiB prefix, then 2 MiB ranges near the tail.
//! Raw entries stay memory-mapped. RefPack needs a single sequential decode.
use super::*;

const FIRST: usize = 8 * 1024 * 1024;
const NEXT: usize = 2 * 1024 * 1024;
enum Bytes {
    Mapped(Arc<dbpf::Package>, dbpf::IndexEntry),
    Decoded(Vec<u8>),
}
impl Bytes {
    fn get(&self) -> Result<&[u8], CommandError> {
        match self {
            Self::Mapped(pkg, entry) => pkg.read_raw(entry).map_err(support::invalid),
            Self::Decoded(bytes) => Ok(bytes),
        }
    }
}

#[derive(Clone)]
pub(super) struct Tail {
    bytes: Arc<Bytes>,
    offset: usize,
}

// Never turn a split code point into two replacement characters.
fn boundary(bytes: &[u8], end: usize) -> usize {
    if end >= bytes.len() {
        return bytes.len();
    }
    let le = bytes.starts_with(&[255, 254]);
    if le || bytes.starts_with(&[254, 255]) {
        let end = end & !1;
        let pair = [bytes[end - 2], bytes[end - 1]];
        let word = if le {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        };
        return if (0xd800..=0xdbff).contains(&word) {
            end - 2
        } else {
            end
        };
    }
    let mut offset = end;
    while offset > end.saturating_sub(3) && bytes[offset] & 0xc0 == 0x80 {
        offset -= 1;
    }
    offset
}

pub(in crate::ui::shell::packages) fn read_large(
    pkg: Arc<dbpf::Package>,
    row: &dbpf::IndexEntry,
    ty: u32,
    probe: bool,
) -> Result<Result<Preview, Vec<u8>>, CommandError> {
    let data = if row.compressed {
        if u64::from(row.decompressed_size) > package::RESOURCE_DECOMPRESSED_MAX {
            return Err(support::invalid("input.size"));
        }
        Bytes::Decoded(pkg.read(row).map_err(support::invalid)?)
    } else {
        Bytes::Mapped(pkg, row.clone())
    };
    let bytes = data.get()?;
    if probe && !resource_preview::looks_text(bytes) {
        return Ok(Err(
            bytes[..bytes.len().min(package::RESOURCE_BYTES_MAX)].to_vec()
        ));
    }
    let offset = boundary(bytes, FIRST);
    let mut preview = resource_preview::text_bytes(ty, &bytes[..offset])?;
    if let Preview::Text(src) = &mut preview
        && offset < bytes.len()
    {
        src.tail = Some(Tail {
            bytes: Arc::new(data),
            offset,
        });
    }
    Ok(Ok(preview))
}

impl Tail {
    fn read(&self) -> Result<(String, Option<Self>), CommandError> {
        let bytes = self.bytes.get()?;
        let end = boundary(bytes, self.offset + NEXT);
        let chunk = &bytes[self.offset..end];
        let data;
        let input = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
            data = [&bytes[..2], chunk].concat();
            &data[..]
        } else {
            chunk
        };
        let (text, _) = resource_preview::decode_text(0, input)?;
        let next = (end < bytes.len()).then(|| Self {
            bytes: self.bytes.clone(),
            offset: end,
        });
        Ok((text, next))
    }
}

impl Source {
    pub(super) fn visible_styles(
        &self,
        range: Range<usize>,
        dark: bool,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        if range.is_empty() || matches!(self.lang, "er2" | "ini" | "text" | "hlsl") {
            return vec![];
        }
        let theme = library::syntax_theme(dark);
        if let Some(h) = &self.highlighter {
            return h.styles(&range, &theme);
        }
        let base = range.start;
        let mut parser = self
            .viewport_syntax
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let h = parser.get_or_insert_with(|| SyntaxHighlighter::new(self.lang));
        h.update(None, &Rope::from_str(&self.body[range.clone()]));
        h.styles(&(0..range.len()), &theme)
            .into_iter()
            .map(|(r, s)| (r.start + base..r.end + base, s))
            .collect()
    }
    fn extend_index(&mut self, part: Source) {
        // The last row may straddle a chunk. All offsets in the appended
        // index are relative to this row, including long-line continuations.
        let last = self.starts.len() - 1;
        let base = self.starts[last];
        let width = |s: &Self| {
            let row = &s.body[s.row(s.widest)];
            row.len() + 3 * row.bytes().filter(|&b| b == b'\t').count()
        };
        if width(&part) >= width(self) {
            self.widest = last + part.widest;
        }
        let body = Arc::make_mut(&mut self.body);
        body.truncate(base as usize);
        body.push_str(&part.body);
        self.starts
            .extend(part.starts.into_iter().skip(1).map(|v| base + v));
        self.continuations
            .extend(part.continuations.into_iter().map(|n| last + n));
        self.comment_depths.truncate(last);
        self.comment_depths.extend(part.comment_depths);
    }
}

impl Studio {
    pub(super) fn load_source_tail(&mut self, generation: u64, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        if b.deck.generation != generation || b.deck.reader.loading_more {
            return;
        }
        let Some(src) = reader_source(b) else { return };
        let Some(tail) = src.tail.clone() else { return };
        let (lang, encoding) = (src.lang, src.encoding);
        let depth = src.comment_depths.last().copied().unwrap_or_default();
        let mut line = src.body[*src.starts.last().unwrap() as usize..].to_string();
        b.deck.reader.loading_more = true;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let (text, next) = tail.read()?;
            line.push_str(&text);
            Ok::<_, CommandError>((Source::indexed(lang, line, encoding, depth, false), next))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                if b.deck.generation != generation {
                    return;
                }
                b.deck.reader.loading_more = false;
                let Some(Preview::Text(src)) = &mut b.preview else {
                    return;
                };
                match result {
                    Ok((text, next)) => {
                        src.extend_index(text);
                        src.tail = next;
                        if let Some(query) = &b.deck.reader.query {
                            let q = val(query, cx);
                            s.find_source(q, true, cx);
                        }
                    }
                    Err(e) => b.deck.reader.load_error = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Bytes, FIRST, Source, Tail, boundary};
    #[test]
    fn source_stream_never_splits_emoji_and_appends_actual_lines() {
        let mut bytes = vec![b'x'; FIRST - 1];
        bytes.extend_from_slice("🗺\r\n地图".as_bytes());
        let offset = boundary(&bytes, FIRST);
        assert_eq!(offset, FIRST - 1);
        let tail = Tail {
            bytes: Arc::new(Bytes::Decoded(bytes)),
            offset,
        };
        let (text, next) = tail.read().unwrap();
        assert!(next.is_none());
        let mut source = Source::new(0, "line\nlast".into(), "UTF-8");
        source.extend_index(Source::indexed(
            "text",
            format!("last{text}"),
            "UTF-8",
            0,
            false,
        ));
        assert_eq!(source.rows(), 3);
        assert_eq!(&source.body[source.row(1)], "last🗺");
        assert_eq!(&source.body[source.row(2)], "地图");
        let bytes: Vec<u8> = "\u{feff}🗺B"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(boundary(&bytes, 4), 2);
        assert_eq!(
            Tail {
                bytes: Arc::new(Bytes::Decoded(bytes)),
                offset: 2
            }
            .read()
            .unwrap()
            .0,
            "🗺B"
        );
    }
    #[test]
    fn source_stream_syntax_stays_at_absolute_byte_offsets() {
        let mut src = Source::new(0x67771f5c, "// test\nconst a = 13;".into(), "UTF-8");
        src.highlighter = None;
        let spans = src.visible_styles(src.row(1), true);
        assert!(
            spans
                .iter()
                .any(|(r, s)| &src.body[r.clone()] == "const" && s.color.is_some())
        );
    }
}
