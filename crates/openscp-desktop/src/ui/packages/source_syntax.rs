//! Line-oriented highlighting for ER2, INI and HLSL fragments.
#[path = "source_hlsl.rs"]
mod hlsl;
use super::*;
pub(super) use hlsl::tokens as hlsl;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Keyword,
    Control,
    Operand,
    Attribute,
    Number,
    String,
    Comment,
    Variable,
}
const DIRECTIVES: &str = "version include pushdir popdir define redefine enddef create if elseif else endif set namespace purge enum flag mode output error";
const COMMANDS: &str = "unitrule globalrule end local nearby connected agent map global rate timetrigger priority applycount maxapplycount onsuccess onfail chain flags globalflags options testagent successevent";
const OPERANDS: &str = "in out is atleast atmost true false";
fn contains(list: &str, word: &str) -> bool {
    list.split_ascii_whitespace()
        .any(|v| v.eq_ignore_ascii_case(word))
}
pub(super) fn er2(row: &str, mut depth: u32, mut emit: impl FnMut(Range<usize>, Kind)) -> u32 {
    let b = row.as_bytes();
    let mut quote = None;
    let mut first = true;
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if depth > 0 || (quote.is_none() && b[i..].starts_with(b"#<")) {
            while i < b.len() {
                if b[i..].starts_with(b"#<") {
                    depth += 1;
                    i += 2
                } else if b[i..].starts_with(b"#>") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1
                }
            }
            emit(start..i, Kind::Comment);
            first = false;
            continue;
        }
        let c = b[i];
        if c == b'$' || (c == b'&' && b.get(i + 1) == Some(&b'{')) {
            i += 1;
            let braces = b.get(i) == Some(&b'{');
            if braces {
                i += 1
            }
            while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b':')) {
                i += 1
            }
            if braces && b.get(i) == Some(&b'}') {
                i += 1
            }
            emit(start..i, Kind::Variable);
        } else if quote.is_some() || matches!(c, b'"' | b'\'') {
            if quote.is_none() {
                quote = Some(c);
                i += 1
            }
            while i < b.len() {
                if Some(b[i]) == quote {
                    i += 1;
                    quote = None;
                    break;
                }
                if b[i] == b'$' || b[i..].starts_with(b"&{") {
                    break;
                }
                i += 1
            }
            emit(start..i, Kind::String)
        } else if c == b'#' {
            if b[i..].starts_with(b"#>") {
                i += 2;
                continue;
            }
            emit(start..row.len(), Kind::Comment);
            break;
        } else if c.is_ascii_alphabetic()
            || matches!(c, b'_' | b'-' | b'!' | b'+' | b'.')
            || c.is_ascii_digit()
        {
            i += 1;
            let attr = c == b'-' && b.get(i).is_some_and(u8::is_ascii_alphabetic);
            let numeric = c.is_ascii_digit()
                || (matches!(c, b'-' | b'+' | b'.') && b.get(i).is_some_and(u8::is_ascii_digit));
            while i < b.len()
                && (b[i].is_ascii_alphanumeric()
                    || matches!(b[i], b'_' | b'@')
                    || (attr && b[i] == b'-')
                    || (numeric && b[i] == b'.'))
            {
                i += 1
            }
            let word = &row[start..i];
            if attr {
                emit(start..i, Kind::Attribute)
            } else if numeric {
                emit(start..i, Kind::Number)
            } else if word.contains('@') {
                emit(start..i, Kind::Variable)
            } else if first && contains(DIRECTIVES, word) {
                emit(start..i, Kind::Control)
            } else if first && contains(COMMANDS, word) {
                emit(start..i, Kind::Keyword)
            } else if contains(OPERANDS, word) {
                emit(start..i, Kind::Operand)
            }
        } else {
            i += 1;
            if c.is_ascii_whitespace() {
                continue;
            }
        }
        first = false;
    }
    depth
}
pub(super) fn tokens(
    row: &str,
    lang: &str,
    depth: u32,
    p: Palette,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = vec![];
    let mut emit = |range: Range<usize>, kind| {
        let (night, day) = match kind {
            Kind::Keyword | Kind::Operand => (0xf97583, 0xd73a49),
            Kind::Control | Kind::Attribute => (0xb392f0, 0x6f42c1),
            Kind::Variable => (0xffab70, 0xa04100),
            Kind::Number => (0x79b8ff, 0x005cc5),
            Kind::String => (0x9ecbff, 0x032f62),
            Kind::Comment => (p.muted, p.muted),
        };
        if !range.is_empty() {
            out.push((
                range,
                HighlightStyle {
                    color: Some(rgb(if p.dark { night } else { day }).into()),
                    ..Default::default()
                },
            ))
        }
    };
    if lang == "er2" {
        er2(row, depth, &mut emit);
    } else if lang == "hlsl" {
        hlsl(row, depth, &mut emit);
    } else if row.trim_start().starts_with(['#', ';']) {
        emit(0..row.len(), Kind::Comment)
    } else if row.trim_start().starts_with('[') {
        emit(0..row.len(), Kind::Control)
    } else if let Some(i) = row.find('=') {
        emit(0..i, Kind::Keyword);
        emit(i + 1..row.len(), Kind::String)
    }
    out
}
