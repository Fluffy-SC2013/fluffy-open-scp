//! Lossless physical source with byte-based generated/original span mapping.
use crate::{Kind, ParseError, split_arguments};
use std::ops::Range;
#[derive(Debug, Clone)]
pub struct Token {
    pub kind: Kind,
    pub value: String,
    pub generated_span: Range<usize>,
    pub source_segments: Vec<Range<usize>>,
}
#[derive(Debug)]
pub struct Line<'a> {
    pub number: usize,
    pub raw: &'a str,
    pub range: Range<usize>,
    pub clean: String,
    pub tokens: Vec<Token>,
}
#[derive(Debug)]
pub struct Document<'a> {
    pub source: &'a str,
    pub lines: Vec<Line<'a>>,
    pub diagnostics: Vec<SyntaxError>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxError {
    UnmatchedClose(usize),
    UnclosedComment(usize),
    Nul(usize),
    Arguments { line: usize, error: ParseError },
}
#[derive(Debug, Default)]
pub struct CommentState {
    openings: Vec<usize>,
}
pub struct Cleaned {
    pub text: String,
    pub positions: Vec<usize>,
}
impl CommentState {
    pub fn depth(&self) -> usize {
        self.openings.len()
    }
    pub fn clear(&mut self) {
        self.openings.clear();
    }
    pub fn strip(&mut self, raw: &str, offset: usize) -> Result<Cleaned, SyntaxError> {
        let bytes = raw.as_bytes();
        let mut out = String::new();
        let mut positions = vec![];
        let mut i = 0;
        while i < bytes.len() {
            let start = i;
            match bytes[i] {
                0 => return Err(SyntaxError::Nul(offset + i)),
                b'"' | b'\'' | b'\\' => {
                    i = bytes[i + 1..]
                        .iter()
                        .position(|b| *b == bytes[start])
                        .map_or(bytes.len(), |n| start + n + 2);
                }
                b'#' => {
                    match bytes.get(i + 1) {
                        Some(b'<') => self.openings.push(offset + i),
                        Some(b'>') => {
                            self.openings
                                .pop()
                                .ok_or(SyntaxError::UnmatchedClose(offset + i))?;
                        }
                        _ => break,
                    }
                    i += 2;
                    continue;
                }
                _ => i += raw[i..].chars().next().unwrap().len_utf8(),
            }
            if self.openings.is_empty() {
                out.push_str(&raw[start..i]);
                positions.extend(offset + start..offset + i);
            }
        }
        let trimmed = out.trim_matches(|c: char| c.is_ascii() && crate::space(c as u8));
        let start = trimmed.as_ptr() as usize - out.as_ptr() as usize;
        let end = start + trimmed.len();
        Ok(Cleaned {
            text: trimmed.into(),
            positions: positions[start..end].to_vec(),
        })
    }
}
pub fn scan(source: &str) -> Document<'_> {
    let mut document = Document {
        source,
        lines: vec![],
        diagnostics: vec![],
    };
    let mut comments = CommentState::default();
    let mut rest = source;
    let (mut offset, mut number) = (0, 1);
    while !rest.is_empty() {
        let length = rest.find(['\r', '\n']).unwrap_or(rest.len());
        let next = length
            + if rest[length..].starts_with("\r\n") {
                2
            } else if length < rest.len() {
                1
            } else {
                0
            };
        let raw = &rest[..next];
        let body = &rest[..length];
        let bom = if offset == 0 && body.starts_with('\u{feff}') {
            3
        } else {
            0
        };
        let clean = match comments.strip(&body[bom..], offset + bom) {
            Ok(c) => c,
            Err(e) => {
                document.diagnostics.push(e);
                Cleaned {
                    text: String::new(),
                    positions: vec![],
                }
            }
        };
        let mut tokens = vec![];
        match split_arguments(&clean.text) {
            Ok(args) => {
                for arg in args {
                    let mut segments: Vec<Range<usize>> = vec![];
                    for &p in &clean.positions[arg.span.clone()] {
                        if let Some(last) = segments.last_mut()
                            && last.end == p
                        {
                            last.end += 1;
                        } else {
                            segments.push(p..p + 1);
                        }
                    }
                    tokens.push(Token {
                        kind: arg.kind,
                        value: arg.value.into(),
                        generated_span: arg.span,
                        source_segments: segments,
                    });
                }
            }
            Err(error) => document.diagnostics.push(SyntaxError::Arguments {
                line: number,
                error,
            }),
        }
        document.lines.push(Line {
            number,
            raw,
            range: offset..offset + next,
            clean: clean.text,
            tokens,
        });
        rest = &rest[next..];
        offset += next;
        number += 1;
    }
    for opening in comments.openings {
        document
            .diagnostics
            .push(SyntaxError::UnclosedComment(opening));
    }
    document
}
