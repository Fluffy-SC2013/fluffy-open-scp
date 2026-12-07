//! Decimal and integer readers, ported from the pinned Python models.
//! These deliberately return a consumed prefix rather than requiring EOF.
use crate::space;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericError {
    pub offset: usize,
    pub message: String,
}
impl std::fmt::Display for NumericError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at byte {}", self.message, self.offset)
    }
}
impl std::error::Error for NumericError {}
pub(crate) fn error(offset: usize, message: impl Into<String>) -> NumericError {
    NumericError {
        offset,
        message: message.into(),
    }
}
pub(crate) fn check(text: &str, start: usize) -> Result<(), NumericError> {
    if !text.is_ascii() || text.contains('\0') || start > text.len() {
        return Err(error(start, "unsupported encoding or cursor"));
    }
    Ok(())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntegerRead {
    pub bits: u64,
    pub end: usize,
    pub overflow: bool,
    pub digit_read: bool,
}
pub fn read_integer(
    text: &str,
    start: usize,
    mut base: u32,
    unsigned: bool,
) -> Result<IntegerRead, NumericError> {
    check(text, start)?;
    let empty = IntegerRead {
        bits: 0,
        end: start,
        overflow: false,
        digit_read: false,
    };
    if base == 1 || base > 36 {
        return Ok(empty);
    }
    let b = text.as_bytes();
    let mut cursor = start;
    while b.get(cursor).is_some_and(|v| space(*v)) {
        cursor += 1;
    }
    let negative = b.get(cursor) == Some(&b'-');
    if matches!(b.get(cursor), Some(b'+' | b'-')) {
        cursor += 1;
    }
    let hex = b.get(cursor) == Some(&b'0') && matches!(b.get(cursor + 1), Some(b'x' | b'X'));
    if base == 0 {
        base = if hex {
            16
        } else if b.get(cursor) == Some(&b'0') {
            8
        } else {
            10
        };
    }
    if base == 16 && hex {
        cursor += 2;
    }
    let mut result = empty;
    while let Some(&byte) = b.get(cursor) {
        let digit = match byte {
            b'0'..=b'9' => (byte - b'0') as u32,
            b'a'..=b'z' => (byte - b'a' + 10) as u32,
            b'A'..=b'Z' => (byte - b'A' + 10) as u32,
            _ => 99,
        };
        if digit >= base {
            break;
        }
        result.digit_read = true;
        match result
            .bits
            .checked_mul(base as u64)
            .and_then(|v| v.checked_add(digit as u64))
        {
            Some(v) => result.bits = v,
            None => result.overflow = true,
        }
        cursor += 1;
    }
    if !result.digit_read {
        return Ok(empty);
    }
    result.end = cursor;
    if unsigned {
        if result.overflow {
            result.bits = u64::MAX;
        }
    } else {
        let limit = if negative {
            1u64 << 63
        } else {
            i64::MAX as u64
        };
        if result.overflow || result.bits > limit {
            result.bits = limit;
            result.overflow = true;
        }
    }
    if negative {
        result.bits = result.bits.wrapping_neg();
    }
    Ok(result)
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RealRead {
    pub value: f64,
    pub end: usize,
}
pub fn read_real(text: &str, start: usize) -> Result<RealRead, NumericError> {
    check(text, start)?;
    let b = text.as_bytes();
    let mut i = start;
    while b.get(i).is_some_and(|v| space(*v)) {
        i += 1;
    }
    let negative = b.get(i) == Some(&b'-');
    if matches!(b.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let mut value = 0.0;
    while let Some(v @ b'0'..=b'9') = b.get(i) {
        value = (v - b'0') as f64 + value * 10.0;
        i += 1;
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        let mut factor = 1.0;
        while let Some(v @ b'0'..=b'9') = b.get(i) {
            factor *= 0.1;
            value += (v - b'0') as f64 * factor;
            i += 1;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        let inverse = b.get(i) == Some(&b'-');
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let mut exponent = 0i32;
        while let Some(v @ b'0'..=b'9') = b.get(i) {
            exponent = exponent.wrapping_mul(10).wrapping_add((v - b'0') as i32);
            i += 1;
        }
        let power = 10.0f64.powf(exponent as f64);
        value *= if inverse { 1.0 / power } else { power };
    }
    Ok(RealRead {
        value: if negative { -value } else { value },
        end: i,
    })
}
