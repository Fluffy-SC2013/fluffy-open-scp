//! Scoped variables for the single-source reader. Development references:
//! cParser::{Variable, SubstituteVariables} and cSetCommand::Execute.
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
pub enum VariableErrorKind {
    InputTooLong,
    UnsupportedEncoding,
    MissingName,
    InvalidName,
    MissingBrace,
    Unknown(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct VariableError {
    pub kind: VariableErrorKind,
    /// Byte range in the cleaned line after macro-parameter expansion.
    pub span: Range<usize>,
}

#[derive(Default, Clone)]
pub struct Variables {
    local: HashMap<String, String>,
    scope: String,
    offsets: Vec<usize>,
    pub(crate) globals: HashMap<String, String>,
}

impl Variables {
    pub fn purge(&mut self, scope: &str) {
        self.local.retain(|key, _| !key.starts_with(scope));
    }

    pub fn push_namespace(&mut self, name: &str) {
        self.offsets.push(self.scope.len());
        self.scope.push_str(&name.to_ascii_lowercase());
        self.scope.push(':');
    }

    pub fn pop_namespace(&mut self) -> bool {
        let Some(end) = self.offsets.pop() else {
            return false;
        };
        self.scope.truncate(end);
        true
    }

    pub fn set_raw(&mut self, name: &str, value: &str) {
        self.local.insert(
            format!("{}{}", self.scope, name.to_ascii_lowercase()),
            value.to_owned(),
        );
    }

    pub fn lookup(&self, name: &str) -> Option<&String> {
        let local = if let Some(absolute) = name.strip_prefix(':') {
            self.local.get(&absolute.to_ascii_lowercase())
        } else {
            let name = name.to_ascii_lowercase();
            std::iter::once(self.scope.len())
                .chain(self.offsets.iter().rev().copied())
                .find_map(|end| self.local.get(&format!("{}{name}", &self.scope[..end])))
        };
        local.or_else(|| self.globals.get(name))
    }

    pub fn set(&mut self, name: &str, text: &str) -> Result<(), VariableError> {
        let value = self.substitute_mode(text, false)?.into_owned();
        self.set_raw(name, &value);
        Ok(())
    }
    pub fn set_global(&mut self, name: &str, value: Option<String>) {
        if let Some(value) = value {
            self.globals.insert(name.into(), value);
        } else {
            self.globals.remove(name);
        }
    }
    pub fn scope(&self) -> &str {
        &self.scope
    }
    pub(crate) fn entries(&self) -> Vec<(String, String)> {
        let mut values = self
            .local
            .iter()
            .chain(&self.globals)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>();
        values.sort();
        values
    }
    pub fn substitute<'a>(&self, text: &'a str) -> Result<Cow<'a, str>, VariableError> {
        self.substitute_mode(text, true)
    }
    pub fn substitute_mode<'a>(
        &self,
        text: &'a str,
        bracket: bool,
    ) -> Result<Cow<'a, str>, VariableError> {
        let Some(mut dollar) = text.find('$') else {
            return Ok(Cow::Borrowed(text));
        };
        if !text.is_ascii() {
            return Err(VariableError {
                kind: VariableErrorKind::UnsupportedEncoding,
                span: 0..text.len(),
            });
        }
        if text.len() > 2047 {
            return Err(VariableError {
                kind: VariableErrorKind::InputTooLong,
                span: 0..text.len(),
            });
        }
        let bytes = text.as_bytes();
        let mut output = String::with_capacity(text.len());
        let mut cursor = 0;
        loop {
            output.push_str(&text[cursor..dollar]);
            let raw = bytes.get(dollar + 1) == Some(&b'{');
            let start = dollar + 1 + usize::from(raw);
            let Some(first) = bytes.get(start) else {
                return Err(VariableError {
                    kind: VariableErrorKind::MissingName,
                    span: dollar..start,
                });
            };
            if !first.is_ascii_alphabetic() && !matches!(first, b'_' | b':') {
                return Err(VariableError {
                    kind: VariableErrorKind::InvalidName,
                    span: start..start + 1,
                });
            }
            let mut end = start + 1;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':'))
            {
                end += 1;
            }
            if raw && bytes.get(end) != Some(&b'}') {
                return Err(VariableError {
                    kind: VariableErrorKind::MissingBrace,
                    span: dollar..end,
                });
            }
            let name = &text[start..end];
            cursor = end + usize::from(raw);
            let value = self.lookup(name).ok_or_else(|| VariableError {
                kind: VariableErrorKind::Unknown(name.to_owned()),
                span: dollar..cursor,
            })?;
            if !raw && bracket {
                output.push('(');
            }
            output.push_str(value);
            if !raw && bracket {
                output.push(')');
            }
            match text[cursor..].find('$') {
                Some(next) => dollar = cursor + next,
                None => break,
            }
        }
        output.push_str(&text[cursor..]);
        Ok(Cow::Owned(output))
    }
}
