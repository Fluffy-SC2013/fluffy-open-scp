//! Build a reversible SCMOD update or export the shared EA city view defaults.
//! Reads installed data only. The host owns installation and rollback.
use openscp_sdk::{
    ResourceId,
    distribution::{self as dist, Limits, OperationContext, Sha256Digest},
    package::{MemoryPackage, OverlayEntry, Package, write_uncompressed_overlay},
    properties::{Kind, PropertyFile, Value},
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "lens/city_defaults.rs"]
mod city_defaults;
#[cfg(feature = "rw4")]
#[path = "lens/skyline.rs"]
mod skyline;

const CAMERA: u32 = 0x40410100;
const LIGHT: u32 = 0x40200100;
const MAIN: u32 = 0x9e5a6813;
const ALT: u32 = 0xd9fea4b9;
const PARENT: u32 = 0x00b2cccb;
const CUBE: u32 = 0x0fbdc914;
const EXPOSURE: u32 = 0x0d673b20;
const TURBIDITY: u32 = 0x0c0f4a6d;
const MODE: u32 = 0x0d2d0452;
const CLOCK: u32 = 0xfc1fb65e;
const MENU: u32 = 0x54d5b0fb;

fn prop(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: 0x00b1b104,
        group,
        instance,
    }
}
fn ensure(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(reason.to_owned().into());
    }
    Ok(())
}
fn parse(data: &[u8]) -> Result<PropertyFile> {
    let f = PropertyFile::parse(data)?;
    ensure(
        f.values.len() == f.claimed_count as usize
            && f.values.windows(2).all(|w| w[0].hash < w[1].hash),
        "noncanonical property table",
    )?;
    Ok(f)
}
fn read(p: &Package, id: ResourceId) -> Result<PropertyFile> {
    let mut entries = p.entries().iter().filter(|e| e.id == id);
    let e = entries.next().ok_or_else(|| format!("missing {id}"))?;
    ensure(
        entries.next().is_none() && e.decompressed_size <= 65536,
        "ambiguous or oversized profile",
    )?;
    parse(&p.read(e)?)
}
fn key(f: &PropertyFile, h: u32) -> Result<u32> {
    match f.get(h).and_then(|v| v.scalar()) {
        Some(Value::Key(k)) if k.group == 0 => Ok(k.instance),
        _ => Err(format!("invalid key {h:08X}").into()),
    }
}
fn number(f: &PropertyFile, h: u32) -> Result<f32> {
    match f.get(h).and_then(|v| v.scalar()) {
        Some(Value::Float(v)) if v.is_finite() => Ok(*v),
        _ => Err(format!("invalid float {h:08X}").into()),
    }
}
// SC::cTiltShiftInfo::Update, SimCity-dev-ida.c 967762–967918.
// A positive near ratio keeps focus at the sampled ground distance. The
// negative stock ratio instead pins the near in-focus limit in world units.
const RADIUS: [f32; 3] = [0.075, 0.055, 0.040];
// The window lens adds a second blur. Widen the world-space band by
// one fifth without moving the focus point or changing the lighting.
const SOFT_RADIUS: [f32; 3] = [0.090, 0.066, 0.048];
const NEAR: [f32; 3] = [3., 3., 3.];
const FAR: [f32; 3] = [5., 5., 5.];
fn focus(mut f: PropertyFile) -> Result<PropertyFile> {
    let mode = f
        .values
        .iter_mut()
        .find(|p| p.hash == MODE)
        .ok_or("missing focus mode")?;
    ensure(
        matches!(mode.scalar(), Some(Value::Int32(0..=2))),
        "invalid mode",
    )?;
    mode.kind = Kind::Scalar(Value::Int32(1));
    for (h, values) in [
        (0x0c0063e9, Some([0.; 3])),
        (0x0c0063ea, Some([6., 4., 3.])),
        (0x0c0063eb, None),
        (0x0c0063ec, Some(RADIUS)),
        (0x0d508f2d, None),
        (0x0c11c5e5, None),
        (0x0c11c5e6, None),
        (0x0c11c5e4, Some(NEAR)),
        (0x0c0063ed, Some(FAR)),
        (0x0e3aff71, None),
        (0x0e3aff70, None),
    ] {
        let p = f
            .values
            .iter_mut()
            .find(|p| p.hash == h)
            .ok_or_else(|| format!("missing focus column {h:08X}"))?;
        let a = p.array().ok_or("not a focus table")?;
        ensure(
            a.len() == 3
                && a.iter()
                    .all(|x| matches!(x,Value::Float(n) if n.is_finite())),
            "invalid focus column",
        )?;
        if let Some(v) = values {
            p.kind = Kind::Array(v.into_iter().map(Value::Float).collect());
        }
    }
    Ok(f)
}
// ShowLaunchUI selects 54D5B0FB. Never copy its fixed sun direction or
// camera into the time-driven world. Preserve the clock, weather and lights.
fn lighting(game: &Package, app: &Package) -> Result<PropertyFile> {
    let menu = read(game, prop(LIGHT, MENU))?;
    let menu_base = read(game, prop(LIGHT, key(&menu, PARENT)?))?;
    let mut city = read(game, prop(LIGHT, CLOCK))?;
    let base = read(game, prop(LIGHT, key(&city, PARENT)?))?;
    ensure(
        key(&menu, PARENT)? == 0xac6f305b
            && key(&city, PARENT)? == 0x2c09938c
            && matches!(
                city.get(0x0d0592b3).and_then(|p| p.scalar()),
                Some(Value::Vector2(_))
            )
            && city.get(0x0d0592b4).is_some(),
        "unknown time-of-day profile",
    )?;
    let reflection = key(&menu_base, CUBE)?;
    ensure(
        reflection == 0x096858e3
            && key(&base, CUBE)? == 0xdca30895
            && number(&menu_base, EXPOSURE)? == 3.
            && number(&base, EXPOSURE)? == 2.5
            && number(&menu_base, TURBIDITY)? == 2.
            && number(&city, TURBIDITY)? == 2.5,
        "unexpected light profile",
    )?;
    let tex = ResourceId {
        type_id: 0x2f4e681b,
        group: 0,
        instance: reflection,
    };
    ensure(
        app.entry(tex)
            .is_some_and(|e| e.decompressed_size == 524652),
        "missing reflection texture",
    )?;
    for h in [CUBE, EXPOSURE, TURBIDITY] {
        ensure(menu.get(h).is_none(), "unexpected menu override")?;
        let source = menu_base.get(h).ok_or("missing field")?.clone();
        if let Some(p) = city.values.iter_mut().find(|p| p.hash == h) {
            ensure(h == TURBIDITY, "unexpected clock override")?;
            *p = source;
        } else {
            city.values.push(source);
        }
    }
    city.values.sort_by_key(|p| p.hash);
    city.claimed_count = city.values.len() as u32;
    Ok(city)
}
fn encoded(id: ResourceId, f: PropertyFile) -> Result<OverlayEntry> {
    let bytes = f.encode_canonical()?;
    ensure(parse(&bytes)? == f, "property roundtrip mismatch")?;
    Ok(OverlayEntry::new(id, bytes))
}
fn build(input: &[u8], data: &Path) -> Result<Vec<u8>> {
    let old = MemoryPackage::parse(input)?;
    let bytes = |id| -> Result<_> {
        Ok(old.read(old.entry(id).ok_or("expected a city camera pair")?, 65536)?)
    };
    ensure(
        old.entries().len() == 2,
        "camera package contains unrelated resources",
    )?;
    let main = focus(parse(&bytes(prop(CAMERA, MAIN))?)?)?;
    let alt = bytes(prop(CAMERA, ALT))?;
    let inherited = parse(&alt)?;
    ensure(
        key(&inherited, PARENT)? == MAIN && inherited.get(MODE).is_none(),
        "unexpected alternate controller",
    )?;
    let game = Package::open(data.join("SimCity_Game.package"))?;
    let app = Package::open(data.join("SimCity_App.package"))?;
    let entries = [
        encoded(prop(LIGHT, CLOCK), lighting(&game, &app)?)?,
        encoded(prop(CAMERA, MAIN), main)?,
        OverlayEntry::new(prop(CAMERA, ALT), alt),
    ];
    let output = write_uncompressed_overlay(&entries)?;
    let pkg = MemoryPackage::parse(&output)?;
    ensure(pkg.entries().len() == entries.len(), "unexpected resources")?;
    for e in entries {
        let item = pkg.entry(e.id).ok_or("missing written resource")?;
        ensure(pkg.read(item, 65536)? == e.data, "resource mismatch")?;
    }
    Ok(output)
}

