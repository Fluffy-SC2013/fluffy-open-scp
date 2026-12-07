//! Shared numeric evaluator. Development preserves the recovered game quirks;
//! OpenSource selects the public C++ library's complete-name dispatch.
//! Portable libm is used; x87 bit-for-bit equivalence is not claimed.
use crate::numbers::{NumericError, check, error, read_integer, read_real};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Dialect {
    #[default]
    Development,
    OpenSource,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Int(i32),
    Uint(u32),
    Bool(bool),
    Real(f64),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Int,
    Uint,
    Bool,
    Real,
}
pub type Callback =
    Arc<dyn for<'a> Fn(&mut Evaluator<'a>) -> Result<f64, NumericError> + Send + Sync>;
#[derive(Clone)]
pub struct Function {
    pub integer: Callback,
    pub real: Option<Callback>,
}
#[derive(Clone)]
pub struct Environment {
    pub dialect: Dialect,
    functions: HashMap<String, Function>,
}
impl Default for Environment {
    fn default() -> Self {
        let mut env = Self {
            dialect: Dialect::default(),
            functions: HashMap::new(),
        };
        crate::parser::install_strings(&mut env);
        env
    }
}
impl Environment {
    /// Exact-case keys, replacement and removal follow native RegisterFunction.
    pub fn register(&mut self, name: impl Into<String>, function: Option<Function>) {
        let name = name.into();
        if let Some(f) = function {
            self.functions.insert(name, f);
        } else {
            self.functions.remove(&name);
        }
    }
    pub fn parse(&self, text: &str, kind: Type) -> Result<Value, NumericError> {
        let mut r = Evaluator::new(text, self)?;
        if text.is_empty() {
            return Err(error(0, "empty expression"));
        }
        let value = match kind {
            Type::Int => Value::Int(r.integer(false, false)?),
            Type::Uint => Value::Uint(r.integer(true, false)? as u32),
            Type::Bool => Value::Bool(r.boolean()? != 0),
            Type::Real => Value::Real(r.real()?),
        };
        if r.cursor != text.len() {
            return Err(error(r.cursor, "garbage at end of expression"));
        }
        Ok(value)
    }
    pub fn real(&self, text: &str) -> Result<f64, NumericError> {
        match self.parse(text, Type::Real)? {
            Value::Real(v) => Ok(v),
            _ => unreachable!(),
        }
    }
    pub fn vector(&self, text: &str, size: usize, rgba: bool) -> Result<Vec<f32>, NumericError> {
        if !(2..=4).contains(&size) || (rgba && size != 4) {
            return Err(error(0, "invalid vector shape"));
        }
        let mut r = Evaluator::new(text, self)?;
        let mut values = vec![r.real()? as f32];
        if rgba {
            for _ in 0..2 {
                r.expect(',')?;
                values.push(r.real()? as f32);
            }
        }
        r.space();
        if r.cursor == text.len() {
            if rgba {
                values.push(1.0);
            } else {
                values.resize(size, values[0]);
            }
            return Ok(values);
        }
        while values.len() < size {
            r.expect(',')?;
            values.push(r.real()? as f32);
        }
        Ok(values)
    }
}
pub struct Evaluator<'a> {
    pub text: &'a str,
    pub cursor: usize,
    env: &'a Environment,
    depth: usize,
    steps: usize,
}
impl<'a> Evaluator<'a> {
    pub fn new(text: &'a str, env: &'a Environment) -> Result<Self, NumericError> {
        check(text, 0)?;
        Ok(Self {
            text,
            cursor: 0,
            env,
            depth: 0,
            steps: 0,
        })
    }
    fn bounded<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, NumericError>,
    ) -> Result<T, NumericError> {
        self.depth += 1;
        self.steps += 1;
        if self.depth > 96 || self.steps > 10000 {
            self.depth -= 1;
            return Err(error(self.cursor, "expression work limit"));
        }
        let result = f(self);
        self.depth -= 1;
        result
    }
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.cursor).copied()
    }
    pub fn space(&mut self) {
        while self.peek().is_some_and(crate::space) {
            self.cursor += 1;
        }
    }
    pub fn take(&mut self, s: &str) -> bool {
        self.space();
        if self.text[self.cursor..].starts_with(s) {
            self.cursor += s.len();
            true
        } else {
            false
        }
    }
    pub fn expect(&mut self, c: char) -> Result<(), NumericError> {
        if self.take(&c.to_string()) {
            Ok(())
        } else {
            Err(error(self.cursor, format!("expected '{c}'")))
        }
    }
    fn identifier(&mut self) -> &'a str {
        self.space();
        let start = self.cursor;
        if self.peek().is_some_and(|b| b.is_ascii_alphabetic()) {
            self.cursor += 1;
            while self
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                self.cursor += 1;
            }
        }
        &self.text[start..self.cursor]
    }
    fn matches(&self, name: &str, builtin: &str) -> bool {
        if self.env.dialect == Dialect::Development {
            builtin.starts_with(name)
        } else {
            name == builtin
        }
    }
    pub fn string(&mut self) -> Result<String, NumericError> {
        self.bounded(|r| {
            if r.take("(") {
                let s = r.string()?;
                r.expect(')')?;
                return Ok(s);
            }
            let quoted = r.take("\"");
            let start = r.cursor;
            while let Some(b) = r.peek() {
                if if quoted {
                    b == b'"'
                } else {
                    matches!(b, b')' | b' ' | b',')
                } {
                    break;
                }
                r.cursor += 1;
            }
            let value = r.text[start..r.cursor].to_owned();
            if quoted {
                r.expect('"')?;
            }
            Ok(value)
        })
    }
    pub fn strings(&mut self, count: usize) -> Result<Vec<String>, NumericError> {
        self.expect('(')?;
        let mut out = Vec::new();
        for i in 0..count {
            if i != 0 {
                self.expect(',')?;
            }
            out.push(self.string()?);
        }
        self.expect(')')?;
        Ok(out)
    }
    pub fn integer(&mut self, unsigned: bool, boolean: bool) -> Result<i32, NumericError> {
        self.bounded(|r| {
            let mut value = r.int_term(unsigned, boolean)?;
            loop {
                r.space();
                let op = r.peek();
                if !matches!(op, Some(b'+' | b'-')) {
                    return Ok(value);
                }
                r.cursor += 1;
                let rhs = r.int_term(unsigned, boolean)?;
                value = if op == Some(b'+') {
                    value.wrapping_add(rhs)
                } else {
                    value.wrapping_sub(rhs)
                };
            }
        })
    }
    fn int_term(&mut self, u: bool, b: bool) -> Result<i32, NumericError> {
        self.bounded(|r| {
            let mut v = r.int_factor(u, b)?;
            loop {
                r.space();
                let op = r.peek();
                if !matches!(op, Some(b'*' | b'/' | b'%')) {
                    return Ok(v);
                }
                r.cursor += 1;
                let rhs = r.int_factor(u, b)?;
                v = match op {
                    Some(b'*') => v.wrapping_mul(rhs),
                    Some(b'/') => v
                        .checked_div(rhs)
                        .ok_or_else(|| error(r.cursor, "integer division fault"))?,
                    _ => v
                        .checked_rem(rhs)
                        .ok_or_else(|| error(r.cursor, "integer division fault"))?,
                };
            }
        })
    }
    fn int_factor(&mut self, u: bool, b: bool) -> Result<i32, NumericError> {
        self.bounded(|r| {
            let mut v = r.int_signed(u, b)?;
            if r.take("^") {
                let mut n = r.int_factor(u, b)?;
                let mut out = 1i32;
                while n > 0 {
                    if n & 1 != 0 {
                        out = out.wrapping_mul(v);
                    }
                    n >>= 1;
                    v = v.wrapping_mul(v);
                }
                return Ok(out);
            }
            Ok(v)
        })
    }
    fn int_signed(&mut self, u: bool, b: bool) -> Result<i32, NumericError> {
        self.bounded(|r| {
            while r.take("+") {}
            if r.take("-") {
                return Ok(r.int_signed(u, b)?.wrapping_neg());
            }
            r.int_number(u, b)
        })
    }
    fn int_number(&mut self, u: bool, b: bool) -> Result<i32, NumericError> {
        self.bounded(|r| {
            r.space();
            if r.peek().is_some_and(|c| c.is_ascii_digit()) {
                while r.peek() == Some(b'0')
                    && r.text
                        .as_bytes()
                        .get(r.cursor + 1)
                        .is_some_and(u8::is_ascii_digit)
                {
                    r.cursor += 1;
                }
                let n = read_integer(r.text, r.cursor, 0, true)?;
                r.cursor = n.end;
                if r.env.dialect == Dialect::Development
                    && n.bits > if u { u32::MAX as u64 } else { i32::MAX as u64 }
                {
                    return Err(error(r.cursor, "integer out of range"));
                }
                return Ok(n.bits as i32);
            }
            if r.take("(") {
                let v = if b { r.boolean()? } else { r.integer(u, b)? };
                r.expect(')')?;
                return Ok(v);
            }
            let name = r.identifier();
            if name.is_empty() {
                return Err(error(r.cursor, "bad integer expression"));
            }
            if r.matches(name, "abs") || r.matches(name, "sqr") {
                let abs = r.matches(name, "abs");
                r.expect('(')?;
                let v = r.integer(u, b)?;
                r.expect(')')?;
                return Ok(if abs {
                    v.wrapping_abs()
                } else {
                    v.wrapping_mul(v)
                });
            }
            if r.env.dialect == Dialect::OpenSource {
                if ["floor", "ceil", "round"].contains(&name) {
                    r.expect('(')?;
                    let v = r.real()?;
                    r.expect(')')?;
                    return Ok(match name {
                        "floor" => v.floor(),
                        "ceil" => v.ceil(),
                        _ => (v + 0.5).floor(),
                    } as i32);
                }
                if ["true", "on", "false", "off"].contains(&name) {
                    return Ok(i32::from(name == "true" || name == "on"));
                }
            }
            Ok(r.registered(name, false)? as i32)
        })
    }
    fn registered(&mut self, name: &str, real: bool) -> Result<f64, NumericError> {
        let f = self
            .env
            .functions
            .get(name)
            .ok_or_else(|| error(self.cursor, format!("unknown function '{name}'")))?;
        let call = if real {
            f.real
                .as_ref()
                .ok_or_else(|| error(self.cursor, "boolean function"))?
        } else {
            &f.integer
        };
        let call = Arc::clone(call);
        let v = call(self)?;
        if !real
            && (!v.is_finite() || v.fract() != 0.0 || v < i32::MIN as f64 || v > i32::MAX as f64)
        {
            return Err(error(
                self.cursor,
                "integer callback must return an int32 value",
            ));
        }
        Ok(if real { (v as f32) as f64 } else { v })
    }
    pub fn boolean(&mut self) -> Result<i32, NumericError> {
        self.bounded(|r| {
            let mut v = r.bool_term()?;
            while r.take("or") {
                let rhs = r.bool_term()?;
                if rhs != 0 || v != 0 {
                    v = 1;
                }
            }
            Ok(v)
        })
    }
    fn bool_term(&mut self) -> Result<i32, NumericError> {
        self.bounded(|r| {
            let mut v = r.bool_factor()?;
            while r.take("and") {
                let rhs = r.bool_factor()?;
                v = i32::from(v != 0 && rhs != 0);
            }
            Ok(v)
        })
    }
    fn bool_factor(&mut self) -> Result<i32, NumericError> {
        self.bounded(|r| {
            if r.take("!") || r.take("not") {
                return Ok(i32::from(r.bool_factor()? == 0));
            }
            r.relation()
        })
    }
    fn relation(&mut self) -> Result<i32, NumericError> {
        self.bounded(|r| {
            let start = r.cursor;
            let name = r.identifier();
            let constant = [("true", 1), ("on", 1), ("false", 0), ("off", 0)]
                .into_iter()
                .find(|(s, _)| !name.is_empty() && r.matches(name, s));
            let lhs = if let Some((_, v)) = constant {
                v
            } else if !name.is_empty() && r.env.functions.contains_key(name) {
                r.registered(name, false)? as i32
            } else {
                r.cursor = start;
                r.integer(false, true)?
            };
            r.space();
            let op = r.peek();
            if !matches!(op, Some(b'!' | b'<' | b'=' | b'>')) {
                return Ok(lhs);
            }
            r.cursor += 1;
            let eq = r.peek() == Some(b'=');
            if eq {
                r.cursor += 1;
            } else if matches!(op, Some(b'!' | b'=')) {
                return Err(error(r.cursor, "illegal relation"));
            }
            let rhs = r.relation()?;
            Ok(i32::from(match op {
                Some(b'!') => lhs != rhs,
                Some(b'=') => lhs == rhs,
                Some(b'<') => {
                    if eq {
                        lhs <= rhs
                    } else {
                        lhs < rhs
                    }
                }
                _ => {
                    if eq {
                        lhs >= rhs
                    } else {
                        lhs > rhs
                    }
                }
            }))
        })
    }
    pub fn real(&mut self) -> Result<f64, NumericError> {
        self.bounded(|r| {
            let mut v = r.real_term()?;
            loop {
                let lhs = (v as f32) as f64;
                r.space();
                let op = r.peek();
                if !matches!(op, Some(b'+' | b'-')) {
                    return Ok(v);
                }
                r.cursor += 1;
                let rhs = r.real_term()?;
                v = if op == Some(b'+') {
                    lhs + rhs
                } else {
                    lhs - rhs
                };
                if r.env.dialect == Dialect::OpenSource {
                    v = (v as f32) as f64;
                }
            }
        })
    }
    fn real_term(&mut self) -> Result<f64, NumericError> {
        self.bounded(|r| {
            let mut v = r.real_factor()? as f32;
            loop {
                r.space();
                let op = r.peek();
                if !matches!(op, Some(b'*' | b'/' | b'%'))
                    && !(op == Some(b'x') && r.env.dialect == Dialect::OpenSource)
                {
                    return Ok(v as f64);
                }
                r.cursor += 1;
                let rhs = r.real_factor()?;
                v = match op {
                    Some(b'*' | b'x') => (v as f64 * rhs) as f32,
                    Some(b'/') => (v as f64 / rhs) as f32,
                    _ => {
                        if r.env.dialect == Dialect::Development {
                            sse_remainder(v, rhs as f32)
                        } else {
                            let rhs = rhs as f32;
                            v - (v / rhs).floor() * rhs
                        }
                    }
                };
            }
        })
    }
    fn real_factor(&mut self) -> Result<f64, NumericError> {
        self.bounded(|r| {
            let v = r.real_signed()?;
            if r.take("^") {
                return Ok(v.powf(r.real_factor()?));
            }
            Ok(v)
        })
    }
    fn real_signed(&mut self) -> Result<f64, NumericError> {
        let value = self.bounded(|r| {
            while r.take("+") {}
            if r.take("-") {
                return Ok(-r.real_signed()?);
            }
            r.real_number()
        })?;
        Ok(if self.env.dialect == Dialect::OpenSource {
            (value as f32) as f64
        } else {
            value
        })
    }
    fn real_number(&mut self) -> Result<f64, NumericError> {
        self.bounded(|r| {
            r.space();
            if r.env.dialect == Dialect::OpenSource
                && (r.text[r.cursor..].starts_with("0x") || r.text[r.cursor..].starts_with("0X"))
            {
                let value = read_integer(r.text, r.cursor, 0, true)?;
                r.cursor = value.end;
                return Ok(value.bits as f64);
            }
            if r.peek().is_some_and(|b| b.is_ascii_digit() || b == b'.') {
                let v = read_real(r.text, r.cursor)?;
                r.cursor = v.end;
                return Ok(v.value);
            }
            if r.take("(") {
                let v = (r.real()? as f32) as f64;
                r.expect(')')?;
                return Ok(v);
            }
            let name = r.identifier();
            if name.is_empty() {
                return Err(error(r.cursor, "bad real expression"));
            }
            let names = [
                "pi",
                "e",
                "sqrt",
                "exp",
                "log",
                "erf",
                "abs",
                "sign",
                "sin",
                "cos",
                "tan",
                "asin",
                "acos",
                "atan",
                "sind",
                "cosd",
                "tand",
                "dasin",
                "dacos",
                "datan",
                "floor",
                "ceil",
                "round",
                "wrap",
                "fmod",
                "frac",
                "remainder",
                "sqr",
                "pow",
                "atan2",
                "datan2",
            ];
            let Some(name) = names
                .into_iter()
                .filter(|s| match r.env.dialect {
                    Dialect::Development => *s != "erf",
                    Dialect::OpenSource => {
                        !["sign", "wrap", "fmod", "frac", "remainder"].contains(s)
                    }
                })
                .find(|s| r.matches(name, s))
            else {
                return r.registered(name, true);
            };
            if name == "pi" {
                return Ok(std::f64::consts::PI);
            }
            if name == "e" {
                return Ok(std::f64::consts::E);
            }
            r.expect('(')?;
            let x = (r.real()? as f32) as f64;
            let y = if ["wrap", "fmod", "remainder", "pow", "atan2", "datan2"].contains(&name) {
                r.expect(',')?;
                (r.real()? as f32) as f64
            } else {
                0.0
            };
            r.expect(')')?;
            Ok(match name {
                "erf" => libm::erf(x),
                "wrap" => x - (x / y).floor() * y,
                "sqrt" => x.sqrt(),
                "exp" => x.exp(),
                "log" => x.ln(),
                "abs" => x.abs(),
                "sign" => {
                    if x < 0.0 {
                        -1.0
                    } else if x > 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                }
                "sin" => x.sin(),
                "cos" => x.cos(),
                "tan" => x.tan(),
                "asin" => x.asin(),
                "acos" => x.acos(),
                "atan" => x.atan(),
                "sind" => x.to_radians().sin(),
                "cosd" => x.to_radians().cos(),
                "tand" => x.to_radians().tan(),
                "dasin" => x.asin().to_degrees(),
                "dacos" => x.acos().to_degrees(),
                "datan" => x.atan().to_degrees(),
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                "round" => {
                    if r.env.dialect == Dialect::OpenSource {
                        x.round()
                    } else {
                        (x + 0.5).floor()
                    }
                }
                "fmod" => x % y,
                "frac" => x - x.floor(),
                "remainder" => x - (x / y).floor() * y,
                "sqr" => x * x,
                "pow" => x.powf(y),
                "atan2" => x.atan2(y),
                "datan2" => x.atan2(y).to_degrees(),
                _ => unreachable!(),
            })
        })
    }
}
fn sse_remainder(lhs: f32, rhs: f32) -> f32 {
    let quotient = lhs / rhs;
    let magic = 8388608.0f32.copysign(quotient);
    let rounded = (quotient + magic) - magic;
    let delta = rounded - quotient;
    let correction = if delta.is_nan() || delta > 0.0f32.copysign(quotient) {
        1.0
    } else {
        0.0
    };
    lhs - (rounded - correction) * rhs
}

pub fn wildcard_match(text: &str, pattern: &str) -> Result<bool, NumericError> {
    check(text, 0)?;
    check(pattern, 0)?;
    if (text.len() + 1).saturating_mul(pattern.len() + 1) > 1_000_000 {
        return Err(error(0, "wildcard work limit"));
    }
    let text = text.to_ascii_lowercase();
    let pattern = pattern.to_ascii_lowercase();
    let (t, p) = (text.as_bytes(), pattern.as_bytes());
    let mut next = vec![false; p.len() + 1];
    for i in (0..=t.len()).rev() {
        let mut row = vec![false; p.len() + 1];
        row[p.len()] = i == t.len();
        for j in (0..p.len()).rev() {
            row[j] = if p[j] == b'*' && j == p.len() - 1 {
                true
            } else if i == t.len() {
                false
            } else if p[j] == b'*' {
                row[j + 1] || next[j]
            } else {
                (p[j] == b'?' || p[j] == t[i]) && next[j + 1]
            };
        }
        next = row;
    }
    Ok(next[0])
}
