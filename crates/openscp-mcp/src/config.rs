use openscp_sdk::{
    extension_host::{OfflineInputs, ToolContext, ToolRegistry, sdk_tools_for},
    extensions::{ToolEffect, ToolError},
    map::native::Package,
};
use std::{
    collections::BTreeSet,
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
            [--locale zh-CN|en-US] [--timeout-ms 1..300000]
Default: no tools granted. --allow-read grants all registered read-only tools.
默认不授权。--allow 可重复指定工具，--allow-read 授权所有已注册的只读工具。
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
const UNAVAILABLE: &str = "Unknown or unavailable read tool / 只读工具未知或不可用";

/// Immutable, process-local grants. Never read authority or paths from JSON-RPC.
pub struct Host {
    registry: ToolRegistry,
    grants: BTreeSet<(String, u32)>,
    pub locale: String,
    timeout: Duration,
}

impl Host {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Self>, &'static str> {
        let mut grants = BTreeSet::new();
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
                Some("--allow") => {
                    let value = next()?;
                    let (id, major) = value
                        .to_str()
                        .and_then(|s| s.rsplit_once('@'))
                        .ok_or(INVALID)?;
                    grants.insert((id.into(), major.parse().map_err(|_| INVALID)?));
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
        if all_read && !grants.is_empty() {
            return Err(INVALID);
        }
        if !inputs.sources.is_empty() && (inputs.package.is_none() || inputs.save.is_none()) {
            return Err(INVALID);
        }
        let registry = sdk_tools_for(SCOPE, inputs).map_err(|_| UNAVAILABLE)?;
        if all_read {
            grants.extend(
                registry
                    .inventory()
                    .filter(|s| s.effect == ToolEffect::Read)
                    .map(|s| (s.id.clone(), s.major)),
            );
        }
        let host = Host {
            registry,
            grants,
            locale,
            timeout,
        };
        host.context().map_err(|_| UNAVAILABLE)?;
        Ok(Some(host))
    }

    /// Each request gets its own deadline and cancellation token.
    pub fn context(&self) -> Result<ToolContext<'_>, ToolError> {
        let mut ctx = self
            .registry
            .context(SCOPE, None, Instant::now() + self.timeout);
        for (id, major) in &self.grants {
            ctx.grant(id, *major, ToolEffect::Read)?;
        }
        Ok(ctx)
    }
}
