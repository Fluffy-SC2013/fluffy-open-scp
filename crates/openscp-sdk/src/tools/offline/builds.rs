//! Offline builds produce one bounded in-memory artifact. Only the independently
//! authorized writer can publish it, to an exact host-owned, create-only target.
use super::super::{ToolEffect, ToolSpec, route_bytes, route_input, tool_spec};
use super::*;
mod regions;
use crate::{
    package::{memory::MemoryPackage, write_uncompressed_overlay},
    properties::region_authoring::{self, CoastalRegionSpec, RegionLocale, RetailSources},
    save,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Mutex, RwLock, RwLockReadGuard},
};

/// Host-owned retail inputs for coastal, custom region and registry builds.
/// Keep the mapped files unchanged for the lifetime of this registration.
pub struct CoastalSources {
    pub terrain: Package,
    pub ep1: Package,
    pub app: Package,
    pub game: Package,
    pub locale: Package,
    pub language: RegionLocale,
}

impl CoastalSources {
    /// Open only the four named retail packages and the specified locale table.
    pub fn open(
        root: &Path,
        locale: &Path,
        language: RegionLocale,
    ) -> crate::package::Result<Self> {
        Ok(Self {
            terrain: Package::open(root.join("SimCity_RegionTerrain0.package"))?,
            ep1: Package::open(root.join("SimCityDataEP1.package"))?,
            app: Package::open(root.join("SimCity_App.package"))?,
            game: Package::open(root.join("SimCity_Game.package"))?,
            locale: Package::open(locale)?,
            language,
        })
    }

    fn sources(&self) -> RetailSources<'_> {
        RetailSources {
            terrain: &self.terrain,
            ep1: &self.ep1,
            app: &self.app,
            game: &self.game,
            locale: &self.locale,
            language: self.language,
        }
    }
}

/// One immutable input snapshot, optionally with a single export destination.
/// The host changes the shared revision under its write lock to invalidate a
/// registration. Use a fresh revision for each snapshot, never recycle a token.
pub struct BuildBindings {
    pub revision: Arc<RwLock<String>>,
    pub coastal: Option<CoastalSources>,
    /// Complete set of independent region packages for a shared UI build.
    pub regions: Vec<Package>,
    pub output: Option<PathBuf>,
    /// Local diagnostic sink for native errors. Never forwarded to a provider.
    pub diagnostic: Option<fn(&str, &str)>,
}
impl BuildBindings {
    pub fn new(revision: impl Into<String>) -> Self {
        Self {
            revision: Arc::new(RwLock::new(revision.into())),
            coastal: None,
            regions: Vec::new(),
            output: None,
            diagnostic: None,
        }
    }
}

