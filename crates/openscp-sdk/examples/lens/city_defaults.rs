//! Local EA defaults. Read the stock controller, never layer a second user
//! controller on top of it. Only the three non-camera Skyline resources carry over.
use super::*;

const DISTANCE: u32 = 0x00fc5228;
const FOV: u32 = 0x00fc6857;
const SOURCE: &str = "748925309bcdfaeecc8f61632c2e6dc37438ec6e12c1b42f988eff82815cce29";
const STREET: ResourceId = ResourceId {
    type_id: 0x2f4e681b,
    group: 0,
    instance: 0x7946bd31,
};
const LEVELS: usize = 26;
const RANGE: [f32; 2] = [30., 3200.];
// SimCity-dev-ida.c:963068–963099, 260924. Each frame closes rate * dt
// of the remaining distance/angle. Limit a 30 Hz step to a quarter.
const RATE: f32 = 30. * 0.25;

fn samples(f: &PropertyFile, hash: u32) -> Result<Vec<f32>> {
    f.get(hash)
        .and_then(|p| p.array())
        .ok_or("missing camera curve")?
        .iter()
        .map(|v| match v {
            Value::Float(x) if x.is_finite() => Ok(*x),
            _ => Err("invalid curve sample".into()),
        })
        .collect()
}

// UpdateZoomLevel (959642–959660) uses i / count, not i / (count - 1).
// The projected half-height of the plane through the aim point is
// distance * tan(vertical_fov / 2). Equal ratios avoid a stalled or
// reversed zoom step as the camera narrows its field of view.
fn half_height(fov: &[f32], i: usize) -> f64 {
    let p = i as f64 * (fov.len() - 1) as f64 / LEVELS as f64;
    let k = p.floor() as usize;
    let angle = fov[k] as f64 + p.fract() * (fov[k + 1] as f64 - fov[k] as f64);
    (angle.to_radians() * 0.5).tan()
}

fn distances(fov: &[f32]) -> Result<Vec<f32>> {
    ensure(
        fov.len() == LEVELS && fov.iter().all(|x| *x > 0. && *x < 180.),
        "unexpected vertical FOV",
    )?;
    let start = RANGE[0] as f64 * half_height(fov, 0);
    let ratio = RANGE[1] as f64 * half_height(fov, LEVELS - 1) / start;
    let mut curve: Vec<f32> = (0..LEVELS)
        .map(|i| {
            let t = i as f64 / (LEVELS - 1) as f64;
            (start * ratio.powf(t) / half_height(fov, i)) as f32
        })
        .collect();
    curve[0] = RANGE[0];
    curve[LEVELS - 1] = RANGE[1];
    ensure(
        curve.windows(2).all(|p| p[1] > p[0] && p[1] / p[0] < 1.25),
        "unsafe camera step",
    )?;
    Ok(curve)
}

fn set(f: &mut PropertyFile, hash: u32, kind: Kind) -> Result<()> {
    let item = f
        .values
        .iter_mut()
        .find(|p| p.hash == hash)
        .ok_or("missing motion property")?;
    item.kind = kind;
    Ok(())
}

fn controller(mut f: PropertyFile, old: &PropertyFile) -> Result<OverlayEntry> {
    let before = samples(old, DISTANCE)?;
    ensure(
        before.len() == LEVELS && before[0] == RANGE[0] && before[LEVELS - 1] == RANGE[1],
        "camera endpoints changed",
    )?;
    let fov = samples(&f, FOV)?;
    let curve = distances(&fov)?;
    set(
        &mut f,
        DISTANCE,
        Kind::Array(curve.into_iter().map(Value::Float).collect()),
    )?;
    for h in [0x00fc71fc, 0x00fc7205] {
        let pitch = samples(old, h)?;
        ensure(
            pitch.len() == 1 && (0.0..90.0).contains(&pitch[0]),
            "unexpected pitch",
        )?;
        set(&mut f, h, Kind::Array(vec![Value::Float(pitch[0])]))?;
    }
    // The SDK lens owns the blur. Do not restore the game's automatic
    // terrain-focus algorithm or the old mod's focus tables.
    ensure(
        matches!(f.get(MODE).and_then(|p| p.scalar()), Some(Value::Int32(1))),
        "unexpected camera mode",
    )?;
    set(&mut f, MODE, Kind::Scalar(Value::Int32(0)))?;
    // ConfigUpdated (964352–964371, 730791–730798, 733697–733704):
    // drag and glide both override the base heading and pitch rates.
    for h in [0x00f75fa6, 0x0d6756d3, 0x0d6756d4] {
        ensure(number(&f, h)? == 12., "unexpected interpolation rate")?;
        set(&mut f, h, Kind::Scalar(Value::Float(RATE)))?;
    }
    // Glide mouse rotation (733298–733312) also writes the current angle
    // directly. Reduce the angular step without changing heading presets.
    for (h, expected) in [(0x08e452f1, 0.05), (0x08e452f2, 0.035)] {
        ensure(
            number(&f, h)? == expected,
            "unexpected rotation sensitivity",
        )?;
        set(&mut f, h, Kind::Scalar(Value::Float(expected * 0.75)))?;
    }
    encoded(prop(CAMERA, MAIN), f)
}

