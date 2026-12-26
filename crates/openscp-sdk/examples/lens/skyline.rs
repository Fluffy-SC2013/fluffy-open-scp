//! Camera 0.1.4. Generate an original street environment, and use the
//! game's higher resolution for the shared city impostor target.
use super::*;
use openscp_sdk::rw4::{self, Rw4File, SectionType, writer::TemplatePiece};

const STREET: ResourceId = ResourceId {
    type_id: 0x2f4e681b,
    group: 0,
    instance: 0x7946bd31,
};
const SIZE: usize = 512;
const TARGET: u32 = 0xaba2a8e2;
const LIGHTING: u32 = 0x046170a6;

// D3D face order. Z is up in this game's reflection map.
fn direction(face: usize, u: f32, v: f32) -> [f32; 3] {
    match face {
        0 => [1., -v, -u],
        1 => [-1., -v, u],
        2 => [u, 1., v],
        3 => [u, -1., -v],
        4 => [u, -v, 1.],
        _ => [-u, -v, -1.],
    }
}
fn noise(mut i: u32) -> f32 {
    i = (i ^ (i >> 16)).wrapping_mul(0x7feb352d);
    i = (i ^ (i >> 15)).wrapping_mul(0x846ca68b);
    ((i ^ (i >> 16)) & 65535) as f32 / 65535.
}
fn street([x, y, z]: [f32; 3]) -> [f32; 3] {
    // Two rows of buildings on each side of a square. Evaluate in ray
    // space so cornices, window grids and sky line up across face edges.
    let horizontal = x.hypot(y).max(0.00001);
    let h = z / horizontal;
    let a = y.atan2(x) / std::f32::consts::TAU + 0.5;
    let sky = (h.max(0.) / h.hypot(1.)).sqrt();
    let sun = (((0.8 * x + 0.6 * y + 0.65 * z) / horizontal.hypot(z)) / 1.1927)
        .clamp(0., 1.)
        .powi(80);
    let daylight = [
        92. - 63. * sky + 70. * sun,
        106. - 58. * sky + 62. * sun,
        119. - 42. * sky + 44. * sun,
    ];
    for (n, seed, base) in [(18., 13, -0.24), (34., 97, -0.10)] {
        let k = (a * n).floor();
        let block = (k as u32 % n as u32) + seed;
        let u = (a * n - k - 0.5) * 2.;
        let height = h * (u * std::f32::consts::PI / n).cos();
        let roof = 0.075 + noise(block) * if seed == 13 { 0.42 } else { 0.83 };
        if height < base || height > roof || u.abs() > 0.93 {
            continue;
        }
        let facing = 0.53 + 0.47 * noise(block + 140);
        let tint = if noise(block + 52) > 0.5 {
            [90., 76., 61.]
        } else {
            [61., 73., 83.]
        };
        let row = (height - base) * if seed == 13 { 19. } else { 36. };
        let col = (u + 1.) * (3. + (noise(block + 62) * 4.).floor());
        let pane = 0.2 + noise(block * 491 + row.floor() as u32 * 57 + col.floor() as u32) * 0.8;
        let color = if roof - height < 0.011 || row.fract() < 0.09 {
            [109., 110., 108.]
        } else if col.fract() > 0.21 && row.fract() > 0.28 {
            if pane > 0.95 {
                [110., 84., 49.]
            } else {
                [12. + 14. * pane, 21. + 25. * pane, 27. + 34. * pane]
            }
        } else {
            tint
        };
        return color.map(|c| c * facing * (0.67 + 0.33 * row.min(3.) / 3.));
    }
    if h < -0.24 {
        let stripe = ((-x / z).abs() - 0.54).abs() < 0.018 && (y / z).fract().abs() < 0.57;
        return if stripe {
            [58., 58., 55.]
        } else {
            [15., 18., 21.]
        };
    }
    if h < -0.065 {
        return [24., 32., 25.];
    }
    daylight
}

fn pixels(side: usize) -> Vec<u8> {
    let mut blob = Vec::with_capacity(32 * side * side);
    for face in 0..6 {
        let mut level = Vec::with_capacity(side * side * 4);
        for y in 0..side {
            for x in 0..side {
                let uv = |t: usize| (t as f32 + 0.5) * 2. / side as f32 - 1.;
                let [r, g, b] = street(direction(face, uv(x), uv(y)));
                level.extend([b.round() as u8, g.round() as u8, r.round() as u8, 255]);
            }
        }
        let mut w = side;
        loop {
            blob.extend_from_slice(&level);
            if w == 1 {
                break;
            }
            // Box-filter each face separately, including the terminal 1x1 mip.
            for y in 0..w / 2 {
                for x in 0..w / 2 {
                    for c in 0..4 {
                        let i = (y * w + x) * 8 + c;
                        let sum = [0, 4, w * 4, w * 4 + 4]
                            .map(|j| level[i + j] as u16)
                            .into_iter()
                            .sum::<u16>();
                        level[(y * w / 2 + x) * 4 + c] = ((sum + 2) / 4) as u8;
                    }
                }
            }
            w /= 2;
            level.truncate(w * w * 4);
        }
    }
    blob
}

