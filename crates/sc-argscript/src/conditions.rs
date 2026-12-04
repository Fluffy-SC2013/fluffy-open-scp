//! Boolean expression subset used by HeroVillain_CreateDestroy.
//! Offsets refer to the substituted expression passed to ParseBool.
use crate::space;

#[derive(Debug, PartialEq, Eq)]
pub enum ConditionError {
    UnsupportedExpression(usize),
    Expected { offset: usize, token: &'static str },
    WorkLimit,
}

struct Expression<'a> {
    text: &'a str,
    pos: usize,
}

pub(crate) fn evaluate(text: &str) -> Result<bool, ConditionError> {
    let mut expr = Expression { text, pos: 0 };
    let value = expr.disjunction(0)?;
    if expr.pos != text.len() {
        return Err(ConditionError::UnsupportedExpression(expr.pos));
    }
    Ok(value)
}

impl<'a> Expression<'a> {
    fn take(&mut self, token: &str) -> bool {
        while self
            .text
            .as_bytes()
            .get(self.pos)
            .is_some_and(|&b| space(b))
        {
            self.pos += 1;
        }
        if self.text[self.pos..].starts_with(token) {
            self.pos += token.len();
            return true;
        }
        false
    }

    fn expect(&mut self, token: &'static str) -> Result<(), ConditionError> {
        if self.take(token) {
            Ok(())
        } else {
            Err(ConditionError::Expected {
                offset: self.pos,
                token,
            })
        }
    }

    fn disjunction(&mut self, depth: usize) -> Result<bool, ConditionError> {
        let mut value = self.conjunction(depth)?;
        while self.take("or") {
            value |= self.conjunction(depth)?;
        }
        Ok(value)
    }

    fn conjunction(&mut self, depth: usize) -> Result<bool, ConditionError> {
        let mut value = self.factor(depth)?;
        while self.take("and") {
            value &= self.factor(depth)?;
        }
        Ok(value)
    }

    fn factor(&mut self, depth: usize) -> Result<bool, ConditionError> {
        if depth >= 96 {
            return Err(ConditionError::WorkLimit);
        }
        if self.take("!") || self.take("not") {
            return Ok(!self.factor(depth + 1)?);
        }
        if self.take("(") {
            let value = self.disjunction(depth + 1)?;
            self.expect(")")?;
            return Ok(value);
        }
        if self.take("1") {
            return Ok(true);
        }
        if self.take("0") {
            return Ok(false);
        }
        let start = self.pos;
        while self
            .text
            .as_bytes()
            .get(self.pos)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            self.pos += 1;
        }
        let name = &self.text[start..self.pos];
        if !name.is_empty() {
            for (word, value) in [
                ("true", true),
                ("on", true),
                ("false", false),
                ("off", false),
            ] {
                if word.starts_with(name) {
                    return Ok(value);
                }
            }
        }
        if name != "match" {
            return Err(ConditionError::UnsupportedExpression(start));
        }
        self.expect("(")?;
        let text = self.string(depth + 1)?;
        self.expect(",")?;
        let pattern = self.string(depth + 1)?;
        self.expect(")")?;
        wildcard(text.as_bytes(), pattern.as_bytes())
    }

    fn string(&mut self, depth: usize) -> Result<&'a str, ConditionError> {
        if depth >= 96 {
            return Err(ConditionError::WorkLimit);
        }
        if self.take("(") {
            let value = self.string(depth + 1)?;
            self.expect(")")?;
            return Ok(value);
        }
        let quoted = self.take("\"");
        let start = self.pos;
        while let Some(&b) = self.text.as_bytes().get(self.pos) {
            if if quoted {
                b == b'"'
            } else {
                matches!(b, b')' | b' ' | b',')
            } {
                break;
            }
            self.pos += 1;
        }
        let value = &self.text[start..self.pos];
        if quoted {
            self.expect("\"")?;
        }
        Ok(value)
    }
}

fn wildcard(text: &[u8], pattern: &[u8]) -> Result<bool, ConditionError> {
    if (text.len() + 1).saturating_mul(pattern.len() + 1) > 1_000_000 {
        return Err(ConditionError::WorkLimit);
    }
    let mut row = vec![false; pattern.len() + 1];
    for i in (0..=text.len()).rev() {
        let mut diagonal = row[pattern.len()];
        row[pattern.len()] = i == text.len();
        for j in (0..pattern.len()).rev() {
            let below = row[j];
            row[j] = if pattern[j] == b'*' && j + 1 == pattern.len() {
                true
            } else if i == text.len() {
                false
            } else if pattern[j] == b'*' {
                below || row[j + 1]
            } else {
                diagonal && (pattern[j] == b'?' || pattern[j].eq_ignore_ascii_case(&text[i]))
            };
            diagonal = below;
        }
    }
    Ok(row[0])
}
