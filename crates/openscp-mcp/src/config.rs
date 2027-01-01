use openscp_sdk::{
    extension_host::{
        BuildBindings, CoastalSources, OfflineInputs, ToolContext, ToolRegistry, sdk_tools_for,
        sdk_tools_with_builds,
    },
    extensions::{ToolEffect, ToolError},
    map::native::Package,
    properties::region_authoring::RegionLocale,
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::Read,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub const USAGE: &str = "\
openscp-mcp [--allow ID@MAJOR ... | --allow-read] [--package PATH]
            [--asset PATH] [--save PATH] [--source-package PATH ...]
            [--scmod PATH] [--hdpack PATH]
            [--revision TOKEN --allow-build ID@MAJOR ...]
            [--map-source-dir DIR [--map-locale-package PATH] [--map-language en-US|zh-CN|zh-TW]]
            [--region-package PATH ...]
            [--allow-write openscp.artifact.write@1 --output NEW_FILE]
            [--locale zh-CN|en-US] [--timeout-ms 1..300000]
Default: no tools granted. --allow-read grants all registered read-only tools.
默认不授权。--allow 可重复指定工具，--allow-read 授权所有已注册的只读工具。
Build grants stage in memory. Writing requires a separate grant and one new host file.
构建只生成内存产物。另存需要单独授权，目标为宿主指定的新文件。
--map-package is an alias for --package. 地图包参数兼容 --map-package。";

fn read_input(path: PathBuf, max: u64) -> Result<Vec<u8>, &'static str> {
    let invalid = "Unreadable or oversized input / 输入无法读取或超限";
    if !path.is_file() {
        return Err(invalid);
    }
    let file = std::fs::File::open(path).map_err(|_| invalid)?;
    if file.metadata().map_err(|_| invalid)?.len() > max {
        return Err(invalid);
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    if bytes.len() as u64 > max {
        return Err(invalid);
    }
    Ok(bytes)
}

fn open_package(path: PathBuf) -> Result<Package, &'static str> {
    let invalid = "Cannot open package / 无法打开资源包";
    if !path.is_file() {
        return Err(invalid);
    }
    Package::open(path).map_err(|_| invalid)
}

const SCOPE: &str = "mcp-stdio";
const INVALID: &str = "Invalid option or value / 参数或参数值无效";
const UNAVAILABLE: &str = "Tool unavailable or grant mismatch / 工具不可用或授权类型不符";

/// Immutable, process-local grants. Never read authority or paths from JSON-RPC.
pub struct Host {
    registry: ToolRegistry,
    grants: BTreeMap<(String, u32), ToolEffect>,
    revision: Option<String>,
    pub locale: String,
    timeout: Duration,
}

