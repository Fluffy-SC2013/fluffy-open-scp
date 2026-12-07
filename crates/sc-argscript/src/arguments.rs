//! cArgumentSpec consumption without native varargs or hidden destination writes.
//! Partial writes, flags and the raw native status survive conversion failures.
use crate::{
    expression::{Environment, Type, Value as Number},
    numbers::{NumericError, read_integer, read_real},
    split_arguments,
};
use std::{collections::HashMap, sync::Arc};

pub const VECTOR: u16 = 0x4000;
pub const REPEAT: u16 = 0x8000;
pub const BASE: u16 = 0x3fff;
#[derive(Debug, Clone)]
pub struct ArgInfo {
    pub name: String,
    pub type_id: u16,
    pub dependent: bool,
    pub destination: Option<String>,
    pub flag: Option<u8>,
}
impl ArgInfo {
    pub fn new(name: impl Into<String>, type_id: u16) -> Self {
        let name = name.into();
        Self {
            destination: Some(name.clone()),
            name,
            type_id,
            dependent: true,
            flag: None,
        }
    }
}
#[derive(Debug, Clone)]
pub struct OptionSpec {
    pub name: String,
    pub arguments: Vec<ArgInfo>,
    pub flag: Option<u8>,
}
#[derive(Debug, Clone)]
pub struct EnumSpec {
    pub name: String,
    pub values: Vec<(String, i32)>,
    pub help_values: Vec<(String, i32)>,
}
#[derive(Debug, Clone)]
pub struct ArgumentSpec {
    pub arguments: Vec<ArgInfo>,
    pub options: Vec<OptionSpec>,
    pub enums: Vec<EnumSpec>,
    pub respect_help: bool,
}
impl Default for ArgumentSpec {
    fn default() -> Self {
        Self {
            arguments: vec![],
            options: vec![],
            enums: vec![],
            respect_help: true,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Int(i32),
    Bool(bool),
    Float(f32),
    Double(f64),
    Vector(Vec<f32>),
    Deferred {
        route: &'static str,
        text: String,
        type_id: u16,
    },
}
/// Caller-owned conversion functions. Exact route names match the pinned Python
/// converter map; replacement/removal affects only this registry instance.
pub type Converter = Arc<dyn Fn(&str) -> Result<Value, NumericError> + Send + Sync>;
#[derive(Clone, Default)]
pub struct ConversionRegistry {
    routes: HashMap<String, Converter>,
}
impl ConversionRegistry {
    pub fn register(&mut self, route: impl Into<String>, converter: Option<Converter>) {
        let route = route.into();
        if let Some(converter) = converter {
            self.routes.insert(route, converter);
        } else {
            self.routes.remove(&route);
        }
    }
    pub fn contains(&self, route: &str) -> bool {
        self.routes.contains_key(route)
    }
}
fn compatible(base: u16, value: &Value) -> bool {
    match (base, value) {
        (_, Value::Deferred { .. }) => true,
        (1, Value::Bool(_)) | (2, Value::Int(_)) | (3, Value::Float(_)) | (4, Value::Double(_)) => {
            true
        }
        (7..=11, Value::Vector(values)) => {
            values.len()
                == match base {
                    7 => 2,
                    8 | 10 => 3,
                    _ => 4,
                }
        }
        _ => false,
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    pub destination: String,
    pub value: Value,
    pub append: bool,
    pub argv_index: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionContext {
    pub route: Option<&'static str>,
    pub argv_index: usize,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpecResult {
    pub native_code: u8,
    pub message: String,
    pub flags: u32,
    pub writes: Vec<Write>,
    pub cursor: usize,
    pub conversion_failure: Option<NumericError>,
    pub conversion_context: Option<Box<ConversionContext>>,
}
impl SpecResult {
    pub fn fully_converted(&self) -> bool {
        self.native_code == 0
            && self.conversion_failure.is_none()
            && !self
                .writes
                .iter()
                .any(|w| matches!(w.value, Value::Deferred { .. }))
    }
}

/// Dependency brackets are declarative, not Rust optional-argument semantics.
pub fn dependency_slots(rows: &[(String, Option<ArgInfo>)]) -> Result<Vec<ArgInfo>, String> {
    let (mut result, mut depth, mut previous) = (Vec::<ArgInfo>::new(), 0i32, 0i32);
    for (index, (token, info)) in rows.iter().enumerate() {
        let mut text = token.as_str();
        if let Some(s) = text.strip_prefix('[') {
            depth += 1;
            text = s;
        }
        let dependent = depth == previous;
        while let Some(s) = text.strip_suffix(']') {
            depth -= 1;
            text = s;
        }
        if text == "..." {
            if result.is_empty() || index != rows.len() - 1 {
                return Err("kSpecEllipsisError".into());
            }
            result.last_mut().unwrap().type_id |= VECTOR | REPEAT;
        } else {
            let mut info = info.clone().ok_or("explicit ArgInfo required")?;
            if text.is_empty() {
                return Err("empty spec token".into());
            }
            info.dependent = dependent;
            result.push(info);
            previous = depth;
        }
    }
    if depth != 0 {
        return Err("kSpecUnbalancedBrackets".into());
    }
    Ok(result)
}
fn is_option(s: &str) -> bool {
    s.as_bytes().first() == Some(&b'-') && s.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic)
}
struct Consumer<'a> {
    spec: &'a ArgumentSpec,
    env: Option<&'a Environment>,
    converters: Option<&'a ConversionRegistry>,
    result: SpecResult,
}
impl Consumer<'_> {
    fn flag(&mut self, bit: Option<u8>) -> Result<(), (u8, String)> {
        if let Some(bit) = bit {
            if bit > 31 {
                return Err((4, "flag index outside 32-bit range".into()));
            }
            self.result.flags |= 1u32 << bit;
        }
        Ok(())
    }
    fn convert(
        &mut self,
        info: &ArgInfo,
        text: &str,
        append: bool,
        index: usize,
    ) -> Result<(), (u8, String)> {
        let base = if append {
            info.type_id & BASE
        } else {
            info.type_id
        };
        let mut route = None;
        if base >= 12 && (base as usize - 12) < self.spec.enums.len() {
            let enumeration = &self.spec.enums[base as usize - 12];
            let value = enumeration
                .help_values
                .iter()
                .chain(&enumeration.values)
                .find(|(k, _)| k.eq_ignore_ascii_case(text))
                .map(|(_, v)| *v)
                .ok_or_else(|| {
                    (
                        6,
                        format!("Unknown enum '{text}' of type {}", enumeration.name),
                    )
                })?;
            if let Some(destination) = &info.destination {
                self.result.writes.push(Write {
                    destination: destination.clone(),
                    value: Value::Int(value),
                    append,
                    argv_index: index,
                });
            } else if !append {
                return Err((4, "scalar enum requires destination".into()));
            }
            return Ok(());
        }
        match base {
            1..=4 => {
                route = Some(match (base, self.env.is_some(), append) {
                    (1, true, _) => "ParseBool",
                    (2, true, _) => "ParseInt",
                    (3, true, _) => "ParseFloat",
                    (1, false, true) => "StrtoI32.bool",
                    (1, false, false) => "AtoI64.bool",
                    (2, false, true) => "StrtoI32",
                    (2, false, false) => "AtoI64",
                    (3, false, _) => "StrtodEnglish.float32",
                    _ => "StrtodEnglish.float64",
                })
            }
            7..=11 if self.env.is_some() => {
                route = Some(match base {
                    7 => "ParseVector2",
                    8 => "ParseVector3",
                    9 => "ParseVector4",
                    10 => "ParseRGB",
                    _ => "ParseRGBA",
                })
            }
            5 | 6 => {}
            _ => {
                return Err((
                    4,
                    format!(
                        "Unknown {}arg type {base}",
                        if append { "stl::vector " } else { "" }
                    ),
                ));
            }
        }
        let Some(destination) = &info.destination else {
            return Ok(());
        };
        let converted = (|| -> Result<Value, NumericError> {
            if let Some(route) = route
                && let Some(convert) = self
                    .converters
                    .and_then(|registry| registry.routes.get(route))
            {
                let value = convert(text)?;
                if !compatible(base, &value) {
                    return Err(crate::numbers::error(
                        0,
                        format!(
                            "converter '{route}' returned a value incompatible with type {base}"
                        ),
                    ));
                }
                return Ok(value);
            }
            Ok(match route {
                Some("ParseBool") => match self.env.unwrap().parse(text, Type::Bool)? {
                    Number::Bool(v) => Value::Bool(v),
                    _ => unreachable!(),
                },
                Some("ParseInt") => match self.env.unwrap().parse(text, Type::Int)? {
                    Number::Int(v) => Value::Int(v),
                    _ => unreachable!(),
                },
                Some("ParseFloat") => Value::Float(self.env.unwrap().real(text)? as f32),
                Some("AtoI64" | "StrtoI32") => {
                    Value::Int(read_integer(text, 0, 10, false)?.bits as i32)
                }
                Some("AtoI64.bool" | "StrtoI32.bool") => {
                    Value::Bool(read_integer(text, 0, 10, false)?.bits as i32 != 0)
                }
                Some("StrtodEnglish.float32") => Value::Float(read_real(text, 0)?.value as f32),
                Some("StrtodEnglish.float64") => Value::Double(read_real(text, 0)?.value),
                Some("ParseVector2") => Value::Vector(self.env.unwrap().vector(text, 2, false)?),
                Some("ParseVector3") => Value::Vector(self.env.unwrap().vector(text, 3, false)?),
                Some("ParseVector4") => Value::Vector(self.env.unwrap().vector(text, 4, false)?),
                Some("ParseRGBA") => Value::Vector(self.env.unwrap().vector(text, 4, true)?),
                Some(route) => Value::Deferred {
                    route,
                    text: text.into(),
                    type_id: base,
                },
                None => Value::Text(text.into()),
            })
        })();
        match converted {
            Ok(value) => {
                self.result.writes.push(Write {
                    destination: destination.clone(),
                    value,
                    append,
                    argv_index: index,
                });
                Ok(())
            }
            Err(error) => {
                self.result.conversion_failure = Some(error.clone());
                self.result.conversion_context = Some(Box::new(ConversionContext {
                    route,
                    argv_index: index,
                }));
                Err((4, error.to_string()))
            }
        }
    }
    fn argument(
        &mut self,
        info: &ArgInfo,
        value: &str,
        index: usize,
        repeat: bool,
    ) -> Result<(), (u8, String)> {
        if repeat {
            return self.convert(info, value, true, index);
        }
        self.flag(info.flag)?;
        if info.type_id & VECTOR != 0 {
            let args = split_arguments(value).map_err(|e| (4, format!("{e:?}")))?;
            for arg in args {
                self.convert(info, arg.value, true, index)?;
            }
            Ok(())
        } else {
            self.convert(info, value, false, index)
        }
    }
    fn option(
        &mut self,
        infos: &[ArgInfo],
        argv: &[String],
        cursor: &mut usize,
    ) -> Result<(), (u8, String)> {
        let (mut slot, mut repeated) = (0, false);
        while *cursor < argv.len() && slot < infos.len() {
            if is_option(&argv[*cursor]) {
                break;
            }
            let repeat = slot == infos.len() - 1 && infos[slot].type_id & REPEAT != 0;
            self.argument(&infos[slot], &argv[*cursor], *cursor, repeat)?;
            if repeat {
                repeated = true;
            } else {
                slot += 1;
            }
            *cursor += 1;
        }
        if repeated || slot >= infos.len() || !infos[slot].dependent {
            Ok(())
        } else {
            let needed = infos[slot..].iter().take_while(|i| i.dependent).count();
            Err((
                2,
                format!("Not enough arguments: expecting at least {needed} more"),
            ))
        }
    }
}
impl ArgumentSpec {
    pub fn checked_execute<T>(
        &self,
        argv: &[String],
        env: Option<&Environment>,
        execute: impl FnOnce(&[Write], u32) -> T,
    ) -> Result<T, SpecResult> {
        let result = self.parse(argv, env);
        if !result.fully_converted() {
            return Err(result);
        }
        Ok(execute(&result.writes, result.flags))
    }
    pub fn checked_execute_with_converters<T>(
        &self,
        argv: &[String],
        env: Option<&Environment>,
        converters: &ConversionRegistry,
        execute: impl FnOnce(&[Write], u32) -> T,
    ) -> Result<T, SpecResult> {
        let result = self.parse_with_converters(argv, env, converters);
        if !result.fully_converted() {
            return Err(result);
        }
        Ok(execute(&result.writes, result.flags))
    }
    /// argv includes the original command even after Chomp. Native reparsing
    /// classifies options from values; quoted option-looking values retain that quirk.
    pub fn parse(&self, argv: &[String], env: Option<&Environment>) -> SpecResult {
        self.consume(argv, env, None)
    }
    pub fn parse_with_converters(
        &self,
        argv: &[String],
        env: Option<&Environment>,
        converters: &ConversionRegistry,
    ) -> SpecResult {
        self.consume(argv, env, Some(converters))
    }
    fn consume(
        &self,
        argv: &[String],
        env: Option<&Environment>,
        converters: Option<&ConversionRegistry>,
    ) -> SpecResult {
        let mut c = Consumer {
            spec: self,
            env,
            converters,
            result: SpecResult::default(),
        };
        let (mut cursor, mut slot) = (1, 0);
        let parsed = (|| -> Result<(), (u8, String)> {
            if argv.is_empty() {
                return Err((4, "empty argv".into()));
            }
            while cursor < argv.len() {
                let value = &argv[cursor];
                if is_option(value) {
                    let name = &value[1..];
                    cursor += 1;
                    if self.respect_help
                        && (name.eq_ignore_ascii_case("h") || name.eq_ignore_ascii_case("help"))
                    {
                        return Err((1, "help requested".into()));
                    }
                    let option = self
                        .options
                        .iter()
                        .find(|o| o.name.eq_ignore_ascii_case(name))
                        .ok_or_else(|| (5, format!("Unknown option '{name}'")))?;
                    c.flag(option.flag)?;
                    c.option(&option.arguments, argv, &mut cursor)
                        .map_err(|(code, msg)| (code, format!("{msg} in -{name}")))?;
                } else {
                    let info = self.arguments.get(slot).ok_or_else(|| {
                        (
                            3,
                            format!(
                                "Too many default arguments (expecting at most {})\n",
                                self.arguments.len()
                            ),
                        )
                    })?;
                    let repeat = slot == self.arguments.len() - 1 && info.type_id & REPEAT != 0;
                    c.argument(info, value, cursor, repeat)?;
                    if !repeat {
                        slot += 1;
                    }
                    cursor += 1;
                }
            }
            if let Some(info) = self.arguments.get(slot)
                && info.dependent
                && info.type_id & REPEAT == 0
            {
                return Err((2, "Not enough arguments".into()));
            }
            Ok(())
        })();
        c.result.cursor = cursor;
        if let Err((code, msg)) = parsed {
            c.result.native_code = code;
            c.result.message = msg;
        } else {
            c.result.message = "no error".into();
        }
        c.result
    }
}

/// C++-style argument consumption with ordered repeated options and explicit
/// unused-option checking. Chomp removes main arguments, not original storage.
pub struct CommandArgs<'a> {
    pub argv: Vec<crate::Argument<'a>>,
    main: Vec<usize>,
    options: Vec<(usize, std::ops::Range<usize>, bool)>,
}
impl<'a> CommandArgs<'a> {
    pub fn has_option(&self, name: &str) -> bool {
        self.options
            .iter()
            .any(|(i, _, _)| self.argv[*i].value[1..].eq_ignore_ascii_case(name))
    }
    pub fn flag(&mut self, name: &str) -> Result<bool, String> {
        let Some((_, range, handled)) = self.options.iter_mut().find(|(i, _, handled)| {
            !*handled && self.argv[*i].value[1..].eq_ignore_ascii_case(name)
        }) else {
            return Ok(false);
        };
        if range.start < range.end {
            return Err(format!("Not expecting any arguments for option '{name}'"));
        }
        *handled = true;
        Ok(true)
    }
    pub fn parse(text: &'a str) -> Result<Self, crate::ParseError> {
        let argv = split_arguments(text)?;
        let (mut main, mut options) = (vec![], vec![]);
        let mut current = None;
        for (i, arg) in argv.iter().enumerate() {
            if arg.kind == crate::Kind::Option {
                if let Some(j) = current {
                    let (_, range, _): &mut (usize, std::ops::Range<usize>, bool) = &mut options[j];
                    range.end = i;
                }
                options.push((i, i + 1..argv.len(), false));
                current = Some(options.len() - 1);
            } else if current.is_none() {
                main.push(i);
            }
        }
        Ok(Self {
            argv,
            main,
            options,
        })
    }
    pub fn chomp(&mut self) {
        if !self.main.is_empty() {
            self.main.remove(0);
        }
    }
    pub fn main(&self) -> Vec<&str> {
        self.main.iter().map(|&i| self.argv[i].value).collect()
    }
    pub fn option(&mut self, name: &str) -> Option<Vec<&str>> {
        let (index, range, handled) = self.options.iter_mut().find(|(i, _, handled)| {
            !*handled && self.argv[*i].value[1..].eq_ignore_ascii_case(name)
        })?;
        let _ = index;
        *handled = true;
        Some(self.argv[range.clone()].iter().map(|a| a.value).collect())
    }
    pub fn unhandled(&self) -> Vec<&str> {
        self.options
            .iter()
            .filter(|(_, _, handled)| !*handled)
            .map(|(i, _, _)| self.argv[*i].value)
            .collect()
    }
    pub fn mark_all_handled(&mut self) {
        for (_, _, h) in &mut self.options {
            *h = true;
        }
    }
}
