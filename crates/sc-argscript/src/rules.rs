//! Source-level successor references in preprocessed unitRule/globalRule bodies.
//! Supply all sources in the desired lookup scope before calling finish().
use crate::{Argument, Kind, source::Site};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleKind {
    Unit,
    Global,
}

#[derive(Debug)]
pub struct Rule {
    pub kind: RuleKind,
    pub name: String,
    pub site: Site,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    OnSuccess,
    OnFail,
    Chain,
}

#[derive(Debug)]
pub struct Reference {
    /// Index into RuleGraph::rules.
    pub owner: usize,
    pub branch: Branch,
    pub target: String,
    pub site: Site,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Resolution {
    Unique(usize),
    Missing,
    Ambiguous(Vec<usize>),
}

#[derive(Default, Debug)]
pub struct RuleGraph {
    pub rules: Vec<Rule>,
    pub links: Vec<(Reference, Resolution)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LinkError {
    ExpectedName,
    NestedRule,
    OutsideRule,
    InvalidTarget,
    UnclosedRule,
}

#[derive(Default)]
pub struct RuleCollector {
    rules: Vec<Rule>,
    current: Option<usize>,
    references: Vec<Reference>,
}

impl RuleCollector {
    /// Callback for source::parse_*; option payloads belong to the domain
    /// validator. Only positional successor names are linked here.
    pub fn observe(&mut self, site: &Site, args: &[Argument<'_>]) -> Result<(), LinkError> {
        let positional = &args[..args
            .iter()
            .position(|a| a.kind == Kind::Option)
            .unwrap_or(args.len())];
        let Some((command, params)) = positional.split_first() else {
            return Ok(());
        };
        let branch = match command.value.to_ascii_lowercase().as_str() {
            "unitrule" | "globalrule" => {
                let [name] = params else {
                    return Err(LinkError::ExpectedName);
                };
                if self.current.is_some() {
                    return Err(LinkError::NestedRule);
                }
                self.current = Some(self.rules.len());
                self.rules.push(Rule {
                    kind: if command.value.eq_ignore_ascii_case("unitrule") {
                        RuleKind::Unit
                    } else {
                        RuleKind::Global
                    },
                    name: name.value.into(),
                    site: site.clone(),
                });
                return Ok(());
            }
            "end" => {
                self.current.take().ok_or(LinkError::OutsideRule)?;
                return Ok(());
            }
            "onsuccess" => Branch::OnSuccess,
            "onfail" => Branch::OnFail,
            "chain" => Branch::Chain,
            _ => return Ok(()),
        };
        let owner = self.current.ok_or(LinkError::OutsideRule)?;
        let [target] = params else {
            if params.is_empty() && args.len() > positional.len() && branch == Branch::OnSuccess {
                return Ok(());
            }
            return Err(LinkError::InvalidTarget);
        };
        if target.value.is_empty() {
            return Err(LinkError::InvalidTarget);
        }
        self.references.push(Reference {
            owner,
            branch,
            target: target.value.into(),
            site: site.clone(),
        });
        Ok(())
    }

    pub fn finish(self) -> Result<RuleGraph, LinkError> {
        if self.current.is_some() {
            return Err(LinkError::UnclosedRule);
        }
        let mut symbols: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, rule) in self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == RuleKind::Unit)
        {
            symbols
                .entry(rule.name.to_ascii_lowercase())
                .or_default()
                .push(i);
        }
        let links = self
            .references
            .into_iter()
            .map(|r| {
                let resolved = match symbols
                    .get(&r.target.to_ascii_lowercase())
                    .map(Vec::as_slice)
                {
                    Some([i]) => Resolution::Unique(*i),
                    Some(indices) => Resolution::Ambiguous(indices.to_vec()),
                    None => Resolution::Missing,
                };
                (r, resolved)
            })
            .collect();
        Ok(RuleGraph {
            rules: self.rules,
            links,
        })
    }
}
