#[cfg(not(feature = "skyline-vulkan"))]
fn main() {}

#[cfg(feature = "skyline-vulkan")]
fn main() {
    compile("city_resolve", include_str!("src/city_resolve.wgsl"));
    #[cfg(feature = "skyline-hdr10")]
    compile("city_hdr10", include_str!("src/city_hdr10.wgsl"));
}

#[cfg(feature = "skyline-vulkan")]
fn compile(name: &str, src: &str) {
    use naga::{back::spv, front::wgsl, valid::*};
    println!("cargo:rerun-if-changed=src/{name}.wgsl");
    let shader = wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
    let info = Validator::new(
        ValidationFlags::all(),
        Capabilities::IMMEDIATES | Capabilities::SHADER_FLOAT16_IN_FLOAT32,
    )
    .validate(&shader)
    .unwrap_or_else(|e| panic!("{name} validation: {e:?}"));
    let options = spv::Options {
        lang_version: (1, 3),
        ..Default::default()
    };
    let words = spv::write_vec(&shader, &info, &options, None).expect("city resolve SPIR-V");
    let bytes: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join(format!("{name}.spv")), bytes).unwrap();
}