fn cube(side: usize) -> Result<Vec<u8>> {
    let levels = side.ilog2() + 1;
    let header = [
        rw4::TEXTURE_TYPE_RAW_BGRA,
        rw4::TEXTURE_FLAG_CUBEMAP,
        0x3ab0024,
        side as u32 * 0x10001,
        (levels << 8) | 32,
        0,
        0,
        0,
    ];
    let part = |kind, payload| {
        let mut s = rw4::writer_section(kind, payload);
        s.alignment = 4;
        TemplatePiece::Section(s)
    };
    let bytes = rw4::writer::build_template(
        0x04000000,
        &[
            part(SectionType::BLOB, pixels(side)),
            part(
                SectionType::TEXTURE,
                header.into_iter().flat_map(u32::to_le_bytes).collect(),
            ),
        ],
        &[0, 0x10030, 0x10031, 0x10032, 0x10010, 0x20003],
        0x1b8,
        [0; 6],
    );
    let f = Rw4File::parse(&bytes)?;
    let map = f.decode_cubemap(&bytes, 1)?;
    ensure(
        map.width as usize == side
            && map.height == map.width
            && map.mip_count() == levels
            && map.face_stride_bytes().map(|s| s * 6) == Some(map.blob.len()),
        "invalid street cube",
    )?;
    for face in 0..6 {
        let image = map.decode_face_top_mip_rgba(face)?;
        ensure(
            image.len() == side * side * 4 && image.chunks_exact(4).all(|p| p[3] == 255),
            "invalid street face",
        )?;
    }
    Ok(bytes)
}

fn target(app: &Package) -> Result<OverlayEntry> {
    // SimCity-dev-ida.c 847132–847138 and 847263–847269 read this vector
    // during graphics changes and initial creation. Keep every other byte.
    let id = prop(0x40470103, LIGHTING);
    let high = read(app, id)?;
    let ultra = read(app, prop(0x40470104, LIGHTING))?;
    let size = |f: &PropertyFile| match f.get(TARGET)?.scalar()? {
        Value::Vector2(v) => Some(*v),
        _ => None,
    };
    ensure(
        size(&high) == Some([1024.; 2]) && size(&ultra) == Some([2048.; 2]),
        "unexpected impostor settings",
    )?;
    let mut raw = app.read(app.entry(id).ok_or("missing lighting tier")?)?;
    let key = TARGET.to_be_bytes();
    let offsets: Vec<_> = raw
        .windows(4)
        .enumerate()
        .filter(|(_, v)| *v == key)
        .map(|(i, _)| i)
        .collect();
    ensure(offsets.len() == 1, "ambiguous city target")?;
    let mut expected = high;
    *expected
        .values
        .iter_mut()
        .find(|p| p.hash == TARGET)
        .ok_or("target")? = ultra.get(TARGET).unwrap().clone();
    for offset in [8, 12] {
        let start = offsets[0] + offset;
        raw.get_mut(start..start + 4)
            .ok_or("target range")?
            .copy_from_slice(&2048f32.to_be_bytes());
    }
    ensure(parse(&raw)? == expected, "unrelated lighting changes")?;
    Ok(OverlayEntry::new(id, raw))
}

pub(super) fn build(input: &[u8], data: &Path) -> Result<Vec<u8>> {
    let old = MemoryPackage::parse(input)?;
    ensure(old.entries().len() == 3, "expected Center camera")?;
    let app = Package::open(data.join("SimCity_App.package"))?;
    let tier = target(&app)?;
    for path in fs::read_dir(data)? {
        let path = path?.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("package"))
        {
            continue;
        }
        let pkg = Package::open(&path)?;
        ensure(
            pkg.entry(STREET).is_none()
                && (path.ends_with("SimCity_App.package") || pkg.entry(tier.id).is_none()),
            "street or lighting resource collision",
        )?;
    }
    let get =
        |id| -> Result<_> { Ok(old.read(old.entry(id).ok_or("missing Center resource")?, 65536)?) };
    let light = prop(LIGHT, CLOCK);
    let mut clock = parse(&get(light)?)?;
    ensure(
        key(&clock, CUBE)? == 0x096858e3,
        "unexpected city reflection",
    )?;
    let p = clock
        .values
        .iter_mut()
        .find(|p| p.hash == CUBE)
        .ok_or("cube key")?;
    let Kind::Scalar(Value::Key(k)) = &mut p.kind else {
        return Err("cube shape".into());
    };
    k.instance = STREET.instance;
    let mut entries = vec![
        encoded(light, clock)?,
        tier,
        OverlayEntry::new(STREET, cube(SIZE)?),
    ];
    for id in [prop(CAMERA, MAIN), prop(CAMERA, ALT)] {
        entries.push(OverlayEntry::new(id, get(id)?));
    }
    let bytes = write_uncompressed_overlay(&entries)?;
    let out = MemoryPackage::parse(&bytes)?;
    ensure(out.entries().len() == entries.len(), "skyline entries")?;
    for e in entries {
        ensure(
            out.read(out.entry(e.id).ok_or("lost skyline resource")?, 16 << 20)? == e.data,
            "skyline readback",
        )?;
    }
    Ok(bytes)
}

#[test]
fn six_faces_and_full_mips() {
    let bytes = cube(64).unwrap();
    assert_eq!(
        bytes.len(),
        372 + 6 * 4 * (4096 + 1024 + 256 + 64 + 16 + 4 + 1)
    );
    let map = Rw4File::parse(&bytes)
        .unwrap()
        .decode_cubemap(&bytes, 1)
        .unwrap();
    let sky = map.decode_face_top_mip_rgba(4).unwrap();
    let ground = map.decode_face_top_mip_rgba(5).unwrap();
    assert!(sky[(32 * 64 + 32) * 4 + 2] > ground[(32 * 64 + 32) * 4 + 2]);
}
