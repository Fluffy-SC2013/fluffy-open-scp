#[cfg(not(feature = "skyline-vulkan"))]
fn main() {}

#[cfg(feature = "skyline-vulkan")]
fn main() {
    use naga::{back::spv, front::wgsl, valid::*};
    println!("cargo:rerun-if-changed=src/city_resolve.wgsl");
    let src = include_str!("src/city_resolve.wgsl");
    let shader = wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
    let info = Validator::new(ValidationFlags::all(), Capabilities::IMMEDIATES)
        .validate(&shader)
        .expect("city resolve validation");
    let options = spv::Options {
        lang_version: (1, 3),
        ..Default::default()
    };
    let words = spv::write_vec(&shader, &info, &options, None).expect("city resolve SPIR-V");
    let bytes: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("city_resolve.spv"), bytes).unwrap();
}
