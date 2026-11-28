//! Macro frontend with caller-provided or filesystem include resolution. All line
//! numbers are one-based; calls run from the outermost to the innermost site.
use crate::conditions::{ConditionError, evaluate};
use crate::macros::{MacroError, MacroTable, ReplayError};
use crate::variables::{VariableError, Variables};
use crate::{Argument, Kind, ParseError, space, split_arguments};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub line: usize,
    pub calls: Vec<usize>,
    pub origin: Arc<Origin>,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub file: PathBuf,
    /// Physical files for the corresponding entries in Site::calls.
    pub call_files: Vec<PathBuf>,
    /// Include statements, ordered from the root to the current stream.
    pub includes: Vec<(PathBuf, usize)>,
}

#[derive(Debug, PartialEq)]
pub struct Diagnostic<E> {
    pub site: Site,
    pub cause: Cause<E>,
}

#[derive(Debug, PartialEq)]
pub enum Cause<E> {
    /// Offset in the command after variable substitution.
    Syntax(ParseError),
    Macro(MacroError),
    Command(E),
    UnmatchedComment,
    UnclosedComment,
    UnclosedDefinition,
    UnexpectedEnddef,
    ExpectedNameAndArguments,
    Variable(VariableError),
    ExpectedAssignment,
    ExpectedCondition,
    Condition(ConditionError),
    UnclosedCondition,
    ExpectedNamespaceName,
    UnexpectedEnd,
    ExpectedBareEnd,
    UnclosedBlock(BlockKind),
    UnsupportedDirective(String),
    UnsupportedByte,
    ExpansionLimit,
    ExpectedIncludePath,
    IncludeRead(PathBuf, io::ErrorKind, String),
    IncludeCycleOrDepth(PathBuf),
    IncludeRootUnsupported,
    StreamBalance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Namespace,
    UnitRule,
    GlobalRule,
}

#[derive(Debug)]
pub enum FileError<E> {
    Read(std::io::Error),
    Parse(Diagnostic<E>),
}

/// Read a UTF-8 .er2 file; the supplied path identifies all diagnostic sites.
pub fn parse_file<E>(
    path: &Path,
    command: impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
) -> Result<(), FileError<E>> {
    let source = std::fs::read_to_string(path).map_err(FileError::Read)?;
    parse_with_loader(
        path,
        &source,
        HashMap::new(),
        &|p| std::fs::read_to_string(p),
        command,
    )
    .map_err(FileError::Parse)
}

struct Pending {
    name: String,
    params: String,
    body: Vec<(usize, String)>,
    opening: Site,
    replace: bool,
}

struct Clause {
    active: bool,
    triggered: bool,
    opening: Site,
}

#[derive(Default)]
struct Reader<'a> {
    loader: Option<&'a SourceLoader<'a>>,
    active: Vec<PathBuf>,
    body_sites: Vec<(PathBuf, usize)>,
    variables: Variables,
    macros: MacroTable,
    pending: Option<Pending>,
    comments: Vec<Site>,
    replays: usize,
    blocks: Vec<(BlockKind, Site)>,
    clauses: Vec<Clause>,
}

/// Handles define/redefine/enddef/create in one source, retaining callback
/// effects on failure. Other commands go to the caller for validation.
pub fn parse_source<E>(
    source: &str,
    command: impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
) -> Result<(), Diagnostic<E>> {
    parse_source_with_globals(source, HashMap::new(), command)
}

/// Parse with exact-case caller bindings. Script assignments are local to this run.
pub fn parse_source_with_globals<E>(
    source: &str,
    globals: HashMap<String, String>,
    mut command: impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
) -> Result<(), Diagnostic<E>> {
    let mut reader = Reader::default();
    reader.variables.globals = globals;
    reader.stream(
        source,
        Path::new("<input>"),
        &[],
        &Origin::default(),
        &mut command,
    )
}

