//! Typed ER2 frontend. Validation and native encoding are separate stages.
//! Domain signatures follow the pinned unit_rule_{frontend,domain}.py models.
use crate::{Argument, Kind, source::Site};
use std::collections::{HashMap, HashSet};

pub fn symbol_id(name: &str) -> u32 {
    name.bytes().fold(0x811c9dc5u32, |h, b| {
        h.wrapping_mul(0x1000193) ^ u32::from(b.to_ascii_lowercase())
    })
}
fn identifier(name: &str) -> bool {
    let mut b = name.bytes();
    b.next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && b.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub id: u32,
}
impl Symbol {
    fn parse(name: &str) -> Result<Self, String> {
        if !identifier(name) {
            return Err(format!("invalid symbol '{name}'"));
        }
        Ok(Self {
            name: name.into(),
            id: symbol_id(name),
        })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Agent,
    Nearby,
    Connected,
    Map,
    Global,
}
impl Scope {
    fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "local" => Self::Local,
            "agent" => Self::Agent,
            "nearby" => Self::Nearby,
            "connected" => Self::Connected,
            "map" => Self::Map,
            "global" => Self::Global,
            _ => return None,
        })
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum Quantity {
    Integer(i32),
    BinRead {
        resource: Symbol,
        scope: Scope,
        remaining_capacity: bool,
    },
    External(String),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Numeric {
    Integer(i32),
    Real(f32),
    External(String),
}
#[derive(Debug, Clone)]
pub struct OptionValue {
    pub name: String,
    pub values: Vec<String>,
}
#[derive(Debug, Clone)]
pub enum Instruction {
    Resource {
        scope: Scope,
        resource: Symbol,
        verb: String,
        quantity: Quantity,
    },
    ApplyCount {
        minimum: Numeric,
        maximum: Numeric,
    },
    ResourceBounded,
    Flags {
        global: bool,
        operations: Vec<(String, Vec<Symbol>)>,
    },
    TimeTrigger {
        period: Symbol,
        time: Numeric,
        modifiers: Vec<OptionValue>,
    },
    Rate(Numeric),
    Priority(Numeric),
    Transport(Vec<OptionValue>),
    Edge {
        branch: String,
        target: Option<Symbol>,
        create_unit: Option<(Symbol, Vec<f32>)>,
    },
    AgentTest {
        handler: Symbol,
        can_reach: Symbol,
    },
    Event {
        category: String,
        target: Symbol,
        arguments: Vec<String>,
        modifiers: Vec<OptionValue>,
    },
}
#[derive(Debug, Clone)]
pub struct Command {
    pub site: Site,
    pub instruction: Instruction,
}
#[derive(Debug, Clone)]
pub struct Rule {
    pub global: bool,
    pub name: Symbol,
    pub site: Site,
    pub body: Vec<Command>,
}
#[derive(Debug, Clone)]
pub struct DomainError {
    pub site: Site,
    pub message: String,
}
#[derive(Debug, Default)]
pub struct Program {
    pub rules: Vec<Rule>,
}
#[derive(Default)]
pub struct Compiler {
    program: Program,
    current: Option<usize>,
    names: HashSet<(bool, u32)>,
}
fn parts<'a>(args: &'a [Argument<'_>]) -> (&'a [Argument<'a>], Vec<OptionValue>) {
    let first = args
        .iter()
        .position(|a| a.kind == Kind::Option)
        .unwrap_or(args.len());
    let mut options: Vec<OptionValue> = vec![];
    for a in &args[first..] {
        if a.kind == Kind::Option {
            options.push(OptionValue {
                name: a.value[1..].to_ascii_lowercase(),
                values: vec![],
            });
        } else {
            options.last_mut().unwrap().values.push(a.value.into());
        }
    }
    (&args[..first], options)
}
fn options(
    options: &[OptionValue],
    signature: &[(&str, usize, usize)],
    repeated: &[&str],
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for op in options {
        let (_, min, max) = signature
            .iter()
            .find(|(n, _, _)| *n == op.name)
            .ok_or_else(|| format!("unsupported option -{}", op.name))?;
        if !seen.insert(&op.name) && !repeated.contains(&op.name.as_str()) {
            return Err(format!("repeated singleton option -{}", op.name));
        }
        if !(*min..=*max).contains(&op.values.len()) {
            return Err(format!("wrong argument count for -{}", op.name));
        }
    }
    Ok(())
}
fn numeric(text: &str, integer: bool, nonnegative: bool) -> Result<Numeric, String> {
    if text.starts_with('$') {
        return Ok(Numeric::External(text.into()));
    }
    if integer {
        let v = text
            .parse::<i32>()
            .map_err(|_| format!("expected int32 literal '{text}'"))?;
        if nonnegative && v < 0 {
            return Err("negative value".into());
        }
        Ok(Numeric::Integer(v))
    } else {
        let value = text
            .parse::<f32>()
            .map_err(|_| format!("expected finite number '{text}'"))?;
        if !value.is_finite() || (nonnegative && value < 0.0) {
            return Err("nonfinite or negative value".into());
        }
        Ok(Numeric::Real(value))
    }
}
fn quantity(text: &str) -> Result<Quantity, String> {
    if text.starts_with('$') {
        return Ok(Quantity::External(text.into()));
    }
    if let Some((name, scope)) = text.split_once('@') {
        let remaining_capacity = name.starts_with('!');
        let resource = Symbol::parse(name.trim_start_matches('!'))?;
        return Ok(Quantity::BinRead {
            resource,
            scope: Scope::parse(scope).ok_or("unknown bin scope")?,
            remaining_capacity,
        });
    }
    let value = if text.starts_with("0x") || text.starts_with("0X") {
        i32::from_str_radix(&text[2..], 16)
    } else {
        text.parse()
    }
    .map_err(|_| format!("unsupported quantity '{text}'"))?;
    Ok(Quantity::Integer(value))
}
impl Compiler {
    pub fn observe(&mut self, site: &Site, args: &[Argument<'_>]) -> Result<(), DomainError> {
        self.line(site, args).map_err(|message| DomainError {
            site: site.clone(),
            message,
        })
    }
    fn line(&mut self, site: &Site, args: &[Argument<'_>]) -> Result<(), String> {
        let (main, ops) = parts(args);
        let Some(first) = main.first() else {
            return Ok(());
        };
        let command = first.value.to_ascii_lowercase();
        let a = main.iter().skip(1).map(|a| a.value).collect::<Vec<_>>();
        if command == "unitrule" || command == "globalrule" {
            if self.current.is_some() || a.len() != 1 || !ops.is_empty() {
                return Err("nested or malformed rule header".into());
            }
            let name = Symbol::parse(a[0])?;
            let global = command == "globalrule";
            if !self.names.insert((global, name.id)) {
                return Err("duplicate rule or symbol hash collision".into());
            }
            self.current = Some(self.program.rules.len());
            self.program.rules.push(Rule {
                global,
                name,
                site: site.clone(),
                body: vec![],
            });
            return Ok(());
        }
        if command == "end" {
            if !a.is_empty() || !ops.is_empty() || self.current.take().is_none() {
                return Err("unexpected or malformed end".into());
            }
            return Ok(());
        }
        let owner = self.current.ok_or("command outside rule")?;
        let arity = |n| {
            if a.len() == n {
                Ok(())
            } else {
                Err(format!("{command}: expected {n} arguments"))
            }
        };
        let no_options = || {
            if ops.is_empty() {
                Ok(())
            } else {
                Err(format!("{command}: unexpected option"))
            }
        };
        let instruction = if let Some(scope) = Scope::parse(&command) {
            arity(3)?;
            no_options()?;
            let verb = a[1].to_ascii_lowercase();
            if !["in", "out", "is", "atleast", "atmost"].contains(&verb.as_str()) {
                return Err("unknown resource verb".into());
            }
            Instruction::Resource {
                scope,
                resource: Symbol::parse(a[0])?,
                verb,
                quantity: quantity(a[2])?,
            }
        } else {
            match command.as_str() {
                "applycount" => {
                    no_options()?;
                    if !(1..=2).contains(&a.len()) {
                        return Err("applyCount requires one or two bounds".into());
                    }
                    let minimum = numeric(a[0], true, true)?;
                    let maximum = numeric(a[a.len() - 1], true, true)?;
                    if let (Numeric::Integer(min), Numeric::Integer(max)) = (&minimum, &maximum)
                        && min > max
                    {
                        return Err("reversed applyCount bounds".into());
                    }
                    Instruction::ApplyCount { minimum, maximum }
                }
                "maxapplycount" => {
                    arity(0)?;
                    no_options()?;
                    Instruction::ResourceBounded
                }
                "flags" | "globalflags" => {
                    arity(0)?;
                    options(
                        &ops,
                        &[
                            ("if", 1, 64),
                            ("ifnot", 1, 64),
                            ("set", 1, 64),
                            ("clear", 1, 64),
                        ],
                        &[],
                    )?;
                    if ops.is_empty() {
                        return Err("empty flags".into());
                    }
                    let operations = ops
                        .iter()
                        .map(|op| {
                            Ok((
                                op.name.clone(),
                                op.values
                                    .iter()
                                    .map(|v| Symbol::parse(v))
                                    .collect::<Result<Vec<_>, String>>()?,
                            ))
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    Instruction::Flags {
                        global: command == "globalflags",
                        operations,
                    }
                }
                "timetrigger" => {
                    arity(2)?;
                    options(
                        &ops,
                        &[("fromcreate", 0, 0), ("count", 1, 1), ("variance", 1, 1)],
                        &[],
                    )?;
                    for op in &ops {
                        if op.name != "fromcreate" {
                            numeric(&op.values[0], op.name == "count", true)?;
                        }
                    }
                    Instruction::TimeTrigger {
                        period: Symbol::parse(a[0])?,
                        time: numeric(a[1], false, false)?,
                        modifiers: ops,
                    }
                }
                "rate" | "priority" => {
                    arity(1)?;
                    no_options()?;
                    let v = numeric(a[0], true, command == "rate")?;
                    if command == "rate" {
                        Instruction::Rate(v)
                    } else {
                        Instruction::Priority(v)
                    }
                }
                "options" => {
                    arity(0)?;
                    if ops.is_empty() {
                        return Err("empty transport options".into());
                    }
                    options(
                        &ops,
                        &[
                            ("sendto", 1, 1),
                            ("resendto", 1, 1),
                            ("or", 1, 1),
                            ("createagent", 1, 1),
                            ("using", 1, 1),
                            ("via", 1, 1),
                            ("dieafter", 1, 1),
                            ("region", 1, 1),
                            ("switchto", 2, 2),
                            ("perapplication", 0, 0),
                            ("resend", 0, 0),
                            ("ignorestability", 0, 0),
                        ],
                        &["or", "switchto"],
                    )?;
                    for op in &ops {
                        match op.name.as_str() {
                            "sendto" | "resendto" | "or" | "createagent" | "using" | "via" => {
                                Symbol::parse(&op.values[0])?;
                            }
                            "switchto" => {
                                Symbol::parse(&op.values[0])?;
                                numeric(&op.values[1], false, true)?;
                            }
                            "dieafter" => {
                                numeric(&op.values[0], false, true)?;
                            }
                            _ => {}
                        }
                    }
                    Instruction::Transport(ops)
                }
                "onsuccess" | "onfail" | "chain" => {
                    if a.len() > 1 || (a.is_empty() && ops.is_empty()) {
                        return Err("edge requires target or action".into());
                    }
                    if command != "onsuccess" && !ops.is_empty() {
                        return Err("action branch outside verified contract".into());
                    }
                    options(&ops, &[("createunit", 2, 2)], &[])?;
                    let create_unit = if let Some(op) = ops.first() {
                        let raw = args.iter().find(|arg| arg.value == op.values[1]);
                        if raw.is_none_or(|arg| arg.kind != Kind::Group) {
                            return Err("createUnit offset must be parenthesized".into());
                        }
                        let components = op.values[1].split(',').map(str::trim).collect::<Vec<_>>();
                        if components.len() != 3 {
                            return Err("createUnit offset requires three components".into());
                        }
                        let values = components
                            .into_iter()
                            .map(|v| match numeric(v, false, false)? {
                                Numeric::Real(value) => Ok(value),
                                _ => Err("unresolved createUnit offset".into()),
                            })
                            .collect::<Result<Vec<_>, String>>()?;
                        Some((Symbol::parse(&op.values[0])?, values))
                    } else {
                        None
                    };
                    Instruction::Edge {
                        branch: command,
                        target: a.first().map(|v| Symbol::parse(v)).transpose()?,
                        create_unit,
                    }
                }
                "testagent" => {
                    arity(1)?;
                    options(&ops, &[("canreach", 1, 1)], &[])?;
                    if ops.len() != 1 {
                        return Err("testAgent requires canReach".into());
                    }
                    Instruction::AgentTest {
                        handler: Symbol::parse(a[0])?,
                        can_reach: Symbol::parse(&ops[0].values[0])?,
                    }
                }
                "successevent" => {
                    if a.len() < 2 {
                        return Err("successEvent requires category and target".into());
                    }
                    let category = a[0].to_ascii_lowercase();
                    let allowed = match category.as_str() {
                        "uievent" => vec![],
                        "telemetry" => vec![("resource", 2, 2)],
                        "vignette" => vec![("start", 0, 0), ("stop", 0, 0)],
                        "alert" => vec![("clear", 0, 0)],
                        "history" => vec![],
                        _ => return Err("unknown event category".into()),
                    };
                    options(&ops, &allowed, &[])?;
                    if ops
                        .iter()
                        .filter(|o| ["start", "stop", "clear"].contains(&o.name.as_str()))
                        .count()
                        > 1
                    {
                        return Err("conflicting event actions".into());
                    }
                    if category == "history" {
                        if a.len() != 4
                            || !["local", "global"].contains(&a[2].to_ascii_lowercase().as_str())
                        {
                            return Err("invalid history resource".into());
                        }
                        Symbol::parse(a[3])?;
                    } else if category != "uievent" {
                        arity(2)?;
                    }
                    for op in &ops {
                        if op.name == "resource" {
                            if !["local", "global"]
                                .contains(&op.values[0].to_ascii_lowercase().as_str())
                            {
                                return Err("invalid event resource scope".into());
                            }
                            Symbol::parse(&op.values[1])?;
                        }
                    }
                    Instruction::Event {
                        category,
                        target: Symbol::parse(a[1])?,
                        arguments: a[2..].iter().map(|s| s.to_string()).collect(),
                        modifiers: ops,
                    }
                }
                _ => return Err(format!("unsupported ER2 command '{command}'")),
            }
        };
        self.program.rules[owner].body.push(Command {
            site: site.clone(),
            instruction,
        });
        Ok(())
    }
    pub fn finish(self) -> Result<Program, DomainError> {
        if let Some(i) = self.current {
            return Err(DomainError {
                site: self.program.rules[i].site.clone(),
                message: "unclosed rule".into(),
            });
        }
        Ok(self.program)
    }
}
impl Program {
    /// IDs not defined in this compilation unit must be supplied by an explicit
    /// external symbol catalog. A hash is an identity, not proof of existence.
    pub fn unresolved_rules(&self, external: &HashSet<u32>) -> Vec<(Site, Symbol)> {
        let units = self
            .rules
            .iter()
            .filter(|r| !r.global)
            .map(|r| r.name.id)
            .collect::<HashSet<_>>();
        self.rules
            .iter()
            .flat_map(|r| &r.body)
            .filter_map(|c| match &c.instruction {
                Instruction::Edge {
                    target: Some(t), ..
                } if !units.contains(&t.id) && !external.contains(&t.id) => {
                    Some((c.site.clone(), t.clone()))
                }
                _ => None,
            })
            .collect()
    }
    /// Source IR is inspectable even when external values remain unresolved.
    pub fn unresolved_variables(&self) -> Vec<String> {
        let mut values = HashSet::new();
        for rule in &self.rules {
            for command in &rule.body {
                match &command.instruction {
                    Instruction::Rate(Numeric::External(s))
                    | Instruction::Priority(Numeric::External(s))
                    | Instruction::Resource {
                        quantity: Quantity::External(s),
                        ..
                    } => {
                        values.insert(s.clone());
                    }
                    Instruction::ApplyCount { minimum, maximum } => {
                        for n in [minimum, maximum] {
                            if let Numeric::External(s) = n {
                                values.insert(s.clone());
                            }
                        }
                    }
                    Instruction::TimeTrigger {
                        time, modifiers, ..
                    } => {
                        if let Numeric::External(s) = time {
                            values.insert(s.clone());
                        }
                        for op in modifiers {
                            for v in &op.values {
                                if v.contains('$') {
                                    values.insert(v.clone());
                                }
                            }
                        }
                    }
                    Instruction::Transport(ops) => {
                        for op in ops {
                            for v in &op.values {
                                if v.contains('$') {
                                    values.insert(v.clone());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut result = values.into_iter().collect::<Vec<_>>();
        result.sort();
        result
    }
}

/// Count signatures is deliberately separate from native ERZ encoding coverage.
pub fn instruction_counts(program: &Program) -> HashMap<&'static str, usize> {
    let mut out = HashMap::new();
    for r in &program.rules {
        for c in &r.body {
            let kind = match c.instruction {
                Instruction::Resource { .. } => "resource",
                Instruction::ApplyCount { .. } | Instruction::ResourceBounded => "apply",
                Instruction::Flags { .. } => "flags",
                Instruction::TimeTrigger { .. } => "time",
                Instruction::Rate(_) => "rate",
                Instruction::Priority(_) => "priority",
                Instruction::Transport(_) => "transport",
                Instruction::Edge { .. } => "edge",
                Instruction::AgentTest { .. } => "agentTest",
                Instruction::Event { .. } => "event",
            };
            *out.entry(kind).or_default() += 1;
        }
    }
    out
}
