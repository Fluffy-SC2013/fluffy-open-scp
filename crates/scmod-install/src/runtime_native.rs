//! Function-for-function port of scripts/map_runtime_contract.py.
//! The golden executable hash, 16 gates, branches and PE encoding stay unchanged.
use crate::*;
use std::{collections::BTreeSet, io::Write};
const BASE: &str = "ec73512ead5b540ab0f205b83f0380cf05baf76a9284bef61d2b705e5e61f993";
const GOLDEN: u32 = 0xe11f2425;
const ERROR: &str = "mapEditor.runtimeUnsupported";
type Result<T> = std::result::Result<T, String>;
fn bytes(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(at..at.checked_add(len).ok_or(ERROR)?)
        .ok_or_else(|| ERROR.into())
}
fn u16at(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes(data, at, 2)?.try_into().map_err(error)?,
    ))
}
fn u32at(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes(data, at, 4)?.try_into().map_err(error)?,
    ))
}
fn put(data: &mut [u8], at: usize, value: &[u8]) -> Result<()> {
    data.get_mut(at..at + value.len())
        .ok_or(ERROR)?
        .copy_from_slice(value);
    Ok(())
}
fn align(n: usize, size: usize) -> Result<usize> {
    if size == 0 {
        return Err(ERROR.into());
    }
    Ok(n.div_ceil(size) * size)
}
struct Section {
    virtual_size: usize,
    start: usize,
    size: usize,
    raw: usize,
}
struct Image {
    pe: usize,
    optional: usize,
    table: usize,
    sections: Vec<Section>,
}
impl Image {
    fn new(data: &[u8]) -> Result<Self> {
        let pe = u32at(data, 60)? as usize;
        let optional = pe + 24;
        if bytes(data, 0, 2)? != b"MZ"
            || bytes(data, pe, 4)? != b"PE\0\0"
            || u16at(data, optional)? != 0x10b
        {
            return Err(ERROR.into());
        }
        let table = optional + u16at(data, pe + 20)? as usize;
        let count = u16at(data, pe + 6)? as usize;
        let mut sections = Vec::new();
        for i in 0..count {
            let at = table + i * 40;
            sections.push(Section {
                virtual_size: u32at(data, at + 8)? as usize,
                start: u32at(data, at + 12)? as usize,
                size: u32at(data, at + 16)? as usize,
                raw: u32at(data, at + 20)? as usize,
            });
        }
        Ok(Self {
            pe,
            optional,
            table,
            sections,
        })
    }
    fn offset(&self, rva: usize) -> Result<usize> {
        self.sections
            .iter()
            .find(|s| s.start <= rva && rva < s.start + s.size)
            .map(|s| s.raw + rva - s.start)
            .ok_or_else(|| ERROR.into())
    }
    fn rva(&self, offset: usize) -> Result<usize> {
        self.sections
            .iter()
            .find(|s| s.raw <= offset && offset < s.raw + s.size)
            .map(|s| s.start + offset - s.raw)
            .ok_or_else(|| ERROR.into())
    }
}
fn decode_hex(text: &str) -> Result<Vec<u8>> {
    if text.len() % 2 != 0 {
        return Err(ERROR.into());
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|c| {
            let s = std::str::from_utf8(c).map_err(error)?;
            u8::from_str_radix(s, 16).map_err(error)
        })
        .collect()
}
fn gates(base: &[u8]) -> Result<Vec<(usize, Vec<u8>)>> {
    if digest(base) != BASE {
        return Err(ERROR.into());
    }
    let image = Image::new(base)?;
    let prefixes = [
        "81bed4030000",
        "81be207a0200",
        "81b8207a0200",
        "81b8d4030000",
        "81ba207a0200",
        "817c2438",
    ]
    .into_iter()
    .map(decode_hex)
    .collect::<Result<Vec<_>>>()?;
    let needle = GOLDEN.to_le_bytes();
    let mut rows = Vec::new();
    for (at, window) in base.windows(4).enumerate().filter(|(_, w)| *w == needle) {
        let _ = window;
        let matches = prefixes
            .iter()
            .filter(|p| at >= p.len() && base.get(at - p.len()..at) == Some(p.as_slice()))
            .collect::<Vec<_>>();
        if matches.len() != 1 || bytes(base, at + 4, 1)? != [0x75] {
            return Err(ERROR.into());
        }
        let prefix = matches[0];
        let mut original = prefix.clone();
        original.extend(needle);
        rows.push((image.rva(at - prefix.len())?, original));
    }
    if rows.len() != 16 {
        return Err(ERROR.into());
    }
    Ok(rows)
}
fn branch(site: usize, target: usize) -> Result<Vec<u8>> {
    let delta = i32::try_from(target as i64 - site as i64 - 5).map_err(error)?;
    let mut out = vec![0xe9];
    out.extend(delta.to_le_bytes());
    Ok(out)
}
fn checksum(data: &[u8], at: usize) -> u32 {
    let mut total = 0u64;
    for i in (0..data.len()).step_by(2) {
        let lo = if (at..at + 4).contains(&i) {
            0
        } else {
            data[i]
        };
        let hi = if (at..at + 4).contains(&(i + 1)) {
            0
        } else {
            *data.get(i + 1).unwrap_or(&0)
        };
        total += u16::from_le_bytes([lo, hi]) as u64;
    }
    while total >> 16 != 0 {
        total = (total & 65535) + (total >> 16);
    }
    total as u32 + data.len() as u32
}
pub(crate) fn build(base: &[u8], environments: &BTreeSet<u32>) -> Result<Vec<u8>> {
    let image = Image::new(base)?;
    let envs = environments
        .iter()
        .filter(|&&e| e != GOLDEN)
        .copied()
        .collect::<Vec<_>>();
    if envs.is_empty() {
        return Ok(base.to_vec());
    }
    if envs.len() > 100 {
        return Err(ERROR.into());
    }
    let opt = image.optional;
    let sa = u32at(base, opt + 32)? as usize;
    let fa = u32at(base, opt + 36)? as usize;
    let last = image.sections.last().ok_or(ERROR)?;
    let rva = align(last.start + last.virtual_size, sa)?;
    if rva != u32at(base, opt + 56)? as usize {
        return Err(ERROR.into());
    }
    let header = image.table + image.sections.len() * 40;
    if header + 40 > u32at(base, opt + 60)? as usize || bytes(base, header, 40)? != [0; 40] {
        return Err(ERROR.into());
    }
    let mut payload = Vec::new();
    let mut redirects = Vec::new();
    for (site, original) in gates(base)? {
        payload.resize(align(payload.len(), 16)?, 0xcc);
        let entry = rva + payload.len();
        let mut compares = vec![original.clone()];
        for env in &envs {
            let mut row = original[..original.len() - 4].to_vec();
            row.extend(env.to_le_bytes());
            compares.push(row);
        }
        let jump_size = if compares.len() == 2 { 2 } else { 6 };
        let end = compares.iter().map(Vec::len).sum::<usize>() + (compares.len() - 1) * jump_size;
        let mut body = Vec::new();
        for (i, compare) in compares.iter().enumerate() {
            body.extend(compare);
            if i + 1 < compares.len() {
                let delta = end - body.len() - jump_size;
                if jump_size == 2 {
                    body.extend([0x74, u8::try_from(delta).map_err(error)?]);
                } else {
                    body.extend([0x0f, 0x84]);
                    body.extend(i32::try_from(delta).map_err(error)?.to_le_bytes());
                }
            }
        }
        payload.extend(body);
        payload.extend(branch(rva + payload.len(), site + original.len())?);
        redirects.push((site, entry, original));
    }
    let raw = align(base.len(), fa)?;
    let size = align(payload.len(), fa)?;
    let mut out = base.to_vec();
    out.resize(raw, 0);
    out.extend(&payload);
    out.resize(raw + size, 0);
    put(&mut out, header, b".ew4096\0")?;
    for (offset, value) in [
        (8, payload.len()),
        (12, rva),
        (16, size),
        (20, raw),
        (24, 0),
        (28, 0),
    ] {
        put(
            &mut out,
            header + offset,
            &u32::try_from(value).map_err(error)?.to_le_bytes(),
        )?;
    }
    put(&mut out, header + 32, &[0; 4])?;
    put(&mut out, header + 36, &0x60000020u32.to_le_bytes())?;
    put(
        &mut out,
        image.pe + 6,
        &u16::try_from(image.sections.len() + 1)
            .map_err(error)?
            .to_le_bytes(),
    )?;
    put(
        &mut out,
        opt + 56,
        &u32::try_from(align(rva + payload.len(), sa)?)
            .map_err(error)?
            .to_le_bytes(),
    )?;
    put(
        &mut out,
        opt + 4,
        &(u32at(base, opt + 4)? + size as u32).to_le_bytes(),
    )?;
    put(&mut out, opt + 128, &[0; 8])?;
    for (site, entry, original) in redirects {
        let at = image.offset(site)?;
        let mut redirect = branch(site, entry)?;
        redirect.resize(original.len(), 0x90);
        put(&mut out, at, &redirect)?;
    }
    let value = checksum(&out, opt + 64);
    put(&mut out, opt + 64, &value.to_le_bytes())?;
    Ok(out)
}
fn supported(base: &[u8], current: &[u8]) -> Result<BTreeSet<u32>> {
    if digest(base) != BASE {
        return Err(ERROR.into());
    }
    if base == current {
        return Ok([GOLDEN].into());
    }
    let image = Image::new(current)?;
    let mut environments = None;
    for (site, original) in gates(base)? {
        let at = image.offset(site)?;
        if bytes(current, at, 1)? != [0xe9] {
            return Err(ERROR.into());
        }
        let delta =
            i32::from_le_bytes(bytes(current, at + 1, 4)?.try_into().map_err(error)?) as i64;
        let mut pos = image.offset(usize::try_from(site as i64 + 5 + delta).map_err(error)?)?;
        let prefix = &original[..original.len() - 4];
        let mut found = Vec::new();
        for _ in 0..102 {
            if bytes(current, pos, prefix.len())? != prefix {
                return Err(ERROR.into());
            }
            found.push(u32at(current, pos + prefix.len())?);
            pos += original.len();
            if bytes(current, pos, 1)? == [0x74] {
                pos += 2;
            } else if bytes(current, pos, 2)? == [0x0f, 0x84] {
                pos += 6;
            } else {
                break;
            }
        }
        let values = found.iter().copied().collect::<BTreeSet<_>>();
        if found.first() != Some(&GOLDEN) || environments.as_ref().is_some_and(|e| e != &values) {
            return Err(ERROR.into());
        }
        environments = Some(values);
    }
    let envs = environments.ok_or(ERROR)?;
    if build(base, &envs)? != current {
        return Err(ERROR.into());
    }
    Ok(envs)
}
fn verified_seed(game: &Path) -> Result<(Vec<u8>, PathBuf)> {
    let profile: Value =
        serde_json::from_str(include_str!("../resources/runtime-seed.json")).map_err(error)?;
    if profile["format"] != "openscp.verified-runtime-seed/1" || profile["target_sha256"] != BASE {
        return Err(ERROR.into());
    }
    let mut sources = vec![game.join("SimCity/SimCity.exe"), game.join("SimCity.exe"),
        game.join("SimCityUserData/Patches/UpdatedApp/SimCity.exe")];
    sources.extend(runtime_candidates(game)?);
    for source in sources {
        if !source.is_file() {
            continue;
        }
        check_file(&source)?;
        if !source.canonicalize().map_err(error)?.starts_with(game) {
            return Err(ERROR.into());
        }
        if profile["source_size"].as_u64() != Some(fs::metadata(&source).map_err(error)?.len()) { continue; }
        let raw = fs::read(&source).map_err(error)?;
        if profile["source_size"].as_u64() != Some(raw.len() as u64)
            || profile["source_sha256"] != digest(&raw)
        {
            continue;
        }
        let mut out = raw;
        out.resize(profile["target_size"].as_u64().ok_or(ERROR)? as usize, 0);
        for row in profile["writes"].as_array().ok_or(ERROR)? {
            put(
                &mut out,
                row["offset"].as_u64().ok_or(ERROR)? as usize,
                &decode_hex(row["hex"].as_str().ok_or(ERROR)?)?,
            )?;
        }
        if digest(&out) != BASE {
            return Err(ERROR.into());
        }
        return Ok((out, source));
    }
    Err(ERROR.into())
}
fn path(value: &Value, key: &str) -> Result<PathBuf> {
    value[key]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| ERROR.into())
}
fn prepare_runtime(request: &Value, staging: Option<&Path>) -> Result<Value> {
    let cities: Vec<crate::runtime_contract::City> =
        serde_json::from_value(request["cities"].clone()).map_err(error)?;
    if cities.is_empty() {
        return Ok(Value::Null);
    }
    if cities.iter().any(|c| c.width != 8192 || c.height != 8192) {
        return Err("mapEditor.runtimeSizeUnsupported".into());
    }
    let directory = path(request, "directory")?.canonicalize().map_err(error)?;
    let game = directory.parent().ok_or(ERROR)?;
    let executable = game.join("SimCity/SimCity-HalfCoast-8192-Frontage.exe");
    check_file(&executable)?;
    let current = if executable.is_file() {
        Some(fs::read(&executable).map_err(error)?)
    } else {
        None
    };
    if current.is_none() && staging.is_none() {
        return Err(ERROR.into());
    }
    let baseline = game.join("archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe");
    check_file(&baseline)?;
    let mut seed_source = None;
    let base = if current.as_ref().is_some_and(|c| digest(c) == BASE) {
        current.clone().ok_or(ERROR)?
    } else if baseline.is_file() {
        fs::read(&baseline).map_err(error)?
    } else {
        let (base, source) = verified_seed(game)?;
        seed_source = Some(source);
        base
    };
    let mut envs = supported(&base, current.as_deref().unwrap_or(&base))?;
    envs.extend(cities.iter().map(|c| c.environment));
    let result = build(&base, &envs)?;
    if supported(&base, &result)? != envs {
        return Err(ERROR.into());
    }
    let candidate = staging.map(|s| s.join("map-runtime.exe"));
    let baseline_candidate = staging.map(|s| s.join("map-runtime-baseline.exe"));
    if let (Some(candidate), Some(seed)) = (&candidate, &baseline_candidate) {
        fs::write(candidate, &result).map_err(error)?;
        fs::write(seed, &base).map_err(error)?;
    }
    Ok(
        json!({"executable":executable,"sourceSha256":current.as_ref().map(|v|digest(v)),"sha256":digest(&result),"candidate":candidate,"environments":envs,"changed":current.as_deref()!=Some(result.as_slice()),"baseline":baseline,"baselineCandidate":baseline_candidate,"baselineSha256":BASE,"gateCount":16,"seedSource":seed_source}),
    )
}
fn archive_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    check_file(path)?;
    if path.is_file() {
        if fs::read(path).map_err(error)? != bytes {
            return Err("Archive content conflict".into());
        }
        return Ok(());
    }
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(error)?;
    output.write_all(bytes).map_err(error)
}
fn ledger(root: &Path, line: &str) -> Result<()> {
    let path = root.join("MANIFEST.md");
    check_file(&path)?;
    let mut output = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(error)?;
    writeln!(
        output,
        "{} {line}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    )
    .map_err(error)
}
pub(crate) fn archive_package(path: &Path, bytes: &[u8]) -> Result<()> {
    let root = path.parent().and_then(Path::parent).ok_or(ERROR)?;
    let archive = root.join("test-archive");
    check_file(&archive)?;
    fs::create_dir_all(&archive).map_err(error)?;
    let name = format!(
        "{}-{}.package",
        path.file_stem().ok_or(ERROR)?.to_string_lossy(),
        &digest(bytes)[..8]
    );
    let target = archive.join(name);
    archive_bytes(&target, bytes)?;
    ledger(
        &archive,
        &format!(
            "SCMOD package withdrawn {} SHA-256 `{}`; archived at {}",
            path.display(),
            digest(bytes),
            target.display()
        ),
    )
}
pub(crate) fn record_deploy(path: &Path, sha: &str, id: &str) -> Result<()> {
    let archive=path.parent().and_then(Path::parent).ok_or(ERROR)?.join("test-archive");
    check_file(&archive)?;fs::create_dir_all(&archive).map_err(error)?;
    ledger(
        &archive,
        &format!(
            "SCMOD deploy {id}: {} SHA-256 `{sha}`; runtime unverified",
            path.display()
        ),
    )
}
fn apply_runtime(plan: &Value) -> Result<Value> {
    if plan.is_null() || plan["changed"] != true {
        return Ok(plan.clone());
    }
    let target = path(plan, "executable")?;
    ensure_installation_closed(target.parent().and_then(Path::parent).ok_or(ERROR)?)?;
    check_file(&target)?;
    let current = if target.is_file() {
        Some(fs::read(&target).map_err(error)?)
    } else {
        None
    };
    if current.as_ref().map(|v| digest(v)).as_deref() != plan["sourceSha256"].as_str() {
        return Err("mapEditor.runtimeChanged".into());
    }
    let candidate = fs::read(path(plan, "candidate")?).map_err(error)?;
    if plan["sha256"] != digest(&candidate) {
        return Err("mapEditor.runtimeChanged".into());
    }
    let root = target.parent().and_then(Path::parent).ok_or(ERROR)?;
    let archive = root.join("archive");
    check_file(&archive)?;
    fs::create_dir_all(&archive).map_err(error)?;
    let seed = fs::read(path(plan, "baselineCandidate")?).map_err(error)?;
    if digest(&seed) != BASE {
        return Err(ERROR.into());
    }
    archive_bytes(&path(plan, "baseline")?, &seed)?;
    if let Some(current) = &current {
        let name = format!(
            "{}-{}.exe",
            target.file_stem().ok_or(ERROR)?.to_string_lossy(),
            &digest(current)[..8]
        );
        archive_bytes(&archive.join(name), current)?;
    }
    ledger(
        root,
        &format!(
            "Map runtime archive {:?} SHA-256 {:?}; additive environment upgrade pending.",
            target,
            current.as_ref().map(|v| digest(v))
        ),
    )?;
    fs::create_dir_all(target.parent().ok_or(ERROR)?).map_err(error)?;
    crate::write_atomic(&target, &candidate, target.exists())?;
    if fs::read(&target).map_err(error)? != candidate {
        return Err("mapEditor.runtimeChanged".into());
    }
    ledger(
        root,
        &format!(
            "Map runtime deployed {} SHA-256 `{}`; environments {}; 16 gates statically verified; runtime acceptance pending.",
            target.display(),
            digest(&candidate),
            plan["environments"]
        ),
    )?;
    Ok(plan.clone())
}
fn ui_game_root<'a>(directory: &'a Path, name: &str) -> Result<(&'a Path, Option<String>)> {
    crate::security::no_links(directory)?;
    if name == crate::map_ui::PRIORITY
        && directory
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n.eq_ignore_ascii_case("Locale"))
    {
        let lang = directory
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 32
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
            .ok_or(ERROR)?;
        let simcity_data = directory.parent().and_then(|p| p.parent()).ok_or(ERROR)?;
        Ok((simcity_data.parent().ok_or(ERROR)?, Some(lang.to_owned())))
    } else {
        Ok((directory.parent().ok_or(ERROR)?, None))
    }
}

