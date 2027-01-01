// The desktop source tree owns the pinned 8 km runtime. The offline crate
// ships only Rust code and can still validate a runtime supplied by the host.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(bundled_map_runtime)");
    println!("cargo::rerun-if-changed=src/native_8k");
    if std::path::Path::new("src/native_8k/d3d9.dll").is_file() {
        println!("cargo::rustc-cfg=bundled_map_runtime");
    }
}