pub type SourceLoader<'a> = dyn Fn(&Path) -> io::Result<String> + 'a;

/// Parse a named root supplied by the caller. The loader receives each include
/// path relative to the executing stream, including during macro replay.
pub fn parse_with_loader<E>(
    root: &Path,
    source: &str,
    globals: HashMap<String, String>,
    loader: &SourceLoader<'_>,
    mut command: impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
) -> Result<(), Diagnostic<E>> {
    let mut reader = Reader {
        loader: Some(loader),
        ..Reader::default()
    };
    reader.variables.globals = globals;
    reader.stream(source, root, &[], &Origin::default(), &mut command)
}

impl Reader<'_> {
    fn stream<E>(
        &mut self,
        source: &str,
        file: &Path,
        calls: &[usize],
        parent: &Origin,
        command: &mut impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
    ) -> Result<(), Diagnostic<E>> {
        let root = self.active.is_empty();
        self.active.push(file.to_owned());
        let origin = Arc::new(Origin {
            file: file.to_owned(),
            ..parent.clone()
        });
        let site = |line| Site {
            line,
            calls: calls.to_vec(),
            origin: Arc::clone(&origin),
        };
        let block_depth = self.blocks.len();
        let clause_depth = self.clauses.len();
        let mut rest = source.strip_prefix('\u{feff}').unwrap_or(source);
        let mut line = 1;
        while !rest.is_empty() {
            let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
            self.line(&rest[..end], site(line), command)?;
            rest = &rest[end..];
            if let Some(next) = rest.strip_prefix("\r\n") {
                rest = next;
            } else if !rest.is_empty() {
                rest = &rest[1..];
            }
            line += 1;
        }
        if root && let Some(site) = self.comments.pop() {
            return Err(Diagnostic {
                site,
                cause: Cause::UnclosedComment,
            });
        }
        if let Some(pending) = self.pending.take() {
            return Err(Diagnostic {
                site: pending.opening,
                cause: Cause::UnclosedDefinition,
            });
        }
        if self.clauses.len() > clause_depth
            && let Some(clause) = self.clauses.pop()
        {
            return Err(Diagnostic {
                site: clause.opening,
                cause: Cause::UnclosedCondition,
            });
        }
        if self.blocks.len() > block_depth
            && let Some((kind, site)) = self.blocks.pop()
        {
            return Err(Diagnostic {
                site,
                cause: Cause::UnclosedBlock(kind),
            });
        }
        if self.blocks.len() != block_depth || self.clauses.len() != clause_depth {
            return Err(Diagnostic {
                site: site(line),
                cause: Cause::StreamBalance,
            });
        }
        self.active.pop();
        Ok(())
    }
    // StripCommentsAndWhiteSpace (0x8A5200) shields # until the next
    // matching quote/backslash, including while scanning a block comment.
    fn clean<E>(&mut self, raw: &str, site: &Site) -> Result<String, Cause<E>> {
        let b = raw.as_bytes();
        if b.contains(&0) {
            return Err(Cause::UnsupportedByte);
        }
        let mut out = String::new();
        let mut i = 0;
        while i < b.len() {
            let start = i;
            match b[i] {
                b'#' => {
                    match b.get(i + 1) {
                        Some(b'<') => self.comments.push(site.clone()),
                        Some(b'>') => {
                            self.comments.pop().ok_or(Cause::UnmatchedComment)?;
                        }
                        _ => break,
                    }
                    i += 2;
                    continue;
                }
                b'"' | b'\'' | b'\\' => {
                    i = b[i + 1..]
                        .iter()
                        .position(|&v| v == b[start])
                        .map_or(b.len(), |n| start + n + 2);
                }
                _ => {
                    i += raw[i..].chars().next().unwrap().len_utf8();
                }
            }
            if self.comments.is_empty() {
                out.push_str(&raw[start..i]);
            }
        }
        Ok(out
            .trim_matches(|c: char| c.is_ascii() && space(c as u8))
            .to_owned())
    }

    fn line<E>(
        &mut self,
        raw: &str,
        site: Site,
        command: &mut impl FnMut(&Site, &[Argument<'_>]) -> Result<(), E>,
    ) -> Result<(), Diagnostic<E>> {
        let fail = |cause| Diagnostic {
            site: site.clone(),
            cause,
        };
        let clean = self.clean(raw, &site).map_err(fail)?;
        if clean.is_empty() {
            return Ok(());
        }
        if let Some(pending) = &mut self.pending {
            if clean.eq_ignore_ascii_case("enddef") {
                let p = self.pending.take().unwrap();
                self.macros
                    .define(&p.name, &p.params, p.body, p.replace)
                    .map_err(|e| fail(Cause::Macro(e)))?;
            } else {
                // MacroTable preserves this location key through expansion and errors.
                let location = self.body_sites.len();
                self.body_sites.push((site.origin.file.clone(), site.line));
                pending.body.push((location, clean));
            }
            return Ok(());
        }
        let mut evaluating_elseif = false;
        if let Some(clause) = self.clauses.last_mut() {
            if clean.eq_ignore_ascii_case("endif") {
                self.clauses.pop();
                return Ok(());
            }
            if clean == "else" {
                clause.active = !clause.triggered;
                clause.triggered = true;
                return Ok(());
            }
            if clean.starts_with("elseif") {
                if clause.triggered {
                    clause.active = false;
                    return Ok(());
                }
                evaluating_elseif = true;
            } else if !clause.active && !clean.starts_with("if") {
                return Ok(());
            }
        }
        let expanded = self
            .variables
            .substitute(&clean)
            .map_err(|e| fail(Cause::Variable(e)))?;
        let args = split_arguments(&expanded).map_err(|e| fail(Cause::Syntax(e)))?;
        let main = &args[..args
            .iter()
            .position(|a| a.kind == Kind::Option)
            .unwrap_or(args.len())];
        let Some(first) = main.first() else {
            return Ok(());
        };
        let name = first.value.to_ascii_lowercase();
        if evaluating_elseif || name == "if" {
            let [_, condition] = main else {
                return Err(fail(Cause::ExpectedCondition));
            };
            let matched = evaluate(condition.value).map_err(|e| fail(Cause::Condition(e)))?;
            if evaluating_elseif {
                let clause = self
                    .clauses
                    .last_mut()
                    .expect("elseif belongs to an open clause");
                clause.active = matched;
                clause.triggered = matched;
            } else {
                let parent = self.clauses.last().is_none_or(|c| c.active);
                self.clauses.push(Clause {
                    active: parent && matched,
                    triggered: !parent || matched,
                    opening: site,
                });
            }
            return Ok(());
        }
        match name.as_str() {
            "include" | "sinclude" => {
                let [_, arg] = main else {
                    return Err(fail(Cause::ExpectedIncludePath));
                };
                if arg.value.starts_with(['/', '\\']) {
                    return Err(fail(Cause::IncludeRootUnsupported));
                }
                let loader = self
                    .loader
                    .ok_or_else(|| fail(Cause::UnsupportedDirective(name.clone())))?;
                let dir = self
                    .active
                    .last()
                    .and_then(|p| p.parent())
                    .unwrap_or(Path::new(""));
                let path = dir.join(arg.value.replace('\\', "/"));
                if self.active.len() >= 32 || self.active.contains(&path) {
                    return Err(fail(Cause::IncludeCycleOrDepth(path)));
                }
                let text = match loader(&path) {
                    Ok(text) => text,
                    Err(e) if name == "sinclude" && e.kind() == io::ErrorKind::NotFound => {
                        return Ok(());
                    }
                    Err(e) => return Err(fail(Cause::IncludeRead(path, e.kind(), e.to_string()))),
                };
                let mut origin = (*site.origin).clone();
                origin.includes.push((origin.file.clone(), site.line));
                self.stream(&text, &path, &site.calls, &origin, command)
            }
            "namespace" => {
                let [_, namespace] = main else {
                    return Err(fail(Cause::ExpectedNamespaceName));
                };
                self.variables.push_namespace(namespace.value);
                self.blocks.push((BlockKind::Namespace, site));
                Ok(())
            }
            "unitrule" | "globalrule" => {
                command(&site, &args).map_err(|e| fail(Cause::Command(e)))?;
                let kind = if name == "unitrule" {
                    BlockKind::UnitRule
                } else {
                    BlockKind::GlobalRule
                };
                self.blocks.push((kind, site));
                Ok(())
            }
            "end" => {
                if main.len() != 1 {
                    return Err(fail(Cause::ExpectedBareEnd));
                }
                let (kind, _) = self
                    .blocks
                    .pop()
                    .ok_or_else(|| fail(Cause::UnexpectedEnd))?;
                match kind {
                    BlockKind::Namespace => {
                        self.variables.pop_namespace();
                        Ok(())
                    }
                    _ => command(&site, &args).map_err(|e| fail(Cause::Command(e))),
                }
            }
            "set" => {
                let [_, target, value] = main else {
                    return Err(fail(Cause::ExpectedAssignment));
                };
                self.variables.set_raw(target.value, value.value);
                Ok(())
            }
            "else" | "elseif" | "endif" | "screate" | "seti" | "setu" | "setb" | "setf"
            | "undefine" | "sundefine" | "pushdir" | "popdir" => {
                Err(fail(Cause::UnsupportedDirective(name)))
            }
            "enddef" => Err(fail(Cause::UnexpectedEnddef)),
            "define" | "redefine" | "create" => {
                let [_, target, group] = main else {
                    return Err(fail(Cause::ExpectedNameAndArguments));
                };
                if name == "create" {
                    let (definition, values) = self
                        .macros
                        .prepare(target.value, group.value)
                        .map_err(|e| fail(Cause::Macro(e)))?;
                    let mut calls = site.calls.clone();
                    calls.push(site.line);
                    let body_site = |location: &(PathBuf, usize)| Site {
                        line: location.1,
                        origin: Arc::new(Origin {
                            file: location.0.clone(),
                            call_files: site
                                .origin
                                .call_files
                                .iter()
                                .cloned()
                                .chain([site.origin.file.clone()])
                                .collect(),
                            includes: site.origin.includes.clone(),
                        }),
                        calls: calls.clone(),
                    };
                    return definition
                        .replay(&values, |line, expanded| {
                            self.replays += 1;
                            if calls.len() > 32 || self.replays > 10_000 {
                                return Err(Diagnostic {
                                    site: body_site(&self.body_sites[line]),
                                    cause: Cause::ExpansionLimit,
                                });
                            }
                            self.line(expanded, body_site(&self.body_sites[line]), command)
                        })
                        .map_err(|error| match error {
                            ReplayError::Command { error, .. } => error,
                            ReplayError::Expansion { line, error } => Diagnostic {
                                site: body_site(&self.body_sites[line]),
                                cause: Cause::Macro(error),
                            },
                            ReplayError::Call(error) => fail(Cause::Macro(error)),
                        });
                }
                if name == "define" && self.macros.contains(target.value) {
                    return Err(fail(Cause::Macro(MacroError::Duplicate)));
                }
                split_arguments(group.value)
                    .map_err(|e| fail(Cause::Macro(MacroError::Arguments(e))))?;
                self.pending = Some(Pending {
                    name: target.value.into(),
                    params: group.value.into(),
                    opening: site,
                    body: vec![],
                    replace: name == "redefine",
                });
                Ok(())
            }
            _ => command(&site, &args).map_err(|e| fail(Cause::Command(e))),
        }
    }
}