pub(super) fn export(previous: &Path, data: &Path, out: &Path) -> Result<()> {
    ensure(
        fs::metadata(previous)?.len() == 8391366,
        "unexpected Skyline package",
    )?;
    let bytes = fs::read(previous)?;
    ensure(
        Sha256Digest::of(&bytes).as_str() == SOURCE,
        "expected verified Skyline 0.1.4",
    )?;
    let old = MemoryPackage::parse(&bytes)?;
    let get = |id| -> Result<_> {
        Ok(old.read(old.entry(id).ok_or("missing Skyline resource")?, 16 << 20)?)
    };
    let app = Package::open(data.join("SimCity_App.package"))?;
    let main = prop(CAMERA, MAIN);
    let alt = prop(CAMERA, ALT);
    let light = prop(LIGHT, CLOCK);
    ensure(
        old.entries().len() == 5 && key(&parse(&get(light)?)?, CUBE)? == STREET.instance,
        "unexpected reflection profile",
    )?;
    ensure(
        key(&read(&app, alt)?, PARENT)? == MAIN,
        "alternate controller must inherit the main one",
    )?;
    let entries = [
        controller(read(&app, main)?, &parse(&get(main)?)?)?,
        OverlayEntry::new(light, get(light)?),
        OverlayEntry::new(
            prop(0x40470103, 0x046170a6),
            get(prop(0x40470103, 0x046170a6))?,
        ),
        OverlayEntry::new(STREET, get(STREET)?),
    ];
    let bytes = write_uncompressed_overlay(&entries)?;
    let built = MemoryPackage::parse(&bytes)?;
    ensure(
        built.entries().len() == 4 && built.entry(alt).is_none(),
        "unexpected override",
    )?;
    for e in entries {
        ensure(
            built.read(built.entry(e.id).ok_or("missing output")?, 16 << 20)? == e.data,
            "default readback mismatch",
        )?;
    }
    fs::create_dir_all(out)?;
    let path = out.join(Sha256Digest::of(&bytes).package_name());
    let mut file = File::create_new(&path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    ensure(fs::read(&path)? == bytes, "default write failed")?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_steps_and_endpoints() {
        let fov: Vec<_> = (0..LEVELS).map(|i| 35. - 15. * i as f32 / 25.).collect();
        let z = distances(&fov).unwrap();
        assert_eq!([z[0], z[LEVELS - 1]], RANGE);
        let h: Vec<_> = z
            .iter()
            .enumerate()
            .map(|(i, d)| *d as f64 * half_height(&fov, i))
            .collect();
        for p in h.windows(3) {
            assert!(p[1] > p[0] && (p[1] / p[0] - p[2] / p[1]).abs() < 1e-6);
        }
        assert!(distances(&[0.; LEVELS]).is_err());
        assert!(distances(&fov[..25]).is_err());
    }
    #[test]
    fn motion_at_15_30_60_hz() {
        for fps in [15., 30., 60.] {
            let step = RATE / fps;
            assert!(step <= 0.5 && step < 12. / fps);
            assert!((1. - step).powi((fps * 0.4) as i32) < 0.05);
        }
    }
}
