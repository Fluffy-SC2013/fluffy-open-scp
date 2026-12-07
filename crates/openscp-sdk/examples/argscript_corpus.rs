//! Read-only real ER2 validation. No game launch, package writes or deployment.
//! Usage: argscript_corpus <extracted-aec-dir> <output-dir> <root-id> ...
use openscp_sdk::{
    argscript::{
        self,
        er2::{Compiler, Program},
        parser::{Config, Parser},
        source::{Cause, Site},
        variables::VariableErrorKind,
    },
    package,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() < 3 {
        return Err("usage: argscript_corpus <aec-dir> <output-dir> <root-id> ...".into());
    }
    let directory = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    std::fs::create_dir_all(output)?;
    let mut sources = HashMap::new();
    let mut files = vec![];
    for path in std::fs::read_dir(directory)? {
        let path = path?.path();
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().and_then(|s| s.to_str()) != Some("aec")
            || !name.starts_with("HeroesAndVillains-Scripts_")
        {
            continue;
        }
        let id = name.rsplit('_').next().unwrap().to_ascii_uppercase();
        let bytes = std::fs::read(&path)?;
        let text = String::from_utf8(bytes.clone())?;
        if sources.insert(id.clone(), text).is_some() {
            return Err(format!("duplicate source identity {id}").into());
        }
        files.push(json!({"path":path,"instance":id,"sha256":hash(&bytes),"bytes":bytes.len()}));
    }
    let loader = |path: &Path| -> io::Result<String> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or(io::ErrorKind::InvalidInput)?;
        let identity = if sources.contains_key(&stem.to_ascii_uppercase()) {
            stem.to_ascii_uppercase()
        } else {
            format!("{:08X}", argscript::er2::symbol_id(stem))
        };
        sources.get(&identity).cloned().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("unbound include {path:?} -> {identity}"),
            )
        })
    };
    let roots = args[2..]
        .iter()
        .map(|s| s.to_string_lossy().to_ascii_uppercase())
        .collect::<Vec<_>>();
    let reference_path = std::env::var_os("OPENSCP_ER2_SOURCE_PACKAGE").ok_or(
        "set OPENSCP_ER2_SOURCE_PACKAGE to the original package for identity verification",
    )?;
    let reference_bytes = std::fs::read(&reference_path)?;
    let reference_hash = hash(&reference_bytes);
    let reference = package::Package::open(&reference_path)?;
    for file in &mut files {
        let id = u32::from_str_radix(file["instance"].as_str().unwrap(), 16)?;
        let matches = reference
            .entries()
            .iter()
            .filter(|e| e.id.type_id == 0x08068aec && e.id.instance == id)
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(format!(
                "source {id:08X} has {} original-package candidates",
                matches.len()
            )
            .into());
        }
        let original = reference.read(matches[0])?;
        let original_hash = hash(&original);
        if original_hash != file["sha256"].as_str().unwrap() {
            return Err(format!("source SHA-256 differs from original package: {id:08X}").into());
        }
        file["originalResourceSha256"] = json!(original_hash);
        file["originalTgi"] = json!(format!("{}", matches[0].id));
    }
    let mut strict_failures = vec![];
    let mut strict_compilation = vec![];
    for root in &roots {
        let path = PathBuf::from(format!("corpus/{root}.er2"));
        let source = loader(&path)?;
        if let Err(e) = Parser::default().analyze(&path, &source, &loader) {
            strict_failures.push(json!({"root":root,"file":e.site.origin.file,"line":e.site.line,"raw":format!("{:?}",e.cause)}));
        }
        match Parser::default().compile(&path, &source, &loader) {
            Ok(bytes) => {
                strict_compilation.push(json!({"root":root,"success":true,"bytes":bytes.len()}))
            }
            Err(e) => {
                strict_compilation.push(json!({"root":root,"success":false,"raw":format!("{e:?}")}))
            }
        }
    }
    let mut config = Config::default();
    let mut rows = vec![];
    let mut program = Program::default();
    let mut attempts = vec![];
    // Analysis-only symbolic bindings preserve missing names. They are never
    // admitted to compile() or interpreted as invented numeric constants.
    for _ in 0..64 {
        rows.clear();
        let mut compiler = Compiler::default();
        let parser = Parser::new(config.clone());
        let mut failure = None;
        for root in &roots {
            let path = PathBuf::from(format!("corpus/{root}.er2"));
            let source = loader(&path)?;
            let result=parser.parse(&path,&source,&loader,|site:&Site,argv:&[argscript::Argument<'_>]|{
                compiler.observe(site,argv)?;
                rows.push(json!({"file":site.origin.file,"line":site.line,"calls":site.calls,"arguments":argv.iter().map(|a|a.value).collect::<Vec<_>>()}));Ok::<_,argscript::er2::DomainError>(())
            });
            if let Err(error) = result {
                failure = Some(error);
                break;
            }
        }
        match failure {
            None => {
                program = compiler.finish().map_err(|e| format!("{e:?}"))?;
                break;
            }
            Some(e) => {
                match &e.cause {
                    Cause::Variable(v) => match &v.kind {
                        VariableErrorKind::Unknown(name) if !config.globals.contains_key(name) => {
                            attempts.push(json!({"variable":name,"file":e.site.origin.file,"line":e.site.line}));
                            config.globals.insert(name.clone(), format!("${{{name}}}"));
                        }
                        _ => return Err(format!("{e:?}").into()),
                    },
                    _ => return Err(format!("{e:?}").into()),
                }
            }
        }
    }
    if program.rules.is_empty() {
        return Err("analysis failed or exhausted symbolic binding limit".into());
    }
    let mut encoded = vec![];
    let mut rejected = vec![];
    for rule in &program.rules {
        let one = Program {
            rules: vec![rule.clone()],
        };
        match argscript::binary::encode_retail(&one){
            Ok(bytes)=>{
                let readback=package::erz_parse_summary(&bytes)?;
                if !readback.exact||readback.rule_count!=1||readback.rule_samples[0].id!=rule.name.id{return Err("native binary readback mismatch".into());}
                let file=output.join(format!("{:08X}.erz",rule.name.id));std::fs::write(&file,&bytes)?;
                encoded.push(json!({"name":rule.name.name,"id":rule.name.id,"path":file,"sha256":hash(&bytes),"exactReadback":true}));
            },Err(e)=>rejected.push(json!({"name":rule.name.name,"file":e.site.origin.file,"line":e.site.line,"phase":"encoding","reason":e.reason})),
        }
    }
    let full_accepted = strict_compilation
        .iter()
        .all(|result| result["success"] == true);
    let report = json!({"schema":"openscp.argscript.corpus/1","referencePackage":{"path":reference_path.to_string_lossy(),"sha256":reference_hash},"sourceFiles":files,"roots":roots,"strictParsingFailures":strict_failures,"strictCompilation":strict_compilation,"analysisOnlyBindings":attempts,"expandedRows":rows.len(),"rules":program.rules.len(),"unitRules":program.rules.iter().filter(|r|!r.global).count(),"globalRules":program.rules.iter().filter(|r|r.global).count(),"unresolvedVariables":program.unresolved_variables(),"unresolvedRuleReferences":program.unresolved_rules(&Default::default()).len(),"instructions":argscript::er2::instruction_counts(&program),"encodedSubset":encoded,"encodingRejected":rejected,"fullCompilationAccepted":full_accepted,"runtimeVerified":false});
    std::fs::write(
        output.join("rust-corpus.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    std::fs::write(
        output.join("rust-expanded.json"),
        serde_json::to_vec_pretty(&rows)?,
    )?;
    println!(
        "source_files={} rows={} rules={} encoded_subset={} encoding_rejected={} full_compilation={}",
        files.len(),
        rows.len(),
        program.rules.len(),
        encoded.len(),
        rejected.len(),
        full_accepted
    );
    // Full compilation is the requested acceptance gate; partial analysis and
    // encoding are reported, never converted into a successful test exit.
    if full_accepted {
        Ok(())
    } else {
        Err("full real-corpus compilation remains blocked; see rust-corpus.json".into())
    }
}
