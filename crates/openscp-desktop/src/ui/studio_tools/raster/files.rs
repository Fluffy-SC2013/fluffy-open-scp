//! Standalone rasterIO: keep RGBA masks unpremultiplied and independent of
//! display colors. Temporary package handles are reacquired by path for each IO.
use super::*;
use base64::engine::general_purpose::STANDARD;
use paint::Art;
use serde_json::Value;
use service::raster_edit;
use sign::Recipe;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Png,
    Package,
    Atlas,
}
fn require(ok: bool, l: Locale) -> Result<(), CommandError> {
    if ok {
        Ok(())
    } else {
        Err(support::invalid(l.t(
            "Raster 文档格式、尺寸或通道数据无效。",
            "Invalid raster format, dimensions or channel data.",
        )))
    }
}
fn valid(size: [u32; 2]) -> bool {
    size.iter().all(|n| (1..=4096).contains(n))
}
fn reverse(data: &mut [u8], w: u32) {
    let stride = w as usize * 4;
    let h = data.len() / stride;
    for y in 0..h / 2 {
        let (a, b) = data.split_at_mut((h - 1 - y) * stride);
        a[y * stride..(y + 1) * stride].swap_with_slice(&mut b[..stride])
    }
}
pub fn color(c: [u8; 4]) -> u32 {
    u32::from_be_bytes([0, c[0], c[1], c[2]])
}
fn linear(c: u32) -> [f32; 4] {
    let [_, r, g, b] = c.to_be_bytes();
    let convert = |v: u8| {
        let f = v as f32 / 255.;
        0.5 * if f <= 0.04045 {
            f / 12.92
        } else {
            ((f + 0.055) / 1.055).powf(2.4)
        }
    };
    [convert(r), convert(g), convert(b), 0.]
}
fn parse_hex(v: &Value) -> Option<u32> {
    let s = v.as_str()?.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    hex(s)
}
fn raw(art: &Art) -> Vec<u8> {
    if art.profile != 0 || art.base.is_none() {
        return art.pixels.clone();
    }
    art.export()
}
pub fn schema(art: &Art, mips: bool) -> Value {
    schema_with_pixels(art, &art.style, &raw(art), mips)
}

