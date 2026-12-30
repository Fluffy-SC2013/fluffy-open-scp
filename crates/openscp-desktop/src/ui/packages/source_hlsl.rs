//! Fragments may start inside a function or use shader template parameters
//! like texcoord<t0>. Highlight without requiring a complete translation unit.
use super::Kind;
use std::ops::Range;

fn ty(word: &str) -> bool {
    ["float", "half", "double", "int", "uint", "bool", "fixed"]
        .iter()
        .any(|base| {
            word.strip_prefix(base).is_some_and(|tail| {
                matches!(
                    tail.as_bytes(),
                    [] | [b'1'..=b'4'] | [b'1'..=b'4', b'x', b'1'..=b'4']
                )
            })
        })
}

pub(in super::super) fn tokens(
    row: &str,
    mut block: u32,
    mut emit: impl FnMut(Range<usize>, Kind),
) -> u32 {
    let b = row.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if block != 0 || b[i..].starts_with(b"/*") {
            if block == 0 {
                i += 2
            }
            if let Some(end) = row[i..].find("*/") {
                i += end + 2;
                block = 0;
                emit(start..i, Kind::Comment);
                continue;
            }
            emit(start..b.len(), Kind::Comment);
            return 1;
        }
        if b[i..].starts_with(b"//") {
            emit(i..b.len(), Kind::Comment);
            break;
        }
        let c = b[i];
        i += 1;
        if matches!(c, b'"' | b'\'') {
            while i < b.len() {
                let next = b[i];
                i += 1;
                if next == c {
                    break;
                }
                if next == b'\\' && i < b.len() {
                    i += 1;
                }
            }
            emit(start..i, Kind::String);
        } else if c.is_ascii_alphabetic() || matches!(c, b'_' | b'#') {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let word = &row[start..i];
            let kind = match word {
                "const" | "static" | "uniform" | "in" | "out" | "inout" | "void" | "struct"
                | "register" | "sampler" | "sampler2D" | "sampler3D" | "samplerCUBE" | "matrix"
                | "vector" | "texture" | "row_major" | "column_major" => Kind::Keyword,
                "return" | "if" | "else" | "for" | "while" | "break" | "continue" | "discard"
                | "do" | "switch" | "case" => Kind::Control,
                "true" | "false" => Kind::Operand,
                "Current" | "In" | "Out" => Kind::Variable,
                _ if c == b'#' => Kind::Attribute,
                _ if ty(word) => Kind::Keyword,
                _ if row[i..].trim_start().starts_with('(') => Kind::Control,
                _ => continue,
            };
            emit(start..i, kind);
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i).is_some_and(u8::is_ascii_digit)) {
            if c == b'0' && matches!(b.get(i), Some(b'x' | b'X')) {
                i += 1;
                while i < b.len() && b[i].is_ascii_hexdigit() {
                    i += 1;
                }
            } else {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                if matches!(b.get(i), Some(b'e' | b'E')) {
                    i += 1;
                    if matches!(b.get(i), Some(b'+' | b'-')) {
                        i += 1;
                    }
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            if matches!(b.get(i), Some(b'h' | b'f' | b'u' | b'F' | b'U' | b'H')) {
                i += 1;
            }
            emit(start..i, Kind::Number);
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::{Kind, tokens};
    #[test]
    fn shader_comments_types_intrinsics_and_numbers() {
        let row = "float4x4 v = mul(In.x, 0.98e-2f); /* 变换";
        let mut got = vec![];
        assert_eq!(tokens(row, 0, |range, k| got.push((&row[range], k))), 1);
        assert_eq!(
            got,
            [
                ("float4x4", Kind::Keyword),
                ("mul", Kind::Control),
                ("In", Kind::Variable),
                ("0.98e-2f", Kind::Number),
                ("/* 变换", Kind::Comment)
            ]
        );
        let line = "– */ return .5; // end";
        got.clear();
        assert_eq!(tokens(line, 1, |range, k| got.push((&line[range], k))), 0);
        assert_eq!(
            got,
            [
                ("– */", Kind::Comment),
                ("return", Kind::Control),
                (".5", Kind::Number),
                ("// end", Kind::Comment)
            ]
        );
    }
}