impl Host {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Self>, &'static str> {
        let mut grants = BTreeMap::new();
        let mut revision = None;
        let mut output = None;
        let mut map_dir = None;
        let mut regions = Vec::new();
        let mut map_locale = None;
        let mut map_language = None;
        let mut all_read = false;
        let mut inputs = OfflineInputs::default();
        let mut locale = "en-US".to_owned();
        let mut timeout = Duration::from_secs(30);
        while let Some(flag) = args.next() {
            let mut next = || args.next().ok_or(INVALID);
            match flag.to_str() {
                Some("--help" | "-h") => {
                    eprintln!("{USAGE}");
                    return Ok(None);
                }
                Some("--version") => {
                    eprintln!("openscp-mcp {}", env!("CARGO_PKG_VERSION"));
                    return Ok(None);
                }
                Some("--allow-read") => all_read = true,
                Some(grant @ ("--allow" | "--allow-build" | "--allow-write")) => {
                    let effect = match grant {
                        "--allow-build" => ToolEffect::Build,
                        "--allow-write" => ToolEffect::Write,
                        _ => ToolEffect::Read,
                    };
                    let value = next()?;
                    let (id, major) = value
                        .to_str()
                        .and_then(|s| s.rsplit_once('@'))
                        .ok_or(INVALID)?;
                    let key = (id.to_owned(), major.parse::<u32>().map_err(|_| INVALID)?);
                    if grants
                        .insert(key, effect)
                        .is_some_and(|previous| previous != effect)
                    {
                        return Err(INVALID);
                    }
                }
                Some("--revision") if revision.is_none() => {
                    revision = Some(next()?.into_string().map_err(|_| INVALID)?)
                }
                Some("--output") if output.is_none() => output = Some(PathBuf::from(next()?)),
                Some("--map-source-dir") if map_dir.is_none() => {
                    map_dir = Some(PathBuf::from(next()?))
                }
                Some("--region-package") if regions.len() < 32 => {
                    regions.push(open_package(next()?.into())?)
                }
                Some("--map-locale-package") if map_locale.is_none() => {
                    map_locale = Some(PathBuf::from(next()?))
                }
                Some("--map-language") if map_language.is_none() => {
                    map_language = Some(match next()?.to_str() {
                        Some("en-US") => RegionLocale::EnUs,
                        Some("zh-CN") => RegionLocale::ZhCn,
                        Some("zh-TW") => RegionLocale::ZhTw,
                        _ => return Err(INVALID),
                    });
                }
                Some("--locale") => {
                    locale = next()?.into_string().map_err(|_| INVALID)?;
                    if !matches!(locale.as_str(), "en-US" | "zh-CN") {
                        return Err(INVALID);
                    }
                }
                Some("--timeout-ms") => {
                    let ms = next()?
                        .to_str()
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|ms| (1..=300_000).contains(ms))
                        .ok_or(INVALID)?;
                    timeout = Duration::from_millis(ms);
                }
                Some("--map-package" | "--package") if inputs.package.is_none() => {
                    inputs.package = Some(Arc::new(open_package(next()?.into())?));
                }
                Some("--source-package") if inputs.sources.len() < 32 => {
                    inputs.sources.push(open_package(next()?.into())?)
                }
                Some("--asset") if inputs.asset.is_none() => {
                    inputs.asset = Some(read_input(next()?.into(), 32 << 20)?)
                }
                Some("--save") if inputs.save.is_none() => {
                    let bytes = read_input(next()?.into(), 128 << 20)?;
                    inputs.save = Some(
                        openscp_sdk::save::Save::parse_owned(bytes, Default::default())
                            .map_err(|_| "Invalid save / 存档无效")?,
                    );
                }
                Some("--scmod") if inputs.scmod.is_none() => {
                    inputs.scmod = Some(read_input(next()?.into(), 512 << 20)?)
                }
                Some("--hdpack") if inputs.hdpack.is_none() => {
                    inputs.hdpack = Some(read_input(next()?.into(), 512 << 20)?)
                }
                _ => return Err(INVALID),
            }
        }
        let has = |effect| grants.values().any(|e| *e == effect);
        let build = has(ToolEffect::Build);
        let write = has(ToolEffect::Write);
        if (all_read && has(ToolEffect::Read))
            || write != output.is_some()
            || (write && !build)
            || build != revision.is_some()
            || (map_dir.is_some() && !build)
            || (!regions.is_empty() && map_dir.is_none())
            || (map_dir.is_none() && (map_locale.is_some() || map_language.is_some()))
        {
            return Err(INVALID);
        }
        if !inputs.sources.is_empty() && (inputs.package.is_none() || inputs.save.is_none()) {
            return Err(INVALID);
        }
        let registry = if let Some(token) = &revision {
            let mut bindings = BuildBindings::new(token);
            bindings.regions = regions;
            bindings.output = output;
            bindings.diagnostic = Some(|code, detail| eprintln!("openscp-mcp {code} {detail:?}"));
            if let Some(root) = map_dir {
                let language = map_language.unwrap_or(RegionLocale::EnUs);
                let folder = match language {
                    RegionLocale::EnUs => "en-us",
                    RegionLocale::ZhCn => "zh-cn",
                    RegionLocale::ZhTw => "zh-tw",
                };
                let table = map_locale
                    .unwrap_or_else(|| root.join("Locale").join(folder).join("Data.package"));
                bindings.coastal =
                    Some(CoastalSources::open(&root, &table, language).map_err(
                        |_| "Cannot open map sources or locale / 无法打开地图源包或语言包",
                    )?);
            }
            sdk_tools_with_builds(SCOPE, inputs, bindings)
        } else {
            sdk_tools_for(SCOPE, inputs)
        }
        .map_err(|_| UNAVAILABLE)?;
        if all_read {
            for spec in registry
                .inventory()
                .filter(|s| s.effect == ToolEffect::Read)
            {
                if grants
                    .insert((spec.id.clone(), spec.major), ToolEffect::Read)
                    .is_some()
                {
                    return Err(UNAVAILABLE);
                }
            }
        }
        let host = Host {
            registry,
            grants,
            revision,
            locale,
            timeout,
        };
        host.context().map_err(|_| UNAVAILABLE)?;
        Ok(Some(host))
    }

    /// Each request gets its own deadline and cancellation token.
    pub fn context(&self) -> Result<ToolContext<'_>, ToolError> {
        let mut ctx = self.registry.context(
            SCOPE,
            self.revision.as_deref(),
            Instant::now() + self.timeout,
        );
        for ((id, major), effect) in &self.grants {
            ctx.grant(id, *major, *effect)?;
        }
        Ok(ctx)
    }
}