fn soften(input: &[u8]) -> Result<Vec<u8>> {
    update_focus(input, false)
}

fn update_focus(input: &[u8], center: bool) -> Result<Vec<u8>> {
    let old = MemoryPackage::parse(input)?;
    ensure(
        old.entries().len() == 3,
        "expected the photo camera and light",
    )?;
    let id = prop(CAMERA, MAIN);
    let mut entries = Vec::new();
    for key in [prop(LIGHT, CLOCK), id, prop(CAMERA, ALT)] {
        let data = old.read(old.entry(key).ok_or("missing photo resource")?, 65536)?;
        if key == id {
            let mut f = parse(&data)?;
            let mut soft = focus(f.clone())?;
            let radius = soft
                .values
                .iter_mut()
                .find(|p| p.hash == 0x0c0063ec)
                .ok_or("missing focus radius")?;
            radius.kind = Kind::Array(SOFT_RADIUS.into_iter().map(Value::Float).collect());
            if center {
                // cTiltShiftInfo::Update (967751–967762, 967936). Mode 0
                // leaves both ramps disabled. The window lens owns focus.
                ensure(f == soft, "unexpected 0.1.2 focus settings")?;
                f.values
                    .iter_mut()
                    .find(|p| p.hash == MODE)
                    .ok_or("missing mode")?
                    .kind = Kind::Scalar(Value::Int32(0));
                entries.push(encoded(id, f)?);
            } else {
                ensure(focus(f.clone())? == f, "unexpected 0.1.1 focus settings")?;
                entries.push(encoded(id, soft)?);
            }
        } else {
            entries.push(OverlayEntry::new(key, data));
        }
    }
    let output = write_uncompressed_overlay(&entries)?;
    let pkg = MemoryPackage::parse(&output)?;
    ensure(pkg.entries().len() == 3, "unexpected photo resources")?;
    for entry in entries {
        let item = pkg.entry(entry.id).ok_or("missing photo resource")?;
        ensure(
            pkg.read(item, 65536)? == entry.data,
            "photo readback mismatch",
        )?;
    }
    Ok(output)
}