struct Session {
    bound: Bound,
    pinned: String,
    config: BuildBindings,
    pending: Mutex<Option<Artifact>>,
}
struct Artifact {
    id: String,
    digest: String,
    kind: Kind,
    bytes: Vec<u8>,
}
#[derive(Clone, Copy)]
enum Kind {
    Map(CoastalRegionSpec),
    Region(regions::Check),
    Registry,
    Routes,
    Property,
    Cells,
}
impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Map(_) => "coastal-package",
            Self::Region(_) => "region-package",
            Self::Registry => "region-registry",
            Self::Routes => "eco-path-set",
            Self::Property => "property-overlay",
            Self::Cells => "city-save",
        }
    }
}
impl Session {
    fn native_error(&self, code: &str, detail: String) -> ToolError {
        if let Some(sink) = self.config.diagnostic {
            sink(code, &detail);
        }
        fail(code)
    }
    // Hold this guard over the actual commit, not over generation or verification.
    fn guard(&self, ctx: &ToolContext<'_>) -> Result<RwLockReadGuard<'_, String>, ToolError> {
        ctx.checkpoint()?;
        if ctx.scope() != self.bound.owner {
            return Err(ToolError::Unauthorized);
        }
        let live = self
            .config
            .revision
            .try_read()
            .map_err(|_| ToolError::StaleRevision)?;
        if *live != self.pinned || ctx.revision() != Some(self.pinned.as_str()) {
            return Err(ToolError::StaleRevision);
        }
        Ok(live)
    }
}

fn fields(extra: impl IntoIterator<Item = (&'static str, ToolSchema)>) -> ToolSchema {
    let mut schema = object([
        ("artifactId", string(80)),
        ("kind", string(32)),
        ("bytes", size()),
        ("sha256", string(64)),
    ]);
    if let ToolSchema::Object {
        properties,
        required,
        ..
    } = &mut schema
    {
        for (key, value) in extra {
            properties.insert(key.into(), value);
            required.push(key.into());
        }
    }
    schema
}
impl Artifact {
    fn receipt(&self, mut data: Value, spec: &ToolSpec) -> Result<ToolOutput, ToolError> {
        data["artifactId"] = json!(self.id);
        data["sha256"] = json!(self.digest);
        data["bytes"] = json!(self.bytes.len());
        data["kind"] = json!(self.kind.label());
        let mut out = ToolOutput::new(data);
        out.artifacts.push(self.id.clone());
        out.validate(spec)?;
        Ok(out)
    }
}

type Built = Result<(Kind, Vec<u8>, Value), ToolError>;
fn builder(
    t: &mut ToolRegistry,
    session: &Arc<Session>,
    spec: ToolSpec,
    run: impl Fn(&Session, &ToolContext<'_>, &Value) -> Built + Send + Sync + 'static,
) -> Registry {
    let session = session.clone();
    t.register(
        spec.clone(),
        move |ctx: &ToolContext<'_>, call: &ToolCall| {
            drop(session.guard(ctx)?);
            let mut slot = session
                .pending
                .try_lock()
                .map_err(|_| fail("artifact.busy"))?;
            *slot = None;
            let (kind, bytes, summary) = run(&session, ctx, &call.arguments)?;
            ctx.checkpoint()?;
            if bytes.len() > 128 << 20 {
                return Err(ToolError::LimitExceeded);
            }
            let digest = format!("{:x}", Sha256::digest(&bytes));
            let artifact = Artifact {
                id: format!("sha256:{digest}"),
                digest,
                kind,
                bytes,
            };
            let result = artifact.receipt(summary, &spec)?;
            let _revision = session.guard(ctx)?;
            *slot = Some(artifact);
            Ok(result)
        },
    )
}

fn coastal(session: &Session, ctx: &ToolContext<'_>, a: &Value) -> Built {
    let src = session
        .config
        .coastal
        .as_ref()
        .ok_or(ToolError::Unauthorized)?;
    let spec = CoastalRegionSpec {
        seed: uint(a, "seed"),
    };
    let region = region_authoring::generate_coastal_region(spec);
    ctx.checkpoint()?;
    let data = region_authoring::build_region_from(&src.sources(), &region, spec.seed)
        .map_err(|e| session.native_error("map.coastal_build_failed", e))?;
    let count = MemoryPackage::parse(&data)
        .map_err(|_| fail("map.invalid_package"))?
        .entries()
        .len();
    Ok((
        Kind::Map(spec),
        data,
        json!({"seed":spec.seed,"sideMeters":region_authoring::SIDE_METERS,"packageEntries":count}),
    ))
}

fn property(session: &Session, _: &ToolContext<'_>, a: &Value) -> Built {
    let (entry, summary) = resources::compose_property(&session.bound.inputs, a)?;
    let bytes = write_uncompressed_overlay(std::slice::from_ref(&entry))
        .map_err(|_| fail("resource.overlay_build"))?;
    let package = MemoryPackage::parse(&bytes).map_err(|_| fail("resource.overlay_readback"))?;
    if package.entries().len() != 1
        || package
            .entry(entry.id)
            .and_then(|e| package.read_raw(e).ok())
            != Some(entry.data.as_slice())
    {
        return Err(fail("resource.overlay_readback"));
    }
    Ok((Kind::Property, bytes, summary))
}

fn cells(session: &Session, _: &ToolContext<'_>, a: &Value) -> Built {
    let input = session
        .bound
        .inputs
        .save
        .as_ref()
        .ok_or(ToolError::Unauthorized)?;
    let view = input.inspect().map_err(|e| fail(e.code()))?;
    let id = uint(a, "mapId");
    let edits = saves::cell_edits(a)
        .into_iter()
        .map(|e| save::edit::CellEdit {
            x: e.x,
            y: e.y,
            value: e.value,
        })
        .collect();
    let result = input
        .with_map_edits(view.header.environment, &[(id, edits)].into())
        .map_err(|e| fail(e.code()))?;
    let after = result.inspect().map_err(|e| fail(e.code()))?;
    if view.opaque_tail != after.opaque_tail || input.encoding() != result.encoding() {
        return Err(fail("save.invalid_readback"));
    }
    let before = view
        .maps
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| fail("save.missing_map"))?;
    let changed = after
        .maps
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| fail("save.missing_map"))?;
    let count = before
        .values()
        .zip(changed.values())
        .filter(|(x, y)| x != y)
        .count();
    Ok((
        Kind::Cells,
        result.original_bytes().to_vec(),
        json!({"changedCells":count,"tailUnchanged":true}),
    ))
}