pub(super) fn schema_with_pixels(
    art: &Art,
    style: &paint::Style,
    pixels: &[u8],
    mips: bool,
) -> Value {
    let mut out = snapshot(art.profile, style.name.clone(), art.size, pixels, mips);
    for key in ["decal", "sampling", "lot", "source"] {
        if let Some(custom) = style.meta.get(key) {
            if let (Some(base), Some(fields)) = (out[key].as_object_mut(), custom.as_object()) {
                base.extend(fields.clone())
            } else {
                out[key] = custom.clone()
            }
        }
    }
    out["sampling"]["generateMips"] = json!(mips);
    if art.profile != 0 {
        let decal = &mut out["decal"];
        decal["layers"] = json!(style.layers);
        decal["colors"] = json!(style.colors.map(|c| format!("#{c:06x}")));
        if let Some(r) = &style.recipe {
            decal["generator"] = json!(r)
        }
        if art.profile == 1 {
            decal["sign"] = json!({"effect":if style.marquee{"marquee"}else{"steady"},"axis":if style.vertical{"vertical"}else{"horizontal"},"speed":style.speed as f32/10.})
        }
    } else {
        for (i, c) in style.colors.iter().enumerate() {
            let [_, r, g, b] = c.to_be_bytes();
            let tile = out["lot"]["colors"][i][3].as_u64().unwrap_or(0);
            out["lot"]["colors"][i] = json!([r, g, b, tile])
        }
    }
    out
}
pub(super) fn unpack(mut v: Value, l: Locale) -> Result<Art, CommandError> {
    require(
        v["format"] == "openscp.raster"
            && v["schema_version"] == 1
            && v["image"]["encoding"] == "rgba8-base64"
            && v["sampling"]["generateMips"].is_boolean()
            && v["sampling"]["metersPerPixel"]
                .as_f64()
                .is_some_and(|n| n > 0.),
        l,
    )?;
    let profile = PROFILES
        .iter()
        .position(|s| v["profile"] == *s)
        .ok_or_else(|| {
            support::invalid(l.t("不支持此 Raster 用途。", "Unsupported raster purpose."))
        })?;
    let img = v["image"].take();
    let size: [u32; 2] =
        serde_json::from_value(json!([img["width"], img["height"]])).map_err(support::invalid)?;
    require(valid(size), l)?;
    let pixels = STANDARD
        .decode(img["data"].as_str().unwrap_or(""))
        .map_err(support::invalid)?;
    require(pixels.len() == size[0] as usize * size[1] as usize * 4, l)?;
    let mut a = Art::new(profile, size, pixels);
    a.style.name = v["name"].as_str().unwrap_or("").to_owned();
    require(!a.style.name.trim().is_empty(), l)?;
    let colors: [[u8; 4]; 4] =
        serde_json::from_value(v["lot"]["colors"].clone()).map_err(support::invalid)?;
    require(
        colors.iter().all(|c| c[3] < 16) && v["lot"]["baseTile"].as_u64().unwrap_or(8) < 16,
        l,
    )?;
    for (key, count, min, max) in [
        ("borderWidths", 4, 0., 0.5),
        ("borderPatternIndices", 4, 0., 15.),
        ("colorHeights", 4, -1e30, 1e30),
        ("borderHeights", 4, -1e30, 1e30),
        ("size", 2, f64::MIN_POSITIVE, 1e30),
        ("tilePeriod", 2, f64::MIN_POSITIVE, 1e30),
    ] {
        if !v["lot"][key].is_null() {
            require(
                v["lot"][key].as_array().is_some_and(|xs| {
                    xs.len() == count
                        && xs
                            .iter()
                            .all(|n| n.as_f64().is_some_and(|v| v >= min && v <= max))
                }),
                l,
            )?
        }
    }
    let lot = &v["lot"];
    for key in ["slots", "outlineSlots"] {
        require(
            lot[key].is_null() || serde_json::from_value::<[bool; 4]>(lot[key].clone()).is_ok(),
            l,
        )?;
    }
    require(
        lot["borderColors"].is_null()
            || serde_json::from_value::<[[u8; 3]; 4]>(lot["borderColors"].clone()).is_ok(),
        l,
    )?;
    require(
        lot["borderPatternIndices"].is_null()
            || serde_json::from_value::<[u8; 4]>(lot["borderPatternIndices"].clone()).is_ok(),
        l,
    )?;
    require(
        lot["baseTile"].is_null() || lot["baseTile"].as_u64().is_some_and(|n| n < 16),
        l,
    )?;
    // Package IDs are leases valid in the originating process only.
    // Preserve the TGI but require re-binding to the current catalogue.
    let valid_tgi = |tgi: &Value| {
        ["typeId", "group", "instance"]
            .iter()
            .all(|key| tgi[*key].as_u64().is_some_and(|v| v <= u32::MAX as u64))
    };
    for pointer in ["/source", "/lot/target", "/decal/atlas"] {
        if let Some(source) = v.pointer_mut(pointer).filter(|s| !s.is_null()) {
            require(
                source["name"].is_string()
                    && (source["tgi"].is_null() || valid_tgi(&source["tgi"])),
                l,
            )?;
            if let Some(fields) = source.as_object_mut() {
                fields.remove("packageId");
            }
        }
    }
    let d = &v["decal"];
    require(
        (d["entryTgi"].is_null() || valid_tgi(&d["entryTgi"]))
            && (profile != 0 || d["layers"].is_null())
            && (profile == 1 || d["sign"].is_null()),
        l,
    )?;
    require(
        d["aspectRatio"].as_f64().is_some_and(|n| n > 0.)
            && d["entryId"].is_string()
            && d["replaceInstance"].is_string()
            && d["colors"]
                .as_array()
                .is_some_and(|xs| xs.len() == 4 && xs.iter().all(|x| parse_hex(x).is_some())),
        l,
    )?;
    if profile == 0 {
        a.style.colors = colors.map(color)
    } else {
        a.style.colors = std::array::from_fn(|i| parse_hex(&d["colors"][i]).unwrap());
        if !d["layers"].is_null() {
            a.style.layers =
                serde_json::from_value(d["layers"].clone()).map_err(support::invalid)?
        }
        if !d["generator"].is_null() {
            let r: Recipe =
                serde_json::from_value(d["generator"].clone()).map_err(support::invalid)?;
            require(r.valid() && size == r.size(), l)?;
            a.style.recipe = Some(r);
        }
        if !d["sign"].is_null() {
            let s = &d["sign"];
            let speed = s["speed"].as_f64().unwrap_or(0.);
            require(
                profile == 1
                    && (s["axis"] == "horizontal" || s["axis"] == "vertical")
                    && (s["effect"] == "steady" || s["effect"] == "marquee")
                    && (0.1..=2.).contains(&speed),
                l,
            )?;
            a.style.marquee = s["effect"] == "marquee";
            a.style.vertical = s["axis"] == "vertical";
            a.style.speed = (speed * 10.).round() as u8;
        }
    }
    a.style.meta = v;
    a.saved = a.revision;
    Ok(a)
}
pub fn import(path: &Path, profile: usize, l: Locale) -> Result<Art, CommandError> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        let reader = std::fs::File::open(path).map_err(support::invalid)?;
        return unpack(
            serde_json::from_reader(std::io::BufReader::new(reader)).map_err(support::invalid)?,
            l,
        );
    }
    let reader = image::ImageReader::open(path).map_err(support::invalid)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    let mut reader = reader.with_guessed_format().map_err(support::invalid)?;
    reader.limits(limits);
    let image = reader.decode().map_err(support::invalid)?.into_rgba8();
    let mut a = Art::new(profile, [image.width(), image.height()], image.into_raw());
    if profile == 0 {
        reverse(&mut a.pixels, a.size[0])
    }
    a.style.name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Ok(a)
}
pub fn entry(
    app: &Services,
    directory: String,
    mut source: Source,
    profile: usize,
    l: Locale,
) -> Result<Art, CommandError> {
    scope::acquire(app, directory, false, |scope| {
        let id = |path: &str| {
            scope
                .packages
                .iter()
                .find(|v| v.path == path)
                .map(|p| p.package_id)
                .ok_or_else(|| support::invalid("package.notFound"))
        };
        let owner_id = id(&source.owner_path)?;
        let lookup = source.path.is_empty() && source.entry_index.is_some();
        let read = |package_id| {
            app.block_on(service::raster_catalog::read_raster_source(
                &app.state,
                package_id,
                source.tgi.clone(),
                false,
            ))
        };
        let (package_id, data) = if lookup {
            let mut files = scope.packages.iter().collect::<Vec<_>>();
            files.sort_by_key(|f| f.package_id != owner_id);
            let (file, data) = files
                .into_iter()
                .find_map(|f| read(f.package_id).ok().map(|data| (f, data)))
                .ok_or_else(|| {
                    support::invalid(l.t(
                        "已打开的包中找不到条目关联的 Raster。",
                        "The referenced raster was not found in the opened packages.",
                    ))
                })?;
            source.path = file.path.clone();
            (file.package_id, data)
        } else {
            let package_id = id(&source.path)?;
            (package_id, read(package_id)?)
        };
        let v = serde_json::to_value(data).map_err(support::invalid)?;
        let size: [u32; 2] =
            serde_json::from_value(json!([v["width"], v["height"]])).map_err(support::invalid)?;
        require(valid(size), l)?;
        let mut pixels = STANDARD
            .decode(v["rgbaBase64"].as_str().unwrap_or(""))
            .map_err(support::invalid)?;
        require(pixels.len() == size[0] as usize * size[1] as usize * 4, l)?;
        if profile == 0 {
            reverse(&mut pixels, size[0])
        }
        let mut art = Art::new(profile, size, pixels);
        let style = &mut art.style;
        let owner = json!({"name":tgi(&source.owner),"tgi":source.owner,"packageId":owner_id});
        style.name = tgi(&source.tgi);
        if profile == 0 {
            let lot = app.block_on(package::read_lot_editor_session(
                &app.state,
                package::LotEditorSessionRequest {
                    package_id: owner_id,
                    tgi: source.owner.clone(),
                },
            ))?;
            if !lot.lot_colors_authored.iter().any(|&x| x) {
                return Err(support::invalid(l.t(
                    "该 Lot 未配置地面材质。",
                    "This Lot has no authored surface materials.",
                )));
            }
            style.name = format!("Lot 0x{:x}", source.owner.instance);
            style.colors = lot.lot_colors.map(color);
            style.meta["lot"] = json!({"colors":lot.lot_colors,"baseTile":lot.lot_base_tile,"size":lot.lot_size,"tilePeriod":lot.lot_tile_period,"target":owner,
 "borderColors":lot.lot_border_colors,"borderWidths":lot.lot_border_widths,"borderPatternIndices":lot.lot_border_pattern_indices,"colorHeights":lot.lot_color_heights,"borderHeights":lot.lot_border_heights});
            art.touched = vec![0; (size[0] * size[1]) as usize];
            art.base = Some(std::mem::replace(
                &mut art.pixels,
                vec![0; (size[0] * size[1] * 4) as usize],
            ));
        } else if let Some(index) = source.entry_index {
            let request = serde_json::from_value(json!({"packageId":owner_id,"tgi":source.owner}))
                .map_err(support::invalid)?;
            let dict = app.block_on(package::read_decal_dictionary(&app.state, request))?;
            let item = dict
                .entries
                .iter()
                .find(|item| item.index == index)
                .ok_or_else(|| support::invalid("resource.notFound"))?;
            let entry = item
                .id
                .as_ref()
                .ok_or_else(|| support::invalid("resource.notFound"))?;
            if lookup
                && (entry.instance.to_string() != source.key
                    || !item.raster.as_ref().is_some_and(|r| {
                        r.instance == source.tgi.instance
                            && r.group == source.tgi.group
                            && (if r.type_id == 0 {
                                0x2f4e681c
                            } else {
                                r.type_id
                            }) == source.tgi.type_id
                    }))
            {
                return Err(support::invalid(l.t(
                    "贴花字典已更新，请重新选择图集。",
                    "The decal dictionary changed. Reselect the atlas.",
                )));
            }
            style.name = format!("Decal 0x{:x}", entry.instance);
            let instance = if profile == 1 {
                format!("0x{:x}", entry.instance)
            } else {
                String::new()
            };
            style.meta["decal"] = json!({"atlas":owner,"entryId":instance,"replaceInstance":instance,"aspectRatio":item.aspect_ratio.unwrap_or(size[0]as f32/size[1]as f32)});
            if profile == 1 {
                style.meta["decal"]["entryTgi"] = json!(entry)
            }
            style.colors = item.colors_rgba8.unwrap_or([[255; 4]; 4]).map(color);
        }
        style.meta["source"] = json!({"name":style.name,"packageId":package_id,"tgi":source.tgi});
        art.source_path = Some(source.path);
        art.owner_path = Some(source.owner_path);
        art.saved = art.revision;
        Ok(art)
    })
}