fn apply_ui(plans: &Value) -> Result<Value> {
    if plans.is_null() {
        return Ok(Value::Null);
    }
    for plan in plans.as_array().ok_or(ERROR)? {
        let name = plan["name"].as_str().ok_or(ERROR)?;
        if ![
            crate::map_ui::PRIORITY,
            crate::map_ui::FAST_PRIORITY,
            "000_LauncherTweak.package",
            "openscp-panel-runtime-v1.package",
        ]
        .contains(&name)
        {
            return Err("mapEditor.runtimeUiInvalid".into());
        }
        let directory = path(plan, "directory")?;
        let (root, locale_tag) = ui_game_root(&directory, name)?;
        ensure_installation_closed(root)?;
        let target = directory.join(name);
        check_file(&target)?;
        let previous = if target.is_file() {
            Some(fs::read(&target).map_err(error)?)
        } else {
            None
        };
        if previous.as_ref().map(|v| digest(v)).as_deref() != plan["previousSha256"].as_str() {
            return Err("mapEditor.runtimeChanged".into());
        }
        let candidate = fs::read(path(plan, "candidate")?).map_err(error)?;
        if plan["sha256"] != digest(&candidate) {
            return Err("mapEditor.runtimeChanged".into());
        }
        // Reuse a verified provider without replacing it or creating an archive.
        if previous.as_deref() == Some(candidate.as_slice()) {
            continue;
        }
        let archive = root.join("archive");
        check_file(&archive)?;
        fs::create_dir_all(&archive).map_err(error)?;
        if let Some(previous) = previous {
            let stem = Path::new(name).file_stem().ok_or(ERROR)?.to_string_lossy();
            let old = archive.join(match &locale_tag {
                Some(lang) => format!("{stem}-{lang}-{}.package", &digest(&previous)[..8]),
                None => format!("{stem}-{}.package", &digest(&previous)[..8]),
            });
            archive_bytes(&old, &previous)?;
            ledger(
                root,
                &format!("Archived {} SHA-256 `{}`", old.display(), digest(&previous)),
            )?;
        }
        crate::write_atomic(&target, &candidate, target.exists())?;
        if fs::read(&target).map_err(error)? != candidate {
            return Err("mapEditor.runtimeChanged".into());
        }
        ledger(
            root,
            &format!(
                "Shared provider deployed {} SHA-256 `{}`; unrelated resources preserved; runtime acceptance pending.",
                target.display(),
                digest(&candidate)
            ),
        )?;
    }
    Ok(plans.clone())
}
pub(crate) fn invoke(request: &Value, staging: &Path) -> Result<Value> {
    match request["action"].as_str() {
        Some("prepare") => prepare_runtime(request, Some(staging)),
        Some("verify") => {
            let plan = prepare_runtime(request, None)?;
            if plan["changed"] == true {
                Err("mapEditor.runtimeInstallRequired".into())
            } else {
                Ok(plan)
            }
        }
        Some("apply") => apply_runtime(&request["plan"]),
        Some("apply-ui") => apply_ui(&request["plan"]),
        _ => Err(ERROR.into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_encoding_matches_the_pinned_python_reference_for_short_and_long_branches() {
        let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR").map(PathBuf::from) else {
            return;
        };
        let base = fs::read(
            source
                .parent()
                .unwrap()
                .join("archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe"),
        )
        .unwrap();
        assert_eq!(digest(&base), BASE);
        for (envs, expected) in [
            (
                [GOLDEN, 3625497508].into_iter().collect::<BTreeSet<_>>(),
                "e65cc90ed14fc7d3bad13b5293149ceb3f08129b6fbdfd28eb06cc60078eda0f",
            ),
            (
                [GOLDEN, 3625497508, 123456].into_iter().collect(),
                "bf689aa8f516a1b29e9c5319ad24e7c6e981e3a652903d38d2c785a08a8fc47f",
            ),
        ] {
            let result = build(&base, &envs).unwrap();
            assert_eq!(digest(&result), expected);
            assert_eq!(supported(&base, &result).unwrap(), envs);
            let mut corrupted = result;
            corrupted[4096] ^= 1;
            assert!(supported(&base, &corrupted).is_err());
        }
    }
}

/// Verify bundled bytes and retain every environment already installed. No compilation.
pub(crate) fn bundled_plan(plan:&Value,candidate:&Path,baseline:&Path,directory:&Path)->Result<Value>{
    let base=fs::read(baseline).map_err(error)?;
    let bytes=fs::read(candidate).map_err(error)?;
    if digest(&base)!=BASE || plan["sha256"]!=digest(&bytes){return Err(ERROR.into());}
    let environments=supported(&base,&bytes)?;
    if plan["environments"]!=json!(environments){return Err(ERROR.into());}
    let root=directory.parent().ok_or(ERROR)?;
    let target=root.join("SimCity/SimCity-HalfCoast-8192-Frontage.exe");
    check_file(&target)?;
    let current=if target.is_file(){Some(fs::read(&target).map_err(error)?)}else{None};
    if let Some(current)=&current {
        let installed = supported(&base, current)?;
        if environments.is_subset(&installed) {
            let mut reused = plan.clone();
            reused["executable"] = json!(target);
            reused["changed"] = json!(false);
            reused["environments"] = json!(installed);
            reused["sha256"] = json!(digest(current));
            reused["sourceSha256"] = reused["sha256"].clone();
            return Ok(reused);
        }
        if !installed.is_subset(&environments){return Err("map_runtime_conflict_rebuild_bundle".into());}
    }
    let mut plan=plan.clone();
    plan["candidate"]=json!(candidate);plan["baselineCandidate"]=json!(baseline);
    plan["executable"]=json!(target);plan["baseline"]=json!(root.join("archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe"));
    plan["sourceSha256"]=json!(current.as_ref().map(|v|digest(v)));
    plan["changed"]=json!(current.as_deref()!=Some(bytes.as_slice()));
    Ok(plan)
}
