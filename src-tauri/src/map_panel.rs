//! 地图开发面板：区域枚举 + 彩色俯视渲染。仅预览用途；
//! 未来在渲染缓冲上叠加多层资源视图与笔刷能力。
//! ED 网格已确认为全游戏共享布局（region_map::SHARED_ED_GRID），
//! 无需按区域求解/缓存。
use base64::Engine as _;
use serde::Serialize;

use sc_properties::{region_map, region_write};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionSummaryDto {
    pub group: String,
    pub display_name: Option<String>,
    pub display_name_en: Option<String>,
    pub numeric_id: String,
    pub plot_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceLayerDto {
    /// 资源 kind（coal/ore/oil/...）。
    pub kind: String,
    /// RGBA PNG（裁剪框 1/2 尺寸，前端拉伸到裁剪框显示）。
    pub png_base64: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionRenderDto {
    pub png_base64: String,
    pub width: u32,
    pub height: u32,
    pub origin_world: (f32, f32),
    pub meters_per_pixel: f32,
    pub water_plane: i32,
    pub desert: bool,
    pub display_name: Option<String>,
    pub display_name_en: Option<String>,
    pub plot_count: usize,
    /// 城市地块中心——**PNG 像素坐标**（前端零换算直接绘制）。
    pub plots: Vec<(f32, f32)>,
    /// 资源画刷：目标 map 名 + 各 stamp **PNG 像素坐标**。
    pub brushes: Vec<(String, Vec<(f32, f32)>)>,
    /// 资源分布图层（游戏数据视图同款等值线色带）。
    pub resource_layers: Vec<ResourceLayerDto>,
}

#[cfg_attr(tauri_host, tauri::command)]
pub fn map_panel_list_regions(package_path: String) -> Result<Vec<RegionSummaryDto>, String> {
    let package =
        dbpf::Package::open(std::path::PathBuf::from(&package_path)).map_err(|e| e.to_string())?;
    // 真名链：区域模板 join → 注册表 → zh locale（旁包缺失时回退内置表）
    let parent = std::path::Path::new(&package_path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let sibling = |name: &str| dbpf::Package::open(parent.join(name)).ok();
    let ep1 = sibling("SimCityDataEP1.package");
    let game = sibling("SimCity_Game.package");
    let locale = dbpf::Package::open(parent.join("Locale").join("zh-tw").join("Data.package")).ok();
    Ok(sc_properties::region_3d::region_list_named(
        &package,
        ep1.as_ref(),
        game.as_ref(),
        locale.as_ref(),
    )
    .into_iter()
    .map(|r| RegionSummaryDto {
        group: format!("{:08X}", r.group),
        display_name: r.display_name,
        display_name_en: r.display_name_en,
        numeric_id: r.numeric_id,
        plot_count: r.plot_count,
    })
    .collect())
}

#[cfg_attr(tauri_host, tauri::command)]
pub fn map_panel_render_region(
    package_path: String,
    group: String,
) -> Result<RegionRenderDto, String> {
    let group =
        u32::from_str_radix(group.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
    let package =
        dbpf::Package::open(std::path::PathBuf::from(&package_path)).map_err(|e| e.to_string())?;

    let out = region_map::render_region_png(&package, group, None).map_err(|e| e.to_string())?;
    // 世界坐标 → PNG 像素：前端零换算直接绘制（避免 originWorld 断链导致整体偏移）。
    // metersPerPixel = 米/像素，故除。
    let to_px = |(wx, wy): (f32, f32)| -> (f32, f32) {
        (
            (wx - out.origin_world.0) / out.meters_per_pixel,
            (wy - out.origin_world.1) / out.meters_per_pixel,
        )
    };
    let plots = out.plots.iter().copied().map(to_px).collect();
    let brushes = out
        .brushes
        .iter()
        .map(|(name, stamps)| {
            (
                name.clone(),
                stamps.iter().copied().map(to_px).collect::<Vec<_>>(),
            )
        })
        .collect();
    let resource_layers = out
        .resource_layers
        .iter()
        .map(|(kind, png)| ResourceLayerDto {
            kind: kind.clone(),
            png_base64: base64::engine::general_purpose::STANDARD.encode(png),
        })
        .collect();
    Ok(RegionRenderDto {
        png_base64: base64::engine::general_purpose::STANDARD.encode(&out.png),
        width: out.width,
        height: out.height,
        origin_world: out.origin_world,
        meters_per_pixel: out.meters_per_pixel,
        water_plane: out.water_plane,
        desert: out.desert,
        display_name: out.display_name,
        display_name_en: out.display_name_en,
        plot_count: out.plots.len(),
        plots,
        brushes,
        resource_layers,
    })
}

/// 3D 预览数据。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Region3DDto {
    /// 高度 PNG（RGBA：R=raw 高 8 位、G=低 8 位，无损 16-bit 编码）。
    pub height_png_base64: String,
    /// 生态 PNG（RGBA：R=土壤、G=森林、B=地下水、A=255）。
    pub ground_png_base64: String,
    pub terrain_textures: std::collections::HashMap<String, String>,
    pub water_foam_png_base64: Option<String>,
    pub water_params: Option<sc_properties::region_3d::RegionWaterParams>,
    pub forest_models: Vec<sc_properties::map_assets::MapModel>,
    pub static_layers: Option<sc_properties::region_bootstrap::StaticLayers>,
    pub static_status: String,
    pub static_error: Option<String>,
    pub road_assets: Option<sc_properties::map_assets::RoadAssets>,
    pub size: u32,
    pub meters_per_pixel: f32,
    pub origin_world: (f32, f32),
    pub water_z: f32,
    pub height_div: f32,
    pub height_bias: f32,
    pub desert: bool,
    pub biome: &'static str,
    pub display_name: Option<String>,
    pub display_name_en: Option<String>,
    pub plots: Vec<sc_properties::region_3d::Region3DPlot>,
    /// 资源画刷清单（目标 map 名 + stamp 世界坐标）。
    pub brushes: Vec<(String, Vec<(f32, f32)>)>,
}

/// 区域 3D 数据（高度场 + 地面场 + 地块名 + 伟工位）。
/// 自动探测旁包：同目录 SimCityDataEP1.package / SimCity_Game.package /
/// Locale/zh-tw/Data.package（缺失时名字链与伟工位降级）。
#[cfg_attr(tauri_host, tauri::command)]
pub fn map_panel_region_3d(package_path: String, group: String) -> Result<Region3DDto, String> {
    let group =
        u32::from_str_radix(group.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
    let package =
        dbpf::Package::open(std::path::PathBuf::from(&package_path)).map_err(|e| e.to_string())?;
    let parent = std::path::Path::new(&package_path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let sibling =
        |name: &str| -> Option<dbpf::Package> { dbpf::Package::open(parent.join(name)).ok() };
    let ep1 = sibling("SimCityDataEP1.package");
    let game = sibling("SimCity_Game.package");
    let locale = parent.join("Locale").join("zh-tw").join("Data.package");
    let locale = dbpf::Package::open(locale).ok();
    let mut out = sc_properties::region_3d::region_3d(
        &package,
        group,
        ep1.as_ref(),
        game.as_ref(),
        locale.as_ref(),
    )
    .map_err(|e| e.to_string())?;
    // Localized introduction prose is optional; do not invent translations.
    let english = dbpf::Package::open(parent.join("Locale/en-us/Data.package")).ok();
    if let (Some(game), Some(english)) = (game.as_ref(), english.as_ref()) {
        let entries = sc_properties::region_city::registry(game, locale.as_ref(), Some(english));
        for plot in &mut out.plots {
            if let Some(info) = &mut plot.info {
                if let Ok(id) = u32::from_str_radix(&info.name_entry, 16) {
                    if let Some(entry) = entries.get(&id) {
                        *info = entry.clone();
                    }
                }
            }
        }
    }
    let graphics = sibling("SimCity_Graphics.package");
    let app = sibling("SimCity_App.package");
    let (static_layers, static_status, static_error) = match ep1.as_ref() {
        Some(ep1) => match sc_properties::region_bootstrap::load(&package, ep1, group) {
            Ok(mut layers) => {
                sc_map::artwork_routes::resolve_city_avenues(&mut layers);
                (Some(layers), "ready".to_string(), None)
            }
            Err(error) => (None, "invalid".to_string(), Some(error)),
        },
        None => (None, "missing".to_string(), None),
    };
    let road_assets = static_layers.as_ref().and_then(|layers| {
        let game = game.as_ref()?;
        let ids: std::collections::BTreeSet<_> = layers
            .sources
            .iter()
            .flat_map(|s| s.curves.iter().map(|c| c.entry_id))
            .collect();
        let textures: Vec<_> = [graphics.as_ref(), app.as_ref(), ep1.as_ref()]
            .into_iter()
            .flatten()
            .collect();
        let mut roads = sc_properties::map_assets::road_assets(
            game,
            &textures,
            &ids.into_iter().collect::<Vec<_>>(),
        );
        sc_properties::map_assets::append_road_instances(
            &mut roads,
            game,
            &textures,
            &layers.regional_units,
        );
        Some(roads)
    });
    let cubemap = sc_properties::region_3d::region_terrain_cubemap(&package, group);
    let biome = sc_map::authored_environment::Biome::ALL.into_iter()
        .find(|preset| Some(preset.diffuse_cubemap()) == cubemap)
        .unwrap_or(if out.desert {
            sc_map::authored_environment::Biome::Desert
        } else {
            sc_map::authored_environment::Biome::Temperate
        });
    Ok(Region3DDto {
        forest_models: graphics
            .as_ref()
            .map(|gfx| {
                sc_properties::region_3d::region_tree_model_ids(&package, group)
                    .map(|ids| sc_properties::map_assets::forest_models_for_ids(gfx, &ids))
                    .filter(|models| !models.is_empty())
                    .unwrap_or_else(|| sc_properties::map_assets::forest_models_for_ids(gfx, &biome.tree_model_ids()))
            })
            .unwrap_or_default(),
        static_layers,
        static_status,
        static_error,
        road_assets,
        water_params: sc_properties::region_3d::region_water_params(&package, group),
        water_foam_png_base64: app
            .as_ref()
            .and_then(water_foam_png)
            .map(|png| base64::engine::general_purpose::STANDARD.encode(png)),
        terrain_textures: app
            .as_ref()
            .map(|app_pkg| {
                sc_properties::region_3d::region_terrain_detail_pngs(&package, group, app_pkg)
            })
            .unwrap_or_default()
            .into_iter()
            .map(|(name, png)| (name, base64::engine::general_purpose::STANDARD.encode(png)))
            .collect(),
        height_png_base64: base64::engine::general_purpose::STANDARD.encode(&out.height_png),
        ground_png_base64: base64::engine::general_purpose::STANDARD.encode(&out.ground_png),
        size: out.size,
        meters_per_pixel: out.meters_per_pixel,
        origin_world: out.origin_world,
        water_z: out.water_z,
        height_div: out.height_div,
        height_bias: out.height_bias,
        desert: biome.is_desert(),
        biome: biome.as_str(),
        display_name: out.display_name,
        display_name_en: out.display_name_en,
        plots: out.plots,
        brushes: out.brushes,
    })
}

/// cWaterTextureSet::Init binds beach_foam (FNV-1 A8EAF18E), group zero.
/// Water height/normal/choppy textures are generated by the runtime FFT.
pub(crate) fn water_foam_png(package: &dbpf::Package) -> Option<Vec<u8>> {
    let entry = package
        .entries()
        .iter()
        .find(|e| e.id.type_id == 0x2F4E_681B && e.id.group == 0 && e.id.instance == 0xA8EA_F18E)?;
    let bytes = package.read(entry).ok()?;
    let file = rw4::Rw4File::parse(&bytes).ok()?;
    let section = file
        .sections_of_type(rw4::SectionType::TEXTURE)
        .next()?
        .number;
    let texture = file.decode_texture(&bytes, section).ok()?;
    let image = image::RgbaImage::from_raw(
        u32::from(texture.width),
        u32::from(texture.height),
        texture.decode_top_mip_rgba().ok()?,
    )?;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// 高度图写回结果。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeightmapWriteDto {
    pub entry_count: usize,
    pub size_bytes: usize,
    pub out_path: String,
    /// 输入高度场边长（恒 4096）。
    pub region_px: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainEditDto {
    height_png_base64: Option<String>,
    entry_count: usize,
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn map_panel_apply_terrain(
    package_path: String,
    group: String,
    strokes: Vec<sc_properties::terrain_brush::TerrainStroke>,
    out_path: Option<String>,
) -> Result<TerrainEditDto, String> {
    crate::host::spawn_blocking(move || {
        let group =
            u32::from_str_radix(group.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
        let source = std::path::Path::new(&package_path);
        let package = dbpf::Package::open(source).map_err(|e| e.to_string())?;
        let original = region_write::read_region_field(&package, group)?;
        let edited = sc_properties::terrain_brush::apply_strokes(&original, &strokes)?;
        if let Some(path) = out_path {
            let output = std::path::Path::new(&path);
            if output.exists() || output.extension().and_then(|ext| ext.to_str()) != Some("package")
            {
                return Err("choose a new .package path".into());
            }
            let (bytes, entry_count) =
                region_write::build_local_heightmap_overlay(&package, group, &original, &edited)?;
            if entry_count != 0 {
                crate::atomic_fs::write_atomic(output, &bytes, false).map_err(|e| e.to_string())?;
            }
            return Ok(TerrainEditDto {
                height_png_base64: None,
                entry_count,
            });
        }

        let span = sc_properties::region_3d::region_visible_size(&package, group);
        let offset = ((16384.0 - span / 2.0) / 8.0) as usize;
        let size = (span / 16.0) as u32;
        let width = region_write::REGION_FIELD_PX;
        let png = image::RgbaImage::from_fn(size, size, |x, y| {
            let index = (offset + y as usize * 2) * width + offset + x as usize * 2;
            let raw = ([index, index + 1, index + width, index + width + 1]
                .into_iter()
                .map(|i| u32::from(edited[i]))
                .sum::<u32>()
                / 4) as u16;
            let [high, low] = raw.to_be_bytes();
            image::Rgba([high, low, 0, 255])
        });
        let mut buffer = std::io::Cursor::new(Vec::new());
        png.write_to(&mut buffer, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        use base64::Engine;
        Ok(TerrainEditDto {
            height_png_base64: Some(
                base64::engine::general_purpose::STANDARD.encode(buffer.into_inner()),
            ),
            entry_count: 0,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 高度图回写（map-workbench E1 / priorities P0-1）。
///
/// 输入 16-bit 灰度 PNG（4096²；像素值 = 高度 raw 值，raw = (z+1024)×32，
/// 1 px = 8 m；8-bit PNG 会被升位，精度受限，导入 UI 应优先 16-bit），
/// 经 341-tile 金字塔重排（复用源包各 tile 原始 20 B 头）生成未压缩
/// overlay 包并原子落盘。同步命令，耗时约亚秒级（与 render_region 同量级）。
#[cfg_attr(tauri_host, tauri::command)]
pub fn map_panel_write_heightmap(
    package_path: String,
    group: String,
    heights_png_path: String,
    out_path: String,
) -> Result<HeightmapWriteDto, String> {
    let group =
        u32::from_str_radix(group.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
    let package =
        dbpf::Package::open(std::path::PathBuf::from(&package_path)).map_err(|e| e.to_string())?;
    let img = image::open(&heights_png_path).map_err(|e| format!("读取高度图 PNG 失败：{e}"))?;
    let (width, height) = (img.width(), img.height());
    if width != region_write::REGION_FIELD_PX as u32
        || height != region_write::REGION_FIELD_PX as u32
    {
        return Err(format!("高度图尺寸 {width}×{height} ≠ 4096×4096"));
    }
    let heights = img.into_luma16().into_raw();
    let bytes = region_write::build_heightmap_overlay(&package, group, &heights)?;
    let size_bytes = bytes.len();
    if let Some(parent) = std::path::Path::new(&out_path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    crate::atomic_fs::write_atomic(std::path::Path::new(&out_path), &bytes, true)
        .map_err(|e| e.to_string())?;
    Ok(HeightmapWriteDto {
        entry_count: region_write::TILES_PER_REGION,
        size_bytes,
        out_path,
        region_px: region_write::REGION_FIELD_PX as u32,
    })
}

#[cfg(test)]
mod ecology_preview_tests {
    #[test]
    fn native_desolation_preview_uses_desert_textures_and_flora() {
        let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else { return; };
        let root = std::path::PathBuf::from(source);
        let preview = super::map_panel_region_3d(
            root.join("SimCity_RegionTerrain1.package").to_string_lossy().into_owned(),
            "DD1935B6".into(),
        ).unwrap();
        assert_eq!(preview.biome, "desert");
        let avenue = sc_map::artwork_routes::HIGH_AVENUE;
        let sources = &preview.static_layers.as_ref().unwrap().sources;
        let region = sources.iter().find(|s| s.site == "0").unwrap();
        assert_eq!(region.curves.iter().filter(|c| c.entry_id == avenue).count(), 13);
        let roads = preview.road_assets.as_ref().unwrap();
        assert!(!roads.ribbons[&avenue].is_empty());
        assert!(!roads.sweeps[&avenue].is_empty());
        assert!(preview.desert);
        let graphics = dbpf::Package::open(root.join("SimCity_Graphics.package")).unwrap();
        let models = sc_properties::map_assets::forest_models_for_ids(
            &graphics, &sc_map::authored_environment::Biome::Desert.tree_model_ids());
        assert!(!models.is_empty());
        assert_eq!(preview.forest_models.iter().map(|m| m.id).collect::<Vec<_>>(),
            models.iter().map(|m| m.id).collect::<Vec<_>>());
        let app = dbpf::Package::open(root.join("SimCity_App.package")).unwrap();
        let faces = sc_properties::region_3d::terrain_cubemap_pngs(
            &app, sc_map::authored_environment::Biome::Desert.diffuse_cubemap()).unwrap();
        assert_eq!(preview.terrain_textures.len(), 4);
        use base64::Engine;
        for (slot, png) in faces {
            assert_eq!(preview.terrain_textures[&slot], base64::engine::general_purpose::STANDARD.encode(png));
        }
    }
}

#[cfg(test)]
mod native_ecology_capture {
    #[test]
    fn capture_native_ecology_previews() {
        let Ok(output) = std::env::var("OPENSCP_NATIVE_PREVIEW_OUTPUT") else { return; };
        let source = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        for (name, group, biome) in [
            ("temperate", "C2A9C48F", "temperate"), ("coastal", "A0B60DDE", "coastal"),
            ("tropical", "936ECB37", "tropical"), ("desert", "DD1935B6", "desert"),
            ("delta", "9E9B1FF0", "delta"),
        ] {
            let group_id = u32::from_str_radix(group, 16).unwrap();
            let path = ["SimCity_RegionTerrain0.package", "SimCity_RegionTerrain1.package"].into_iter()
                .map(|n| source.join(n)).find(|p| dbpf::Package::open(p).unwrap().entries().iter()
                    .any(|e| e.id.group == group_id)).unwrap();
            let dto = super::map_panel_region_3d(path.to_string_lossy().into_owned(), group.into()).unwrap();
            assert_eq!(dto.biome, biome);
            assert_eq!(dto.terrain_textures.len(), 4);
            assert!(!dto.forest_models.is_empty());
            std::fs::write(std::path::Path::new(&output).join(format!("{name}.json")), serde_json::to_vec(&dto).unwrap()).unwrap();
            println!("captured {name}: {group}");
        }
    }
}

#[cfg(test)]
mod plateau_acceptance {
    #[test]
    fn near_flat_wave_road_profile_becomes_level_and_cliffs_stay_exact() {
        let n=128; let raw=sc_map::native_height::RAW_PER_METER;
        let mut h=vec![0u16;n*n];
        for y in 0..n {for x in 0..n {
            let z=if x<88 {-800. + (x as f64/5.).sin()*0.8+(y as f64/7.).sin()*0.3}
                else {-800.+(x-88) as f64*5.};
            h[y*n+x]=sc_map::native_height::from_world(z).unwrap();
        }}
        let before=h.clone();
        sc_map::plateaus::level_near_flat(&mut h,n,1024.,-870.,raw);
        let road=&h[64*n+16..64*n+64];
        assert!(road.iter().all(|v|*v==road[0]), "road interior must have zero undulation");
        for y in 0..n {for x in 104..n {assert_eq!(h[y*n+x],before[y*n+x]);}}
        let once=h.clone();
        sc_map::plateaus::level_near_flat(&mut h,n,1024.,-870.,raw);
        assert!(h[64*n+16..64*n+64].iter().all(|v|*v==once[64*n+16]));
        let mut sea=vec![sc_map::native_height::from_world(-871.).unwrap();n*n];let original=sea.clone();
        sc_map::plateaus::level_near_flat(&mut sea,n,1024.,-870.,raw);assert_eq!(sea,original);
    }
}