fn resource(ty: u32) -> Value {
    json!({"typeId":ty,"group":0,"instance":(uuid::Uuid::new_v4().as_u128() as u32).max(1)})
}
pub fn save(
    app: &Services,
    path: PathBuf,
    kind: Format,
    mut data: Value,
    owner: Option<String>,
    directory: String,
    l: Locale,
) -> Result<(), CommandError> {
    let [w, h]: [u32; 2] =
        serde_json::from_value(json!([data["image"]["width"], data["image"]["height"]]))
            .map_err(support::invalid)?;
    if kind == Format::Json {
        return std::fs::write(path, serde_json::to_vec(&data).map_err(support::invalid)?)
            .map_err(support::invalid);
    }
    let mut rgba = STANDARD
        .decode(data["image"]["data"].as_str().unwrap_or(""))
        .map_err(support::invalid)?;
    let profile = data["profile"].as_str().unwrap_or("").to_owned();
    if profile == "lot-mask" {
        if kind == Format::Png {
            reverse(&mut rgba, w)
        } else {
            rgba = openscp_project::lot::edges(&rgba, w as usize, &data["lot"])
        }
    } else {
        for i in 0..4 {
            if data["decal"]["layers"][i]["visible"] == false {
                for c in rgba.iter_mut().skip(i).step_by(4) {
                    *c = 0
                }
            }
        }
    }
    if kind == Format::Png {
        return image::save_buffer_with_format(
            path,
            &rgba,
            w,
            h,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(support::invalid);
    }
    if !overlay_destination(&path) {
        return Err(support::invalid(l.t(
            "请另存为游戏数据目录外的新 .package 文件。",
            "Save a new .package file outside SimCityData.",
        )));
    }
    require(data["decal"]["sign"]["effect"] != "marquee", l)?;
    let mips = data["sampling"]["generateMips"] == true;
    if profile == "lot-mask" {
        reverse(&mut rgba, w);
        let lot = &data["lot"];
        let req=serde_json::from_value(json!({"width":w,"height":h,"rgbaBase64":STANDARD.encode(&rgba),"generateMips":mips,
 "rasterTgi":resource(RASTER),"lotTgi":resource(0x00b1b104),"outputPath":path,"lotSize":lot["size"],
 "colors":lot["colors"],"baseTile":lot["baseTile"],"borderColors":lot["borderColors"],"borderPatternIndices":lot["borderPatternIndices"],
 "borderWidths":lot["borderWidths"],"colorHeights":lot["colorHeights"],"borderHeights":lot["borderHeights"]})).map_err(support::invalid)?;
        app.block_on(raster_edit::create_lot_overlay(req))?;
        return Ok(());
    }
    if kind == Format::Atlas {
        let d = &mut data["decal"];
        let parse = |s: &Value| -> Result<Option<u32>, CommandError> {
            let text = s.as_str().unwrap_or("");
            if text.trim().is_empty() {
                Ok(None)
            } else {
                hex(text).map(Some).ok_or_else(|| {
                    support::invalid(l.t(
                        "条目 ID 须为 1 至 8 位十六进制数。",
                        "Use 1–8 hex digits for the entry ID.",
                    ))
                })
            }
        };
        let replace = parse(&d["replaceInstance"])?;
        let id = replace.or(parse(&d["entryId"])?);
        let mut entry = resource(0);
        if let Some(instance) = id {
            entry["instance"] = json!(instance)
        }
        for key in ["typeId", "group"] {
            if let Some(v) = d["entryTgi"][key].as_u64() {
                entry[key] = json!(v)
            }
        }
        let colors: [[_; 4]; 4] =
            std::array::from_fn(|i| linear(parse_hex(&d["colors"][i]).unwrap_or(0xffffff)));
        return scope::acquire(app, directory, false, |scope| {
            let alias = scope
                .packages
                .iter()
                .find(|p| Some(&p.path) == owner.as_ref())
                .ok_or_else(|| {
                    support::invalid(l.t("请先选择贴花图集。", "Choose a decal atlas first."))
                })?;
            let req=serde_json::from_value(json!({"width":w,"height":h,"rgbaBase64":STANDARD.encode(&rgba),"generateMips":mips,"rasterTgi":resource(RASTER),"outputPath":path,
 "atlas":{"packageId":alias.package_id,"tgi":d["atlas"]["tgi"]},"entryId":entry,"aspectRatio":d["aspectRatio"],"colors":colors,
 "replaceInstance":replace,"expectedMaterialInstance":if profile=="decal-graffiti"{0xe5390a98u32}else{0x73684efcu32}})).map_err(support::invalid)?;
            app.block_on(raster_edit::register_decal_entry(&app.state, req))?;
            Ok(())
        });
    }
    let tgi: package::TgiDto = serde_json::from_value(if data["source"]["tgi"].is_object() {
        data["source"]["tgi"].clone()
    } else {
        resource(RASTER)
    })
    .map_err(support::invalid)?;
    require(tgi.type_id == RASTER, l)?;
    save_raster_pixels(
        None,
        RasterOverlay {
            width: w,
            height: h,
            rgba: &rgba,
            tgi,
            generate_mips: mips,
            companion_property: None,
            output_path: path.display().to_string(),
        },
    )?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::{Art, Locale, Recipe, reverse, schema, unpack};
    #[test]
    fn raster_schema_preserves_hidden_channels_and_animation() {
        let mut art = Art::sign(Recipe::parse(0, "ORBIT HOTEL", 2076, 0).unwrap(), 1);
        art.style.layers[2].visible = false;
        art.style.layers[3].locked = true;
        art.style.marquee = true;
        art.style.speed = 14;
        let json = schema(&art, true);
        let result = unpack(json.clone(), Locale(false)).unwrap();
        assert_eq!(result.pixels, art.pixels);
        assert_eq!(result.style.layers, art.style.layers);
        assert_eq!(result.style.recipe, art.style.recipe);
        assert!(result.style.marquee);
        assert_eq!(result.style.speed, 14);
        let mut rebound = json.clone();
        rebound["decal"]["atlas"] = serde_json::json!({"name":"atlas","packageId":77,"tgi":{"typeId":1,"group":2,"instance":3}});
        let rebound = unpack(rebound, Locale(false)).unwrap();
        assert!(
            rebound.style.meta["decal"]["atlas"]
                .get("packageId")
                .is_none()
        );
        assert_eq!(rebound.style.meta["decal"]["atlas"]["tgi"]["instance"], 3);
        let mut broken = json;
        broken["image"]["width"] = 0.into();
        assert!(unpack(broken, Locale(true)).is_err());
    }
    #[test]
    fn decal_motifs_round_trip_in_both_materials_and_reject_bad_options() {
        use super::sign::decal;
        for profile in [1, 2] {
            for mode in decal::CLASSIC..decal::CLASSIC + decal::TITLES.len() {
                let mut r = Recipe::parse(mode, decal::title(mode), u32::MAX, 5).unwrap();
                r.options = decal::Options {
                    direction: 2,
                    detail: 0,
                };
                let mut art = Art::sign(r.clone(), profile);
                art.style.marquee = profile == 1;
                let json = schema(&art, true);
                let result = unpack(json.clone(), Locale(true)).unwrap();
                assert_eq!(result.profile, profile);
                assert_eq!(result.style.colors, r.colors());
                assert_eq!(result.style.marquee, profile == 1);
                assert!(result.export() == r.generate());
                assert_eq!(result.style.recipe, Some(r));
                let mut bad = json;
                bad["decal"]["generator"]["options"]["detail"] = 3.into();
                assert!(unpack(bad, Locale(false)).is_err());
            }
        }
        let old = Art::sign(Recipe::parse(0, "ORBIT HOTEL", 2076, 0).unwrap(), 1);
        assert!(
            schema(&old, true)["decal"]["generator"]
                .get("options")
                .is_none()
        );
    }

    #[test]
    fn raster_lot_orientation_is_reversible() {
        let mut bytes = (0..24u8).collect::<Vec<_>>();
        let original = bytes.clone();
        reverse(&mut bytes, 2);
        assert_eq!(bytes[0], 16);
        reverse(&mut bytes, 2);
        assert_eq!(bytes, original);
    }
}
