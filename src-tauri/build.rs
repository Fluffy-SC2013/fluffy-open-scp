fn main() {
    println!("cargo:rustc-check-cfg=cfg(tauri_host)");
    println!("cargo:rustc-cfg=tauri_host");
    tauri_build::build()
}
