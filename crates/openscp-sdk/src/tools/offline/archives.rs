use super::*;
use crate::{distribution as dist, hdpack};
use std::io::Cursor;

fn manifest_schema() -> ToolSchema {
    object([
        ("id", string(128)),
        ("version", string(256)),
        ("fileCount", size()),
        ("formatVersion", word()),
        ("required", list(string(256), 256)),
        ("optional", list(string(256), 256)),
        ("conflicts", list(string(256), 256)),
    ])
}
fn summarize(m: &dist::Manifest) -> Value {
    json!({"id":m.id,"version":m.version,"fileCount":m.files.len(),"formatVersion":m.format_version,
      "required":m.runtime.requires.iter().map(|e|&e.id).collect::<Vec<_>>(),
      "optional":m.runtime.optional.iter().map(|e|&e.id).collect::<Vec<_>>(),
      "conflicts":m.runtime.conflicts.iter().map(|e|&e.id).collect::<Vec<_>>()})
}
pub(super) fn register(t: &mut ToolRegistry) -> Registry {
    add(
        t,
        "distribution.validate-manifest",
        "校验 SCMOD 清单及依赖声明，不安装。",
        "Validate a SCMOD manifest and summarize dependency declarations without installing it.",
        object([("manifest", string(65536))]),
        manifest_schema(),
        |_, a| {
            let manifest =
                dist::Manifest::from_slice(str_at(a, "manifest").as_bytes(), &Default::default())
                    .map_err(|e| fail(e.code))?;
            Ok(summarize(&manifest))
        },
    )?;
    add(
        t,
        "distribution.check-fields",
        "检查模组 ID、相对路径和版本范围语法，不访问文件。",
        "Check a mod ID, archive-relative path and version range syntax without filesystem access.",
        object([
            ("id", string(256)),
            ("relative", string(512)),
            ("versionRange", string(256)),
        ]),
        object([
            ("validId", boolean()),
            ("validPath", boolean()),
            ("validRange", boolean()),
        ]),
        |_, a| {
            Ok(
                json!({"validId":dist::manifest::validate_id(str_at(a,"id")),"validPath":dist::validate_path(str_at(a,"relative")).is_ok(),
              "validRange":dist::VersionRange::parse(str_at(a,"versionRange")).is_ok()}),
            )
        },
    )?;
    add(
        t,
        "launch.check-traces",
        "检查离线加载记录能否组成同一预读计划，不执行预读和启动。",
        "Validate prior load traces for one read-ahead plan without reading files or launching anything.",
        object([
            ("traces", array(string(16384), 1, 16)),
            ("minimumLoads", int(1, 16)),
            ("budgetBytes", word()),
        ]),
        object([("compatible", boolean()), ("loads", size())]),
        |_, a| {
            let traces = a["traces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| crate::launch::LoadTrace::decode(s.as_str().unwrap().as_bytes()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| fail("launch.invalid_trace"))?;
            let valid = crate::launch::LoadTrace::plan(
                &traces,
                uint(a, "minimumLoads") as usize,
                uint(a, "budgetBytes").into(),
            )
            .is_ok();
            Ok(json!({"compatible":valid,"loads":traces.len()}))
        },
    )
}

pub(super) fn bind(t: &mut ToolRegistry, b: &Bound) -> Registry {
    if b.inputs.scmod.is_some() {
        b.add(
            t,
            "distribution.inspect",
            "查看已绑定 SCMOD 清单和依赖。未校验全部文件。",
            "Inspect the bound SCMOD manifest and dependencies without verifying payloads.",
            object([]),
            manifest_schema(),
            |_, s, _| {
                let m = dist::read_manifest(
                    Cursor::new(s.scmod.as_deref().unwrap()),
                    &Default::default(),
                )
                .map_err(|e| fail(e.code))?;
                Ok(summarize(&m.manifest))
            },
        )?;
        b.add(
            t,
            "distribution.files",
            "分页列出 SCMOD 声明的文件及摘要，不解包。",
            "Page through declared SCMOD files and digests without extracting them.",
            page([]),
            paged(object([
                ("path", string(240)),
                ("bytes", size()),
                ("sha256", string(64)),
            ])),
            |_, s, a| {
                let m = dist::read_manifest(
                    Cursor::new(s.scmod.as_deref().unwrap()),
                    &Default::default(),
                )
                .map_err(|e| fail(e.code))?;
                let files = m.manifest.files;
                Ok(paginate(
                    a,
                    files.len(),
                    files
                        .iter()
                        .map(|v| json!({"path":v.path,"bytes":v.size,"sha256":v.sha256.as_str()})),
                ))
            },
        )?;
        b.add(
            t,
            "distribution.verify",
            "校验已绑定 SCMOD 的清单、文件及哈希，不安装。",
            "Verify the bound SCMOD and its file digests without installation.",
            object([]),
            object([("archiveSha256", string(64)), ("manifestSha256", string(64)), ("fileCount", size()), ("archiveEntries", size()), ("bytes", size())]),
            |ctx, s, _| {
                let check = || ctx.checkpoint().is_err();
                let limits = dist::Limits {
                    max_total_bytes: 1 << 30,
                    max_file_bytes: 512 << 20,
                    ..Default::default()
                };
                let archive = dist::verify(Cursor::new(s.scmod.as_deref().unwrap()), &limits, &dist::OperationContext { is_cancelled: Some(&check), progress: None }).map_err(|e| fail(e.code))?;
                let r = archive.report();
                Ok(json!({"archiveSha256":r.archive_sha256.as_str(),"manifestSha256":r.manifest_sha256.as_str(),
                    "fileCount":archive.manifest().files.len(),"archiveEntries":r.file_count,"bytes":r.archive_bytes}))
            },
        )?;
    }
    if b.inputs.hdpack.is_some() {
        b.add(
            t,
            "hdpack.inspect",
            "校验已绑定的 OpenSCP 高清纹理档案索引并列出替换槽位。",
            "Check the bound OpenSCP HD archive index and list texture bindings.",
            page([]),
            object([
                ("model", string(26)),
                (
                    "bindings",
                    paged(object([
                        ("mesh", word()),
                        ("material", word()),
                        ("slot", word()),
                        ("role", string(32)),
                        ("original", string(26)),
                        ("candidate", string(26)),
                        ("bytes", size()),
                    ])),
                ),
            ]),
            |_, s, a| {
                let file = hdpack::Archive::open(
                    Cursor::new(s.hdpack.as_deref().unwrap()),
                    hdpack::Limits {
                        entries: 65536,
                        texture_bytes: 128 << 20,
                        archive_bytes: 512 << 20,
                    },
                )
                .map_err(|e| fail(e.code()))?;
                let rows = file.entries();
                Ok(json!({"model":hex(file.model().0),"bindings":paginate(a,rows.len(),rows.iter().map(|v|json!({
                    "mesh":v.mesh,"material":v.material,"slot":v.slot,"role":format!("{:?}",v.role),
                    "original":hex(v.original),"candidate":hex(v.candidate),"bytes":v.length}))) }))
            },
        )?;
    }
    Ok(())
}