struct Sources(BTreeMap<String, Vec<u8>>);
impl dist::ArtifactSource for Sources {
    fn open(&mut self, path: &str) -> dist::Result<Box<dyn Read + '_>> {
        Ok(Box::new(Cursor::new(self.0.get(path).ok_or_else(
            || std::io::Error::other("missing payload"),
        )?)))
    }
}
fn main() -> Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if let [flag, old, data, out] = args.as_slice()
        && flag == "--defaults"
    {
        return city_defaults::export(Path::new(old), Path::new(data), Path::new(out));
    }
    let (archive,camera,data,out,from,to)=match args.as_slice(){
        #[cfg(feature="rw4")]
        [flag,archive,camera,data,out] if flag=="--skyline" => (archive,camera,Some(Path::new(data)),out,"0.1.3","0.1.4"),
        [flag,archive,camera,out] if flag=="--center" => (archive,camera,None,out,"0.1.2","0.1.3"),
        [flag,archive,camera,out] if flag=="--soften" => (archive,camera,None,out,"0.1.1","0.1.2"),
        [archive,camera,data,out] => (archive,camera,Some(Path::new(data)),out,"0.1.0","0.1.1"),
        _=>return Err("city_photo --defaults SKYLINE.package SimCityData OUTPUT_DIR | [--skyline] CAMERA.scmod INSTALLED.package SimCityData OUTPUT_DIR | --soften/--center PHOTO.scmod INSTALLED.package OUTPUT_DIR".into()),
    };
    let (limits, ctx) = (Limits::default(), OperationContext::default());
    ensure(
        fs::metadata(archive)?.len() < 32 << 20 && fs::metadata(camera)?.len() < 1 << 20,
        "input size",
    )?;
    let mut original = dist::verify(File::open(archive)?, &limits, &ctx)?;
    let mut manifest = original.manifest().clone();
    ensure(
        manifest.version == from
            && manifest
                .files
                .iter()
                .filter(|f| f.role == "camera-main")
                .count()
                == 1
            && manifest.files.iter().all(|f| {
                f.size < 32 << 20 && (f.role == "camera-main" || f.path.starts_with("assets/mod/"))
            }),
        "expected a matching camera-only release",
    )?;
    let mut sources = Sources(BTreeMap::new());
    for f in &mut manifest.files {
        let mut payload = Vec::new();
        original.copy_file(&f.path, &mut payload, &ctx)?;
        if f.role == "camera-main" {
            ensure(
                payload == fs::read(camera)?,
                "installed camera differs from release",
            )?;
            payload = match data {
                #[cfg(feature = "rw4")]
                Some(dir) if to == "0.1.4" => skyline::build(&payload, dir)?,
                Some(dir) => build(&payload, dir)?,
                None if to == "0.1.3" => update_focus(&payload, true)?,
                None => soften(&payload)?,
            };
            f.sha256 = Sha256Digest::of(&payload);
            f.size = payload.len() as u64;
            f.path = format!("payload/packages/{}", f.sha256.package_name());
            println!("DBPF {} bytes={}", f.sha256.as_str(), f.size);
        }
        sources.0.insert(f.path.clone(), payload);
    }
    manifest.version = to.into();
    manifest
        .name
        .insert("zh-CN".into(), "城市摄影 · 移轴与玻璃反射".into());
    manifest.name.insert(
        "en-US".into(),
        "City Photography · Tilt Shift and Glass Reflections".into(),
    );
    let (result, report) = dist::write(
        Cursor::new(Vec::new()),
        &manifest,
        &mut sources,
        &limits,
        &ctx,
    )?;
    let mut check = dist::verify(Cursor::new(result.get_ref()), &limits, &ctx)?;
    ensure(
        check.report().archive_sha256 == report.archive_sha256,
        "archive mismatch",
    )?;
    for (path, bytes) in sources.0 {
        let mut got = Vec::new();
        check.copy_file(&path, &mut got, &ctx)?;
        ensure(got == bytes, "SCMOD payload mismatch")?;
    }
    fs::create_dir_all(out)?;
    let file = Path::new(out).join(report.archive_sha256.archive_name());
    let mut dst = File::create_new(&file)?;
    dst.write_all(result.get_ref())?;
    dst.sync_all()?;
    println!("SCMOD {}", file.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_missing_table() {
        assert!(focus(PropertyFile::default()).is_err());
    }
    #[test]
    fn softened_band_preserves_positive_near_focus() {
        for i in 0..3 {
            assert!((SOFT_RADIUS[i] / RADIUS[i] - 1.2).abs() < 1e-6);
            assert!(SOFT_RADIUS[i] * (1. + NEAR[i]) < 1.);
        }
    }
    #[test]
    fn focus_band_scales_with_zoom() {
        for i in 0..3 {
            for z in [150., 800., 3000.] {
                let r = RADIUS[i] * z;
                assert!(z - r * (1. + NEAR[i]) > 0.);
                assert!(r < z * 0.1 && r * (1. + FAR[i]) < z * 0.5);
            }
        }
    }
}
