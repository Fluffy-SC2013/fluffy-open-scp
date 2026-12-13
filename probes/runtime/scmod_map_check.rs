//! Read-only SCMOD map preflight. Drag archives here or run with --cli.
use sc_map::{
    native_8k as native,
    runtime_contract::City,
    transport::{SHIPPING_MAIN as MAIN, SHIPPING_SHORE as SHORE},
};
use sc_properties::{
    PropertyFile, Value,
    region_state::{RegionState, read_state},
};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Point = [f64; 2];
fn msg(zh: &str, en: &str) -> String {
    if std::env::args_os().any(|s| s == "--en") {
        en
    } else {
        zh
    }
    .to_owned()
}
fn check(path: &Path) -> Result<bool> {
    let mut z = scmod::verify(File::open(path)?, &Default::default(), &Default::default())?;
    let m = z.manifest().clone();
    let hash = z.report().archive_sha256.to_string();
    println!(
        "SHA256 {hash}   {} {}",
        m.files.len(),
        msg("个文件校验通过", "files verified")
    );
    if let Some(stem) = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("OpenSCP_"))
    {
        if stem.len() == 64 && !stem.eq_ignore_ascii_case(&hash) {
            return Err(msg("文件名哈希不符", "Filename hash mismatch").into());
        }
    }
    let mut get = |p: &str| -> Result<Vec<u8>> {
        let mut buf = vec![];
        z.copy_file(p, &mut buf, &Default::default())?;
        Ok(buf)
    };
    let maps: Vec<_> = m
        .files
        .iter()
        .filter(|f| f.target == scmod::manifest::Target::GameData)
        .collect();
    let [map] = maps.as_slice() else {
        return Err("Expected one map package".into());
    };
    let data = get(&map.path)?;
    if !m.extensions.contains_key("org.openscp.map-dimensions") {
        if !m.extensions.contains_key("org.openscp.map-ui")
            || m.extensions.contains_key("org.openscp.native-8k")
        {
            return Err("Missing map dimensions".into());
        }
        return retail(&data);
    }
    let cities: Vec<City> = serde_json::from_value(
        m.extensions
            .get("org.openscp.map-dimensions")
            .ok_or_else(|| msg("缺少地图声明", "Missing map dimensions"))?
            .clone(),
    )?;
    let Some(ini) = native::descriptor(&cities)? else {
        return Err(msg(
            "仅支持单城 8K，未完成校验",
            "Only single-city 8K supported, unchecked",
        )
        .into());
    };
    let env = cities[0].environment;
    let ext = m
        .extensions
        .get("org.openscp.native-8k")
        .ok_or("Missing 8K runtime")?;
    if ext["contract"] != native::CONTRACT
        || ext["environment"] != env
        || ext["dll"] != "payload/runtime/d3d9.dll"
        || ext["config"] != "payload/runtime/OpenSCP-map-runtime.ini"
    {
        return Err("8K runtime declaration mismatch".into());
    }
    if get("payload/runtime/d3d9.dll")? != native::RUNTIME
        || get("payload/runtime/OpenSCP-map-runtime.ini")? != ini.as_bytes()
    {
        return Err("Runtime DLL / INI mismatch".into());
    }
    native::release::verify(&data, env)?;
    println!(
        "8192 × 8192   {env:08X}   {}   16/16 {}",
        native::CONTRACT,
        msg("统计图着色器", "overlay shaders")
    );
    let rows = dbpf::memory::entries(&data)?;
    let mut sea = None;
    let mut heights = None;
    let mut city = None;
    for row in &rows {
        let id = row.id;
        match (id.type_id, id.instance) {
            (0x00b1b104, 0x51e7a18d) => {
                let p = PropertyFile::parse(&row.data)?;
                if let Some(Value::Float(x)) = p.get(0xe16be1a).and_then(|p| p.scalar()) {
                    sea = Some(*x as f64)
                }
            }
            (0x03e421f0, 0x8238c400) if id.group == env => heights = Some(&row.data[20..]),
            (0x08068aed, _) => {
                let mut raw = vec![];
                flate2::read::GzDecoder::new(&row.data[..])
                    .take(128 * 1024 * 1024 + 1)
                    .read_to_end(&mut raw)?;
                let state = read_state(&raw)?;
                if state.environment == env {
                    city = Some((state, u32::from_be_bytes(raw[4..8].try_into()?)))
                }
            }
            _ => {}
        }
    }
    let (state, script) = city.ok_or("Missing city")?;
    let rules = &rows
        .iter()
        .find(|r| r.id.type_id == 0x08068aeb && r.id.instance == script && r.id.group == 0x40800200)
        .ok_or("Missing city rules")?
        .data;
    if rules.windows(4).any(|w| w == 0x27daa9cfu32.to_be_bytes()) {
        return Err(msg(
            "检测到旧自动拆除规则标识",
            "Legacy RCI cleanup signature found",
        )
        .into());
    }
    let sea = sea.ok_or("Missing sea level")?;
    let depth: Vec<_> = heights
        .ok_or("Missing heights")?
        .chunks_exact(2)
        .map(|w| sea - sc_map::native_height::world(u16::from_le_bytes([w[0], w[1]])))
        .collect();
    let min = depth.iter().copied().filter(|x| *x > 0.).reduce(f64::min);
    println!(
        "{} × 512²   {} {:.2} m   RCI cleanup OFF",
        state.maps.len(),
        msg("水下采样最浅", "Min wet sample"),
        min.unwrap_or(0.)
    );
    audit_routes(&state, &depth)
}
fn retail(data: &[u8]) -> Result<bool> {
    let rows = dbpf::memory::entries(data)?;
    let mut sea = None;
    let mut heights = HashMap::new();
    for r in &rows {
        if r.id.type_id == 0xb1b104 && r.id.instance == 0x51e7a18d {
            let props = PropertyFile::parse(&r.data)?;
            if let Some(Value::Float(x)) = props.get(0xe16be1a).and_then(|p| p.scalar()) {
                sea = Some(*x as f64)
            }
        }
        if r.id.type_id == 0x03e421f0 && r.data.len() == 20 + 256 * 256 * 2 {
            heights.insert(r.id.group, &r.data[20..]);
        }
    }
    let sea = sea
        .filter(|x| x.is_finite())
        .ok_or("Missing regional sea level")?;
    let mut count = 0;
    let mut warn = false;
    for r in rows
        .iter()
        .filter(|r| r.id.type_id == 0x08068aed && r.id.instance != 0x7439cb9c)
    {
        let mut raw = vec![];
        flate2::read::GzDecoder::new(&r.data[..])
            .take(128 * 1024 * 1024 + 1)
            .read_to_end(&mut raw)?;
        let state = read_state(&raw)?;
        let h = heights
            .get(&state.environment)
            .ok_or("Missing retail city height field")?;
        if state.maps.is_empty()
            || state
                .maps
                .iter()
                .any(|m| m.size != 128 || m.values.len() != 128 * 128)
        {
            return Err("Invalid retail simulation layers".into());
        }
        let d: Vec<_> = h
            .chunks_exact(2)
            .map(|w| sea - sc_map::native_height::world(u16::from_le_bytes([w[0], w[1]])))
            .collect();
        println!(
            "2048 × 2048   {:08X}   {} × 128²",
            state.environment,
            state.maps.len()
        );
        warn |= audit_routes(&state, &d)?;
        count += 1;
    }
    if !(1..=16).contains(&count) {
        return Err("Invalid retail city count".into());
    }
    Ok(warn)
}
fn sample(d: &[f64], [x, y]: Point) -> f64 {
    let n = d.len().isqrt();
    let [x, y] = [x, y].map(|v| (v / 8. + n as f64 / 2.).clamp(0., (n - 1) as f64));
    let (i, j) = (x as usize, y as usize);
    let row =
        |r: usize| d[r * n + i] * (1. - x.fract()) + d[r * n + (i + 1).min(n - 1)] * x.fract();
    row(j) * (1. - y.fract()) + row((j + 1).min(n - 1)) * y.fract()
}
fn audit_routes(state: &RegionState, depth: &[f64]) -> Result<bool> {
    let water = &state
        .maps
        .iter()
        .find(|m| m.id == 0xab4a0ea0)
        .ok_or("Missing water depth layer")?
        .values;
    let mut degree = HashMap::new();
    let mut graph = HashMap::<_, Vec<_>>::new();
    let side = water.len().isqrt();
    let mut closest = f32::INFINITY;
    let mut exits = vec![];
    let mut warn = false;
    let mut stats = [
        (HashSet::new(), f64::INFINITY, f64::INFINITY, [0.; 2]),
        (HashSet::new(), f64::INFINITY, f64::INFINITY, [0.; 2]),
    ];
    let mut side_errors = 0;
    for c in &state.curves {
        if !c.controls.iter().flatten().all(|x| x.is_finite()) {
            return Err("Invalid path coordinates".into());
        }
        let [a, b] = [c.controls[0], c.controls[3]].map(|p| p.map(f32::to_bits));
        for k in [a, b] {
            *degree.entry(k).or_insert(0usize) += 1
        }
        if !matches!(c.entry_id, MAIN | SHORE) {
            continue;
        }
        for (p, q) in [(a, b), (b, a)] {
            graph.entry(p).or_default().push(q);
            // Same root selection as map_shore::connected_mains. Distance alone
            // does not establish whether there is a working external portal.
            if c.entry_id == MAIN {
                let dist = p[..2]
                    .iter()
                    .map(|x| (f32::from_bits(*x).abs() - side as f32 * 8.).abs())
                    .fold(f32::INFINITY, f32::min);
                if dist < closest {
                    closest = dist;
                    exits.clear();
                    exits.push(p)
                }
            }
        }
        let shore = c.entry_id == SHORE;
        let (paths, lowest, eco, location) = &mut stats[shore as usize];
        paths.insert(c.path);
        let cp = c.controls.map(|v| [v[0] as f64, v[1] as f64]);
        let pos = |t: f64| -> Point {
            let u = 1. - t;
            std::array::from_fn(|j| {
                u * u * u * cp[0][j]
                    + 3. * u * u * t * cp[1][j]
                    + 3. * u * t * t * cp[2][j]
                    + t * t * t * cp[3][j]
            })
        };
        let length = cp
            .windows(2)
            .map(|p| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1]))
            .sum::<f64>();
        if !(0.0..=100000.).contains(&length) || length == 0. {
            return Err("Invalid shipping segment".into());
        }
        let n = (length * 10.).ceil() as usize;
        for i in 0..=n {
            let p = pos(i as f64 / n as f64);
            let z = sample(depth, p);
            if z < *lowest {
                *lowest = z;
                *location = p
            }
            let [x, y] =
                p.map(|q| (q / 16. + side as f64 / 2.).clamp(0., (side - 1) as f64) as usize);
            *eco = eco.min(water[y * side + x] as f64 / 32.);
        }
        if shore {
            // Match the editor's 12 chords and nine cross-sections per chord.
            for j in 0..12 {
                let p = pos(j as f64 / 12.);
                let q = pos((j + 1) as f64 / 12.);
                let (x, y) = (q[0] - p[0], q[1] - p[1]);
                let l = x.hypot(y);
                for s in 0..=8 {
                    let t = s as f64 / 8.;
                    let probe = |k: f64| {
                        sample(depth, [p[0] + t * x - k * y / l, p[1] + t * y + k * x / l])
                    };
                    if l == 0. || probe(48.) >= 0. || probe(-16.) < 1.5 || probe(-32.) < 1.5 {
                        side_errors += 1
                    }
                }
            }
        }
    }
    let max = degree.values().max().copied().unwrap_or(0);
    println!(
        "{} {}   {} {max}/4",
        msg("路段", "Segments"),
        state.curves.len(),
        msg("最大接点度数", "Max node degree")
    );
    if max > 4 {
        return Err("EcoPath degree > 4".into());
    }
    if closest.is_finite() {
        println!(
            "{} {closest:.1} m",
            msg("主航线距边界", "Main route to boundary")
        )
    }
    while let Some(p) = exits.pop() {
        if let Some(v) = graph.remove(&p) {
            exits.extend(v)
        }
    }
    if !graph.is_empty() || side_errors > 0 {
        warn = true;
        println!(
            "{} {}   {} {}",
            msg("未接入主网的航点", "Unconnected shipping nodes"),
            graph.len(),
            msg("岸线朝向异常", "Shore direction failures"),
            side_errors
        )
    }
    for (name, (paths, z, w, p)) in [msg("主航线", "Main"), msg("近岸航线", "Shore")]
        .into_iter()
        .zip(stats)
    {
        print!("{name} {}", paths.len());
        if paths.is_empty() {
            println!();
            continue;
        }
        println!(
            "   {} {z:.2} m @ ({:.1}, {:.1})   {} {w:.2} m",
            msg("地形最浅", "Min terrain depth"),
            p[0],
            p[1],
            msg("模拟最浅", "Min simulated depth")
        );
        warn |= z < 10. || w < 10.;
    }
    Ok(warn)
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let cli = args.iter().any(|s| s == "--cli");
    let mut files: Vec<_> = args
        .into_iter()
        .filter(|s| s != "--cli" && s != "--en")
        .map(std::path::PathBuf::from)
        .collect();
    if files.is_empty() && !cli {
        println!(
            "{}",
            msg(
                "拖入 SCMOD 文件并按回车",
                "Drop a SCMOD file and press Enter"
            )
        );
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        files.push(line.trim().trim_matches('"').into());
    }
    let mut code = if files.is_empty() { 2 } else { 0 };
    for path in files {
        println!("\n{}", path.display());
        let now = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(check(&path).map_err(|e| e.to_string()));
        });
        let (status, label) = match rx.recv_timeout(Duration::from_secs(55)) {
            Ok(Ok(false)) => (0, msg("静态通过", "STATIC PASS")),
            Ok(Ok(true)) => (
                1,
                msg(
                    "风险：检查航线连通、方向或低于 10 m 的水深",
                    "WARNING: check shipping connectivity, orientation or depth below 10 m",
                ),
            ),
            Ok(Err(e)) => (
                2,
                format!("{} {e}", msg("未通过或不支持", "FAILED / UNSUPPORTED")),
            ),
            Err(e) => (3, format!("{} {e}", msg("未完成", "INCOMPLETE"))),
        };
        println!("[{label}] {:.2} s", now.elapsed().as_secs_f64());
        code = code.max(status);
        if status == 3 {
            break;
        }
    }
    if !cli {
        println!("{}", msg("按回车关闭", "Press Enter to close"));
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(code)
}