fn destination(path: &Path) -> Result<PathBuf, ToolError> {
    let invalid = || fail("artifact.invalid_destination");
    let absolute = std::path::absolute(path).map_err(|_| invalid())?;
    let name = absolute.file_name().ok_or_else(invalid)?;
    if name.to_string_lossy().contains(':') {
        return Err(invalid());
    }
    let parent = absolute
        .parent()
        .ok_or_else(invalid)?
        .canonicalize()
        .map_err(|_| invalid())?;
    if !parent.is_dir()
        || parent.components().any(|part| {
            let s = part.as_os_str().to_string_lossy();
            s.eq_ignore_ascii_case("SimCityData") || s.eq_ignore_ascii_case("SimCityUserData")
        })
    {
        return Err(invalid());
    }
    Ok(parent.join(name))
}

fn publish(
    session: &Session,
    ctx: &ToolContext<'_>,
    id: &str,
    spec: &ToolSpec,
) -> Result<ToolOutput, ToolError> {
    drop(session.guard(ctx)?);
    let target = session
        .config
        .output
        .as_deref()
        .ok_or(ToolError::Unauthorized)?;
    let mut slot = session
        .pending
        .try_lock()
        .map_err(|_| fail("artifact.busy"))?;
    let artifact = slot
        .as_ref()
        .filter(|a| a.id == id)
        .ok_or_else(|| fail("artifact.unknown"))?;
    if destination(target)? != target {
        return Err(ToolError::StaleRevision);
    }
    match fs::symlink_metadata(target) {
        Ok(_) => return Err(fail("artifact.exists")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(fail("artifact.invalid_destination")),
    }
    ctx.checkpoint()?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".openscp-")
        .tempfile_in(target.parent().unwrap())
        .map_err(|_| fail("artifact.stage"))?;
    for chunk in artifact.bytes.chunks(1 << 20) {
        ctx.checkpoint()?;
        tmp.write_all(chunk).map_err(|_| fail("artifact.write"))?;
    }
    tmp.as_file()
        .sync_all()
        .map_err(|_| fail("artifact.sync"))?;
    tmp.rewind().map_err(|_| fail("artifact.readback"))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        ctx.checkpoint()?;
        let n = tmp.read(&mut buf).map_err(|_| fail("artifact.readback"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    if format!("{:x}", hash.finalize()) != artifact.digest {
        return Err(fail("artifact.digest_mismatch"));
    }
    let mut data = json!({"verified":true});
    if let Kind::Map(seed) = artifact.kind {
        let package = Package::open(tmp.path()).map_err(|_| fail("map.package_readback"))?;
        let report = region_authoring::verify_coastal_region(&package, seed)
            .map_err(|e| session.native_error("map.coastal_readback", e))?;
        data["map"] = json!({"template":report.template,"regionGroup":report.region_environment,
            "cityGroup":report.city_environment,"cityUid":report.city_uid,"sideMeters":report.region_side_meters,
            "packageEntries":report.package_entries,"seed":seed.seed});
    }
    if let Kind::Region(expected) = artifact.kind {
        let package = Package::open(tmp.path()).map_err(|_| fail("map.package_readback"))?;
        regions::verify(&package, expected)
            .map_err(|e| session.native_error("map.region_readback", e))?;
    }
    let result = artifact.receipt(data, spec)?;
    let _revision = session.guard(ctx)?;
    tmp.persist_noclobber(target).map_err(|e| {
        if e.error.kind() == io::ErrorKind::AlreadyExists {
            fail("artifact.exists")
        } else {
            fail("artifact.publish")
        }
    })?;
    *slot = None;
    Ok(result)
}

pub(super) fn bind(t: &mut ToolRegistry, bound: Bound, mut config: BuildBindings) -> Registry {
    let pinned = config
        .revision
        .try_read()
        .map_err(|_| ToolError::StaleRevision)?
        .clone();
    if !ToolCall::valid_context(&bound.owner, Some(&pinned)) {
        return Err(ToolError::InvalidMessage);
    }
    config.output = config.output.as_deref().map(destination).transpose()?;
    let session = Arc::new(Session {
        bound,
        pinned,
        config,
        pending: Mutex::new(None),
    });
    let output = session.config.output.as_deref();
    let accepts = |ext: &str| {
        output.is_none_or(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
    };
    if accepts("package") && session.config.coastal.is_some() {
        regions::register(t, &session)?;
        builder(
            t,
            &session,
            tool_spec(
                "openscp.map.build-coastal",
                ToolEffect::Build,
                "在内存生成单城 8192 米半海湾候选包，模板身份固定。返回产物 ID，保存需独立授权。",
                "Build an in-memory 8192 m Half Coast candidate with fixed template identity. Saving requires a separate grant.",
                object([("seed", word())]),
                fields([
                    ("seed", word()),
                    ("sideMeters", word()),
                    ("packageEntries", size()),
                ]),
            ),
            coastal,
        )?;
    }
    if accepts("bin") {
        builder(
            t,
            &session,
            tool_spec(
                "openscp.map.build-routes",
                ToolEffect::Build,
                "编码并回读独立 EcoPathSet 交通路径，生成内存产物。",
                "Build a standalone EcoPathSet in memory and verify the route round trip.",
                route_input(),
                fields([("routeCount", size())]),
            ),
            |_, ctx, a| {
                let (count, bytes) = route_bytes(ctx, a)?;
                Ok((Kind::Routes, bytes, json!({"routeCount":count})))
            },
        )?;
    }
    if accepts("package") && session.bound.inputs.package.is_some() {
        builder(
            t,
            &session,
            tool_spec(
                "openscp.resource.build-property-overlay",
                ToolEffect::Build,
                "在内存构建单个 PROP 数值修改的同 TGI 覆盖包，不安装。",
                "Build an in-memory single-PROP overlay with the original TGI. No installation.",
                resources::property_input(),
                fields([("before", num()), ("after", num())]),
            ),
            property,
        )?;
    }
    if accepts("egb") && session.bound.inputs.save.is_some() {
        builder(
            t,
            &session,
            tool_spec(
                "openscp.save-editor.build-cells",
                ToolEffect::Build,
                "修改副本的指定网格并回读，保留原始 EGB 编码，不覆盖源存档。",
                "Build a separate EGB with edited cells, preserving encoding and verifying readback.",
                saves::cells_input(),
                fields([("changedCells", size()), ("tailUnchanged", boolean())]),
            ),
            cells,
        )?;
    }
    if output.is_some() {
        if !t.inventory().any(|s| s.effect == ToolEffect::Build) {
            return Err(fail("artifact.invalid_destination"));
        }
        let report = object([
            ("template", string(64)),
            ("regionGroup", word()),
            ("cityGroup", word()),
            ("cityUid", word()),
            ("sideMeters", word()),
            ("packageEntries", size()),
            ("seed", word()),
        ]);
        let spec = tool_spec(
            "openscp.artifact.write",
            ToolEffect::Write,
            "将最近一次构建返回的 artifactId 回读校验并另存到宿主指定的新文件。禁止覆盖或部署。",
            "Verify and publish the latest built artifactId to the host's new file. Never overwrite or deploy.",
            object([("artifactId", string(80))]),
            optional(fields([("verified", boolean()), ("map", report)]), &["map"]),
        );
        t.register(
            spec.clone(),
            move |ctx: &ToolContext<'_>, call: &ToolCall| {
                publish(&session, ctx, str_at(&call.arguments, "artifactId"), &spec)
            },
        )?;
    }
    Ok(())
}
