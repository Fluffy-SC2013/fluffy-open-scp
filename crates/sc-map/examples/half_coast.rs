use dbpf::Package;
use sc_properties::region_authoring::{CoastalRegionSpec, RegionLocale, RetailSources};
use std::{io::Write, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [root, locale, language, output] = args.as_slice() else {
        return Err(
            "usage: half_coast <retail-data> <locale.package> <language> <NEW-output.package>"
                .into(),
        );
    };
    let open = |name: &str| Package::open(Path::new(root).join(name));
    let terrain = open("SimCity_RegionTerrain0.package")?;
    let ep1 = open("SimCityDataEP1.package")?;
    let app = open("SimCity_App.package")?;
    let game = open("SimCity_Game.package")?;
    let locale = Package::open(locale)?;
    let language = match language.as_str() {
        "en-US" => RegionLocale::EnUs,
        "zh-CN" => RegionLocale::ZhCn,
        "zh-TW" => RegionLocale::ZhTw,
        _ => return Err("unsupported language".into()),
    };
    let built = sc_map::half_coast::build(
        &RetailSources {
            terrain: &terrain,
            ep1: &ep1,
            app: &app,
            game: &game,
            locale: &locale,
            language,
        },
        CoastalRegionSpec::default(),
    )?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)?;
    file.write_all(&built.map)?;
    file.sync_all()?;
    let rows = dbpf::memory::entries(&std::fs::read(output)?)?;
    assert_eq!(rows.len(), 714);
    use sha2::{Digest, Sha256};
    println!(
        "{} {}",
        rows.len(),
        format_args!("{:x}", Sha256::digest(&built.map))
    );
    for resource in &built.ui {
        println!(
            "shared UI {} {:x}",
            resource.id,
            Sha256::digest(&resource.data)
        );
    }
    Ok(())
}
