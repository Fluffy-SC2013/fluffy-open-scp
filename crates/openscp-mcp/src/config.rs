use openscp_sdk::{
    extension_host::{ToolContext, ToolRegistry, register_region_reader, sdk_tools},
    extensions::{ToolEffect, ToolError},
    map::native::Package,
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub const USAGE: &str = "\
openscp-mcp [--allow ID@MAJOR ... | --allow-read] [--map-package PATH]
            [--locale zh-CN|en-US] [--timeout-ms 1..300000]
Default: no tools granted. --allow-read grants all registered read-only tools.
默认不授权。--allow 可重复指定工具，--allow-read 授权所有已注册的只读工具。
--map-package binds one local map package. 仅绑定一个本地地图包。";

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
        let mut package = None;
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
                Some("--map-package") if package.is_none() => {
                    package = Some(PathBuf::from(next()?))
                }
                _ => return Err(INVALID),
            }
        }
        if all_read && !grants.is_empty() {
            return Err(INVALID);
        }
        let mut registry = sdk_tools().map_err(|_| UNAVAILABLE)?;
        if let Some(path) = package {
            let invalid_map = "Cannot open map package / 无法打开地图包";
            if !path.is_file() {
                return Err(invalid_map);
            }
            let package = Arc::new(Package::open(path).map_err(|_| invalid_map)?);
            register_region_reader(&mut registry, move |scope, _| {
                (scope == SCOPE).then(|| Arc::clone(&package))
            })
            .map_err(|_| UNAVAILABLE)?;
        }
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
