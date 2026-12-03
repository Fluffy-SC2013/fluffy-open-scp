//! Native-map capability boundary. Publication declares what compiled bytes
//! require; installation verifies or additively extends a recognized runtime.
use super::*;

pub(super) const EXTENSION: &str = "org.openscp.map-runtime";
pub(super) const VERSION: &str = ">=1.0.0 <2.0.0";

pub(super) fn cities(path: &Path) -> Result<Vec<sc_map::runtime_contract::City>, CommandError> {
    let package = dbpf::Package::open(path).map_err(error)?;
    sc_map::runtime_contract::inspect(&package).map_err(error)
}

pub(super) fn invoke(request: Value, staging: &Path) -> Result<Value, CommandError> { openscp_sdk::distribution::install::map_runtime::invoke(request, staging).map_err(error) }
pub(super) fn prepare(files:&[Value],declared:Option<&Value>,directory:&Path,staging:&Path)->Result<Value,CommandError>{openscp_sdk::distribution::install::map_runtime::prepare(files,declared,directory,staging).map_err(error)}
pub(super) fn apply(plan:&Value,staging:&Path)->Result<Value,CommandError>{openscp_sdk::distribution::install::map_runtime::apply(plan,staging).map_err(error)}
pub(super) fn verify_legacy(artifact:&Path,directory:&Path)->Result<(),CommandError>{openscp_sdk::distribution::install::map_runtime::verify_legacy(artifact,directory).map_err(error)}
