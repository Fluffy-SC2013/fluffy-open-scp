//! Unified host API. Effects are returned to the host, never executed implicitly.
use crate::{
    Argument,
    expression::{Environment, Function, Type, Value, wildcard_match},
    numbers::NumericError,
    source::{self, Diagnostic, Site, SourceLoader},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
};

pub const BUILTINS: &[&str] = &[
    "include",
    "sinclude",
    "end",
    "list",
    "help",
    "eval",
    "wait",
    "set",
    "sete",
    "setb",
    "seti",
    "setu",
    "setf",
    "setc",
    "setv2",
    "setv3",
    "setv4",
    "namespace",
    "purge",
    "if",
    "define",
    "redefine",
    "undefine",
    "sundefine",
    "create",
    "screate",
    "arraycreate",
    "pushdir",
    "popdir",
    "output",
    "showarguments",
    "error",
    "version",
];
#[derive(Clone, Default)]
pub struct Config {
    pub globals: HashMap<String, String>,
    pub expression: Environment,
    pub converters: crate::arguments::ConversionRegistry,
    /// Absent version bounds are never guessed.
    pub versions: Option<(i32, i32)>,
    /// Names visible to commandExists. Block-local commands do not belong here.
    pub commands: HashSet<String>,
    pub external_rules: HashSet<u32>,
}
#[derive(Debug, Clone)]
pub enum Effect {
    Output(String),
    Wait,
    Help(Option<String>),
    Suppressed { site: Site, message: String },
}
#[derive(Debug)]
pub struct Report<E = ()> {
    pub effects: Vec<Effect>,
    pub processed_lines: usize,
    pub suppressed: Vec<Diagnostic<E>>,
}
impl<E> Default for Report<E> {
    fn default() -> Self {
        Self {
            effects: vec![],
            processed_lines: 0,
            suppressed: vec![],
        }
    }
}
#[derive(Default)]
pub struct Parser {
    pub config: Config,
}
impl Parser {
    pub fn new(config: Config) -> Self {
        Self { config }
    }
    pub fn parse<E>(
        &self,
        name: &Path,
        source: &str,
        loader: &SourceLoader<'_>,
        command: impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
    ) -> Result<Report<E>, Diagnostic<E>> {
        source::parse_configured(name, source, &self.config, loader, command)
    }
    pub fn evaluate(&self, text: &str, kind: Type) -> Result<Value, NumericError> {
        self.config.expression.parse(text, kind)
    }
    /// Consume a typed command specification through the same configured
    /// expression environment and caller-owned conversion routes.
    pub fn convert(
        &self,
        spec: &crate::arguments::ArgumentSpec,
        argv: &[String],
    ) -> crate::arguments::SpecResult {
        spec.parse_with_converters(argv, Some(&self.config.expression), &self.config.converters)
    }
    pub fn analyze(
        &self,
        name: &Path,
        source: &str,
        loader: &SourceLoader<'_>,
    ) -> Result<
        (crate::er2::Program, Report<crate::er2::DomainError>),
        Diagnostic<crate::er2::DomainError>,
    > {
        let mut compiler = crate::er2::Compiler::default();
        let report = self.parse(name, source, loader, |site, args| {
            compiler.observe(site, args)
        })?;
        let program = compiler.finish().map_err(|e| Diagnostic {
            site: e.site.clone(),
            cause: source::Cause::Command(e),
        })?;
        Ok((program, report))
    }
    pub fn compile(
        &self,
        name: &Path,
        source: &str,
        loader: &SourceLoader<'_>,
    ) -> Result<Vec<u8>, CompileError> {
        let (program, report) = self
            .analyze(name, source, loader)
            .map_err(CompileError::Frontend)?;
        if !program.unresolved_variables().is_empty() {
            return Err(CompileError::UnresolvedVariables(
                program.unresolved_variables(),
            ));
        }
        let missing = program.unresolved_rules(&self.config.external_rules);
        if !missing.is_empty() {
            return Err(CompileError::UnresolvedRules(missing));
        }
        if !report.suppressed.is_empty() {
            return Err(CompileError::SuppressedFailure(report.suppressed));
        }
        crate::binary::encode_retail(&program).map_err(CompileError::Encoding)
    }
}
#[derive(Debug)]
pub enum CompileError {
    Frontend(Diagnostic<crate::er2::DomainError>),
    UnresolvedVariables(Vec<String>),
    UnresolvedRules(Vec<(Site, crate::er2::Symbol)>),
    SuppressedFailure(Vec<Diagnostic<crate::er2::DomainError>>),
    Encoding(crate::binary::EncodingError),
}
impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for CompileError {}

pub(crate) fn install_strings(env: &mut Environment) {
    env.register(
        "match",
        Some(Function {
            integer: Arc::new(|r| {
                let a = r.strings(2)?;
                Ok(f64::from(wildcard_match(&a[0], &a[1])?))
            }),
            real: None,
        }),
    );
    env.register(
        "eq",
        Some(Function {
            integer: Arc::new(|r| {
                let a = r.strings(2)?;
                Ok(f64::from(a[0].eq_ignore_ascii_case(&a[1])))
            }),
            real: None,
        }),
    );
}
