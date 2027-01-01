#[cfg(not(tauri_host))]
#[path = "../../crates/openscp-app/src/native_render.rs"]
pub mod native_render;
#[cfg(not(tauri_host))]
#[path = "../../crates/openscp-app/src/viewer_lot_states.rs"]
pub mod viewer_lot_states;

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

use dbpf::{IndexEntry, Package, ResourceId};
use sc_store::{EventInput, PackageInput};
use serde::{Deserialize, Serialize};
use serde_json::json;
use crate::host::{AppHandle, State};
#[cfg(tauri_host)]
use tauri::Emitter;

use crate::activity::{ACTIVITY_EVENT, AppState, CommandError};
use crate::media_tools::{self, MediaTools, ToolError};

pub const RESOURCE_PAGE_DEFAULT_LIMIT: usize = 100;
pub const RESOURCE_PAGE_MAX_LIMIT: usize = 1_000;
pub const RESOURCE_BYTES_MAX: usize = 4 * 1024;
pub const RESOURCE_DATA_MAX: u64 = 32 * 1024 * 1024;
pub const RESOURCE_DECOMPRESSED_MAX: u64 = 256 * 1024 * 1024;
pub const PROPERTY_PATCH_MAX: usize = 256;
pub const PROPERTY_OVERLAY_MAX: u64 = 64 * 1024 * 1024;
const PROPERTY_RESOURCE_TYPE: u32 = sc_properties::PROPERTY_RESOURCE_TYPE;
pub const EXPORT_PROGRESS_EVENT: &str = "export:progress";
pub const MAX_OPEN_PACKAGES: usize = 64;
pub const MAX_EXPORT_JOBS: usize = 128;

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct RegistryKey {
    main: PathBuf,
    user: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportStatus {
    pub job_id: u64,
    pub phase: String,
    pub output_path: String,
    pub error: Option<String>,
}

use crate::locale_service::CachedLocale;

#[derive(Debug)]
pub struct PackageManager {
    next_package_id: AtomicU64,
    next_job_id: AtomicU64,
    packages: Mutex<HashMap<u64, Arc<Package>>>,
    editor_packages: Mutex<HashMap<u64, Arc<Package>>>,
    registries: Mutex<HashMap<RegistryKey, Arc<sc_registry::Registry>>>,
    jobs: Mutex<HashMap<u64, ExportStatus>>,
    #[cfg(not(tauri_host))]
    viewer_lots: viewer_lot_states::Cache,
    /// 游戏 Locale/<lang>/Data.package 的字符串表缓存（语义预览卡 text 解析），
    /// 键 = 包路径。Locale 包 16MB/362 表，避免每次预览重建。
    pub(crate) locale_cache: Mutex<HashMap<PathBuf, CachedLocale>>,
}

impl PackageManager {
    /// Read-only preview scope: reuse open handles and add local dependencies
    /// without registering sidebar packages or consuming the global pool.
    pub(crate) fn preview_scope(&self, dependencies: Vec<Package>) -> Result<Self, PackageError> {
        let scope = Self::new();
        {
            let mut scoped = scope.packages.lock().map_err(|_| PackageError::StatePoisoned)?;
            for (id, package) in self.all_packages_with_ids()? {
                scoped.insert(id, package);
            }
            let mut next = scoped.keys().copied().max().unwrap_or(0) + 1;
            for package in dependencies {
                scoped.insert(next, Arc::new(package));
                next += 1;
            }
            scope.next_package_id.store(next, Ordering::Relaxed);
        }
        Ok(scope)
    }

    pub fn new() -> Self {
        Self {
            next_package_id: AtomicU64::new(1),
            next_job_id: AtomicU64::new(1),
            packages: Mutex::new(HashMap::new()),
            editor_packages: Mutex::new(HashMap::new()),
            registries: Mutex::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()),
            #[cfg(not(tauri_host))]
            viewer_lots: viewer_lot_states::Cache::default(),
            locale_cache: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn insert(&self, package: Package) -> Result<(u64, Arc<Package>), PackageError> {
        let identity = fs::canonicalize(package.path()).unwrap_or_else(|_| package.path().to_path_buf());
        let mut packages = self
            .packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?;
        // Opening one file repeatedly must reuse its identity, including calls
        // racing from model restoration and library loading.
        if let Some((id, existing)) = packages.iter().find(|(_, existing)| {
            fs::canonicalize(existing.path()).unwrap_or_else(|_| existing.path().to_path_buf()) == identity
        }) {
            return Ok((*id, Arc::clone(existing)));
        }
        if packages.len() >= MAX_OPEN_PACKAGES {
            return Err(PackageError::PackageLimitExceeded(MAX_OPEN_PACKAGES));
        }
        let id = self.next_package_id.fetch_add(1, Ordering::Relaxed);
        if id == 0 {
            return Err(PackageError::InvalidArgument(
                "package id space exhausted".into(),
            ));
        }
        let package = Arc::new(package);
        packages.insert(id, Arc::clone(&package));
        Ok((id, package))
    }

    pub(crate) fn close(&self, id: u64) -> Result<(), PackageError> {
        self.packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?
            .remove(&id)
            .map(|_| ())
            .ok_or(PackageError::PackageNotFound(id))
    }

    pub(crate) fn get(&self, id: u64) -> Result<Arc<Package>, PackageError> {
        if let Some(package) = self
            .packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?
            .get(&id)
            .cloned()
        {
            return Ok(package);
        }
        self.editor_packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?
            .get(&id)
            .cloned()
            .ok_or(PackageError::PackageNotFound(id))
    }

    /// Page-owned identity. Explorer deduplication never adopts these IDs.
    pub(crate) fn acquire_editor_package(
        &self,
        path: &Path,
    ) -> Result<(u64, Arc<Package>), PackageError> {
        let canonical = fs::canonicalize(path)?;
        let existing = self
            .all_packages()?
            .into_iter()
            .find(|p| p.path() == canonical);
        let package = match existing {
            Some(p) => p,
            None => Arc::new(Package::open(&canonical)?),
        };
        let mut entries = self
            .editor_packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?;
        if entries.len() >= MAX_OPEN_PACKAGES {
            return Err(PackageError::PackageLimitExceeded(MAX_OPEN_PACKAGES));
        }
        let id = self.next_package_id.fetch_add(1, Ordering::Relaxed);
        entries.insert(id, Arc::clone(&package));
        Ok((id, package))
    }

    pub(crate) fn release_editor_package(&self, id: u64) -> Result<(), PackageError> {
        self.editor_packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?
            .remove(&id);
        Ok(())
    }

    /// Internal preview dependencies share the existing canonical package handle.
    pub(crate) fn open_reusable(&self, path: &Path) -> Result<u64, PackageError> {
        let canonical = fs::canonicalize(path)?;
        let mut packages = self
            .packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?;
        if let Some((&id, _)) = packages
            .iter()
            .find(|(_, package)| package.path() == canonical)
        {
            return Ok(id);
        }
        if packages.len() >= MAX_OPEN_PACKAGES {
            return Err(PackageError::PackageLimitExceeded(MAX_OPEN_PACKAGES));
        }
        let package = Arc::new(Package::open(&canonical)?);
        let id = self.next_package_id.fetch_add(1, Ordering::Relaxed);
        if id == 0 {
            return Err(PackageError::InvalidArgument(
                "package id space exhausted".into(),
            ));
        }
        packages.insert(id, package);
        Ok(id)
    }

    /// 所有已打开包的快照（跨包资源查找用，如 LotMask）。
    fn all_packages(&self) -> Result<Vec<Arc<Package>>, PackageError> {
        Ok(self
            .all_packages_with_ids()?
            .into_iter()
            .map(|(_, package)| package)
            .collect())
    }

    pub(crate) fn is_path_open(&self, path: &Path) -> bool {
        let Ok(canonical) = fs::canonicalize(path) else {
            return false;
        };
        self.all_packages()
            .map(|entries| entries.iter().any(|p| p.path() == canonical))
            .unwrap_or(false)
    }

    pub(crate) fn all_packages_with_ids(&self) -> Result<Vec<(u64, Arc<Package>)>, PackageError> {
        let mut result: Vec<_> = self
            .packages
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?
            .iter()
            .map(|(id, package)| (*id, Arc::clone(package)))
            .collect();
        result.extend(
            self.editor_packages
                .lock()
                .map_err(|_| PackageError::StatePoisoned)?
                .iter()
                .map(|(id, package)| (*id, Arc::clone(package))),
        );
        Ok(result)
    }

    fn next_job_id(&self) -> Result<u64, PackageError> {
        let id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        if id == 0 {
            return Err(PackageError::InvalidArgument(
                "export job id space exhausted".into(),
            ));
        }
        Ok(id)
    }

    fn reserve_job(&self, output_path: String) -> Result<u64, PackageError> {
        let id = self.next_job_id()?;
        let mut jobs = self.jobs.lock().map_err(|_| PackageError::StatePoisoned)?;
        if jobs.len() >= MAX_EXPORT_JOBS {
            return Err(PackageError::JobLimitExceeded(MAX_EXPORT_JOBS));
        }
        jobs.insert(
            id,
            ExportStatus {
                job_id: id,
                phase: "queued".into(),
                output_path,
                error: None,
            },
        );
        Ok(id)
    }

    fn update_job(&self, id: u64, phase: &str, error: Option<String>) -> Result<(), PackageError> {
        let mut jobs = self.jobs.lock().map_err(|_| PackageError::StatePoisoned)?;
        let job = jobs.get_mut(&id).ok_or(PackageError::JobNotFound(id))?;
        job.phase = phase.into();
        job.error = error;
        Ok(())
    }

    fn job(&self, id: u64) -> Result<ExportStatus, PackageError> {
        self.jobs
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?
            .get(&id)
            .cloned()
            .ok_or(PackageError::JobNotFound(id))
    }

    fn registry(
        &self,
        main_path: &str,
        user_path: Option<&str>,
    ) -> Result<Arc<sc_registry::Registry>, PackageError> {
        let key = RegistryKey {
            main: fs::canonicalize(main_path)?,
            user: user_path.map(fs::canonicalize).transpose()?,
        };
        let mut registries = self
            .registries
            .lock()
            .map_err(|_| PackageError::StatePoisoned)?;
        if let Some(registry) = registries.get(&key) {
            return Ok(Arc::clone(registry));
        }
        let registry = match &key.user {
            Some(user) => sc_registry::Registry::open_with_user(&key.main, user),
            None => sc_registry::Registry::open(&key.main),
        }?;
        let registry = Arc::new(registry);
        registries.insert(key, Arc::clone(&registry));
        Ok(registry)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TgiDto {
    pub type_id: u32,
    pub group: u32,
    pub instance: u32,
}

impl From<ResourceId> for TgiDto {
    fn from(id: ResourceId) -> Self {
        Self {
            type_id: id.type_id,
            group: id.group,
            instance: id.instance,
        }
    }
}

impl From<TgiDto> for ResourceId {
    fn from(id: TgiDto) -> Self {
        Self {
            type_id: id.type_id,
            group: id.group,
            instance: id.instance,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSummary {
    pub package_id: u64,
    pub path: String,
    pub size: u64,
    pub kind: String,
    pub major_version: i32,
    pub minor_version: i32,
    pub entry_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSummary {
    pub tgi: TgiDto,
    pub offset: u64,
    pub stored_size: u64,
    pub decompressed_size: u64,
    pub compressed: bool,
    /// property 资源的语义子类型（sc-properties::semantic 判定，单一真源）。
    /// 非 property 或解析失败时为 None。
    #[serde(default)]
    pub semantic: Option<SemanticTagDto>,
}

impl From<&IndexEntry> for ResourceSummary {
    fn from(entry: &IndexEntry) -> Self {
        Self {
            tgi: entry.id.into(),
            offset: entry.offset,
            stored_size: entry.stored_len(),
            decompressed_size: u64::from(entry.decompressed_size),
            compressed: entry.compressed,
            semantic: None,
        }
    }
}

/// property 语义子类型的对外 DTO：id 与 `PropertySemantic` 的 serde
/// kebab-case 一致，标签由后端下发（前端按 locale 选用，避免两份映射表漂移）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticTagDto {
    pub id: String,
    pub label_zh: String,
    pub label_en: String,
}

impl From<sc_properties::PropertySemantic> for SemanticTagDto {
    fn from(semantic: sc_properties::PropertySemantic) -> Self {
        let id = serde_json::to_value(&semantic)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        Self {
            id,
            label_zh: semantic.label_zh().to_owned(),
            label_en: semantic.label_en().to_owned(),
        }
    }
}

/// 列表行的语义 tag 计算：group 低 16 位已归属的家族直接查表（不读文件）；
/// 无归属（Other 桶，含随机 group 副本/画笔模板）才解析内容做结构判定。
fn resource_semantic(package: &Package, entry: &IndexEntry) -> Option<SemanticTagDto> {
    if entry.id.type_id != sc_properties::PROPERTY_RESOURCE_TYPE {
        return None;
    }
    let by_group = sc_properties::property_semantic_by_group(entry.id.group);
    if by_group != sc_properties::PropertySemantic::Other {
        return Some(by_group.into());
    }
    let data = package.read(entry).ok()?;
    let file = sc_properties::PropertyFile::parse(&data).ok()?;
    Some(sc_properties::property_semantic(&file, entry.id.group).into())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeCount {
    pub type_id: u32,
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePage {
    pub items: Vec<ResourceSummary>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub type_counts: Vec<TypeCount>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPackageResponse {
    pub package: PackageSummary,
    pub resources: ResourcePage,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPackageRequest {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListResourcesRequest {
    pub package_id: u64,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub filter: Option<String>,
    pub type_id: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadResourceBytesRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    pub offset: u64,
    pub length: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadResourceDataRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
}

/// property 预览请求：额外携带 UI 语言（映射游戏 Locale 目录，解析卡片文案）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPropertyPreviewRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    /// BCP-47 风格语言标签（如 "zh-CN"/"en-US"）；缺省按英文。
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceData {
    pub total_length: u64,
    pub data_base64: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyPatchRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    pub patches: Vec<PropertyPatch>,
    pub output_path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum PropertyPatchValue {
    Bool(bool),
    Int32(i32),
    UInt32(u32),
    Float(f32),
    String8(String),
    String16(String),
    Key {
        instance: u32,
        type_id: u32,
        group: u32,
    },
    Text {
        table_id: u32,
        instance_id: u32,
    },
    Vector2([f32; 2]),
    Vector3([f32; 3]),
    ColorRgb {
        r: f32,
        g: f32,
        b: f32,
    },
    Vector4([f32; 4]),
    ColorRgba {
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    },
    Transform(sc_properties::Transform),
    BoundingBox {
        min: [f32; 3],
        max: [f32; 3],
    },
    Array(Vec<PropertyPatchValue>),
    Empty,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyPatch {
    pub hash: u32,
    pub value: PropertyPatchValue,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyPatchResult {
    pub output_path: String,
    pub tgi: TgiDto,
    pub changed_hashes: Vec<u32>,
    pub property_bytes: u64,
    pub overlay_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LotEditorSessionRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RasterPreviewRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    /// 预览视图（对齐原 SCP 的 Display Channel）：quantized（默认）/ composite /
    /// r / g / b / a。
    #[serde(default)]
    pub channel: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RasterPreviewData {
    pub raster_type: u32,
    pub width: u32,
    pub height: u32,
    pub mip_count: u32,
    pub pixel_size: u32,
    pub pixel_format: u32,
    /// 实际渲染所用的视图，供前端按通道缓存。
    pub channel: String,
    /// pixFmt 21（D3DFMT_A8R8G8B8，未压缩）可解码为 PNG；压缩变体仅元数据。
    pub decodable: bool,
    pub png_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotEditorSession {
    pub tgi: TgiDto,
    /// Audio declarations and source provenance returned with building source parsing.
    pub audio_bindings: Vec<sc_audio::references::Binding>,
    pub audio_sources: Option<crate::audio_native::discovery::DiscoveryReport>,
    pub asset_name: Option<String>,
    /// 完整属性字典（解析产物）。**不序列化**——前端 TS 类型与消费面均无此
    /// 字段，逐响应白抬 JSON 体积（大 property 数十字节→数百 KB 的纯税）。
    /// 保留在结构体中供 Rust 侧测试/未来命令拆分使用。
    #[serde(skip_serializing)]
    pub document: sc_properties::LotEditorDocument,
    pub model_available: bool,
    /// LOD1 模型 TGI（camelCase 拷贝，前端无需触碰 document 内部结构）。
    pub model_key: Option<TgiDto>,
    /// LOD1~LOD4 模型资源位置（跨包解析；None = 该级缺失）。
    pub model_lods: Vec<Option<LodModelRef>>,
    /// Lot 地面尺寸（LotSize 0x0CCB7FC8，camelize 拷贝）。
    pub lot_size: Option<[f32; 2]>,
    /// 地面贴图周期 `0x0CCB7FD0`（米/格）：引擎用世界坐标除以它得到平铺 UV
    /// （`frac(pos/period)`），平铺次数 = `LotSize / period`（非整数）。缺省 8.0。
    pub lot_tile_period: Option<[f32; 2]>,
    /// LotPlacementTransform（0x0DB7FB17）行主序 12 floats；地面矩形需取其逆。
    pub lot_placement: Option<[f32; 12]>,
    /// LotMask 四色量化地面图 PNG（LotColor1-4 着色，服务端解码）。
    pub lot_mask_png: Option<String>,
    /// LotMask 原始通道权重图。**未压缩 RGBA 字节流的 base64**（宽高同
    /// lot_mask_png；A 字节 = LC4 权重本体）。不走 PNG+canvas：canvas 预乘
    /// alpha 会按 A 等比压缩/清零 RGB（A=LC4 权重 → LC4 低处 LC1-3 全毁，
    /// 2026-09-13 消防局精细满地变绿的根因），前端用 atob 直接构造 ImageData。
    pub lot_mask_raw_rgba: Option<String>,
    /// 默认渲染的地表反照率 PNG：引擎 generic_lot 口径（阈值瀑布 + 通道平色
    /// /边框带平色，未覆盖区铺底图格整格拉伸）。
    pub lot_albedo_png: Option<String>,
    /// "Lot Textures" 地表共享纹理（DXT5 解码 PNG）；None = 缺失或解码失败。
    pub lot_surface_png: Option<String>,
    /// 全局共享法线图集（s15 `lotNormalSampler`，RW4 `0x60E7805D` 解码 PNG）：
    /// 逐 lot 相同，标准切线空间（平坦 = RGB(128,128,255)）。主区格号 =
    /// `LotColor.A`、边框带格号 = `LotBorderColor.A`，按 0x0CCB7FD0 周期平铺，
    /// 是图案质感（方格/砂砾起伏）的来源。
    pub lot_normal_atlas_png: Option<String>,
    /// The native package viewer caches by source RW4 bytes. Never serialize
    /// these in the editor contract or replace the source material slots.
    #[cfg(not(tauri_host))]
    #[serde(skip)]
    pub viewer_atlases: Option<ViewerAtlases>,
    /// 精细渲染贴花纹理（decal 单元按 ID 解析 atlas 条目并四色解码），
    /// 与 units 中 category+index 对应。
    pub decal_textures: Vec<DecalUnitTextureDto>,
    /// LotColor1-4 的 RGBA（A = **图案/法线图集格号** 0-15，非漫反射格；
    /// 两套图集平行同索引，博客 §2）。
    pub lot_colors: [[u8; 4]; 4],
    /// LotColor1-4 是否实际存在于 property（false = 黑/红/绿/蓝回退——
    /// 引擎同款回退调色板，渲染按平色参与）。
    pub lot_colors_authored: [bool; 4],
    /// LotBorderColor1-4（0xD7AF042-45）的 sRGB RGB——mask 渐变带
    /// （0.5±borderWidth）的描边平色。缺失通道回退浅灰。
    pub lot_border_colors: [[u8; 3]; 4],
    /// borderWidth1-4（0xD7AF046-49，float）——逐通道边框带半宽；
    /// 全 0 = 无边框（0.5±0 带为空集）。
    pub lot_border_widths: [f32; 4],
    /// Authored lot relief: color and border heights (generic_lot normal pass).
    pub lot_color_heights: [f32; 4],
    pub lot_border_heights: [f32; 4],
    /// 边框带图案索引（LotBorderColor.A，0-15）——边框带法线图案格号。
    pub lot_border_pattern_indices: [u8; 4],
    /// 底图格索引（三级来源：0x0CCB7FD6 → 0x0CCB7FD2/FD3 推导 → 默认 8）。
    pub lot_base_tile: u8,
    /// LotOverlayBoxOffset（0x0CCB7FC9）：地面 quad 中心覆盖值；
    /// None = 引擎回退到 lot 单元锚点包围盒中心。
    pub lot_overlay_box_offset: Option<[f32; 2]>,
    /// Source and candidate frames, checked against the mesh after loading the LOD.
    #[cfg(not(tauri_host))]
    #[serde(skip)]
    pub viewer_lot_check: Option<viewer_lot_states::Check>,
    /// Model Bounding Box（0x00F9EFBA）的 xy 中心（模型空间）——地面 quad
    /// 中心 = placement 变换后的该点（引擎 FUN_008ba1c0/FUN_007e2260）；
    /// None = 无属性，回退原点。
    pub lot_model_bbox_center: Option<[f32; 2]>,
    /// 由属性字典装配的 Unit 列表（灯光/效果/贴花/道具槽/路径点/生成器）。
    pub units: Vec<sc_properties::LotUnit>,
    /// `0x0CAA6841` 的 Int32 对（路径点区间）。
    pub path_pairs: Vec<i32>,
    /// 后端耗时拆分（毫秒）：parse+units+LOD 解析 / PNG 解码与反照率合成 /
    /// 总计——用于把前端 texture_compose span 拆成「后端 vs IPC/JSON」归属。
    #[serde(default)]
    pub backend_ms: Option<BackendTiming>,
    /// 破洞贴花的假内景光参数（0x0DA76A05/06 scalar）：[光强因子, 半径因子]。
    /// 引擎 decalInteriorMap：lightScale = x*16+1、invRadius = y*4；缺失 None。
    #[serde(default)]
    pub decal_light: Option<[f32; 2]>,
    pub diagnostics: Vec<String>,
}

/// 后端阶段耗时（毫秒），见 `LotEditorSession::backend_ms`。
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendTiming {
    pub parse_ms: f64,
    pub bake_ms: f64,
    pub total_ms: f64,
}

/// 单级 LOD 模型的资源位置（跨包解析结果）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LodModelRef {
    pub package_id: u64,
    pub tgi: TgiDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceBytes {
    pub package_id: u64,
    pub tgi: TgiDto,
    pub offset: u64,
    pub total_length: u64,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveNameRequest {
    pub tgi: TgiDto,
    pub main_registry_path: String,
    pub user_registry_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveNamesRequest {
    pub package_id: u64,
    pub tgis: Vec<TgiDto>,
}

/// PE 精细渲染二进制容器魔数："LOTM"（小端字节序）。
///
/// v4 布局：`magic | version | mesh_count`，每 mesh `u32 len + GLB`
/// （COLOR_0 调色板烘焙 + TEXCOORD_1.x=materialIndex/255）；`material_count`，
/// 每材质 6 张 `u32 len + PNG`（base/normal/rough/ao/tintRaw/palette）+
/// `u32 params_len + f32[] + u32 param_cols`（slot0 参数表）；每 mesh
/// `u32 material_index + u8 uv_kind(0无/1贴图/2tint)`。解析见 `three-gltf.ts`。
pub const LOT_MODEL_PAYLOAD_MAGIC: u32 = 0x4D54_4F4C;

/// 单个网格 GLB 的体积上限（异常模型防御）。作者 Building40 路线必须把
/// 全部材质组保留在一个完整网格中；88k 顶点的希望大厦已超过旧 8MB 上限。
/// 64MiB 能覆盖当前真实样本，同时仍拒绝失控输入；不得为迎合上限拆网格。
const MESH_GLB_MAX_BYTES: usize = 64 * 1024 * 1024;

/// 文本预览全量字节上限（虚拟滚动渲染下超大文本的内存护栏）。
const TEXT_PREVIEW_MAX_BYTES: usize = 8 * 1024 * 1024;

/// 文本预览：全量原始字节（`crate::host::Binary` 通道，避免 JSON 数字数组
/// 膨胀）；由前端做字符集判定（严格 UTF-8 → BOM → 宽松解码 + 二进制段标记）
/// 与虚拟滚动渲染。超出上限截断，`totalLength` 由前端对比得出。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_resource_text(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<crate::host::Binary, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let bytes = read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, _package, _manager, _store| {
            let take = data.len().min(TEXT_PREVIEW_MAX_BYTES);
            Ok(data[..take].to_vec())
        },
    )
    .await?;
    Ok(crate::host::binary(bytes))
}

/// 文本预览单段字节上限（分段动态加载：首段由预览管线给出，后续段由
/// read_resource_text_range 按需拉取）。
pub(crate) const TEXT_PREVIEW_CHUNK_MAX: u32 = 2 * 1024 * 1024;

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_resource_text_range(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
    offset: u64,
    length: u32,
) -> Result<crate::host::Binary, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let bytes = read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, _package, _manager, _store| {
            let start = (offset as usize).min(data.len());
            let end = (start + length as usize).min(data.len());
            Ok(data[start..end].to_vec())
        },
    )
    .await?;
    Ok(crate::host::binary(bytes))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LotModelMeshesRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedResourceName {
    pub tgi: TgiDto,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NameResolution {
    pub tgi: TgiDto,
    pub type_name: String,
    pub group_name: String,
    pub instance_name: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Raw,
    Obj,
    Glb,
    Png,
    Jpg,
    Gif,
    Tga,
    Dds,
    Wav,
    Mp3,
    Ogg,
    Flac,
    Vp6,
    Mp4,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    pub format: ExportFormat,
    pub output_path: String,
    pub media_id: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportAccepted {
    pub job_id: u64,
    pub output_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub job_id: u64,
    pub phase: String,
    pub completed: usize,
    pub total: usize,
    pub tgi: Option<TgiDto>,
    pub output_path: String,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum PackageError {
    #[error("package {0} was not found")]
    PackageNotFound(u64),
    #[error("resource {0} was not found in package")]
    ResourceNotFound(ResourceId),
    #[error("too many open packages (limit {0})")]
    PackageLimitExceeded(usize),
    #[error("export job {0} was not found")]
    JobNotFound(u64),
    #[error("too many export jobs (limit {0})")]
    JobLimitExceeded(usize),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("resource byte range is invalid")]
    InvalidRange,
    #[error("resource range exceeds the {0} byte limit")]
    LimitExceeded(usize),
    #[error("resource declares more than the {0} byte decompression limit")]
    DecompressionLimitExceeded(u64),
    #[error("generated export exceeds the {0} byte limit")]
    OutputLimitExceeded(u64),
    #[error("media tool was not found: {0}")]
    ToolNotFound(&'static str),
    #[error("media tool failed to start: {0}")]
    ToolSpawn(#[from] ToolError),
    #[error("media tool output is invalid: {0}")]
    InvalidMediaOutput(&'static str),
    #[error("output path already exists: {0}")]
    OutputExists(String),
    #[error("package state is unavailable")]
    StatePoisoned,
    #[error("dbpf error: {0}")]
    Dbpf(#[from] dbpf::Error),
    #[error("dbpf writer error: {0}")]
    Overlay(#[from] dbpf::WriterError),
    #[error("properties error: {0}")]
    Properties(#[from] sc_properties::Error),
    #[error("Wwise SoundBank error: {0}")]
    Wwise(#[from] crate::wwise::WwiseError),
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("registry error: {0}")]
    Registry(#[from] sc_registry::Error),
    #[error("rw4 error: {0}")]
    Rw4(#[from] rw4::Error),
    #[error("export format is not supported for this resource")]
    UnsupportedExport,
    #[error("exporter error: {0}")]
    Exporter(#[from] sc_exporter::Error),
    #[error("export io error: {0}")]
    Io(#[from] std::io::Error),
}

impl PackageError {
    fn code(&self) -> &'static str {
        match self {
            Self::PackageNotFound(_) | Self::ResourceNotFound(_) | Self::JobNotFound(_) => {
                "not_found"
            }
            Self::PackageLimitExceeded(_) | Self::JobLimitExceeded(_) => "limit_exceeded",
            Self::InvalidArgument(_) => "invalid_argument",
            Self::InvalidRange => "invalid_range",
            Self::LimitExceeded(_)
            | Self::DecompressionLimitExceeded(_)
            | Self::OutputLimitExceeded(_) => "limit_exceeded",
            Self::OutputExists(_) => "output_exists",
            Self::StatePoisoned => "internal_error",
            Self::Dbpf(_) => "corrupt_package",
            Self::Overlay(_) => "overlay_write_failed",
            Self::Properties(_) => "corrupt_resource",
            Self::Wwise(_) => "corrupt_resource",
            Self::Image(_) => "corrupt_resource",
            Self::Registry(_) => "registry",
            Self::Rw4(_) => "corrupt_resource",
            Self::UnsupportedExport => "unsupported",
            Self::Exporter(_) => "export_failed",
            Self::ToolNotFound(_) => "tool_not_found",
            Self::ToolSpawn(ToolError::Spawn { .. }) => "tool_spawn_failed",
            Self::ToolSpawn(ToolError::Failed { .. }) => "tool_failed",
            Self::ToolSpawn(ToolError::Timeout { .. }) => "tool_timeout",
            Self::ToolSpawn(ToolError::Wait { .. }) => "tool_failed",
            Self::InvalidMediaOutput(_) => "tool_output_invalid",
            Self::Io(_) => "io",
        }
    }
}

impl From<PackageError> for CommandError {
    fn from(error: PackageError) -> Self {
        CommandError::new(error.code(), error.to_string())
    }
}

fn page_limit(limit: Option<usize>) -> Result<usize, PackageError> {
    let limit = limit.unwrap_or(RESOURCE_PAGE_DEFAULT_LIMIT);
    if limit == 0 {
        return Err(PackageError::InvalidArgument(
            "limit must be greater than zero".into(),
        ));
    }
    if limit > RESOURCE_PAGE_MAX_LIMIT {
        return Err(PackageError::LimitExceeded(RESOURCE_PAGE_MAX_LIMIT));
    }
    Ok(limit)
}

fn package_summary(package_id: u64, package: &Package) -> Result<PackageSummary, PackageError> {
    let metadata = fs::metadata(package.path())?;
    let header = package.header();
    Ok(PackageSummary {
        package_id,
        path: package.path().to_string_lossy().into_owned(),
        size: metadata.len(),
        kind: format!("{:?}", header.kind),
        major_version: header.major_version,
        minor_version: header.minor_version,
        entry_count: package.entries().len(),
    })
}

fn resource_matches(entry: &IndexEntry, filter: &str) -> bool {
    let id = entry.id;
    let text = format!("{:08x}:{:08x}:{:08x}", id.type_id, id.group, id.instance);
    if text.contains(filter) {
        return true;
    }
    if id.type_id.to_string() == filter
        || id.group.to_string() == filter
        || id.instance.to_string() == filter
    {
        return true;
    }
    // TGI 搜索：接受 0x 前缀与任意分段（"0x2f4e681b"、"2f4e681b"、
    // "0x2f4e681b:0:1a2b"、十进制）；分段 hex 需匹配对应组件。
    let stripped = filter.trim_start_matches("0x");
    let parts: Vec<&str> = stripped.split(':').collect();
    let parse_part = |part: &str| u32::from_str_radix(part.trim_start_matches("0x"), 16).ok();
    match parts.as_slice() {
        [single] => {
            // 单值匹配任意分量（type / group / instance）
            parse_part(single).is_some_and(|v| v == id.type_id || v == id.group || v == id.instance)
        }
        [type_part, group_part] => {
            let (t, g) = (parse_part(type_part), parse_part(group_part));
            // 两段可解读为 (type,group) 或 (group,instance)
            (t.is_some_and(|v| v == id.type_id) && g.is_some_and(|v| v == id.group))
                || (t.is_some_and(|v| v == id.group) && g.is_some_and(|v| v == id.instance))
        }
        [type_part, group_part, instance_part] => {
            parse_part(type_part).is_some_and(|v| v == id.type_id)
                && parse_part(group_part).is_some_and(|v| v == id.group)
                && parse_part(instance_part).is_some_and(|v| v == id.instance)
        }
        _ => false,
    }
}

/// 语义名称搜索：registry Instances 官方名（如 GreatWorks_Arcology_01_01_N）。
/// filter 已由 normalized_filter 统一转小写，名称同样小写后做包含匹配。
fn resource_name_matches(
    registry: Option<&sc_registry::Registry>,
    instance: u32,
    filter: &str,
) -> bool {
    let Some(registry) = registry else {
        return false;
    };
    registry
        .instances()
        .get(&instance)
        .is_some_and(|record| record.name.to_ascii_lowercase().contains(filter))
}

fn normalized_filter(filter: Option<&str>) -> Result<Option<String>, PackageError> {
    let Some(filter) = filter else {
        return Ok(None);
    };
    let filter = filter.trim().to_ascii_lowercase();
    if filter.len() > 128 {
        return Err(PackageError::LimitExceeded(128));
    }
    Ok(Some(filter))
}

fn resource_page(
    package: &Package,
    offset: usize,
    limit: usize,
    filter: Option<&str>,
    type_filter: Option<u32>,
    type_counts: Vec<TypeCount>,
    registry: Option<&sc_registry::Registry>,
) -> Result<ResourcePage, PackageError> {
    let filter = normalized_filter(filter)?;
    let mut total = 0usize;
    let mut items = Vec::with_capacity(limit);
    for entry in package.entries() {
        if type_filter.is_some_and(|type_id| entry.id.type_id != type_id) {
            continue;
        }
        if filter.as_deref().is_some_and(|filter| {
            !resource_matches(entry, filter)
                && !resource_name_matches(registry, entry.id.instance, filter)
        }) {
            continue;
        }
        if total >= offset && items.len() < limit {
            let mut item = ResourceSummary::from(entry);
            item.semantic = resource_semantic(package, entry);
            items.push(item);
        }
        total = total
            .checked_add(1)
            .ok_or(PackageError::LimitExceeded(usize::MAX))?;
    }
    Ok(ResourcePage {
        items,
        total,
        offset,
        limit,
        type_counts,
    })
}

/// 已实证的类型语义名（二进制取证，2026-09-12）：优先于 s3db 注册表。
/// s3db 的官方名存在拼写错误（"Uken File (Property/Spore?)"）或无语义
/// （"Greyscale Map (16-bit)"），且不含 EP1 类型。
pub(crate) fn verified_type_name(type_id: u32) -> Option<&'static str> {
    Some(match type_id {
        // MaterialInfo, fragment tables, shader libraries and RenderScript
        // share this ID. The old registry's "C++ File" is misleading.
        0x0469_A3F7 => "Shader",
        0x0806_8AEB => "ER2 Binary Rule File",
        0x0806_8AEC => "ER2 Rule File",
        // 内容实证：游戏状态机脚本纯文本（官方 viewer=viewText）
        0x024A_0E52 => "State Script",
        // 官方注释：grey/color field maps (terrain)
        0x03E4_21EC => "Terrain Field Map (8-bit)",
        0x03E4_21ED => "Terrain Field Map (32-bit)",
        // 16-bit 大端 u16 单通道（channel_code=7，256² 高度图实证）
        0x03E4_21F0 => "Terrain Heightmap (16-bit)",
        // 与离线存档 .egb 解压载荷同魔数（62 2b 9c d7 @+4）＝EcoGame 状态
        // 快照（2026-09-12 存档取样实证，修正先前 ER2 误判）
        0x0806_8AED => "EcoGame State Data (gzip)",
        // EcoGame 状态伴随表（12 字节记录：序号 + 位模式字段）
        0x0806_8AEE => "EcoGame State Table",
        _ => return None,
    })
}

fn type_counts(package: &Package, registry: Option<&sc_registry::Registry>) -> Vec<TypeCount> {
    let mut counts = HashMap::new();
    for entry in package.entries() {
        *counts.entry(entry.id.type_id).or_insert(0usize) += 1;
    }
    let mut counts: Vec<(u32, usize)> = counts.into_iter().collect();
    counts.sort_by_key(|(type_id, _)| *type_id);
    counts
        .into_iter()
        .map(|(type_id, count)| TypeCount {
            type_id,
            name: verified_type_name(type_id)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    registry
                        .map(|registry| registry.type_name(type_id))
                        .unwrap_or_else(|| format!("{type_id:08X}"))
                }),
            count,
        })
        .collect()
}

fn emit_event(
    app: &AppHandle,
    store: &sc_store::Store,
    operation_id: Option<i64>,
    level: &str,
    topic: &str,
    message: &str,
    payload: serde_json::Value,
) {
    let input = EventInput {
        operation_id,
        level: level.into(),
        topic: topic.into(),
        message: message.into(),
        payload: Some(payload),
    };
    if let Ok(event) = store.append_event(&input) {
        let _ = app.emit(ACTIVITY_EVENT, &event);
    }
}

fn finish_operation(
    store: &sc_store::Store,
    operation_id: i64,
    status: &str,
    started: Instant,
    bytes_in: Option<i64>,
    bytes_out: Option<i64>,
    detail: Option<&serde_json::Value>,
) {
    let _ = store.finish_operation(
        operation_id,
        status,
        started.elapsed().as_millis() as i64,
        bytes_in,
        bytes_out,
        detail,
    );
}

fn read_resource(
    package: &Package,
    tgi: ResourceId,
    offset: u64,
    length: usize,
) -> Result<ResourceBytes, PackageError> {
    if length > RESOURCE_BYTES_MAX {
        return Err(PackageError::LimitExceeded(RESOURCE_BYTES_MAX));
    }
    let entry = package
        .entry(tgi)
        .ok_or(PackageError::ResourceNotFound(tgi))?;
    let total_length = if entry.compressed {
        u64::from(entry.decompressed_size)
    } else {
        entry.stored_len()
    };
    let end = offset
        .checked_add(length as u64)
        .ok_or(PackageError::InvalidRange)?;
    if end > total_length {
        return Err(PackageError::InvalidRange);
    }
    let bytes = if entry.compressed {
        if total_length > RESOURCE_DECOMPRESSED_MAX {
            return Err(PackageError::DecompressionLimitExceeded(
                RESOURCE_DECOMPRESSED_MAX,
            ));
        }
        package.read(entry)?[offset as usize..end as usize].to_vec()
    } else {
        package.read_raw(entry)?[offset as usize..end as usize].to_vec()
    };
    Ok(ResourceBytes {
        package_id: 0,
        tgi: tgi.into(),
        offset,
        total_length,
        bytes,
    })
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn open_package(
    state: State<'_, AppState>,
    request: OpenPackageRequest,
) -> Result<OpenPackageResponse, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    let bundled_registry = bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        let started = Instant::now();
        let operation_id = store
            .start_operation("package_open", &request.path, None)
            .map_err(CommandError::from)?;
        let path = PathBuf::from(&request.path);
        let result = (|| -> Result<OpenPackageResponse, PackageError> {
            let canonical = fs::canonicalize(path)?;
            let package = Package::open(&canonical)?;
            let mut summary = package_summary(0, &package)?;
            let counts = type_counts(
                &package,
                package_registry(&store, &manager, &package, bundled_registry.as_deref())
                    .as_deref(),
            );
            let page = resource_page(
                &package,
                0,
                RESOURCE_PAGE_DEFAULT_LIMIT,
                None,
                None,
                counts,
                None,
            )?;
            let (package_id, _) = manager.insert(package)?;
            summary.package_id = package_id;
            let _ = store.record_package_open(&PackageInput {
                path: summary.path.clone(),
                size: i64::try_from(summary.size).map_err(|_| {
                    PackageError::InvalidArgument("package size exceeds storage range".into())
                })?,
                entry_count: i64::try_from(summary.entry_count).map_err(|_| {
                    PackageError::InvalidArgument("entry count exceeds storage range".into())
                })?,
                version: i64::from(summary.major_version),
            });
            Ok(OpenPackageResponse {
                package: summary,
                resources: page,
            })
        })();
        match result {
            Ok(response) => {
                finish_operation(&store, operation_id, "success", started, None, None, None);
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "info",
                    "package",
                    "Package opened",
                    json!({"packageId": response.package.package_id}),
                );
                Ok(response)
            }
            Err(error) => {
                finish_operation(
                    &store,
                    operation_id,
                    "failed",
                    started,
                    None,
                    None,
                    Some(&json!({"error": error.to_string()})),
                );
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "error",
                    "package",
                    "Package open failed",
                    json!({"error": error.to_string()}),
                );
                Err(CommandError::from(error))
            }
        }
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn close_package(
    state: State<'_, AppState>,
    package_id: u64,
) -> Result<(), CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    crate::host::spawn_blocking(move || {
        let started = Instant::now();
        let operation_id = store
            .start_operation("package_close", &package_id.to_string(), None)
            .map_err(CommandError::from)?;
        match manager.close(package_id) {
            Ok(()) => {
                finish_operation(&store, operation_id, "success", started, None, None, None);
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "info",
                    "package",
                    "Package closed",
                    json!({"packageId": package_id}),
                );
                Ok(())
            }
            Err(error) => {
                finish_operation(
                    &store,
                    operation_id,
                    "failed",
                    started,
                    None,
                    None,
                    Some(&json!({"error": error.to_string()})),
                );
                Err(CommandError::from(error))
            }
        }
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn export_status(
    state: State<'_, AppState>,
    job_id: u64,
) -> Result<ExportStatus, CommandError> {
    state.packages.job(job_id).map_err(CommandError::from)
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn list_resources(
    state: State<'_, AppState>,
    request: ListResourcesRequest,
) -> Result<ResourcePage, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    let bundled_registry = bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        let started = Instant::now();
        let operation_id = store
            .start_operation("package_scan", &request.package_id.to_string(), None)
            .map_err(CommandError::from)?;
        let result = (|| -> Result<ResourcePage, PackageError> {
            let limit = page_limit(request.limit)?;
            let package = manager.get(request.package_id)?;
            let registry =
                package_registry(&store, &manager, &package, bundled_registry.as_deref());
            let counts = type_counts(&package, registry.as_deref());
            resource_page(
                &package,
                request.offset.unwrap_or(0),
                limit,
                request.filter.as_deref(),
                request.type_id,
                counts,
                registry.as_deref(),
            )
        })();
        match result {
            Ok(page) => {
                finish_operation(&store, operation_id, "success", started, None, None, None);
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "info",
                    "package",
                    "Resources listed",
                    json!({"packageId": request.package_id, "count": page.items.len()}),
                );
                Ok(page)
            }
            Err(error) => {
                finish_operation(
                    &store,
                    operation_id,
                    "failed",
                    started,
                    None,
                    None,
                    Some(&json!({"error": error.to_string()})),
                );
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "error",
                    "package",
                    "Resource listing failed",
                    json!({"error": error.to_string()}),
                );
                Err(CommandError::from(error))
            }
        }
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_resource_bytes(
    state: State<'_, AppState>,
    request: ReadResourceBytesRequest,
) -> Result<ResourceBytes, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    crate::host::spawn_blocking(move || {
        let tgi: ResourceId = request.tgi.clone().into();
        let started = Instant::now();
        let operation_id = store
            .start_operation(
                "resource_read",
                &format!("{}:{:?}", request.package_id, tgi),
                None,
            )
            .map_err(CommandError::from)?;
        let result = (|| -> Result<ResourceBytes, PackageError> {
            let package = manager.get(request.package_id)?;
            let entry = package
                .entry(tgi)
                .ok_or(PackageError::ResourceNotFound(tgi))?;
            let bytes_in = i64::try_from(entry.stored_len()).ok();
            let result = read_resource(&package, tgi, request.offset, request.length)?;
            let bytes_out = if entry.compressed {
                Some(i64::from(entry.decompressed_size))
            } else {
                i64::try_from(result.bytes.len()).ok()
            };
            let mut result = result;
            result.package_id = request.package_id;
            finish_operation(
                &store,
                operation_id,
                "success",
                started,
                bytes_in,
                bytes_out,
                None,
            );
            Ok(result)
        })();
        match result {
            Ok(result) => {
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "info",
                    "resource",
                    "Resource read",
                    json!({"packageId": result.package_id, "offset": result.offset, "length": result.bytes.len()}),
                );
                Ok(result)
            }
            Err(error) => {
                finish_operation(
                    &store,
                    operation_id,
                    "failed",
                    started,
                    None,
                    None,
                    Some(&json!({"error": error.to_string()})),
                );
                emit_event(
                    &app,
                    &store,
                    Some(operation_id),
                    "error",
                    "resource",
                    "Resource read failed",
                    json!({"error": error.to_string()}),
                );
                Err(CommandError::from(error))
            }
        }
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_resource_data(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<ResourceData, CommandError> {
    let manager = Arc::clone(&state.packages);
    crate::host::spawn_blocking(move || {
        let tgi: ResourceId = request.tgi.into();
        let package = manager
            .get(request.package_id)
            .map_err(CommandError::from)?;
        let entry = package
            .entry(tgi)
            .ok_or_else(|| CommandError::from(PackageError::ResourceNotFound(tgi)))?;
        if u64::from(entry.decompressed_size) > RESOURCE_DATA_MAX {
            return Err(CommandError::from(PackageError::LimitExceeded(
                RESOURCE_DATA_MAX as usize,
            )));
        }
        let data = package.read(entry).map_err(PackageError::Dbpf)?;
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        Ok(ResourceData {
            total_length: u64::from(entry.decompressed_size),
            data_base64: STANDARD.encode(data),
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

const PROPERTY_PREVIEW_MAX_VALUES: usize = 512;
const RW4_HEX_DUMP_BYTES: usize = 128;
const MESH_OBJ_MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyPreviewEntry {
    pub hash: u32,
    pub name: Option<String>,
    pub type_name: String,
    pub value: String,
    pub array_len: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyPreviewData {
    pub claimed_count: u32,
    pub entries: Vec<PropertyPreviewEntry>,
    /// 资源整体语义子类型（结构判据 + group 低 16 位 + Parent 继承）。
    #[serde(default)]
    pub semantic: Option<SemanticTagDto>,
    /// 命中专属预览卡家族时，后端预抽取的结构化载荷（text 已按语言解析）。
    #[serde(default)]
    pub card: Option<SemanticCardData>,
}

// ---- 语义预览卡载荷（Alert / SimAction / MapLayer 第一档） ----

/// 键引用（图标/Parent/Legend 等 ResourceKey 值）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticKeyRef {
    pub type_id: u32,
    pub group_id: u32,
    pub instance_id: u32,
}

/// 已解析的 text 引用（text 为 None = locale 缺失/未配置游戏目录）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticTextRef {
    pub table_id: u32,
    pub instance_id: u32,
    pub text: Option<String>,
}

/// 按 semantic tag 预抽取的预览卡数据。键哈希均为普查实证（05 文档 §2）。
/// 注意：字段级 camelCase 需逐变体标注（enum 级 rename_all 只作用于变体名）。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SemanticCardData {
    /// 城市警报：图标 PNG + 文本 + 显示时长（秒）。
    #[serde(rename_all = "camelCase")]
    Alert {
        parent: Option<SemanticKeyRef>,
        icon: Option<SemanticKeyRef>,
        texts: Vec<SemanticTextRef>,
        duration_seconds: Option<f32>,
    },
    /// 市民/城市行动：行动标题 + 失败标题（多文案包）。
    #[serde(rename_all = "camelCase")]
    SimAction {
        parent: Option<SemanticKeyRef>,
        titles: Vec<SemanticTextRef>,
        failed_titles: Vec<SemanticTextRef>,
    },
    /// 数据图层：名称 + 图标 + 数据条色带（RGBA 序列）+ Legend 脚本引用。
    #[serde(rename_all = "camelCase")]
    MapLayer {
        name: Vec<SemanticTextRef>,
        icon: Option<SemanticKeyRef>,
        bar_colors: Vec<[f32; 4]>,
        legend: Option<SemanticKeyRef>,
    },
    /// 载具/小人（Agent/AgentVehicleModel）：名称 + 模型引用列表 +
    /// 车灯数量与调试名。模型交给前端走 RW4 mesh → three.js 预览。
    #[serde(rename_all = "camelCase")]
    Vehicle {
        parent: Option<SemanticKeyRef>,
        name: Vec<SemanticTextRef>,
        models: Vec<SemanticKeyRef>,
        light_count: Option<usize>,
        light_names: Vec<String>,
        details: sc_properties::vignette::TransportDetails,
    },
    /// 道路/网络：标题 + 路宽 + 是否压平地形 + 外观/幽灵外观（Path 引用）。
    #[serde(rename_all = "camelCase")]
    Road {
        path_title: Vec<SemanticTextRef>,
        appearance: Option<SemanticKeyRef>,
        ghost_appearance: Option<SemanticKeyRef>,
        flatten_terrain: Option<bool>,
        path_width: Option<f32>,
    },
    /// 菜单条目：标题/描述（locale 解析）+ 图标 PNG + 排序与所属菜单。
    #[serde(rename_all = "camelCase")]
    Menu {
        title: Vec<SemanticTextRef>,
        description: Vec<SemanticTextRef>,
        icon: Option<SemanticKeyRef>,
        parent_menu: Option<SemanticKeyRef>,
        order: Option<i32>,
    },
    /// 模拟资源定义（kResourceID*）：Resource Name（locale 解析）。
    #[serde(rename_all = "camelCase")]
    ResourceDef {
        parent: Option<SemanticKeyRef>,
        resource_name: Vec<SemanticTextRef>,
    },
    /// 站点/载具资源装载条目：装载槽（资源引用 + 4 列 int 参数）+ 标量参数。
    /// values 里的 None = 源数据的 -1 哨兵（未装载）。
    #[serde(rename_all = "camelCase")]
    ResourceEntry {
        parent: Option<SemanticKeyRef>,
        slots: Vec<ResourceSlot>,
        scene: sc_properties::vignette::Scene,
        float_a: Option<f32>,
        float_b: Option<f32>,
        enabled: Option<bool>,
    },
}

/// 装载槽：资源引用 + 4 列平行 int32 参数（-1 哨兵 → None）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSlot {
    pub resource: SemanticKeyRef,
    pub values: Vec<Option<i32>>,
}

// 卡片抽取用的特征键（普查实证，见 docs/overview/analyze/05 §2.1）。
const KEY_PARENT: u32 = 0x00B2_CCCB;
const ALERT_ICON_KEY: u32 = 0x0A17_61F9; // kPropEcoAlertIcon → PNG
const ALERT_TEXT: u32 = 0x0F22_1111;
const ALERT_DURATION: u32 = 0x098B_D066; // f32 秒（样例 5.0）
const ACTION_TITLES: u32 = 0x0E28_B5BC; // "Action Title"
const ACTION_FAILED_TITLES: u32 = 0x0E3C_A673; // "Action Failed Title"
const LAYER_NAME: u32 = 0x09B7_11C3; // kPropertyLayerName
const LAYER_ICON_KEY: u32 = 0x09B7_11C5; // kPropertyLayerIconKey → PNG
const LAYER_BAR_COLORS: u32 = 0x0AEB_A422; // "Data Map Bar colors" RGBA×N
const LAYER_LEGEND: u32 = 0x0E01_5219; // kPropertyLayerLegend → 布局脚本
const AGENT_NAME: u32 = 0x0E28_B5D5; // "Agent Name"
const AGENT_VEHICLE_MODELS: u32 = 0x0D8_97169; // Vehicle Models → RW4 模型
const AGENT_LIGHT_NAMES: u32 = 0x0CAA_8F17; // scLightDebugNames（string8，如 headlightCar）
const AGENT_LIGHT_IDS: u32 = 0x0CAA_8F10; // scLightIDs
const ROAD_APPEARANCE: u32 = 0x0953_2375; // Appearance → Path property
const ROAD_GHOST_APPEARANCE: u32 = 0x0953_2377; // Ghost Appearance
const ROAD_FLATTEN: u32 = 0x0E25_0843; // "Flatten terrain" bool
const ROAD_PATH_WIDTH: u32 = 0x0B7E_3A3A; // "Path width" f32
const ROAD_PATH_TITLE: u32 = 0x0EC4_AB13; // "Path Title" text
const MENU_TITLE: u32 = 0x0A09_F5FA; // "Menu Item Title"
const MENU_DESCRIPTION: u32 = 0x0A09_F5FB; // "Menu Item Description"
const MENU_ICON_KEY: u32 = 0x0977_AA8F; // kPropToolIconKey → PNG
const MENU_PARENT: u32 = 0x0DB9_FC63; // "Parent Menu"
const MENU_ORDER: u32 = 0x0DC1_E3E0; // "Menu Item Order" i32
const RESDEF_NAME: u32 = 0x0E9C_F564; // "Resource Name" text
const RESENTRY_SLOTS: u32 = 0x0D9B_DA82; // 资源引用 Key[5]
const RESENTRY_INT_COLS: [u32; 4] = [0x0D9B_DA83, 0x0D9B_DA84, 0x0D9B_DA87, 0x0D9B_DA88]; // 平行 int32[5] 装载参数（-1 哨兵）
const RESENTRY_FLOAT_A: u32 = 0x0D56_0650;
const RESENTRY_FLOAT_B: u32 = 0x0D6F_3BE1;
const RESENTRY_FLAG: u32 = 0x0D6D_BF4A; // bool

fn first_key_ref(file: &sc_properties::PropertyFile, hash: u32) -> Option<SemanticKeyRef> {
    let property = file.get(hash)?;
    let mut found = None;
    let mut scan = |v: &sc_properties::Value| {
        if let sc_properties::Value::Key(k) = v {
            if found.is_none() {
                found = Some(SemanticKeyRef {
                    type_id: k.type_id,
                    group_id: k.group,
                    instance_id: k.instance,
                });
            }
        }
    };
    match &property.kind {
        sc_properties::Kind::Scalar(v) => scan(v),
        sc_properties::Kind::Array(vals) => {
            for v in vals {
                scan(v);
            }
        }
        sc_properties::Kind::Empty => {}
    }
    found
}

fn text_refs(file: &sc_properties::PropertyFile, hash: u32) -> Vec<(u32, u32)> {
    let Some(property) = file.get(hash) else {
        return Vec::new();
    };
    let mut refs = Vec::new();
    let mut scan = |v: &sc_properties::Value| {
        if let sc_properties::Value::Text(t) = v {
            refs.push((t.table_id, t.instance_id));
        }
    };
    match &property.kind {
        sc_properties::Kind::Scalar(v) => scan(v),
        sc_properties::Kind::Array(vals) => {
            for v in vals {
                scan(v);
            }
        }
        sc_properties::Kind::Empty => {}
    }
    refs
}

/// 键引用列表（Vehicle Models 等多模型键）。
fn key_refs(file: &sc_properties::PropertyFile, hash: u32) -> Vec<SemanticKeyRef> {
    let Some(property) = file.get(hash) else {
        return Vec::new();
    };
    let mut refs = Vec::new();
    let mut scan = |v: &sc_properties::Value| {
        if let sc_properties::Value::Key(k) = v {
            refs.push(SemanticKeyRef {
                type_id: k.type_id,
                group_id: k.group,
                instance_id: k.instance,
            });
        }
    };
    match &property.kind {
        sc_properties::Kind::Scalar(v) => scan(v),
        sc_properties::Kind::Array(vals) => {
            for v in vals {
                scan(v);
            }
        }
        sc_properties::Kind::Empty => {}
    }
    refs
}

fn key_refs_of_type(file: &sc_properties::PropertyFile, type_id: u32) -> Vec<SemanticKeyRef> {
    let mut out = Vec::new();
    for property in &file.values {
        let mut scan = |value: &sc_properties::Value| {
            if let sc_properties::Value::Key(key) = value {
                if key.type_id == type_id {
                    out.push(SemanticKeyRef {
                        type_id: key.type_id,
                        group_id: key.group,
                        instance_id: key.instance,
                    });
                }
            }
        };
        match &property.kind {
            sc_properties::Kind::Scalar(value) => scan(value),
            sc_properties::Kind::Array(values) => values.iter().for_each(&mut scan),
            sc_properties::Kind::Empty => {}
        }
    }
    out
}

fn scalar_of<T>(
    file: &sc_properties::PropertyFile,
    hash: u32,
    pick: fn(&sc_properties::Value) -> Option<T>,
) -> Option<T> {
    let property = file.get(hash)?;
    match &property.kind {
        sc_properties::Kind::Scalar(v) => pick(v),
        sc_properties::Kind::Array(vals) => vals.first().and_then(pick),
        sc_properties::Kind::Empty => None,
    }
}

fn pick_float(v: &sc_properties::Value) -> Option<f32> {
    match v {
        sc_properties::Value::Float(f) => Some(*f),
        _ => None,
    }
}

/// int32 列（标量或数组），-1 哨兵 → None。
fn int_column(file: &sc_properties::PropertyFile, hash: u32) -> Vec<Option<i32>> {
    let Some(property) = file.get(hash) else {
        return Vec::new();
    };
    let mut column = Vec::new();
    let mut scan = |v: &sc_properties::Value| {
        column.push(match v {
            sc_properties::Value::Int32(n) if *n != -1 => Some(*n),
            sc_properties::Value::Int32(_) => None,
            _ => None,
        });
    };
    match &property.kind {
        sc_properties::Kind::Scalar(v) => scan(v),
        sc_properties::Kind::Array(vals) => {
            for v in vals {
                scan(v);
            }
        }
        sc_properties::Kind::Empty => {}
    }
    column
}

fn string8_list(file: &sc_properties::PropertyFile, hash: u32) -> Vec<String> {
    let Some(property) = file.get(hash) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut scan = |v: &sc_properties::Value| {
        if let sc_properties::Value::String8(s) = v {
            names.push(s.clone());
        }
    };
    match &property.kind {
        sc_properties::Kind::Scalar(v) => scan(v),
        sc_properties::Kind::Array(vals) => {
            for v in vals {
                scan(v);
            }
        }
        sc_properties::Kind::Empty => {}
    }
    names
}

fn resolved_texts(
    file: &sc_properties::PropertyFile,
    hash: u32,
    locale: Option<&sc_properties::Locale>,
) -> Vec<SemanticTextRef> {
    text_refs(file, hash)
        .into_iter()
        .map(|(table_id, instance_id)| SemanticTextRef {
            table_id,
            instance_id,
            text: locale
                .and_then(|l| l.get(table_id, instance_id))
                .map(str::to_owned),
        })
        .collect()
}

/// 从已解析的 property 抽取预览卡载荷；tag 不属于卡片家族时返回 None。
/// `locale` 来自游戏 Locale 包（见 locale_service::game_locale），缺失时
/// text 引用原样带出（前端显示引用哈希）。
fn extract_semantic_card(
    file: &sc_properties::PropertyFile,
    semantic: sc_properties::PropertySemantic,
    locale: Option<&sc_properties::Locale>,
) -> Option<SemanticCardData> {
    Some(match semantic {
        sc_properties::PropertySemantic::Alert => SemanticCardData::Alert {
            parent: first_key_ref(file, KEY_PARENT),
            icon: first_key_ref(file, ALERT_ICON_KEY),
            texts: resolved_texts(file, ALERT_TEXT, locale),
            duration_seconds: file.get(ALERT_DURATION).and_then(|p| match &p.kind {
                sc_properties::Kind::Scalar(sc_properties::Value::Float(f)) => Some(*f),
                _ => None,
            }),
        },
        sc_properties::PropertySemantic::SimAction => SemanticCardData::SimAction {
            parent: first_key_ref(file, KEY_PARENT),
            titles: resolved_texts(file, ACTION_TITLES, locale),
            failed_titles: resolved_texts(file, ACTION_FAILED_TITLES, locale),
        },
        sc_properties::PropertySemantic::MapLayer => SemanticCardData::MapLayer {
            name: resolved_texts(file, LAYER_NAME, locale),
            icon: first_key_ref(file, LAYER_ICON_KEY),
            bar_colors: file
                .get(LAYER_BAR_COLORS)
                .map(|p| match &p.kind {
                    sc_properties::Kind::Scalar(v) => match v {
                        sc_properties::Value::ColorRgba { r, g, b, a } => vec![[*r, *g, *b, *a]],
                        sc_properties::Value::ColorRgb { r, g, b } => vec![[*r, *g, *b, 1.0]],
                        _ => Vec::new(),
                    },
                    sc_properties::Kind::Array(vals) => vals
                        .iter()
                        .filter_map(|v| match v {
                            sc_properties::Value::ColorRgba { r, g, b, a } => {
                                Some([*r, *g, *b, *a])
                            }
                            sc_properties::Value::ColorRgb { r, g, b } => Some([*r, *g, *b, 1.0]),
                            _ => None,
                        })
                        .collect(),
                    sc_properties::Kind::Empty => Vec::new(),
                })
                .unwrap_or_default(),
            legend: first_key_ref(file, LAYER_LEGEND),
        },
        sc_properties::PropertySemantic::Agent
        | sc_properties::PropertySemantic::AgentVehicleModel => SemanticCardData::Vehicle {
            parent: first_key_ref(file, KEY_PARENT),
            name: resolved_texts(file, AGENT_NAME, locale),
            models: {
                let declared = key_refs(file, AGENT_VEHICLE_MODELS);
                if declared.is_empty() {
                    key_refs_of_type(file, RW4_MODEL_TYPE)
                } else {
                    declared
                }
            },
            light_count: file.get(AGENT_LIGHT_IDS).map(|p| match &p.kind {
                sc_properties::Kind::Array(vals) => vals.len(),
                sc_properties::Kind::Scalar(_) => 1,
                sc_properties::Kind::Empty => 0,
            }),
            light_names: string8_list(file, AGENT_LIGHT_NAMES),
            details: sc_properties::vignette::transport_details(file),
        },
        sc_properties::PropertySemantic::Network => SemanticCardData::Road {
            path_title: resolved_texts(file, ROAD_PATH_TITLE, locale),
            appearance: first_key_ref(file, ROAD_APPEARANCE),
            ghost_appearance: first_key_ref(file, ROAD_GHOST_APPEARANCE),
            flatten_terrain: scalar_of(file, ROAD_FLATTEN, |v| match v {
                sc_properties::Value::Bool(b) => Some(*b),
                _ => None,
            }),
            path_width: scalar_of(file, ROAD_PATH_WIDTH, |v| match v {
                sc_properties::Value::Float(f) => Some(*f),
                _ => None,
            }),
        },
        sc_properties::PropertySemantic::Menu | sc_properties::PropertySemantic::Menu2 => {
            SemanticCardData::Menu {
                title: resolved_texts(file, MENU_TITLE, locale),
                description: resolved_texts(file, MENU_DESCRIPTION, locale),
                icon: first_key_ref(file, MENU_ICON_KEY),
                parent_menu: first_key_ref(file, MENU_PARENT),
                order: scalar_of(file, MENU_ORDER, |v| match v {
                    sc_properties::Value::Int32(n) => Some(*n),
                    _ => None,
                }),
            }
        }
        sc_properties::PropertySemantic::ResourceDef => SemanticCardData::ResourceDef {
            parent: first_key_ref(file, KEY_PARENT),
            resource_name: resolved_texts(file, RESDEF_NAME, locale),
        },
        sc_properties::PropertySemantic::ResourceEntry => {
            let resources = key_refs(file, RESENTRY_SLOTS);
            let columns: Vec<Vec<Option<i32>>> = RESENTRY_INT_COLS
                .map(|hash| int_column(file, hash))
                .to_vec();
            let slots = resources
                .into_iter()
                .enumerate()
                .map(|(i, resource)| ResourceSlot {
                    values: columns
                        .iter()
                        .map(|col| col.get(i).copied().flatten())
                        .collect(),
                    resource,
                })
                .collect();
            SemanticCardData::ResourceEntry {
                scene: sc_properties::vignette::parse(file),
                parent: first_key_ref(file, KEY_PARENT),
                slots,
                float_a: scalar_of(file, RESENTRY_FLOAT_A, pick_float),
                float_b: scalar_of(file, RESENTRY_FLOAT_B, pick_float),
                enabled: scalar_of(file, RESENTRY_FLAG, |v| match v {
                    sc_properties::Value::Bool(b) => Some(*b),
                    _ => None,
                }),
            }
        }
        _ => return None,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4SectionDto {
    pub number: u32,
    pub type_code: u32,
    pub type_name: Option<String>,
    pub size: u32,
}

/// ERZ（0x08068AEB，编译规则库）结构摘要 DTO。
/// 布局证据与字段含义见 docs/overview/glass-box/er2-rules.md。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErzPreviewData {
    pub total_length: usize,
    pub layout_major: u32,
    pub layout_minor: u32,
    pub layout_record: u32,
    pub flag: u8,
    pub rule_count: u32,
    pub rule_name_hashes: Vec<u32>,
    pub rec_a_count: u32,
    pub rec_b_count: u32,
    pub rec_c_count: u32,
    pub constant_count: usize,
    pub constants: Vec<ErzConstantDto>,
    pub d_objects: u32,
    pub d_entries: u32,
    pub e_objects: u32,
    pub e_entries: u32,
    pub blob_length: usize,
    pub strings: Vec<String>,
    pub exact: bool,
    /// 规则记录布局是否受支持（false = 旧补丁布局，仅文件头）。
    pub layout_supported: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EcoGamePreviewData {
    pub type_name: String,
    pub total_length: usize,
    pub compressed: bool,
    pub decompressed_length: Option<usize>,
    pub version: Option<u32>,
    pub environment: Option<u32>,
    pub map_count: Option<usize>,
    pub unit_count: Option<usize>,
    pub curve_count: Option<usize>,
    pub table_words: Vec<u32>,
    pub exact: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErzConstantDto {
    pub hash: u32,
    pub value: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4PreviewData {
    pub file_type: String,
    pub sections: Vec<Rw4SectionDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4MeshDetail {
    pub triangle_count: u32,
    pub vertex_count: u32,
    pub decoded_triangles: usize,
    pub decoded_vertices: usize,
    pub exportable: bool,
    pub bounds_min: Option<[f32; 3]>,
    pub bounds_max: Option<[f32; 3]>,
    pub obj_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4TextureDetail {
    pub width: u16,
    pub height: u16,
    pub mip_count: u32,
    pub texture_type: u32,
    pub png_base64: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4SectionDetail {
    pub number: u32,
    pub type_code: u32,
    pub type_name: Option<String>,
    pub size: u32,
    pub pos: u32,
    pub mesh: Option<Rw4MeshDetail>,
    pub texture: Option<Rw4TextureDetail>,
    pub hex_dump: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4MaterialTexturesDto {
    pub textures: Vec<Rw4MeshTextureDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4MeshTextureDto {
    pub mesh_section: u32,
    pub png_base64: String,
}

/// property 条目值文本化（code 工作台资源预览共用）。
pub(crate) fn property_value_text(kind: &sc_properties::Kind) -> (String, Option<usize>) {
    match kind {
        sc_properties::Kind::Scalar(value) => (value.to_string(), None),
        sc_properties::Kind::Array(values) => {
            let mut text = values
                .iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            if let Some(cut) = text
                .char_indices()
                .nth(PROPERTY_PREVIEW_MAX_VALUES)
                .map(|(i, _)| i)
            {
                text.truncate(cut);
                text.push('…');
            }
            (text, Some(values.len()))
        }
        sc_properties::Kind::Empty => (String::new(), None),
    }
}

fn property_preview(
    data: &[u8],
    group: u32,
    registry: Option<&Arc<sc_registry::Registry>>,
    locale: Option<&sc_properties::Locale>,
) -> Result<PropertyPreviewData, PackageError> {
    let file = sc_properties::PropertyFile::parse(data)?;
    let semantic = sc_properties::property_semantic(&file, group);
    let card = extract_semantic_card(&file, semantic, locale);
    let entries = file
        .values
        .iter()
        .map(|property| {
            let name = registry
                .and_then(|registry| registry.properties().get(&property.hash))
                .map(|record| record.name.clone())
                .filter(|name| !name.is_empty());
            let (value, array_len) = property_value_text(&property.kind);
            PropertyPreviewEntry {
                hash: property.hash,
                name,
                type_name: property.prop_type.name().to_string(),
                value,
                array_len,
            }
        })
        .collect();
    Ok(PropertyPreviewData {
        claimed_count: file.claimed_count,
        entries,
        semantic: Some(semantic.into()),
        card,
    })
}

fn rw4_sections(data: &[u8]) -> Result<Rw4PreviewData, PackageError> {
    let file = rw4::Rw4File::parse(data)?;
    let sections = file
        .sections()
        .iter()
        .map(|section| Rw4SectionDto {
            number: section.number,
            type_code: section.type_code,
            type_name: section.type_name().map(str::to_owned),
            size: section.size,
        })
        .collect();
    Ok(Rw4PreviewData {
        file_type: format!("{:?}", file.file_type()),
        sections,
    })
}

fn mesh_bounds(vertices: &[rw4::DecodedVertex]) -> (Option<[f32; 3]>, Option<[f32; 3]>) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for vertex in vertices {
        if let Some(position) = vertex.position() {
            for axis in 0..3 {
                min[axis] = min[axis].min(position[axis]);
                max[axis] = max[axis].max(position[axis]);
            }
        }
    }
    let any = vertices.iter().any(|vertex| vertex.position().is_some());
    (any.then_some(min), any.then_some(max))
}

fn rw4_section_detail(data: &[u8], number: u32) -> Result<Rw4SectionDetail, PackageError> {
    let file = rw4::Rw4File::parse(data)?;
    let section = file.section(number).ok_or_else(|| {
        PackageError::Rw4(rw4::Error::SectionNumberOutOfRange {
            number,
            count: file.sections().len() as u32,
        })
    })?;
    let mut detail = Rw4SectionDetail {
        number: section.number,
        type_code: section.type_code,
        type_name: section.type_name().map(str::to_owned),
        size: section.size,
        pos: section.pos,
        mesh: None,
        texture: None,
        hex_dump: None,
    };
    if section.type_code == rw4::SectionType::MESH {
        let mesh = file.decode_mesh(data, number)?;
        let (bounds_min, bounds_max) = mesh_bounds(&mesh.vertices);
        let obj_text = sc_exporter::export_obj(&mesh);
        let obj_base64 = (obj_text.len() <= MESH_OBJ_MAX_BYTES).then(|| {
            use base64::{Engine as _, engine::general_purpose::STANDARD};
            STANDARD.encode(obj_text.as_bytes())
        });
        detail.mesh = Some(Rw4MeshDetail {
            triangle_count: mesh.header.triangle_count,
            vertex_count: mesh.header.vertex_count,
            decoded_triangles: mesh.triangles.len(),
            decoded_vertices: mesh.vertices.len(),
            exportable: mesh.is_exportable(),
            bounds_min,
            bounds_max,
            obj_base64,
        });
    } else if section.type_code == rw4::SectionType::TEXTURE {
        let texture = file.decode_texture(data, number)?;
        validate_texture_budget(&texture)?;
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let png = sc_exporter::export_texture(&texture, sc_exporter::TextureOutputFormat::Png)?;
        detail.texture = Some(Rw4TextureDetail {
            width: texture.width,
            height: texture.height,
            mip_count: texture.mip_count(),
            texture_type: texture.texture_type,
            png_base64: STANDARD.encode(png),
        });
    } else {
        let payload = file.payload(data, number)?;
        detail.hex_dump = Some(hex_dump(payload, RW4_HEX_DUMP_BYTES));
    }
    Ok(detail)
}

fn hex_dump(data: &[u8], max_bytes: usize) -> String {
    let mut out = String::new();
    let take = data.len().min(max_bytes);
    for (index, chunk) in data[..take].as_chunks::<16>().0.iter().enumerate() {
        out.push_str(&format!("{:08X}  ", index * 16));
        for byte in *chunk {
            out.push_str(&format!("{byte:02X} "));
        }
        for _ in chunk.len()..16 {
            out.push_str("   ");
        }
        out.push_str(" ");
        for byte in *chunk {
            out.push(if (32..=126).contains(&byte) {
                byte as char
            } else {
                '.'
            });
        }
        out.push('\n');
    }
    if data.len() > max_bytes {
        out.push_str("…\n");
    }
    out
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rw4SectionRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    pub number: u32,
}

async fn read_resource_with<T, F>(
    manager: Arc<PackageManager>,
    store: Arc<sc_store::Store>,
    package_id: u64,
    tgi: TgiDto,
    parse: F,
) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce(&[u8], &Package, &PackageManager, &sc_store::Store) -> Result<T, PackageError>
        + Send
        + 'static,
{
    crate::host::spawn_blocking(move || {
        let tgi: ResourceId = tgi.into();
        let package = manager.get(package_id).map_err(CommandError::from)?;
        let entry = package
            .entry(tgi)
            .ok_or_else(|| CommandError::from(PackageError::ResourceNotFound(tgi)))?;
        if u64::from(entry.decompressed_size) > RESOURCE_DATA_MAX {
            return Err(CommandError::from(PackageError::LimitExceeded(
                RESOURCE_DATA_MAX as usize,
            )));
        }
        let data = package.read(entry).map_err(PackageError::Dbpf)?;
        parse(&data, &package, &manager, &store).map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn patch_value(
    expected: sc_properties::PropType,
    value: &PropertyPatchValue,
) -> Result<sc_properties::Value, PackageError> {
    use sc_properties::Value;
    let result = match (expected, value) {
        (sc_properties::PropType::Bool, PropertyPatchValue::Bool(value)) => Value::Bool(*value),
        (sc_properties::PropType::Int32, PropertyPatchValue::Int32(value)) => Value::Int32(*value),
        (sc_properties::PropType::UInt32, PropertyPatchValue::UInt32(value)) => {
            Value::UInt32(*value)
        }
        (sc_properties::PropType::Float, PropertyPatchValue::Float(value)) => Value::Float(*value),
        (sc_properties::PropType::String8, PropertyPatchValue::String8(value)) => {
            Value::String8(value.clone())
        }
        (sc_properties::PropType::String16, PropertyPatchValue::String16(value)) => {
            Value::String16(value.clone())
        }
        (
            sc_properties::PropType::Key,
            PropertyPatchValue::Key {
                instance,
                type_id,
                group,
            },
        ) => Value::Key(sc_properties::Key {
            instance: *instance,
            type_id: *type_id,
            group: *group,
        }),
        (
            sc_properties::PropType::Text,
            PropertyPatchValue::Text {
                table_id,
                instance_id,
            },
        ) => Value::Text(sc_properties::Text {
            table_id: *table_id,
            instance_id: *instance_id,
        }),
        (sc_properties::PropType::Vector2, PropertyPatchValue::Vector2(value)) => {
            Value::Vector2(*value)
        }
        (sc_properties::PropType::Vector3, PropertyPatchValue::Vector3(value)) => {
            Value::Vector3(*value)
        }
        (sc_properties::PropType::ColorRgb, PropertyPatchValue::ColorRgb { r, g, b }) => {
            Value::ColorRgb {
                r: *r,
                g: *g,
                b: *b,
            }
        }
        (sc_properties::PropType::Vector4, PropertyPatchValue::Vector4(value)) => {
            Value::Vector4(*value)
        }
        (sc_properties::PropType::ColorRgba, PropertyPatchValue::ColorRgba { r, g, b, a }) => {
            Value::ColorRgba {
                r: *r,
                g: *g,
                b: *b,
                a: *a,
            }
        }
        (sc_properties::PropType::Transform, PropertyPatchValue::Transform(value)) => {
            Value::Transform(value.clone())
        }
        (sc_properties::PropType::BoundingBox, PropertyPatchValue::BoundingBox { min, max }) => {
            Value::BoundingBox {
                min: *min,
                max: *max,
            }
        }
        _ => {
            return Err(PackageError::InvalidArgument(
                "property patch value type does not match the property".into(),
            ));
        }
    };
    Ok(result)
}

fn apply_property_patches(
    file: &mut sc_properties::PropertyFile,
    patches: &[PropertyPatch],
) -> Result<Vec<u32>, PackageError> {
    if patches.is_empty() || patches.len() > PROPERTY_PATCH_MAX {
        return Err(PackageError::LimitExceeded(PROPERTY_PATCH_MAX));
    }
    let mut changed = Vec::with_capacity(patches.len());
    for patch in patches {
        if changed.contains(&patch.hash) {
            return Err(PackageError::InvalidArgument(format!(
                "duplicate property patch hash {:#010x}",
                patch.hash
            )));
        }
        let property = file
            .values
            .iter_mut()
            .find(|property| property.hash == patch.hash)
            .ok_or_else(|| {
                PackageError::InvalidArgument(format!(
                    "property hash {:#010x} was not found",
                    patch.hash
                ))
            })?;
        match (&mut property.kind, &patch.value) {
            (sc_properties::Kind::Scalar(current), value) => {
                *current = patch_value(property.prop_type, value)?;
            }
            (sc_properties::Kind::Array(current), PropertyPatchValue::Array(values)) => {
                if values.len() != current.len() {
                    return Err(PackageError::InvalidArgument(format!(
                        "property array {:#010x} length cannot change",
                        patch.hash
                    )));
                }
                for (current, value) in current.iter_mut().zip(values) {
                    *current = patch_value(property.prop_type, value)?;
                }
            }
            (sc_properties::Kind::Empty, PropertyPatchValue::Empty) => {}
            _ => {
                return Err(PackageError::InvalidArgument(format!(
                    "property {:#010x} shape cannot change",
                    patch.hash
                )));
            }
        }
        changed.push(patch.hash);
    }
    Ok(changed)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_lot_editor_session(
    state: State<'_, AppState>,
    request: LotEditorSessionRequest,
) -> Result<LotEditorSession, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let bundled_registry = bundled_registry_path(&state.app);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi.clone(),
        move |data, package, manager, store| {
            build_lot_editor_session(
                data,
                package,
                manager,
                store,
                request,
                bundled_registry.as_deref(),
            )
        },
    )
    .await
}

#[cfg(not(tauri_host))]
#[derive(Debug, Clone)]
pub struct ViewerAtlases {
    pub surface: Option<Vec<u8>>,
    pub normals: Option<Vec<u8>>,
}

/// The package viewer consumes declared audio bindings, but never the
/// cross-package sound dependency report. Keep discovery on the full editor
/// and export paths so opening a model need not rescan the audio catalog.
#[cfg(not(tauri_host))]
pub async fn read_asset_viewer_session(
    state: State<'_, AppState>,
    request: LotEditorSessionRequest,
) -> Result<LotEditorSession, CommandError> {
    let bundled_registry = bundled_registry_path(&state.app);
    read_resource_with(
        Arc::clone(&state.packages),
        Arc::clone(&state.store),
        request.package_id,
        request.tgi.clone(),
        move |data, package, manager, store| {
            assemble_lot_editor_session(
                data, package, manager, store, request, bundled_registry.as_deref(), false,
            )
        },
    )
    .await
}

fn build_lot_editor_session(
    data: &[u8],
    package: &Package,
    manager: &PackageManager,
    store: &sc_store::Store,
    request: LotEditorSessionRequest,
    bundled_registry: Option<&Path>,
) -> Result<LotEditorSession, PackageError> {
    assemble_lot_editor_session(data, package, manager, store, request, bundled_registry, true)
}

fn assemble_lot_editor_session(
    data: &[u8],
    package: &Package,
    manager: &PackageManager,
    store: &sc_store::Store,
    request: LotEditorSessionRequest,
    bundled_registry: Option<&Path>,
    full_editor: bool,
) -> Result<LotEditorSession, PackageError> {
    let backend_started = std::time::Instant::now();
    // decal 的 Lot Textures 查找只扫已打开包；先注册 EcoGame，否则第一次
    // 打开 property 时 decal DTO 会全部缺 png。
    let _ = crate::prop_models::ensure_for_session(manager);
    let tgi = request.tgi;
    if tgi.type_id != PROPERTY_RESOURCE_TYPE {
        return Err(PackageError::InvalidArgument(
            "lot editor requires a property resource".into(),
        ));
    }
    let raw_properties = sc_properties::PropertyFile::parse_with_limits(
        data,
        sc_properties::ParseLimits::default(),
    )?;
    // Parent(0x00B2CCCB) 继承展平：78% 的 property 带继承链，lot 变体常把
    // LotColors / Lot Textures / LotSize 挂在父级，本级只覆盖 LotMask 与 LOD。
    // 不展平会读到"空壳"地表授权（四通道全落格 0 → 整块砖纹）。
    #[cfg(not(tauri_host))]
    let local_lot = viewer_lot_states::Local::read(&raw_properties);
    let properties = resolve_lot_properties(raw_properties, package, manager, store);
    // 精细渲染贴花纹理：decal ID → atlas 条目 → 四色解码 PNG；
    // 附带 materialData 三元组存在性与 material/shader-def 引用
    // 诊断（P4-D1 证据链）。
    let (decal_textures, decal_diag) = crate::decal_dependencies::resolve(&properties, package, manager, store);
    // 破洞贴花假内景光参数（S1）：两个 scalar 即引擎 decalInteriorMap
    // 的光强/半径因子（实证 lot：0.5/2.0 → lightScale=9、invRadius=8）。
    // 须在 properties 被 from_property_file 消耗前读取。
    let decal_light = {
        let get = |hash: u32| -> Option<f32> {
            properties
                .get(hash)
                .and_then(|p| p.scalar())
                .and_then(|v| match v {
                    sc_properties::Value::Float(f) => Some(*f),
                    _ => None,
                })
        };
        match (get(0x0DA7_6A05), get(0x0DA7_6A06)) {
            (Some(scale), Some(radius)) => Some([scale, radius]),
            _ => None,
        }
    };
    let document = sc_properties::LotEditorDocument::from_property_file(properties);
    let lot_placement = document.placement.as_ref()
        .and_then(|t| <[f32; 12]>::try_from(t.matrix.as_slice()).ok());
    let lot_units = document.assemble_units();
    let mut diagnostics = lot_units.diagnostics;
    diagnostics.extend(decal_diag);
    let (model_lods, lod_diagnostics) = resolve_lod_model_refs(
        package,
        request.package_id,
        manager,
        document.model_lods.clone(),
    );
    diagnostics.extend(lod_diagnostics);
    let model_available = model_lods.iter().any(|lod| lod.is_some());
    let model_key = model_lods
        .iter()
        .find_map(|lod| lod.as_ref().map(|reference| reference.tgi.clone()));
    let registry = package_registry(store, manager, package, bundled_registry);
    let asset_name = semantic_instance_name(registry.as_deref(), tgi.instance);
    if registry.is_none() {
        diagnostics.push("property registry is unavailable; using hash identifiers".into());
    }
    let parse_ms = backend_started.elapsed().as_secs_f64() * 1000.0;
    let bake_started = std::time::Instant::now();
    let (colors, lot_colors_authored) = lot_colors(&document);
    let (lot_border_colors, lot_border_widths, lot_border_pattern_indices) = lot_borders(&document);
    // 底图格三级来源（数据驱动，不可硬编码草地格）。
    let (lot_base_tile, lot_base_tile_src) = lot_base_tile(&document);
    diagnostics.push(format!(
        "lot base tile = {lot_base_tile} (source: {lot_base_tile_src})"
    ));
    // The editor/export contract still needs encoded PNGs. The native viewer
    // resolves exactly the same package entries but decodes them only on a
    // SheetCache miss, without PNG encoding, Base64 or WebView transport.
    #[cfg(not(tauri_host))]
    let viewer_atlases = (!full_editor).then(|| {
        let read = |instance| {
            find_resource_across_packages_named(package, manager, instance, &[RW4_MODEL_TYPE])
                .map(|(bytes, _, _)| bytes)
        };
        let surface = document.lot_textures.and_then(|key| {
            let bytes = read(key.instance);
            if bytes.is_none() {
                diagnostics.push(format!("Lot Textures 0x{:08X} not found in open packages", key.instance));
            }
            bytes
        });
        ViewerAtlases { surface, normals: read(0x60E7_805D) }
    });
    let (lot_surface_png, lot_normal_atlas_png) = if full_editor {
        // 地表共享纹理（"Lot Textures" 0x0CCB7FD4 → 纯纹理 RW4，DXT5）。
        // 像素保留在内存供默认反照率合成取底图格，PNG 供前端精细渲染。
        let lot_surface =
            document
                .lot_textures
                .map(|key| match decode_lot_surface_png(package, manager, key) {
                    Ok(decoded) => Some(decoded),
                    Err(message) => {
                        diagnostics.push(message);
                        None
                    }
                });
        let lot_surface_png = lot_surface
            .as_ref()
            .and_then(|surface| surface.as_ref().map(|s| s.0.clone()));
        // 全局共享法线图集（s15 `lotNormalSampler`；键 0x0D0082F1 的目标实例
        // 0x60E7805D）——逐 lot 相同，标准切线空间。主区格号 = `LotColor.A`、
        // 边框带格号 = `LotBorderColor.A`，按 0x0CCB7FD0 周期平铺作为地面
        // normalMap：引擎的图案质感（方格勾缝/砂砾颗粒）全部来自这一层，
        // 覆盖区反照率是平色、不采样漫反射（博客 §3）。
        let lot_normal_atlas_png = decode_lot_surface_png(
            package,
            manager,
            sc_properties::Key {
                instance: 0x60E7_805D,
                type_id: 0,
                group: 0,
            },
        )
        .ok()
        .and_then(|(_, mut pixels)| {
            // Normal atlas alpha encodes coverage, not image opacity. Canvas decoding
            // premultiplies alpha and destroys low-alpha RGB; this RGB-only preview
            // must be opaque. The original package and base coverage remain untouched.
            for pixel in pixels.rgba.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
            encode_rgba_png(pixels.width, pixels.height, pixels.rgba).ok()
        });
        (lot_surface_png, lot_normal_atlas_png)
    } else {
        (None, None)
    };
    let mut mask_dims: Option<(u32, u32)> = None;
    let lot_mask_images = document.lot_mask.and_then(|key| {
        match decode_lot_mask_png(package, manager, key, colors) {
            Ok((png, raw_rgba_base64, dims, raw_rgba)) => {
                mask_dims = Some(dims);
                Some((png, raw_rgba_base64, raw_rgba))
            }
            Err(message) => {
                diagnostics.push(message);
                None
            }
        }
    });
    let lot_mask_png = lot_mask_images.as_ref().map(|(png, _, _)| png.clone());
    let lot_mask_raw_rgba = lot_mask_images.as_ref().map(|(_, raw, _)| raw.clone());
    // 默认模式只显示 LotColor/边框纯色分区；图集纹理仅供精细模式使用。
    let lot_albedo_png = lot_mask_images.as_ref().and_then(|(_, _, raw_rgba)| {
        let (w, h) = mask_dims.expect("mask dims set when mask decoded");
        match compose_lot_albedo_rgba(
            raw_rgba,
            w as usize,
            h as usize,
            colors,
            lot_border_colors,
            lot_border_widths,
            None,
            lot_base_tile,
        ) {
            Ok(rgba) => match encode_rgba_png(w, h, rgba) {
                Ok(png) => Some(png),
                Err(message) => {
                    diagnostics.push(message);
                    None
                }
            },
            Err(message) => {
                diagnostics.push(message);
                None
            }
        }
    });
    // EP1 等部分 lot 无 LotSize（0x0CCB7FC8）属性但带 LotMask：地面
    // 矩形无法构建。回退：mask 光栅尺寸 × 0.75 m/px（主流换算，
    // 如 64px↔48m、128px↔96m；0x5A6EC675 无 LotSize + bbox 71×57
    // 与 128px→96×96 相容）。
    // 【2026-10-05 1m/px 试点回退】0xBA637D54 三证据虽支持 1m/px，
    // 但目视无改善且部分 mod lot 地面被拉大破坏（用户报告）——
    // 待拿到引擎 raster 范围的直接证据后再议。
    let lot_size = document.lot_size.or_else(|| {
    mask_dims.map(|(w, h)| {
        let size = [w as f32 * 0.75, h as f32 * 0.75];
        diagnostics.push(format!(
            "LotSize property missing; ground rect derived from LotMask raster {}x{}px -> {:.0}x{:.0}m",
            w, h, size[0], size[1]
        ));
        size
    })
});
    let lot_overlay_box_offset = document.lot_offset;
    #[cfg(not(tauri_host))]
    let viewer_lot_check = {
        lot_size.filter(|size| {
            !full_editor && document.lot_mask.is_some() && model_available
                && size.iter().all(|v| v.is_finite() && *v > 0.)
        }).map(|size| {
            let owner = manager.viewer_lots.owner(manager, package, tgi.clone().into());
            viewer_lot_states::inspect(&document, local_lot, &lot_units.units, size, owner)
        })
    };
    #[cfg(not(tauri_host))]
    let (lot_size, lot_placement, lot_overlay_box_offset) = match viewer_lot_check {
        Some(check) if check.after != check.before => {
            (Some(check.after.size), check.after.placement, Some(check.after.offset))
        }
        Some(check) => (lot_size, check.before.placement, lot_overlay_box_offset),
        None => (lot_size, lot_placement, lot_overlay_box_offset),
    };
    // 地面贴图周期 0x0CCB7FD0（米/格）；缺失走引擎默认 8.0，并做引擎的
    // 除数保护（落在 (-0.1, 0.1) 的值一律置 0.1，避免除以近零）。
    let lot_tile_period = document
        .properties
        .get(0x0CCB_7FD0)
        .and_then(|property| property.scalar())
        .and_then(|value| match value {
            sc_properties::Value::Vector2(values) => Some(*values),
            _ => None,
        })
        .map(|values| values.map(|value| if value.abs() < 0.1 { 0.1 } else { value }))
        .or(Some([8.0, 8.0]));
    let bake_ms = bake_started.elapsed().as_secs_f64() * 1000.0;
    let timing = BackendTiming {
        parse_ms,
        bake_ms,
        total_ms: backend_started.elapsed().as_secs_f64() * 1000.0,
    };
    diagnostics.push(format!(
        "backend timing: parse+units+LOD {:.1}ms, bake(decode/compose/png) {:.1}ms, total {:.1}ms",
        timing.parse_ms, timing.bake_ms, timing.total_ms
    ));
    let audio_bindings = sc_audio::references::bindings(&document.properties);
    let inspect_audio = !audio_bindings.is_empty()
        || matches!(tgi.group, 0x40E0C000 | 0x40E1C000 | 0x42E1C000 | 0x40E0C700 | 0x40E1C700 | 0x40E0C600 | 0x40E1C600);
    let audio_sources = if !full_editor || !inspect_audio { None } else {
        match crate::audio_native::discovery::for_source(manager, package, tgi.clone()) {
            Ok(report) => Some(report),
            Err(error) => {
                diagnostics.push(format!("audio discovery: {}", error.message));
                None
            }
        }
    };
    Ok(LotEditorSession {
        tgi,
        audio_bindings,
        audio_sources,
        asset_name,
        model_key,
        model_lods,
        lot_size,
        lot_tile_period, // C# CreateLotModel 只消费 12 floats 的完整矩阵（取逆贴地）
        lot_placement,
        lot_mask_png,
        lot_mask_raw_rgba,
        lot_albedo_png,
        lot_normal_atlas_png,
        #[cfg(not(tauri_host))]
        viewer_atlases,
        lot_surface_png,
        lot_colors: colors,
        lot_colors_authored,
        lot_border_colors,
        lot_border_widths,
        lot_color_heights: lot_height_vector(&document.properties, 0x0D02_D58A),
        lot_border_heights: lot_height_vector(&document.properties, 0x0D02_D58B),
        lot_border_pattern_indices,
        lot_base_tile: lot_base_tile as u8,
        lot_overlay_box_offset,
        #[cfg(not(tauri_host))]
        viewer_lot_check,
        lot_model_bbox_center: document
            .properties
            .get(0x00F9_EFBA)
            .and_then(|p| p.scalar().or_else(|| p.array().and_then(|v| v.first())))
            .and_then(|value| match value {
                sc_properties::Value::BoundingBox { min, max } => {
                    Some([(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0])
                }
                _ => None,
            }),
        decal_textures,
        units: lot_units.units,
        path_pairs: lot_units.path_pairs,
        document,
        model_available,
        backend_ms: Some(timing),
        decal_light,
        diagnostics,
    })
}

/// Authored channel/border relief used by generic_lot::overlayGetHeight.
fn lot_height_vector(properties: &sc_properties::PropertyFile, hash: u32) -> [f32; 4] {
    properties
        .get(hash)
        .and_then(|p| p.scalar().or_else(|| p.array().and_then(|v| v.first())))
        .and_then(|value| match value {
            sc_properties::Value::Vector4(values) => {
                Some(values.map(|v| if v.is_finite() { v } else { 0.0 }))
            }
            _ => None,
        })
        .unwrap_or([0.0; 4])
}

/// Decoded 4x4 lot surface atlas, shared by preview albedo composition.
pub(crate) struct SurfacePixels {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// 从图集像素裁出第 `index` 格（4×4，行主序）；尺寸不足时返回 None。
fn extract_atlas_cell(surface: &SurfacePixels, index: usize) -> Option<(usize, usize, Vec<u8>)> {
    const COLS: usize = 4;
    let cw = surface.width as usize / COLS;
    let ch = surface.height as usize / COLS;
    if cw == 0 || ch == 0 {
        return None;
    }
    let ox = (index % COLS) * cw;
    let oy = (index / COLS) * ch;
    let mut out = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        for x in 0..cw {
            let src = ((oy + y) * surface.width as usize + ox + x) * 4;
            let dst = (y * cw + x) * 4;
            out[dst..dst + 4].copy_from_slice(&surface.rgba[src..src + 4]);
        }
    }
    Some((cw, ch, out))
}

/// 默认模式反照率合成——`generic_lot` 像素着色器引擎口径的 CPU 直译
///（= lot_composite.rs 批量模式同款，博客 §3/§7.2）：
/// 每像素四通道 `> 0.5 − borderWidth` 硬阈值 one-hot，按引擎优先级瀑布
/// A边框 > A主色 > B边框 > … > R主色（w→z→y→x）选出唯一胜者；
/// 胜者输出**平色**（边框带 (0.5−bw, 0.5+bw] → LotBorderColor，主区 →
/// LotColor；后端已 linear→sRGB），引擎覆盖区**不采样漫反射**——
/// "tile×tint 双重变暗"旧语义已证伪（博客 §7.3），质感由法线图案光照
/// 承担（精细模式）。默认模式未覆盖区使用中性纯色；传入图集时可按
/// 游戏 UV 铺底图格，图集 U 轴与 mask 列序相反（§5b 朝向）。
#[allow(clippy::too_many_arguments)]
fn compose_lot_albedo_rgba(
    raw: &[u8],
    width: usize,
    height: usize,
    colors: [[u8; 4]; 4],
    borders: [[u8; 3]; 4],
    border_widths: [f32; 4],
    surface: Option<&SurfacePixels>,
    base_tile: usize,
) -> Result<Vec<u8>, String> {
    let expected = width * height * 4;
    if raw.len() < expected {
        return Err(format!(
            "lot mask buffer {} < {} px",
            raw.len() / 4,
            expected / 4
        ));
    }
    let base_cell = surface.and_then(|pixels| extract_atlas_cell(pixels, base_tile));
    // 优先级瀑布顺序（引擎 shader w→z→y→x；边框带先于同通道主色）。
    const PRIORITY: [(usize, bool); 8] = [
        (3, true),
        (3, false),
        (2, true),
        (2, false),
        (1, true),
        (1, false),
        (0, true),
        (0, false),
    ];
    let mut out = vec![0u8; expected];
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let px = &raw[index * 4..index * 4 + 4];
            let value = [
                f32::from(px[0]) / 255.0,
                f32::from(px[1]) / 255.0,
                f32::from(px[2]) / 255.0,
                f32::from(px[3]) / 255.0,
            ];
            let winner = PRIORITY.into_iter().find(|(channel, is_border)| {
                let border = if *is_border {
                    value[*channel] <= 0.5 + border_widths[*channel]
                } else {
                    true
                };
                value[*channel] > 0.5 - border_widths[*channel] && border
            });
            let offset = index * 4;
            match winner {
                Some((channel, true)) => {
                    out[offset..offset + 3].copy_from_slice(&borders[channel]);
                }
                Some((channel, false)) => {
                    out[offset..offset + 3].copy_from_slice(&colors[channel][0..3]);
                }
                None => match base_cell.as_ref() {
                    Some((cw, ch, pixels)) => {
                        // 图集 U 轴与 mask 列序相反（§5b）；像素中心采样。
                        let u = 1.0 - (x as f32 + 0.5) / width as f32;
                        let v = (y as f32 + 0.5) / height as f32;
                        let sx = ((u * *cw as f32) as usize).min(*cw - 1);
                        let sy = ((v * *ch as f32) as usize).min(*ch - 1);
                        let src = (sy * *cw + sx) * 4;
                        out[offset..offset + 3].copy_from_slice(&pixels[src..src + 3]);
                    }
                    None => out[offset..offset + 3].copy_from_slice(&[92, 113, 100]),
                },
            }
            out[offset + 3] = 255;
        }
    }
    Ok(out)
}

pub(crate) fn decode_lot_surface_png(
    current: &Package,
    manager: &PackageManager,
    key: sc_properties::Key,
) -> Result<(String, SurfacePixels), String> {
    let (bytes, _, _) =
        find_resource_across_packages_named(current, manager, key.instance, &[RW4_MODEL_TYPE])
            .ok_or_else(|| {
                format!(
                    "Lot Textures 0x{:08X} not found in open packages",
                    key.instance
                )
            })?;
    let file = rw4::Rw4File::parse(&bytes)
        .map_err(|error| format!("Lot Textures parse failed: {error}"))?;
    let section = file
        .sections_of_type(rw4::SectionType::TEXTURE)
        .next()
        .map(|s| s.number)
        .ok_or_else(|| "Lot Textures has no texture section".to_string())?;
    let texture = file
        .decode_texture(&bytes, section)
        .map_err(|error| format!("Lot Textures decode failed: {error}"))?;
    let rgba = texture
        .decode_top_mip_rgba()
        .map_err(|error| format!("Lot Textures pixel decode failed: {error}"))?;
    let pixels = SurfacePixels {
        width: u32::from(texture.width),
        height: u32::from(texture.height),
        rgba: rgba.clone(),
    };
    Ok((
        encode_rgba_png(u32::from(texture.width), u32::from(texture.height), rgba)?,
        pixels,
    ))
}

/// LotMask 地面图：定位 raster 资源 → 四层量化 → PNG（任何失败转为诊断消息）。
/// 查找顺序：当前包 → 所有已打开包（SCP 在全部已加载索引中查找，
/// LotMask 引用常指向 graphics 包，Key 的 type/group 多为 0）。
fn decode_lot_mask_png(
    current: &Package,
    manager: &PackageManager,
    key: sc_properties::Key,
    colors: [[u8; 4]; 4],
) -> Result<(String, String, (u32, u32), Vec<u8>), String> {
    // 返回：(量化图 PNG, 原始权重 RGBA 字节流 base64, 尺寸, 原始字节)。
    if let Some(entry_id) = find_raster_entry(current, key) {
        return decode_lot_mask_entry(current, &entry_id, colors);
    }
    if let Ok(packages) = manager.all_packages() {
        for package in &packages {
            if let Some(entry_id) = find_raster_entry(package, key) {
                return decode_lot_mask_entry(package, &entry_id, colors);
            }
        }
    }
    Err(format!(
        "LotMask raster 0x{:08X} is missing (it may live in a package that is not open)",
        key.instance
    ))
}

/// LOD1~4 模型跨包定位：精确 TGI（须为模型类型）→ 当前包按 instance 扫描
/// （忽略 group）→ 其它已打开包。返回各级位置与缺失诊断；LOD2-4 常与
/// property 不同包（EP1/graphics），故必须回报 package_id。
fn resolve_lod_model_refs(
    current: &Package,
    current_package_id: u64,
    manager: &PackageManager,
    keys: [Option<sc_properties::Key>; 4],
) -> (Vec<Option<LodModelRef>>, Vec<String>) {
    let mut refs = Vec::with_capacity(4);
    let mut diagnostics = Vec::new();
    for (index, key) in keys.into_iter().enumerate() {
        let Some(key) = key else {
            refs.push(None);
            continue;
        };
        let exact = ResourceId {
            type_id: key.type_id,
            group: key.group,
            instance: key.instance,
        };
        let locate = |package: &Package| -> Option<ResourceId> {
            if let Some(entry) = package.entry(exact) {
                if entry.id.type_id == RW4_MODEL_TYPE {
                    return Some(entry.id);
                }
            }
            package
                .entries()
                .iter()
                .find(|entry| {
                    entry.id.type_id == RW4_MODEL_TYPE && entry.id.instance == key.instance
                })
                .map(|entry| entry.id)
        };
        let mut found: Option<(u64, ResourceId)> =
            locate(current).map(|tgi| (current_package_id, tgi));
        if found.is_none() {
            found = manager.all_packages_with_ids().ok().and_then(|packages| {
                packages
                    .iter()
                    .find_map(|(id, package)| locate(package).map(|tgi| (*id, tgi)))
            });
        }
        match found {
            Some((package_id, tgi)) => refs.push(Some(LodModelRef {
                package_id,
                tgi: TgiDto {
                    type_id: tgi.type_id,
                    group: tgi.group,
                    instance: tgi.instance,
                },
            })),
            None => {
                diagnostics.push(format!(
                    "LOD{} model resource is missing (it may live in a package that is not open)",
                    index + 1
                ));
                refs.push(None);
            }
        }
    }
    (refs, diagnostics)
}

/// SCP 定位语义：先精确 TGI（须为 raster 类型），再按 instance + raster
/// 类型扫描（忽略 group）。
pub(crate) fn find_raster_entry(package: &Package, key: sc_properties::Key) -> Option<ResourceId> {
    const RASTER_TYPE: u32 = 0x2F4E_681C;
    let exact = ResourceId {
        type_id: key.type_id,
        group: key.group,
        instance: key.instance,
    };
    if let Some(entry) = package.entry(exact) {
        if entry.id.type_id == RASTER_TYPE {
            return Some(exact);
        }
    }
    package
        .entries()
        .iter()
        .find(|entry| entry.id.type_id == RASTER_TYPE && entry.id.instance == key.instance)
        .map(|entry| entry.id)
}

fn decode_lot_mask_entry(
    package: &Package,
    entry_id: &ResourceId,
    colors: [[u8; 4]; 4],
) -> Result<(String, String, (u32, u32), Vec<u8>), String> {
    let entry = package
        .entry(*entry_id)
        .ok_or_else(|| "LotMask raster resource is missing".to_string())?;
    if u64::from(entry.decompressed_size) > RESOURCE_DATA_MAX {
        return Err("LotMask raster exceeds the size limit".to_string());
    }
    let data = package
        .read(entry)
        .map_err(|error| format!("LotMask raster read failed: {error}"))?;
    let raster = rw4::RasterImage::parse(&data)
        .map_err(|error| format!("LotMask raster parse failed: {error}"))?;
    if !raster.is_raw_rgba() {
        return Err(format!(
            "LotMask raster uses compressed pixel format {}",
            raster.pixel_format
        ));
    }
    let mut rgba = raster
        .decode_lot_mask_rgba(&colors)
        .map_err(|error| error.to_string())?;
    // 原始通道权重图（未阈值化）：RGBA 字节 = LotColor1-4 覆盖权重
    // （CHANNEL_TO_COLOR: A,R,G,B → 通道 1-4）。引擎 shader 对 mask 做
    // dot(colors, masks) 线性软混合，通道值 0-255 为渐变权重（边界
    // 过渡带），二值化会丢失绿地等弱覆盖区（用户对拍 2026-09-12）。
    let mut raw = raster
        .decode_top_mip_rgba()
        .map_err(|error| error.to_string())?;
    let dims = (raster.width, raster.height);
    // 行序翻转（2026-09-12 用户对拍定论）：引擎 mask 行 0 = 北（+Y），
    // 而 three flipY=false 下 PNG 行 0 显示在 -Y——不翻转则地面上下
    // 颠倒（图书馆停车场出现在建筑上方，游戏在下方）。§31.4 当初的
    // flipY=false 决定方向相反，在此统一翻转，所有消费方（默认贴图/
    // 精细合成/足迹锚定）自动一致。
    let (w, h) = (raster.width as usize, raster.height as usize);
    for row in 0..h / 2 {
        let top = row * w * 4;
        let bottom = (h - 1 - row) * w * 4;
        for i in 0..w * 4 {
            rgba.swap(top + i, bottom + i);
            raw.swap(top + i, bottom + i);
        }
    }
    let quantized_png = encode_rgba_png(raster.width, raster.height, rgba)?;
    // 原始权重图以未压缩 RGBA 字节流的 base64 下发（A = LC4 权重）。
    // 若编码为 PNG 走前端 canvas，预乘 alpha 会按 LC4 权重压缩 LC1-3
    // （见 DTO 字段注释），故此处不做 PNG。
    use base64::Engine as _;
    let raw_base64 = base64::engine::general_purpose::STANDARD.encode(&raw);
    Ok((quantized_png, raw_base64, dims, raw))
}

/// LotColor1-4（0x0D02D586..89）RGBA；A = 地面贴图索引（引擎 16 格图集，
/// C# GroundTextureConverter 即此语义）。缺失用 SCP 的默认黑/红/绿/蓝。
/// RGB 分量是**线性**色值：引擎在 sRGB 输出端做伽马编码，此处出字节时
/// 同步编码（2026-09-13 消防局对拍：线性直出 21,24,21 近黑，编码后
/// 82,87,81 与游戏一致），消费方（量化图/精细着色/锚定）直接使用。
/// 沿 `Parent`(`0x00B2CCCB`) 链展平属性（引擎口径：本级优先，父级补缺，逐级递归）。
///
/// 实现留在 `sc_properties::flatten_parent_inheritance`（不依赖 dbpf），此处只提供
/// "跨包解析父级" 的 resolver：显式 group 必须匹配，仅无 group 的引用按实例查找。
pub(crate) fn flatten_lot_parents(
    root: sc_properties::PropertyFile,
    current: &Package,
    manager: &PackageManager,
) -> sc_properties::PropertyFile {
    flatten_lot_parents_with_sources(root, current, manager, &[])
}

/// 同 `flatten_lot_parents`，额外用 `sources`（通常是 SimCity_Graphics/Game
/// 的独立句柄）兜底父级查找。
///
/// 派生 lot（如 `0xDBF54200` @ SimCity_Graphics）的 `LotColor1-4` /
/// `Lot Textures` 常常只存在于 **SimCity_Game.package** 的父级链里；会话
/// 打开时 Game 不在 manager 的已打开包集合中，父链就会断在中间——四通道
/// 落到引擎回退色（黑/红/绿/蓝）、图集回退本地占位 tile，表现为"部分地面
/// 死黑 + 部分占位草皮"。`locate_sim_source_packages` 能在不注册进包池的
/// 前提下按路径打开这两个源包，供 resolver 只读查找。
pub(crate) fn flatten_lot_parents_with_sources(
    root: sc_properties::PropertyFile,
    current: &Package,
    manager: &PackageManager,
    sources: &[(String, Package)],
) -> sc_properties::PropertyFile {
    // Game graphics and EcoGame simulation properties share instance IDs. An
    // explicit parent group must also match when the parent is in another
    // package. Otherwise a script loaded first can terminate the graphics chain.
    let mut opened = manager.all_packages().unwrap_or_default();
    opened.retain(|p| p.path() != current.path());
    opened.sort_by_key(|p| p.path().parent() != current.path().parent());
    sc_properties::flatten_parent_inheritance(root, |key| {
        let lookup = |package: &Package| {
            let entry = package.entries().iter().find(|entry| {
                entry.id.type_id == PROPERTY_RESOURCE_TYPE
                    && entry.id.instance == key.instance
                    && (key.group == 0 || entry.id.group == key.group)
            })?;
            sc_properties::PropertyFile::parse(&package.read(entry).ok()?).ok()
        };
        lookup(current)
            .or_else(|| opened.iter().find_map(|package| lookup(package)))
            .or_else(|| sources.iter().find_map(|(_, package)| lookup(package)))
    })
}

const LOT_COLOR_HASHES: [u32; 4] = [0x0D02_D586, 0x0D02_D587, 0x0D02_D588, 0x0D02_D589];

/// 派生 lot 可在本级声明图集或部分颜色，剩余地表属性由父级补齐。
pub(crate) fn resolve_lot_properties(
    root: sc_properties::PropertyFile,
    current: &Package,
    manager: &PackageManager,
    store: &sc_store::Store,
) -> sc_properties::PropertyFile {
    if root.get(sc_properties::PARENT_HASH).is_none() {
        return flatten_lot_parents(root, current, manager);
    }
    let properties = flatten_lot_parents(root.clone(), current, manager);
    if lot_chain_resolved(&properties) {
        return properties;
    }
    let sources = locate_sim_source_packages(manager, store).unwrap_or_default();
    if sources.is_empty() {
        return properties;
    }
    flatten_lot_parents_with_sources(root, current, manager, &sources)
}

fn lot_chain_resolved(properties: &sc_properties::PropertyFile) -> bool {
    LOT_COLOR_HASHES
        .iter()
        .all(|hash| lot_color_value(properties, *hash).is_some())
        && matches!(
            properties.get(0x0CCB_7FD4).and_then(|property| property.scalar()),
            Some(sc_properties::Value::Key(key)) if key.instance != 0
        )
}

fn lot_color_value(
    properties: &sc_properties::PropertyFile,
    hash: u32,
) -> Option<&sc_properties::Value> {
    let property = properties.get(hash)?;
    // 部分原版模板把 LotColor 编码为单元素数组。
    match property
        .scalar()
        .or_else(|| property.array().and_then(|values| values.first()))
    {
        color @ Some(sc_properties::Value::ColorRgba { .. }) => color,
        _ => None,
    }
}

#[cfg(test)]
mod derived_lot_parent_chain {
    use super::*;

    #[test]
    fn preview_resolves_parent_colors_when_leaf_already_has_atlas() {
        let Ok(graphics) = std::env::var("SC_DERIVED_LOT_GRAPHICS") else {
            eprintln!("skipping: SC_DERIVED_LOT_GRAPHICS unset");
            return;
        };
        let manager = PackageManager::new();
        let (package_id, package) = manager.insert(Package::open(&graphics).unwrap()).unwrap();
        let id = ResourceId {
            type_id: PROPERTY_RESOURCE_TYPE,
            group: 0x43E1_C000,
            instance: 0x5B5A_23D8,
        };
        let data = package
            .read(package.entry(id).expect("derived lot property"))
            .unwrap();
        let leaf = sc_properties::PropertyFile::parse(&data).unwrap();
        assert!(leaf.get(0x0CCB_7FD4).is_some(), "leaf supplies the atlas");
        assert!(LOT_COLOR_HASHES.iter().all(|hash| leaf.get(*hash).is_none()));

        let store = sc_store::Store::open(":memory:").unwrap();
        let preview = build_lot_editor_session(
            &data,
            &package,
            &manager,
            &store,
            LotEditorSessionRequest {
                package_id,
                tgi: TgiDto {
                    type_id: id.type_id,
                    group: id.group,
                    instance: id.instance,
                },
            },
            None,
        )
        .unwrap();
        assert_eq!(preview.lot_colors_authored, [true; 4]);
        assert_eq!(preview.lot_colors.map(|color| color[3]), [7, 1, 7, 7]);
        assert_eq!(preview.lot_base_tile, 14);
        assert_eq!(preview.lot_tile_period, Some([10.0, 10.0]));
        assert!(preview.lot_mask_raw_rgba.is_some());
        assert!(preview.lot_surface_png.is_some());
        assert!(preview.lot_normal_atlas_png.is_some());
    }

    /// 回归（2026-11-06 用户实证 0xDBF54200）：派生 lot 位于 Graphics，父级
    /// 授权（LotColor1-4 / Lot Textures）只在 Game。会话只打开 Graphics 时
    /// 父链断裂 → 四通道回退黑/红/绿/蓝 + 占位草皮；用源包句柄重试后必须
    /// 全部 authored，且 Lot Textures 可见。
    ///
    /// 需要真实游戏包：设置 SC_DERIVED_LOT_GRAPHICS / SC_DERIVED_LOT_GAME。
    #[test]
    fn game_source_fallback_resolves_inherited_lot_authorization() {
        let (Ok(graphics), Ok(game)) = (
            std::env::var("SC_DERIVED_LOT_GRAPHICS"),
            std::env::var("SC_DERIVED_LOT_GAME"),
        ) else {
            eprintln!("skipping: SC_DERIVED_LOT_GRAPHICS / SC_DERIVED_LOT_GAME unset");
            return;
        };
        const INSTANCE: u32 = 0xDBF5_4200;
        let graphics = Package::open(&graphics).expect("open graphics");
        let game = Package::open(&game).expect("open game");
        let entry = graphics
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == 0x00B1_B104 && entry.id.instance == INSTANCE)
            .cloned()
            .expect("derived lot property");
        let raw = sc_properties::PropertyFile::parse_with_limits(
            &graphics.read(&entry).unwrap(),
            sc_properties::ParseLimits::default(),
        )
        .unwrap();

        // 只打开 Graphics（父级所在的 Game 不在 manager 里）。
        let manager = PackageManager::new();
        let broken = flatten_lot_parents(raw.clone(), &graphics, &manager);
        assert!(
            !lot_chain_resolved(&broken),
            "without Game the inherited authorization must be missing"
        );
        let (_, authored) = lot_colors(&sc_properties::LotEditorDocument::from_property_file(
            broken,
        ));
        assert!(!authored.iter().any(|value| *value));

        let sources = vec![("SimCity_Game.package".to_string(), game)];
        let fixed = flatten_lot_parents_with_sources(raw, &graphics, &manager, &sources);
        let document = sc_properties::LotEditorDocument::from_property_file(fixed);
        let (colors, authored) = lot_colors(&document);
        assert_eq!(authored, [true, true, true, true]);
        assert_eq!(colors[0][3], 7, "LotColor1.A = pattern index 7");
        assert!(document.lot_textures.is_some(), "Lot Textures inherited");
    }
}

/// LotColor1-4 提取（raster 工作台 read_lot_material 共用）。
pub(crate) fn lot_colors(document: &sc_properties::LotEditorDocument) -> ([[u8; 4]; 4], [bool; 4]) {
    const FALLBACKS: [[u8; 4]; 4] = [[0, 0, 0, 0], [255, 0, 0, 0], [0, 255, 0, 0], [0, 0, 255, 0]];
    let mut colors = FALLBACKS;
    let mut authored = [false; 4];
    for (index, hash) in LOT_COLOR_HASHES.iter().enumerate() {
        if let Some(sc_properties::Value::ColorRgba { r, g, b, a }) =
            lot_color_value(&document.properties, *hash)
        {
            authored[index] = true;
            colors[index] = [
                linear_to_srgb_byte(*r),
                linear_to_srgb_byte(*g),
                linear_to_srgb_byte(*b),
                // A = 图集 tile 索引本体（0-15 整数存为 float：图书馆实证
                // a=3/1/8/3；旧 ×16 换算会全部 clamp 成 15 → 单材质 bug）
                a.clamp(0.0, 15.0).round() as u8,
            ];
        }
    }
    (colors, authored)
}

/// LotBorderColor1-4（0xD7AF042-45，线性 ColorRgba → sRGB RGB）与
/// borderWidth1-4（0xD7AF046-49，Float）——地面 mask 渐变带的描边色/半宽
///（addOverlay：maskCenters = 0.5 − borderWidth，borderChk = 0.5 + borderWidth）。
/// 颜色缺失回退浅灰（156,156,156）；宽度缺失 = 0（无边框带自然为空集）。
/// 第三返回值 = **边框图案索引**（LotBorderColor.A，0-15）：引擎边框带的
/// 质感进法线图案图集（borderNormalsIdx），与主区 LotColor.A 平行。
pub(crate) fn lot_borders(
    document: &sc_properties::LotEditorDocument,
) -> ([[u8; 3]; 4], [f32; 4], [u8; 4]) {
    const BORDER_COLOR_HASHES: [u32; 4] = [0x0D7A_F042, 0x0D7A_F043, 0x0D7A_F044, 0x0D7A_F045];
    const BORDER_WIDTH_HASHES: [u32; 4] = [0x0D7A_F046, 0x0D7A_F047, 0x0D7A_F048, 0x0D7A_F049];
    let mut colors = [[156u8; 3]; 4];
    let mut widths = [0.0f32; 4];
    let mut pattern_indices = [0u8; 4];
    for (index, hash) in BORDER_COLOR_HASHES.iter().enumerate() {
        let property = document.properties.get(*hash);
        let value = property
            .and_then(|p| p.scalar())
            .or_else(|| property.and_then(|p| p.array()).and_then(|v| v.first()));
        if let Some(sc_properties::Value::ColorRgba { r, g, b, a }) = value {
            colors[index] = [
                linear_to_srgb_byte(*r),
                linear_to_srgb_byte(*g),
                linear_to_srgb_byte(*b),
            ];
            pattern_indices[index] = a.clamp(0.0, 15.0).round() as u8;
        }
    }
    for (index, hash) in BORDER_WIDTH_HASHES.iter().enumerate() {
        let property = document.properties.get(*hash);
        let value = property
            .and_then(|p| p.scalar())
            .or_else(|| property.and_then(|p| p.array()).and_then(|v| v.first()));
        if let Some(sc_properties::Value::Float(f)) = value {
            widths[index] = *f;
        }
    }
    (colors, widths, pattern_indices)
}

/// 底图格三级来源（引擎 CPU 侧反编译逐字，= lot_composite.rs `base_tile_of`）：
/// `0x0CCB7FD6`（Int32 0..15）优先 → 缺失时由 `0x0CCB7FD2/FD3` 逐分量取 min 后
/// `round((min+1/64)×4)` 推导（x + y×4）→ 顶点默认 8。真实资产两种来源都出现
///（457EA9DB 用推导 = 4、65A873B3 用 FD6 = 1），不可硬编码草地格。
pub(crate) fn lot_base_tile(document: &sc_properties::LotEditorDocument) -> (usize, &'static str) {
    let value_of = |hash: u32| -> Option<&sc_properties::Value> {
        let property = document.properties.get(hash);
        property
            .and_then(|p| p.scalar())
            .or_else(|| property.and_then(|p| p.array()).and_then(|v| v.first()))
    };
    if let Some(sc_properties::Value::Int32(v)) = value_of(0x0CCB_7FD6) {
        return ((*v).clamp(0, 15) as usize, "0x0CCB7FD6");
    }
    if let (Some(sc_properties::Value::Vector2(a)), Some(sc_properties::Value::Vector2(b))) =
        (value_of(0x0CCB_7FD2), value_of(0x0CCB_7FD3))
    {
        let round = |v: f32| (v + 0.5).floor() as i32;
        let rx = round((a[0].min(b[0]) + 1.0 / 64.0) * 4.0);
        let ry = round((a[1].min(b[1]) + 1.0 / 64.0) * 4.0);
        return ((rx + ry * 4).clamp(0, 15) as usize, "0x0CCB7FD2/FD3 推导");
    }
    (8, "默认")
}

/// 线性 0..1 → sRGB 字节（与 lot_compose 探针 to_rgba8 同公式）。
fn linear_to_srgb_byte(linear: f32) -> u8 {
    let linear = if linear.is_finite() {
        linear.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let srgb = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// 测试用 LotColor 表（LC1=黑, LC2=红, LC3=绿, LC4=蓝回退色，A=tile 索引）。
#[cfg(test)]
const FALLBACK_LOT_COLORS_TEST: [[u8; 4]; 4] =
    [[0, 0, 0, 0], [255, 0, 0, 1], [0, 255, 0, 2], [0, 0, 255, 3]];

fn encode_rgba_png_bytes(width: u32, height: u32, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    let image = image::RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "raster pixel buffer size mismatch".to_string())?;
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|error| format!("raster PNG encode failed: {error}"))?;
    Ok(png)
}

fn encode_rgba_png(width: u32, height: u32, rgba: Vec<u8>) -> Result<String, String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    encode_rgba_png_bytes(width, height, rgba).map(|png| STANDARD.encode(png))
}

// ---- 通用图像预览：TGA / CUR(ICO) / Greyscale Map ----

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenericImagePreviewData {
    pub image_kind: String,
    pub width: u32,
    pub height: u32,
    pub png_base64: String,
}

/// TGA（type 2/10，24/32bpp；10 为 RLE）。header 18B：
/// `[id_len, cmap_type, image_type, cmap_spec(5), x(2), y(2), w(2), h(2), bpp, desc]`。
fn decode_tga(data: &[u8]) -> Result<GenericImagePreviewData, String> {
    if data.len() < 18 {
        return Err("tga: truncated header".into());
    }
    let id_len = data[0] as usize;
    let cmap_type = data[1];
    let image_type = data[2];
    let width = u16::from_le_bytes([data[12], data[13]]) as u32;
    let height = u16::from_le_bytes([data[14], data[15]]) as u32;
    let bpp = data[16] as usize;
    let top_down = data[17] & 0x20 != 0;
    let rle = image_type == 10;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(format!("tga: implausible dims {width}x{height}"));
    }
    if cmap_type != 0 || (image_type != 2 && image_type != 10) || (bpp != 24 && bpp != 32) {
        return Err(format!(
            "tga: unsupported type {image_type}/{cmap_type}/{bpp}bpp"
        ));
    }
    let bytes_pp = bpp / 8;
    let px_count = width as usize * height as usize;
    let mut bgr = vec![0u8; px_count * bytes_pp];
    let src = &data[18 + id_len..];
    if rle {
        let mut read = 0usize;
        let mut written = 0usize;
        while written < px_count {
            if read >= src.len() {
                return Err("tga: rle packet stream truncated".into());
            }
            let packet = src[read];
            read += 1;
            let count = (packet & 0x7f) as usize + 1;
            if written + count > px_count {
                return Err("tga: rle overflow".into());
            }
            if packet & 0x80 != 0 {
                if read + bytes_pp > src.len() {
                    return Err("tga: rle packet pixel truncated".into());
                }
                for i in 0..count {
                    bgr[(written + i) * bytes_pp..(written + i + 1) * bytes_pp]
                        .copy_from_slice(&src[read..read + bytes_pp]);
                }
                read += bytes_pp;
            } else {
                let take = count * bytes_pp;
                if read + take > src.len() {
                    return Err("tga: raw packet truncated".into());
                }
                bgr[written * bytes_pp..(written + count) * bytes_pp]
                    .copy_from_slice(&src[read..read + take]);
                read += take;
            }
            written += count;
        }
    } else {
        let take = px_count * bytes_pp;
        if src.len() < take {
            return Err("tga: pixel data truncated".into());
        }
        bgr.copy_from_slice(&src[..take]);
    }
    let mut rgba = Vec::with_capacity(px_count * 4);
    for row in 0..height as usize {
        // TGA 默认自底向上存储；top_down 位置位时才按原序。
        let src_row = if top_down {
            row
        } else {
            height as usize - 1 - row
        };
        for col in 0..width as usize {
            let at = (src_row * width as usize + col) * bytes_pp;
            rgba.extend_from_slice(&[
                bgr[at + 2],
                bgr[at + 1],
                bgr[at],
                bgr.get(at + 3).copied().unwrap_or(255),
            ]);
        }
    }
    Ok(GenericImagePreviewData {
        image_kind: "tga".into(),
        width,
        height,
        png_base64: encode_rgba_png(width, height, rgba)?,
    })
}

/// CUR/ICO 容器。取第一个目录项；32bpp 位为 BGRA（bottom-up），16bpp 为
/// RGB555，另带 1bpp AND mask（直接忽略，预览透明度用 alpha 通道）。
fn decode_cursor(data: &[u8]) -> Result<GenericImagePreviewData, String> {
    if data.len() < 6 || data[0] != 0 || data[1] != 0 {
        return Err("cursor: bad magic".into());
    }
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    if count == 0 || data.len() < 6 + count * 16 {
        return Err("cursor: empty directory".into());
    }
    let entry = &data[6..22];
    let width = if entry[0] == 0 { 256 } else { entry[0] as u32 };
    let height = if entry[1] == 0 { 256 } else { entry[1] as u32 };
    let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
    let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
    if offset + size > data.len() || width == 0 || height == 0 {
        return Err("cursor: entry out of range".into());
    }
    let bmp = &data[offset..offset + size];
    // PNG 内嵌变体（Vista+）
    if bmp.len() >= 8 && bmp[0] == 0x89 && &bmp[1..4] == b"PNG" {
        let png = encode_rgba_png(
            width,
            height,
            image::load_from_memory(bmp)
                .map_err(|e| format!("cursor: embedded png decode failed: {e}"))?
                .to_rgba8()
                .into_raw(),
        )?;
        return Ok(GenericImagePreviewData {
            image_kind: "cursor".into(),
            width,
            height,
            png_base64: png,
        });
    }
    if bmp.len() < 40 {
        return Err("cursor: missing bitmap header".into());
    }
    let bpp = u16::from_le_bytes([bmp[14], bmp[15]]) as usize;
    let stride = ((width as usize * bpp + 31) / 32) * 4;
    let xor_len = stride * height as usize;
    if bpp != 32 && bpp != 24 && bpp != 16 {
        return Err(format!("cursor: unsupported {bpp}bpp"));
    }
    if bmp.len() < 40 + xor_len {
        return Err("cursor: pixel data truncated".into());
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height as usize {
        let src_row = height as usize - 1 - row;
        let line = &bmp[40 + src_row * stride..40 + (src_row + 1) * stride];
        for col in 0..width as usize {
            let at = col * (bpp / 8);
            let (r, g, b, a) = match bpp {
                32 => (line[at + 2], line[at + 1], line[at], line[at + 3]),
                24 => (line[at + 2], line[at + 1], line[at], 255),
                _ => {
                    let v = u16::from_le_bytes([line[at], line[at + 1]]);
                    (
                        (((v >> 10) & 0x1f) as u8) << 3,
                        (((v >> 5) & 0x1f) as u8) << 3,
                        ((v & 0x1f) as u8) << 3,
                        255,
                    )
                }
            };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    Ok(GenericImagePreviewData {
        image_kind: "cursor".into(),
        width,
        height,
        png_base64: encode_rgba_png(width, height, rgba)?,
    })
}

/// Greyscale Map：20 字节大端头 `[0, width, height, channel_code, byte_count]`，
/// code 1 = 单通道灰度、2 = RGBA、7 = 16-bit 大端单通道（Game 包 256²
/// 高度图实证：131092 = 20 + 256×256×2）；像素紧随。
fn decode_greyscale(data: &[u8]) -> Result<GenericImagePreviewData, String> {
    if data.len() < 20 {
        return Err("greyscale: truncated header".into());
    }
    let width = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let height = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
    let channel_code = u32::from_be_bytes([data[12], data[13], data[14], data[15]]);
    let declared = u32::from_be_bytes([data[16], data[17], data[18], data[19]]) as usize;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(format!("greyscale: implausible dims {width}x{height}"));
    }
    let px_count = width as usize * height as usize;
    let body = &data[20..];
    let mut rgba = Vec::with_capacity(px_count * 4);
    match channel_code {
        1 => {
            if body.len() < px_count {
                return Err("greyscale: 8-bit data truncated".into());
            }
            for &g in &body[..px_count] {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        2 => {
            if body.len() < px_count * 4 {
                return Err("greyscale: rgba data truncated".into());
            }
            for px in body[..px_count * 4].chunks_exact(4) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], px[3]]);
            }
        }
        7 => {
            if body.len() < px_count * 2 {
                return Err("greyscale: 16-bit data truncated".into());
            }
            // 高 8 位即灰度（u16 全幅归一化的快速近似，地形高度图观感足够）
            for px in body[..px_count * 2].chunks_exact(2) {
                let g = px[0];
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        code => return Err(format!("greyscale: unknown channel code {code}")),
    }
    let _ = declared;
    Ok(GenericImagePreviewData {
        image_kind: "greyscale".into(),
        width,
        height,
        png_base64: encode_rgba_png(width, height, rgba)?,
    })
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_image_preview(
    state: State<'_, AppState>,
    request: RasterPreviewRequest,
) -> Result<GenericImagePreviewData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, _package, _manager, _store| {
            if data.len() >= 18 && data[0] == 0 && data[1] == 0 {
                if let Ok(cursor) = decode_cursor(data) {
                    return Ok(cursor);
                }
            }
            if data.len() >= 18 && data[1] == 0 && (data[2] == 2 || data[2] == 10) {
                if let Ok(tga) = decode_tga(data) {
                    return Ok(tga);
                }
            }
            decode_greyscale(data).map_err(PackageError::InvalidArgument)
        },
    )
    .await
}

// ---- PE 精细渲染：模型材质解析（migration.md §18.4） ----

const RW4_MODEL_TYPE: u32 = 0x2F4E_681B;
const RASTER_IMAGE_TYPE: u32 = 0x2F4E_681C;

/// 跨包定位资源（当前包 → 所有已打开包，对齐 SCP"全部已加载索引"语义）。
/// 跨包查找资源，附来源包文件名（诊断信息用）。
fn find_resource_across_packages_named(
    current: &Package,
    manager: &PackageManager,
    instance: u32,
    type_ids: &[u32],
) -> Option<(Vec<u8>, u32, String)> {
    let lookup = |pkg: &Package| -> Option<(Vec<u8>, u32, String)> {
        let entry = pkg
            .entries()
            .iter()
            .find(|e| type_ids.contains(&e.id.type_id) && e.id.instance == instance)?
            .clone();
        let name = pkg
            .path()
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some((pkg.read(&entry).ok()?, entry.id.type_id, name))
    };
    lookup(current).or_else(|| {
        manager
            .all_packages()
            .ok()?
            .iter()
            .find_map(|pkg| lookup(pkg))
    })
}

/// 从 raster 或 RW4 包裹资源解出顶层 RGBA（不可解返回 None）。

/// 槽位贴图跨包解析：解出顶层 RGBA + 诊断串（instance/来源包/格式/尺寸）。
///
/// slot0 的 f32 参数表（paletteF32）不是颜色——2026-09-08 源码实证
/// row0=(palU,palU2,interiorScale,interiorOffset)，旧"资产调色板"解读作废。
fn resolve_slot_texture(
    bytes: &[u8],
    type_id: u32,
    instance: u32,
    pkg_name: &str,
) -> Option<(Vec<u8>, u32, u32, String)> {
    if type_id == RASTER_IMAGE_TYPE {
        let raster = rw4::RasterImage::parse(bytes).ok()?;
        let rgba = raster.decode_top_mip_rgba().ok()?;
        return Some((
            rgba,
            raster.width,
            raster.height,
            format!(
                "0x{instance:08X} [{pkg_name} raster pixFmt{} {}x{}]",
                raster.pixel_format, raster.width, raster.height
            ),
        ));
    }
    let file = rw4::Rw4File::parse(bytes).ok()?;
    let number = file
        .sections_of_type(rw4::SectionType::TEXTURE)
        .next()?
        .number;
    let texture = file.decode_texture(bytes, number).ok()?;
    let kind = match texture.texture_type {
        rw4::TEXTURE_TYPE_DXT1 => "DXT1",
        rw4::TEXTURE_TYPE_DXT5 => "DXT5",
        rw4::TEXTURE_TYPE_RAW_BGRA => "rawBGRA",
        rw4::TEXTURE_TYPE_PALETTE_F32 => "paletteF32",
        _ => "other",
    };
    let rgba = texture.decode_top_mip_rgba().ok()?;
    Some((
        rgba,
        u32::from(texture.width),
        u32::from(texture.height),
        format!(
            "0x{instance:08X} [{pkg_name} rw4 {kind} {}x{}]",
            texture.width, texture.height
        ),
    ))
}

/// 材质烘焙上下文（§27 公式）：slot0 参数表 + slot1 tint + slot4 palette 原始像素。
struct MaterialBake {
    params: Vec<[f32; 4]>,
    param_cols: usize,
    tint_rgba: Vec<u8>,
    tint_w: usize,
    tint_h: usize,
    palette_rgba: Vec<u8>,
    pal_w: usize,
    pal_h: usize,
}

/// 单个材质的跨包解析产物（调色板 + 四张通道 PNG，均可为 None）。
struct MaterialResources {
    bake: Option<MaterialBake>,
    base_color_png: Option<Vec<u8>>,
    /// slot0 原始纹理（**车辆/prop 槽位语义 = 漫反射**；建筑 slot0 是参数表
    /// 不在此列）。仅无参数表材质下发——车辆彩色 diffuse（slot1 是其
    /// 灰度副本，建筑槽位语义误用会得到灰车，2026-10-05 实证）。
    slot0_png: Option<Vec<u8>>,
    normal_png: Option<Vec<u8>>,
    roughness_png: Option<Vec<u8>>,
    ao_png: Option<Vec<u8>>,
    /// slot1 原始 color control map（tint 着色器查表键）
    tint_png: Option<Vec<u8>>,
    /// slot4 原始 256×8 调色板
    palette_png: Option<Vec<u8>>,
    /// slot3 原始 shader map（源码语义：B=specularity、A=窗洞/Interior 位置
    /// 预留 5b；kind1 simple 路径的 roughness 反转灰度独立导出，互不影响）
    shader_png: Option<Vec<u8>>,
    /// slot5 原始 interior map（预渲染房间图集；alpha=逐窗灯亮通道，5b。
    /// 旧"relief 高度图"解读作废——图内容即房间/亮灯，与 building4 六采样器
    /// 一一对应：slot0=参数表/1=tint/2=法线/3=shaderMap/4=调色板/5=interiorMap）
    interior_png: Option<Vec<u8>>,
    /// slot0 参数表 f32 字节（row-major cols×4）
    params_f32: Option<Vec<u8>>,
    param_cols: usize,
    /// 槽位解析诊断（instance/来源包/格式/尺寸，逐行）
    diag: String,
}

/// 从 RGBA 取单通道转灰度 PNG（`invert` 时按 255-v 反转）。
fn channel_gray_png(
    rgba: &[u8],
    width: u32,
    height: u32,
    channel: usize,
    invert: bool,
) -> Option<Vec<u8>> {
    let mut gray = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let v = px[channel];
        let v = if invert { 255 - v } else { v };
        gray.extend_from_slice(&[v, v, v, 255]);
    }
    encode_rgba_png_bytes(width, height, gray).ok()
}

/// 解析指定 MATERIAL section 的槽位资源（源码实证语义，migration.md §27）：
/// slot0 = 参数表（f32：row0=(palU,palU2,interiorScale,interiorOffset)、
/// row1=regionXform、row2=regionXform2）/ slot1 = color control map（有参数表
/// 时为 tint 查表键；无参数表时即 simple diffuse 漫反射色）/ slot2 = normal
/// （标准切线空间 RGB，B=沿法线轴；A=spec→AO 代理）/ slot3 = shader map
/// （B=spec → 反转成 roughness）/ slot4 = 256×8 tint palette。
#[cfg(test)]
#[path = "prop_preview_audit.rs"]
mod prop_preview_audit;

#[path = "prop_preview_uv.rs"]
mod prop_preview_uv;
use prop_preview_uv::prop_preview_uv_kind;

/// Color inputs for the native mesh preview. Keep material lookup, palette
/// coordinates and the vehicle/prop slot-0 rule shared with the lot editor.
#[cfg(not(tauri_host))]
pub enum MeshPaint {
    Palette(Vec<[f32; 3]>),
    Diffuse(Vec<u8>),
}

#[cfg(not(tauri_host))]
pub fn mesh_paint(
    state: Option<&AppState>,
    package: &Package,
    file: &rw4::Rw4File,
    data: &[u8],
    material_section: u32,
    mesh: &rw4::DecodedMesh,
) -> Option<MeshPaint> {
    let local;
    let manager = if let Some(state) = state {
        state.packages.as_ref()
    } else {
        local = PackageManager::new();
        &local
    };
    let resources = resolve_material_resources(file, data, package, manager, material_section);
    if let Some(bake) = resources.bake {
        return bake_vertex_colors(mesh, &bake).map(MeshPaint::Palette);
    }
    resources.slot0_png.or(resources.base_color_png).map(MeshPaint::Diffuse)
}

fn resolve_material_resources(
    file: &rw4::Rw4File,
    data: &[u8],
    package: &Package,
    manager: &PackageManager,
    material_section: u32,
) -> MaterialResources {
    let slots: Vec<rw4::TextureSlotRef> = file
        .decode_material(data, material_section)
        .ok()
        .and_then(|m| match m {
            rw4::MaterialSection::Decoded(decoded) => {
                Some(decoded.texture_slots().copied().collect::<Vec<_>>())
            }
            rw4::MaterialSection::Raw(_) => None,
        })
        .unwrap_or_default();
    let slot_diag: std::cell::RefCell<std::collections::BTreeMap<u32, String>> = Default::default();
    let slot_rgba = |slot: u32| -> Option<(Vec<u8>, u32, u32)> {
        let instance = slots
            .iter()
            .find(|r| r.slot_byte() as u32 == slot)
            .map(|r| r.texture_instance)
            .filter(|i| *i != 0)?;
        let (bytes, type_id, pkg_name) = find_resource_across_packages_named(
            package,
            manager,
            instance,
            &[RASTER_IMAGE_TYPE, RW4_MODEL_TYPE],
        )?;
        let (rgba, w, h, diag) = resolve_slot_texture(&bytes, type_id, instance, &pkg_name)?;
        slot_diag.borrow_mut().insert(slot, diag);
        Some((rgba, w, h))
    };

    let mut resources = MaterialResources {
        bake: None,
        base_color_png: None,
        slot0_png: None,
        normal_png: None,
        roughness_png: None,
        ao_png: None,
        tint_png: None,
        palette_png: None,
        shader_png: None,
        interior_png: None,
        params_f32: None,
        param_cols: 0,
        diag: String::new(),
    };
    // slot0 f32 参数表（源码 building5UnpackDataViewPS：palU/palU2/interior/
    // regionXform/regionXform2 逐行对应 row0-3）
    let mut params: Option<(Vec<[f32; 4]>, usize)> = None;
    if let Some(instance) = slots
        .iter()
        .find(|r| r.slot_byte() == 0)
        .map(|r| r.texture_instance)
        .filter(|i| *i != 0)
    {
        if let Some((bytes, _, pkg_name)) =
            find_resource_across_packages_named(package, manager, instance, &[RW4_MODEL_TYPE])
        {
            if let Ok(tex_file) = rw4::Rw4File::parse(&bytes) {
                if let Some(sec) = tex_file
                    .sections_of_type(rw4::SectionType::TEXTURE)
                    .next()
                    .map(|s| s.number)
                {
                    if let Ok(tex) = tex_file.decode_texture(&bytes, sec) {
                        if let Ok(pixels) = tex.decode_palette_f32() {
                            slot_diag.borrow_mut().insert(
                                0,
                                format!(
                                    "0x{instance:08X} [{pkg_name} rw4 paletteF32 {}x{}（参数表：row0=palU/palU2/interior、row1=regionXform、row2=top、row3=padding/room）]",
                                    tex.width, tex.height
                                ),
                            );
                            params = Some((pixels, usize::from(tex.width)));
                        }
                    }
                }
            }
        }
    }
    let slot1 = slot_rgba(1);
    // slot4 = 256×8 tint palette（512×16，2×2 像素块）——烘焙链最终查色表
    let palette_raw = slot_rgba(4);
    // 组装烘焙上下文（building4 链：有 slot0 参数表时 slot1 = tint 查表键）
    let has_params = params.is_some();
    let mut baked = false;
    if let (
        Some((params_table, param_cols)),
        Some((tint_rgba, tint_w, tint_h)),
        Some((pal_rgba, pal_w, pal_h)),
    ) = (params, slot1.clone(), palette_raw)
    {
        if param_cols > 0 {
            resources.tint_png = encode_rgba_png_bytes(tint_w, tint_h, tint_rgba.clone()).ok();
            resources.palette_png = encode_rgba_png_bytes(pal_w, pal_h, pal_rgba.clone()).ok();
            let mut f32_bytes = Vec::with_capacity(params_table.len() * 16);
            for texel in &params_table {
                for value in texel {
                    f32_bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
            resources.params_f32 = Some(f32_bytes);
            resources.param_cols = param_cols;
            resources.bake = Some(MaterialBake {
                params: params_table,
                param_cols,
                tint_rgba,
                tint_w: usize::try_from(tint_w).unwrap_or(0),
                tint_h: usize::try_from(tint_h).unwrap_or(0),
                palette_rgba: pal_rgba,
                pal_w: usize::try_from(pal_w).unwrap_or(0),
                pal_h: usize::try_from(pal_h).unwrap_or(0),
            });
            baked = true;
        }
    }
    if !baked {
        // 无 building4 参数表 = simple diffuse 链：slot1 即漫反射贴图。
        // 旧"R→调色板 LUT"产物为 (palU,palU2,0.125) 垃圾色，已废弃。
        if let Some((rgba, width, height)) = slot1 {
            resources.base_color_png = encode_rgba_png_bytes(width, height, rgba).ok();
        }
        // 车辆/prop 槽位语义：slot0 = 彩色漫反射（vehicleSetupSHParams 的
        // diffuseSampler）。仅无参数表材质解析（建筑 slot0 是 f32 参数表，
        // 上方已消费）。
        if !has_params {
            if let Some((rgba, width, height)) = slot_rgba(0) {
                resources.slot0_png = encode_rgba_png_bytes(width, height, rgba).ok();
            }
        }
        // Raw 材质（无纹理引用可走）：prop/杂件模型的贴图在**模型文件自身的
        // TEXTURE section**（垃圾桶 0x903A704C 实证：#11=彩色 diffuse 256×256、
        // #13=法线；材质段仅含参数无引用）。按序取 [0]=diffuse→slot0_png、
        // [1]=normal→normal_png。建筑模型 Decoded 材质走槽位语义，不受影响。
        // 【限定 slots 空】车辆 Decoded 材质若也被文件扫描，会被模型文件里的
        // 2×2 占位纹理覆盖 slot0 = 白车回归（2026-10-05 实测）。
        if !has_params && slots.is_empty() {
            let file_textures: Vec<(Vec<u8>, u32, u32)> = file
                .sections_of_type(rw4::SectionType::TEXTURE)
                .filter_map(|sec| {
                    let tex = file.decode_texture(data, sec.number).ok()?;
                    let rgba = tex.decode_top_mip_rgba().ok()?;
                    Some((rgba, u32::from(tex.width), u32::from(tex.height)))
                })
                .collect();
            if let Some((rgba, width, height)) = file_textures.first() {
                resources.slot0_png = encode_rgba_png_bytes(*width, *height, rgba.clone()).ok();
            }
            if file_textures.len() > 1 {
                let (rgba, width, height) = &file_textures[1];
                resources.normal_png = encode_rgba_png_bytes(*width, *height, rgba.clone()).ok();
            }
        }
    }
    // slot2：标准切线空间法线（B=沿法线轴，平坦≈128,128,255）+ A=spec（AO 代理）
    if let Some((rgba, width, height)) = slot_rgba(2) {
        resources.ao_png = channel_gray_png(&rgba, width, height, 3, false);
        resources.normal_png = encode_rgba_png_bytes(width, height, rgba).ok();
    }
    // slot3：源码语义（migration.md §28）B=specularity（×kBuildingSpecOverdrive=2
    // 为 specStrength）、A=窗洞/Interior 位置（5b）→ tint 链导出原始 RGBA；
    // kind1 simple 路径沿用旧 roughness 反转灰度
    if let Some((rgba, width, height)) = slot_rgba(3) {
        resources.roughness_png = channel_gray_png(&rgba, width, height, 2, true);
        resources.shader_png = encode_rgba_png_bytes(width, height, rgba).ok();
    }
    // slot5：interior map 图集（5b 假内景；用户目视 mat6_slot5.png 证实为
    // 预渲染房间图+亮灯）。旧 relief 高度图导出（slot5 alpha→灰度 bump_png）
    // 已随 LOTM v9 移除：前端视差已回滚、从不加载该图，逐材质多传一张 PNG
    // 纯属 IPC 浪费（金样本实测 +253KB）。
    if let Some((rgba, width, height)) = slot_rgba(5) {
        resources.interior_png = encode_rgba_png_bytes(width, height, rgba).ok();
    }
    for slot in 0..=5u32 {
        if let Some(line) = slot_diag.borrow().get(&slot) {
            resources.diag.push_str(&format!("  slot{slot} {line}\n"));
        }
    }
    resources
}

/// 逐 mesh UV 类型：0=无 / 1=常规贴图（FLOAT2 或 FLOAT4≤8）/ 2=tint 着色器
/// （FLOAT4 大坐标 facade 世界投影）。
pub(crate) fn mesh_uv_kind(mesh: &rw4::DecodedMesh) -> u8 {
    let mut kind = 0u8;
    for vertex in &mesh.vertices {
        for (element, value) in &vertex.components {
            if element.usage != rw4::DeclarationUsage::TexCoord {
                continue;
            }
            match value {
                rw4::ComponentValue::Float2(_) => kind = kind.max(1),
                rw4::ComponentValue::Float4(f) => {
                    if f[0].abs() <= 8.0 && f[1].abs() <= 8.0 {
                        kind = kind.max(1);
                    } else {
                        kind = kind.max(2);
                    }
                }
                _ => {}
            }
        }
    }
    // A facade mesh must have a usable FLOAT4 on every vertex.  Otherwise the
    // GLB exporter would have to zero-fill TEXCOORD_2/3 for the missing
    // vertices, which presents as windows that work only on one part of a
    // building.  Keep such mixed streams on the ordinary material path.
    // Plugin-authored building containers (SC5 Asset Editor exports) declare
    // the tint chain for every mesh but author facade UVs that can stay below
    // world-projection magnitude; those meshes also carry D3DCOLOR (the
    // parameter-table column), so COLOR + all-vertex FLOAT4 is an equally
    // reliable facade signature.  Census over all 2278 exportable meshes in
    // SimCity_Graphics showed zero classification flips with this relaxation.
    let any_color = mesh.vertices.iter().any(|v| v.d3d_color_g().is_some());
    let has_facade = !mesh.vertices.is_empty()
        && mesh.vertices.iter().all(|v| facade_uv4(v).is_some())
        && (mesh.vertices.iter().any(|v| {
            facade_uv4(v)
                .map(|f| f.iter().any(|value| value.abs() > 8.0))
                .unwrap_or(false)
        }) || any_color);
    if has_facade {
        return 2;
    }
    kind.min(1)
}

/// Return the facade projection FLOAT4 rather than the first TEXCOORD.  Some
/// RW4 declarations contain a regular FLOAT2 beside facade data; selecting the
/// first entry made the exported Top UV point at the ordinary diffuse UV and
/// caused window relief/glass to vary within one mesh.
fn facade_uv4(vertex: &rw4::DecodedVertex) -> Option<[f32; 4]> {
    vertex
        .components
        .iter()
        .filter_map(|(element, value)| {
            if element.usage != rw4::DeclarationUsage::TexCoord {
                return None;
            }
            match value {
                rw4::ComponentValue::Float4(f) => {
                    let score = f.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
                    Some((score, *f))
                }
                _ => None,
            }
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, f)| f)
}

/// facade 顶点色烘焙（building4 源码逐字，migration.md §27）：
/// `baseUv = frac(uv) * regionXform.xy + regionXform.zw` → tint 查表（slot1）
/// → palette 查色（slot4，`BuildingPaletteSample`：subsample = tint.rg ×
/// kPaletteInvSize×0.5 + kPaletteInvSize×0.25；tint.b 为亮度 ×2）。
/// 源码行绑定：row0=(palU,palU2,interiorScale,interiorOffset)、row1=regionXform、
/// row2=regionXform2；**palette V = buildingVariation（实例数据 × 1/8，
/// 0..7 行）不在参数表内**——查看器无实例数据，固定取 variation 行 0
/// （kPaletteSize = int2(256,8)，512×16 物理 = 2×2 块/采样点）。
/// 顶点 materialIndex = D3DCOLOR.G（= 游戏 In.color.r，D3DCOLOR 内存为
/// B,G,R,A 字节序）。无 D3DCOLOR 或参数表的网格返回 None。
fn bake_vertex_colors(mesh: &rw4::DecodedMesh, bake: &MaterialBake) -> Option<Vec<[f32; 3]>> {
    // BuildingPaletteVariationVS(buildingType) = buildingType / 8；无实例数据取行 0
    const BUILDING_VARIATION: f32 = 0.0;
    const K_PALETTE_INV_SIZE: [f32; 2] = [1.0 / 256.0, 1.0 / 8.0];
    let any = mesh.vertices.iter().any(|v| v.d3d_color_g().is_some());
    if !any || bake.param_cols == 0 || bake.tint_w == 0 || bake.pal_w == 0 {
        return None;
    }
    Some(
        mesh.vertices
            .iter()
            .map(|v| {
                const FALLBACK: [f32; 3] = [1.0, 1.0, 1.0];
                let Some(m) = v.d3d_color_g().map(|g| g as usize) else {
                    return FALLBACK;
                };
                let Some(xform) = bake.params.get(bake.param_cols + m).copied() else {
                    return FALLBACK;
                };
                let Some(pal_origin) = bake.params.get(m).copied() else {
                    return FALLBACK;
                };
                let Some(f) = facade_uv4(v) else {
                    return FALLBACK;
                };
                let bu = (f[0] - f[0].floor()) * xform[0] + xform[2];
                let bv = (f[1] - f[1].floor()) * xform[1] + xform[3];
                let tx = ((bu - bu.floor()).clamp(0.0, 0.999) * bake.tint_w as f32) as usize;
                let ty = ((bv - bv.floor()).clamp(0.0, 0.999) * bake.tint_h as f32) as usize;
                let Some(t) = bake.tint_rgba.get((ty * bake.tint_w + tx) * 4..) else {
                    return FALLBACK;
                };
                // uvsBase = (palU, buildingVariation, palU, kSurfacePalV)；
                // row0.y 是 palU2（Top 层列号），不是 V。
                let pu = pal_origin[0]
                    + f32::from(t[0]) / 255.0 * (K_PALETTE_INV_SIZE[0] * 0.5)
                    + K_PALETTE_INV_SIZE[0] * 0.25;
                let pv = BUILDING_VARIATION
                    + f32::from(t[1]) / 255.0 * (K_PALETTE_INV_SIZE[1] * 0.5)
                    + K_PALETTE_INV_SIZE[1] * 0.25;
                let px = ((pu - pu.floor()).clamp(0.0, 0.999) * bake.pal_w as f32) as usize;
                let py = ((pv - pv.floor()).clamp(0.0, 0.999) * bake.pal_h as f32) as usize;
                let Some(p) = bake.palette_rgba.get((py * bake.pal_w + px) * 4..) else {
                    return FALLBACK;
                };
                let bright = f32::from(t[2]) / 255.0 * 2.0;
                [
                    (f32::from(p[0]) * bright / 255.0).clamp(0.0, 1.0),
                    (f32::from(p[1]) * bright / 255.0).clamp(0.0, 1.0),
                    (f32::from(p[2]) * bright / 255.0).clamp(0.0, 1.0),
                ]
            })
            .collect(),
    )
}

/// PE 精细渲染：一次返回模型全部网格 GLB（COLOR_0 按**每 mesh 材质**烘焙）
/// + 逐材质贴图 PNG（0x2001A 绑定表）+ 槽位诊断文本，经原始字节通道传输
/// （`LOT_MODEL_PAYLOAD_MAGIC` v5 容器），取代前端 1+N 次 section 请求。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteExportRequest {
    pub path: String,
    pub data_base64: String,
}

/// 前端 GLTFExporter 产物落盘（路径来自保存对话框；工具本地写自己的导出）。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn write_export_file(request: WriteExportRequest) -> Result<(), CommandError> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let bytes = STANDARD
        .decode(request.data_base64)
        .map_err(|error| PackageError::InvalidArgument(format!("bad base64: {error}")))?;
    if bytes.len() > 512 * 1024 * 1024 {
        return Err(CommandError::from(PackageError::InvalidArgument(
            "export payload exceeds 512MB".into(),
        )));
    }
    std::fs::write(&request.path, bytes)
        .map_err(|error| PackageError::InvalidArgument(format!("write failed: {error}")))?;
    Ok(())
}

// ---- 小人部件模型（GI_Simm 家族，props 文档 §3.1）----

/// 小人 impostor class 22706EFA 的部件模型 key（探针 23/23 本地实证）。
const SIM_BODY_KEYS: [u32; 3] = [0xE553_7FAB, 0xA4EB_8B32, 0xFAC9_B16D];
const SIM_HEAD_KEYS: [u32; 20] = [
    0x22A4_45FE,
    0xF4B8_45DF,
    0x92EA_C3EB,
    0xC351_2C8A,
    0xB93F_52B2,
    0xE662_6E09,
    0x157D_7231,
    0x5007_7BB0,
    0x446B_BC79,
    0x612B_41F5,
    0xBBB3_6488,
    0x359D_E97F,
    0x7655_0072,
    0xC54F_FD13,
    0x35E2_F199,
    0x55DF_9CAE,
    0xFF47_2323,
    0x279C_922A,
    0x97EF_A2B7,
    0x4F49_47B7,
];
/// "SIMF"（小端 u32 0x464D4953）。
const SIM_PARTS_MAGIC: u32 = 0x464D_4953;

/// 定位小人模型所在的 Graphics/Game 包：优先已打开的同名包，否则从
/// 已打开包路径向上找 `SimCityData/`（ecogame_dirs 同款推导），再退
/// 用户设置的 game_data_path。
pub(crate) fn locate_sim_source_packages(
    manager: &PackageManager,
    store: &sc_store::Store,
) -> Result<Vec<(String, Package)>, PackageError> {
    let mut found: Vec<(String, Package)> = Vec::new();
    let mut has =
        |name: &str, found: &mut Vec<(String, Package)>| found.iter().any(|(n, _)| n == name);
    if let Ok(all) = manager.all_packages_with_ids() {
        for (_, pkg) in &all {
            let Some(name) = pkg.path().file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.eq_ignore_ascii_case("SimCity_Graphics.package")
                || name.eq_ignore_ascii_case("SimCity_Game.package")
            {
                if !has(name, &mut found) {
                    found.push((name.to_string(), Package::open(pkg.path())?));
                }
            }
        }
    }
    if found.len() < 2 {
        // 从已打开包路径向上找 SimCityData 目录 + 设置目录，双路兜底
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(all) = manager.all_packages_with_ids() {
            for (_, pkg) in &all {
                let mut dir = pkg.path().parent().map(|p| p.to_path_buf());
                for _ in 0..4 {
                    let Some(d) = dir else { break };
                    candidates.push(d.join("SimCityData"));
                    dir = d.parent().map(|p| p.to_path_buf());
                }
            }
        }
        if let Ok(Some(settings)) = store.app_settings() {
            if let Some(game_data_path) = settings.game_data_path {
                candidates.push(PathBuf::from(&game_data_path));
            }
        }
        for dir in candidates {
            if found.iter().any(|(n, _)| n == "SimCity_Graphics.package")
                && found.iter().any(|(n, _)| n == "SimCity_Game.package")
            {
                break;
            }
            for name in ["SimCity_Graphics.package", "SimCity_Game.package"] {
                if has(name, &mut found) {
                    continue;
                }
                let path = dir.join(name);
                if path.is_file()
                    && let Ok(package) = Package::open(&path)
                {
                    found.push((name.to_string(), package));
                }
            }
        }
    }
    if found.is_empty() {
        return Err(PackageError::PackageNotFound(0));
    }
    Ok(found)
}

/// PE 真小人渲染的全局资产通道：提取 23 个小人部件模型（身体+头部，
/// props 文档 §3.1）为 LOTM 载荷序列。
///
/// 容器（小端）：`"SIMF" | u32 version=1 | u32 part_count`，每部件
/// `u32 instance | u8 kind(0=身体,1=头部) | u32 len | LOTM v10 字节`。
/// 前端按 kind 分组随机合成（身体原点 + 头挂颈点 + outfit tint）。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_sim_parts(
    state: State<'_, AppState>,
) -> Result<crate::host::Binary, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || -> Result<crate::host::Binary, PackageError> {
        let sources = locate_sim_source_packages(&manager, &store)?;
        let mut out = Vec::new();
        out.extend_from_slice(&SIM_PARTS_MAGIC.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // part_count 占位
        let mut part_count = 0u32;
        for (kind, keys) in [(0u8, &SIM_BODY_KEYS[..]), (1u8, &SIM_HEAD_KEYS[..])] {
            for key in keys {
                let Some(package) = sources
                    .iter()
                    .find(|(_, pkg)| {
                        pkg.entries()
                            .iter()
                            .any(|e| e.id.type_id == 0x2F4E_681B && e.id.instance == *key)
                    })
                    .map(|(_, p)| p)
                else {
                    continue; // 单部件缺失跳过（探针实证 23/23 命中）
                };
                let Some(entry) = package
                    .entries()
                    .iter()
                    .find(|e| e.id.type_id == 0x2F4E_681B && e.id.instance == *key)
                    .cloned()
                else {
                    continue;
                };
                let data = package.read(&entry)?;
                let file = rw4::Rw4File::parse(&data)?;
                let lotm = build_lot_model_payload_for_test(&file, &data, package, &manager, *key);
                out.extend_from_slice(&key.to_le_bytes());
                out.push(kind);
                out.extend_from_slice(&(lotm.len() as u32).to_le_bytes());
                out.extend_from_slice(&lotm);
                part_count += 1;
            }
        }
        let count_at = 8usize;
        out[count_at..count_at + 4].copy_from_slice(&part_count.to_le_bytes());
        Ok(crate::host::binary(out))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_lot_model_meshes(
    state: State<'_, AppState>,
    request: LotModelMeshesRequest,
) -> Result<crate::host::Binary, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let payload = read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi.clone(),
        move |data, package, manager, _store| {
            if request.tgi.type_id != RW4_MODEL_TYPE {
                return Err(PackageError::InvalidArgument(
                    "lot model meshes requires an RW4 model resource".into(),
                ));
            }
            let file = rw4::Rw4File::parse(data)?;
            Ok(build_lot_model_payload_for_test(
                &file,
                data,
                package,
                manager,
                request.tgi.instance,
            ))
        },
    )
    .await?;
    Ok(crate::host::binary(payload))
}

/// Export one LOD model as an editable `.blend` (mesh + six-slot materials).
///
/// The payload is the same LOTM the source-file page's six-slot export uses,
/// so both entry points describe the asset identically. Blender runs in
/// background mode on a staged copy; `path` is the user-chosen destination.
#[cfg_attr(tauri_host, tauri::command)]
pub async fn export_lot_model_blend(
    state: State<'_, AppState>,
    request: ExportLotModelBlendRequest,
) -> Result<(), CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let target = std::path::PathBuf::from(&request.path);
    let asset_name = request
        .asset_name
        .clone()
        .unwrap_or_else(|| format!("0x{:08X}", request.tgi.instance));
    let tgi = request.tgi.clone();
    let label = format!("{:08X}:{:08X}:{:08X}", tgi.type_id, tgi.group, tgi.instance);
    let payload = read_resource_with(
        manager,
        store,
        request.package_id,
        tgi.clone(),
        move |data, package, manager, _store| {
            if tgi.type_id != RW4_MODEL_TYPE {
                return Err(PackageError::InvalidArgument(
                    "lot model blend export requires an RW4 model resource".into(),
                ));
            }
            let file = rw4::Rw4File::parse(data)?;
            Ok(build_lot_model_payload_for_test(
                &file,
                data,
                package,
                manager,
                tgi.instance,
            ))
        },
    )
    .await?;
    crate::host::spawn_blocking(move || {
        crate::lot_model_blend::export_to(&payload, &target, &label, &asset_name)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::internal)
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportLotModelBlendRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    /// Absolute destination path ending in `.blend`.
    pub path: String,
    #[serde(default)]
    pub asset_name: Option<String>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropModelsResponse {
    pub resolutions: Vec<crate::prop_models::ResolvedPropModel>,
}

/// PE 精细替换：lot prop resourceID → RW4 模型 TGI（含 EcoGame 包自注册）。
/// 详见 crate::prop_models 模块文档。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn resolve_prop_models(
    state: State<'_, AppState>,
    request: crate::prop_models::PropModelsRequest,
) -> Result<PropModelsResponse, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let resolutions = crate::host::spawn_blocking(move || {
        // Keep existing helper handles alive while other views consume their
        // returned model IDs. insert() now reuses an already-open source path.
        // 直挂模型 prop 的模型实体可能位于游戏源包（Graphics/Game），
        // ensure they are open so the direct-model fallback can find them
        //（脚本表链路原本只依赖 EcoGame 注册，不受影响）。
        if let Ok(sources) = locate_sim_source_packages(&manager, &store) {
            for (_, package) in sources {
                let _ = manager.insert(package);
            }
        }
        crate::prop_models::resolve_all(&manager, &request.resource_ids)
    })
    .await
    .map_err(|error| CommandError::internal(format!("prop model resolve failed: {error}")))?
    .map_err(CommandError::from)?;
    Ok(PropModelsResponse { resolutions })
}

/// PE 关闭时卸载 prop 解析自动注册的 EcoGame 包（会话范围=注册范围，
/// 防止脚本包污染全局资源查找池——同实例跨包碰撞曾致 lot 渲染概率异常）。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn release_prop_model_packages(state: State<'_, AppState>) -> Result<u32, CommandError> {
    let manager = Arc::clone(&state.packages);
    let released = crate::host::spawn_blocking(move || {
        crate::prop_models::release_registered(&manager)
    })
    .await
    .map_err(|error| CommandError::internal(format!("release failed: {error}")))?
    .map_err(CommandError::from)?;
    Ok(released as u32)
}

/// 组装 LOTM 容器：按 MeshMaterialAssignment（0x2001A）逐 mesh 配材质。
///
/// 布局（小端）：`magic | version | mesh_count`，每 mesh `u32 len + GLB`
/// （COLOR_0 烘焙 + TEXCOORD_1.xy=materialIndex/255+内景种子 + TEXCOORD_2/3=
/// facade 世界投影 UV）；`material_count`，每材质 8 张 PNG（base/normal/rough/
/// ao/tintRaw/palette/shaderMap/interiorMap）+ 参数表 f32 + paramCols；每 mesh
/// `u32 material_index + u8 uv_kind`；末尾 `u32 diag_len + UTF-8 诊断文本`
/// （mesh↔material↔slot 贴图及其来源包，供 info 面板复制复盘）。绑定缺失/
/// 材质不可解时回退第一个可解码材质；完全无材质则指向占位空材质。
/// v7 = v6 + 每材质第 8 张 PNG（slot5 interior map，5b 假内景）+
/// TEXCOORD_1 升 VEC4（.y = 内景随机种子）。
/// v8 = v7 + 每材质第 9 张 PNG（slot5 alpha = relief 高度灰度，浮雕 bumpMap）。
/// v9 = v8 − 第 9 张 PNG（前端视差已回滚、reliefPng 从不加载，停发省 IPC；
/// 前端解析器同时兼容 v8/v9）。
pub(crate) fn build_lot_model_payload_for_test(
    file: &rw4::Rw4File,
    data: &[u8],
    package: &Package,
    manager: &PackageManager,
    model_instance: u32,
) -> Vec<u8> {
    let bindings = file.decode_mesh_material_bindings(data);
    let fallback_material = file
        .sections_of_type(rw4::SectionType::MATERIAL)
        .find_map(|s| {
            let decoded = file.decode_material(data, s.number).ok()?;
            matches!(decoded, rw4::MaterialSection::Decoded(_)).then_some(s.number)
        });
    let pkg_name = package
        .path()
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut glbs: Vec<Vec<u8>> = Vec::new();
    let mut mesh_material: Vec<u32> = Vec::new();
    let mut mesh_uv_kinds: Vec<u8> = Vec::new();
    let mut material_sections: Vec<u32> = Vec::new();
    let mut material_resources: Vec<MaterialResources> = Vec::new();
    // 诊断：mesh 行 + 材质块（slot0-5 instance/来源包/格式/尺寸）
    let mut mesh_diag: Vec<String> = Vec::new();
    const MESH_DIAG_CAP: usize = 400;
    let mut mesh_diag_truncated = 0usize;

    for section in file.sections_of_type(rw4::SectionType::MESH) {
        let mesh = match file.decode_mesh(data, section.number) {
            Ok(mesh) => mesh,
            Err(_) => continue,
        };
        if !mesh.is_exportable() {
            continue;
        }
        let bound_section = bindings
            .iter()
            .find(|b| b.mesh_section == section.number)
            .map(|b| b.material_section)
            .or(fallback_material)
            .unwrap_or(u32::MAX);
        let (material_index, added_material) = match material_sections
            .iter()
            .position(|number| *number == bound_section)
        {
            Some(index) => (index as u32, false),
            None => {
                material_resources.push(resolve_material_resources(
                    file,
                    data,
                    package,
                    manager,
                    bound_section,
                ));
                material_sections.push(bound_section);
                ((material_resources.len() - 1) as u32, true)
            }
        };
        let colors = material_resources[material_index as usize]
            .bake
            .as_ref()
            .and_then(|bake| bake_vertex_colors(&mesh, bake));
        let uv_kind = prop_preview_uv_kind(
            &mesh,
            material_resources[material_index as usize].params_f32.is_some(),
        );
        // 逐 mesh 选列/投影诊断（「对称窗只渲染一半/墙面花纹半缺失」取证，
        // 2026-09-26）：g 列 = 逐顶点 D3DCOLOR.G（tint 着色器参数表列号），
        // distinct>1 的 mesh 存在跨列三角形 → regionXform 逐顶点插值可能
        // 把部分三角形混到无关图集区域；facade = FLOAT4 TexCoord 有无
        // （缺失 ⇒ TEXCOORD_2/3 不导出 ⇒ Top 层/掏空全失效）。
        let g_values: Vec<u8> = mesh
            .vertices
            .iter()
            .map(|v| v.d3d_color_g().unwrap_or(0))
            .collect();
        let g_min = g_values.iter().min().copied().unwrap_or(0);
        let g_max = g_values.iter().max().copied().unwrap_or(0);
        let g_distinct: std::collections::HashSet<u8> = g_values.iter().copied().collect();
        let facade_any = mesh.vertices.iter().any(|v| {
            v.components.iter().any(|(e, val)| {
                e.usage == rw4::DeclarationUsage::TexCoord
                    && matches!(val, rw4::ComponentValue::Float4(_))
            })
        });
        let mut diag_line = format!(
            "mesh #{:<4} verts={:<6} tris={:<6} uvKind={} → material #{} (idx {}) facade={} g=[{}-{}]×{}",
            section.number,
            mesh.vertices.len(),
            mesh.triangles.len(),
            uv_kind,
            bound_section,
            material_index,
            facade_any,
            g_min,
            g_max,
            g_distinct.len(),
        );
        let mat_indices: Vec<f32> = mesh
            .vertices
            .iter()
            .map(|v| f32::from(v.d3d_color_g().unwrap_or(0)))
            .collect();
        let glb = sc_exporter::export_glb_with_colors(
            &mesh,
            None,
            &[],
            sc_exporter::EmbeddedTextures::default(),
            colors.as_deref(),
            Some(&mat_indices),
        );
        if glb.bytes.len() > MESH_GLB_MAX_BYTES {
            diag_line.push_str(&format!("  [GLB {} B 超限跳过]", glb.bytes.len()));
            mesh_diag_truncated += 1;
            if added_material {
                // Do not serialize a material that no exported mesh references.
                // The old order produced the exact meshes=0/materials=1 orphan
                // payload that made a valid package look like an orphan shape.
                material_resources.pop();
                material_sections.pop();
            }
        } else {
            glbs.push(glb.bytes);
            mesh_material.push(material_index);
            mesh_uv_kinds.push(uv_kind);
        }
        if mesh_diag.len() < MESH_DIAG_CAP {
            mesh_diag.push(diag_line);
        } else {
            mesh_diag_truncated += 1;
        }
    }

    // 诊断文本
    let mut diag = format!(
        "LOTM v9 | model: {pkg_name} instance=0x{model_instance:08X} | meshes={} materials={} | bindings={}\n",
        glbs.len(),
        material_resources.len(),
        bindings.len(),
    );
    diag.push_str(&mesh_diag.join("\n"));
    diag.push('\n');
    if mesh_diag_truncated > 0 {
        diag.push_str(&format!("…（另有 {mesh_diag_truncated} 条 mesh 略）\n"));
    }
    for (index, (section, resources)) in material_sections
        .iter()
        .zip(&material_resources)
        .enumerate()
    {
        diag.push_str(&format!(
            "material #{} (idx {}) paramCols={} bake={}\n{}",
            section,
            index,
            resources.param_cols,
            if resources.bake.is_some() {
                "有"
            } else {
                "无（slot1 走 diffuse）"
            },
            resources.diag,
        ));
    }

    let mut out = Vec::new();
    out.extend_from_slice(&LOT_MODEL_PAYLOAD_MAGIC.to_le_bytes());
    // v10 = v9 + 每材质第 9 张 PNG（slot0 原始纹理，车辆/prop 漫反射；
    // 前端解析器同时兼容 v9/v10）
    out.extend_from_slice(&10u32.to_le_bytes());
    out.extend_from_slice(&(glbs.len() as u32).to_le_bytes());
    for glb in &glbs {
        out.extend_from_slice(&(glb.len() as u32).to_le_bytes());
        out.extend_from_slice(glb);
    }
    out.extend_from_slice(&(material_resources.len() as u32).to_le_bytes());
    for material in &material_resources {
        for png in [
            &material.base_color_png,
            &material.normal_png,
            &material.roughness_png,
            &material.ao_png,
            &material.tint_png,
            &material.palette_png,
            &material.shader_png,
            &material.interior_png,
            &material.slot0_png,
        ] {
            match png {
                Some(bytes) => {
                    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                    out.extend_from_slice(bytes);
                }
                None => out.extend_from_slice(&0u32.to_le_bytes()),
            }
        }
        match &material.params_f32 {
            Some(bytes) => {
                out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(bytes);
            }
            None => out.extend_from_slice(&0u32.to_le_bytes()),
        }
        out.extend_from_slice(&(material.param_cols as u32).to_le_bytes());
    }
    for (index, uv_kind) in mesh_material.iter().zip(&mesh_uv_kinds) {
        out.extend_from_slice(&index.to_le_bytes());
        out.push(*uv_kind);
    }
    out.extend_from_slice(&(diag.len() as u32).to_le_bytes());
    out.extend_from_slice(diag.as_bytes());
    out
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_raster_preview(
    state: State<'_, AppState>,
    request: RasterPreviewRequest,
) -> Result<RasterPreviewData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    // 默认视图对齐原 SCP：四层量化（RasterChannel.Preview）。
    let view = match request.channel.as_deref() {
        None => rw4::RasterView::Quantized,
        Some(name) => rw4::RasterView::from_name(name).ok_or_else(|| {
            CommandError::from(PackageError::InvalidArgument(format!(
                "unknown raster channel {name}"
            )))
        })?,
    };
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, _package, _manager, _store| {
            let raster = rw4::RasterImage::parse(data)?;
            let mut decodable = false;
            let mut png_base64 = None;
            if raster.is_raw_rgba() {
                if let Ok(rgba) = raster.render_view(view, &rw4::DEFAULT_QUANTIZED_COLORS) {
                    if let Ok(png) = encode_rgba_png(raster.width, raster.height, rgba) {
                        png_base64 = Some(png);
                        decodable = true;
                    }
                }
            }
            Ok(RasterPreviewData {
                raster_type: raster.raster_type,
                width: raster.width,
                height: raster.height,
                mip_count: raster.mip_count,
                pixel_size: raster.pixel_size,
                pixel_format: raster.pixel_format,
                channel: view.name().to_string(),
                decodable,
                png_base64,
            })
        },
    )
    .await
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn patch_property_overlay(
    state: State<'_, AppState>,
    request: PropertyPatchRequest,
) -> Result<PropertyPatchResult, CommandError> {
    let manager = Arc::clone(&state.packages);
    crate::host::spawn_blocking(move || {
        let tgi: ResourceId = request.tgi.clone().into();
        if tgi.type_id != PROPERTY_RESOURCE_TYPE {
            return Err(CommandError::from(PackageError::InvalidArgument(
                "property patch requires a property resource".into(),
            )));
        }
        let package = manager
            .get(request.package_id)
            .map_err(CommandError::from)?;
        let package_path = fs::canonicalize(package.path())
            .map_err(PackageError::Io)
            .map_err(CommandError::from)?;
        let output_path = PathBuf::from(&request.output_path);
        if output_path.exists()
            && fs::canonicalize(&output_path).ok().as_deref() == Some(package_path.as_path())
        {
            return Err(CommandError::from(PackageError::InvalidArgument(
                "property overlay output cannot replace the source package".into(),
            )));
        }
        let entry = package
            .entry(tgi)
            .ok_or(PackageError::ResourceNotFound(tgi))
            .map_err(CommandError::from)?;
        if u64::from(entry.decompressed_size) > RESOURCE_DATA_MAX {
            return Err(CommandError::from(PackageError::LimitExceeded(
                RESOURCE_DATA_MAX as usize,
            )));
        }
        let data = package
            .read(entry)
            .map_err(PackageError::Dbpf)
            .map_err(CommandError::from)?;
        let mut file = sc_properties::PropertyFile::parse_with_limits(
            &data,
            sc_properties::ParseLimits::default(),
        )
        .map_err(PackageError::Properties)
        .map_err(CommandError::from)?;
        let changed_hashes =
            apply_property_patches(&mut file, &request.patches).map_err(CommandError::from)?;
        let property_data = file
            .encode_canonical()
            .map_err(PackageError::Properties)
            .map_err(CommandError::from)?;
        let overlay = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
            tgi,
            property_data.clone(),
        )])
        .map_err(PackageError::Overlay)
        .map_err(CommandError::from)?;
        if overlay.len() as u64 > PROPERTY_OVERLAY_MAX {
            return Err(CommandError::from(PackageError::OutputLimitExceeded(
                PROPERTY_OVERLAY_MAX,
            )));
        }
        #[cfg(tauri_host)]
        write_export(&output_path, &overlay).map_err(CommandError::from)?;
        #[cfg(not(tauri_host))]
        write_new_export(&output_path, &overlay).map_err(CommandError::from)?;
        Ok(PropertyPatchResult {
            output_path: request.output_path,
            tgi: tgi.into(),
            changed_hashes,
            property_bytes: property_data.len() as u64,
            overlay_bytes: overlay.len() as u64,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_wwise_bank(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<crate::wwise_sources::WwiseBankReport, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let package_id = request.package_id;
    let tgi: ResourceId = request.tgi.clone().into();
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, package, manager, store| {
            if tgi.type_id != WWISE_BANK_TYPE_ID {
                return Err(PackageError::InvalidArgument(
                    "Wwise bank inspection requires a BKHD resource".into(),
                ));
            }
            crate::wwise_sources::read_bank(data, package, package_id, tgi, manager, store)
        },
    )
    .await
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_property_preview(
    state: State<'_, AppState>,
    request: ReadPropertyPreviewRequest,
) -> Result<PropertyPreviewData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let bundled_registry = bundled_registry_path(&state.app);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi.clone(),
        move |data, package, manager, store| {
            let registry = package_registry(store, manager, package, bundled_registry.as_deref());
            let group = request.tgi.group;
            // 语言：前端 UI locale 映射到游戏 Locale 目录名（zh 系 → zh-tw）。
            let lang = match request.lang.as_deref() {
                Some(lang) if lang.to_ascii_lowercase().starts_with("zh") => "zh-tw",
                _ => "en-us",
            };
            let locale = crate::locale_service::game_locale(manager, store, lang)
                .map(|arc| Arc::clone(&arc));
            let locale = locale.as_deref();
            let mut preview = property_preview(data, group, registry.as_ref(), locale)?;
            crate::actor_model_preview::station_templates(&mut preview, data, package, manager, store);
            Ok(preview)
        },
    )
    .await
}

// ---- Decal Dictionary：贴花图鉴（对齐原 SCP 的 DecalDictionary 编辑器） ----
//
// 「decal atlas」是普通 Property 资源，靠 GroupContainer 低 16 位区分
// （0xB185 / 0x1651 / 0x1652）。载荷是列式并行数组：条目 *i* 由 7 个数组的
// 下标 *i* 组成，每个条目的 RasterFileID 指向一个 0x2F4E681C Raster，用条目
// 自带的四色把量化/SDF 图还原为可视图像（解析见 `sc_properties::decal`）。
//
// 目录级命令只解析 header（不解像素），缩略图按需批量解码。

/// 单次批量解码的条目数上限。
const DECAL_IMAGE_BATCH_MAX: usize = 256;

/// 精细渲染的贴花纹理：lot decal 单元按 ID 在 Decal Atlas 字典中解析出
/// 的条目，四色解码为 PNG（透明/配色已还原）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalUnitTextureDto {
    /// 层颜色 Color1-4（线性×2，4×4），GLSL uLayerColors；缺失 = 无 colors 条目。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<Vec<f32>>>,
    /// 混合语义："additive" = alpha 全零实心图（加法混合渲染），缺省 = 标准 alpha。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blend: Option<String>,
    /// Decal 类别（0-2，对应 property 的 0x0D109050 + category 列）。
    pub category: u32,
    /// 类别内下标（与前端 DecalUnit 的 index 对应）。
    pub index: u32,
    /// Decal ID 的 instance（lot property 里引用的原值）。
    pub id_instance: u32,
    /// 命中的 Decal Atlas 字典 instance。
    pub atlas_instance: Option<u32>,
    /// 条目宽高比（w/h），贴花 quad 由 scale 与它推导尺寸。
    pub aspect_ratio: Option<f32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 四色解码后的 PNG（base64）。
    pub png: Option<String>,
    pub error: Option<String>,
    /// 命中字典的 material 引用（0xCAAD8C9，effect/材质资源）——decal 变体
    /// （decalProject Front/Lit/SDF/Neon/InteriorMap）判定的数据源（P4-D1）。
    pub material_instance: Option<u32>,
    /// material 资源 shader-def 槽（slot 0x2D）引用的实例——同上，best-effort
    /// 解析失败为 None（诊断文本留痕）。
    pub shader_def_instance: Option<u32>,
    /// 变体标签："hole" = 条目无 Color1-4（破洞/decalInteriorMap 家族，
    /// raster 为 RW4 纹理资源走 surface 解码，alpha = 光衰减掩码）。
    pub variant: Option<String>,
    /// true = raw RGBA 解码失败、退回**四色量化**预览口径（低分辨率 +
    /// 调色板色，观感糊/偏色）。前端据此切 POINT 采样并提示打开对应包。
    #[serde(default)]
    pub quantized: bool,
}

/// 收集全部 Decal Atlas 字典（跨包去重，高细节 textureSize 优先）。
fn collect_decal_atlases(packages: &[&Package]) -> Vec<sc_properties::DecalDictionary> {
    let mut out: Vec<sc_properties::DecalDictionary> = Vec::new();
    let mut seen: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    for package in packages {
        for e in package.entries() {
            if e.id.type_id != 0x00B1_B104 {
                continue;
            }
            if !sc_properties::decal::DECAL_ATLAS_INSTANCE_TYPES.contains(&(e.id.group as u16)) {
                continue;
            }
            if !seen.insert((e.id.group, e.id.instance)) {
                continue;
            }
            if let Ok(bytes) = package.read(e) {
                if let Ok(dict) = sc_properties::DecalDictionary::parse(&bytes) {
                    out.push(dict);
                }
            }
        }
    }
    out.sort_by(|a, b| {
        let a_size = a.texture_size.map(|s| s[0] * s[1]).unwrap_or(0.0);
        let b_size = b.texture_size.map(|s| s[0] * s[1]).unwrap_or(0.0);
        b_size.total_cmp(&a_size)
    });
    out
}

/// 解析 lot decal 单元的贴花纹理。查链路：ID（仅 instance）→ Decal Atlas
pub(crate) fn resolve_decal_textures(
    properties: &sc_properties::PropertyFile,
    package: &Package,
    manager: &PackageManager,
) -> (Vec<DecalUnitTextureDto>, Vec<String>) {
    let mut all: Vec<&Package> = vec![package];
    let manager_packages = manager.all_packages().unwrap_or_default();
    all.extend(manager_packages.iter().map(|p| p.as_ref()));
    let atlases = collect_decal_atlases(&all);
    // 高细节优先（textureSize 大者条目分辨率更高）。
    let mut atlases = atlases;
    atlases.sort_by(|a, b| {
        let a_size = a.texture_size.map(|s| s[0] * s[1]).unwrap_or(0.0);
        let b_size = b.texture_size.map(|s| s[0] * s[1]).unwrap_or(0.0);
        b_size.total_cmp(&a_size)
    });

    let mut out = Vec::new();
    let mut diag = Vec::new();
    // 字典 material → shader-def 实例缓存（同字典只解析一次）。
    let mut shader_def_cache: std::collections::HashMap<u32, Option<u32>> = Default::default();
    for category in 0..3u32 {
        let Some(id_property) = properties.get(0x0D10_9050 + category) else {
            continue;
        };
        let sc_properties::Kind::Array(ids) = &id_property.kind else {
            continue;
        };
        for (index, value) in ids.iter().enumerate() {
            let sc_properties::Value::Key(key) = value else {
                continue;
            };
            let found = atlases.iter().find_map(|dict| {
                dict.entries
                    .iter()
                    .find(|entry| entry.id.map(|k| k.instance) == Some(key.instance))
                    .map(|entry| (dict, entry))
            });
            let (entry, dict) = match found {
                Some((dict, entry)) => (Some(entry), Some(dict)),
                None => (None, None),
            };
            let material_instance = dict.and_then(|d| d.material.as_ref().map(|k| k.instance));
            let shader_def_instance = match material_instance {
                Some(instance) => *shader_def_cache
                    .entry(instance)
                    .or_insert_with(|| resolve_shader_def_instance(instance, package, manager)),
                None => None,
            };
            let mut dto = DecalUnitTextureDto {
                category,
                index: index as u32,
                id_instance: key.instance,
                atlas_instance: None,
                aspect_ratio: entry.and_then(|e| e.aspect_ratio),
                width: None,
                height: None,
                png: None,
                error: None,
                material_instance,
                shader_def_instance,
                variant: None,
                quantized: false,
                blend: None,
                colors: None,
            };
            match entry {
                Some(entry) => {
                    if out.len() >= DECAL_IMAGE_BATCH_MAX {
                        dto.error = Some("decal texture batch limit reached".into());
                    } else {
                        // 渲染口径（2026-10-01 探针 v5 定稿，用户验证与游戏
                        // 一致）：**引擎量化合成**——每像素按 A > B > G > R
                        // 阈值 ≥128 命中设计层，颜色 = Color 行（存储为线性
                        // 一半 → ×2 还原），未命中透明。合成观感 = 印刷层 +
                        // 霓虹层全合成（docs/re/runtime-capture-2026-10-01.md
                        // §五，探针 decal_render_probe 同公式）。
                        // 破洞族（无 Color1-4，RW4 纹理）维持 raw/RW4 直解。
                        let has_colors = entry.colors_rgba8().is_some()
                            || entry.colors.iter().any(Option::is_some);
                        if has_colors {
                            // GLSL 逐片元迁移（2026-10-01）：直传 **raw 掩码纹理**
                            // （RGBA = 四通道距离场/掩码，未量化），层颜色经
                            // dto.colors 下发，合成在片元着色器逐屏幕像素执行
                            // （阈值后置 = 引擎边缘 AA 语义，细分=屏幕/纹理比）。
                            let raw = decode_decal_entry_rgba(entry, package, manager);
                            dto.width = raw.width;
                            dto.height = raw.height;
                            dto.png = raw.png_base64;
                            dto.error = raw.error;
                            // Color1-4 → 线性×2（层颜色，GLSL uLayerColors）
                            dto.colors = Some(
                                entry
                                    .colors
                                    .iter()
                                    .map(|c| {
                                        let z: [f32; 4] = c.unwrap_or([0.0; 4]).map(|v| v * 2.0);
                                        z.to_vec()
                                    })
                                    .collect(),
                            );
                        } else {
                            dto.variant = Some("hole".into());
                            let raw = decode_decal_entry_rgba(entry, package, manager);
                            if raw.png_base64.is_some() {
                                dto.width = raw.width;
                                dto.height = raw.height;
                                dto.png = raw.png_base64;
                                dto.error = raw.error;
                            } else {
                                let decoded = decode_decal_entry(entry, package, manager);
                                dto.quantized = decoded.png_base64.is_some();
                                if dto.quantized {
                                    diag.push(format!(
                                        "decal id 0x{:08X} cat{category}[{index}]: raw RGBA 不可解（{}），退四色量化预览——确认已打开 raster 所在包",
                                        key.instance,
                                        raw.error.as_deref().unwrap_or("raster not found"),
                                    ));
                                }
                                dto.width = decoded.width;
                                dto.height = decoded.height;
                                dto.png = decoded.png_base64;
                                dto.error = decoded.error;
                            }
                        }
                    }
                }
                None => {
                    dto.error = Some("decal id not found in any decal atlas".into());
                }
            }
            out.push(dto);
        }
    }
    // materialData 三元组（0xDA76A05/06/07）存在性探针——S1（破洞假内景光）
    // 与 S7（三纹理）的数据基础，证据先行（P4-D1）。
    for (offset, hash) in [(0u32, 0x0DA7_6A05), (1, 0x0DA7_6A06), (2, 0x0DA7_6A07)] {
        match properties.get(hash) {
            Some(property) => {
                let kind = match &property.kind {
                    sc_properties::Kind::Array(values) => {
                        format!("array[{}]", values.len())
                    }
                    sc_properties::Kind::Scalar(_) => "scalar".into(),
                    sc_properties::Kind::Empty => "empty".into(),
                };
                diag.push(format!(
                    "decal materialData slot{offset} 0x{hash:08X}: present ({kind})"
                ));
            }
            None => diag.push(format!(
                "decal materialData slot{offset} 0x{hash:08X}: absent"
            )),
        }
    }
    (out, diag)
}

/// 破洞家族的 raster 解码：条目 raster 是 **RW4 纹理资源**（type
/// 0x2F4E681B，非裸 raster），走 lot surface 的 RW4 纹理解码（alpha = 光
/// 衰减掩码保留）。
/// 条目 raster 的原始 RGBA 解码（引擎 decal PS 渲染口径：直采 + alpha 混合）。
///
/// raster 有两种载体：裸 Raster（`0x2F4E681C`，pixFmt21 直解，招牌/涂鸦/
/// 废墟家族）与 RW4 纹理资源（`0x2F4E681B`，DXT 解码，破洞家族）。alpha
/// 通道保留——它是柔和衰减（霓虹光晕），不是二值掩码。
pub(crate) fn decode_decal_entry_rgba(
    entry: &sc_properties::DecalEntry,
    package: &Package,
    manager: &PackageManager,
) -> DecalImageData {
    let index = entry.index;
    let Some(raster_key) = entry.raster.clone() else {
        return DecalImageData::failed(index, "decal entry has no raster", None);
    };
    // 裸 Raster（0x2F4E681C，招牌/涂鸦/废墟家族）：pixFmt21 直解。
    let Some((bytes, type_id, _source)) =
        find_decal_raster(package, manager, Some(raster_key.clone()))
    else {
        // RW4 纹理资源（0x2F4E681B，破洞家族）：DXT 解码，alpha 保留。
        return match decode_lot_surface_png(package, manager, raster_key) {
            Ok((png_base64, _pixels)) => DecalImageData {
                index,
                error: None,
                width: None,
                height: None,
                png_base64: Some(png_base64),
            },
            Err(message) => DecalImageData::failed(index, message, None),
        };
    };
    if type_id == RW4_MODEL_TYPE {
        return match decode_lot_surface_png(package, manager, raster_key) {
            Ok((png_base64, _)) => DecalImageData {
                index,
                error: None,
                width: None,
                height: None,
                png_base64: Some(png_base64),
            },
            Err(message) => DecalImageData::failed(index, message, None),
        };
    }
    if type_id != RASTER_IMAGE_TYPE {
        return DecalImageData::failed(
            index,
            "decal entry did not resolve to a raster resource",
            None,
        );
    }
    let raster = match rw4::RasterImage::parse(&bytes) {
        Ok(raster) => raster,
        Err(error) => {
            return DecalImageData::failed(index, format!("raster parse failed: {error}"), None);
        }
    };
    let size = Some((raster.width, raster.height));
    let mut rgba = match raster.decode_top_mip_rgba() {
        Ok(rgba) => rgba,
        Err(error) => {
            return DecalImageData::failed(index, error.to_string(), size);
        }
    };
    match encode_rgba_png(raster.width, raster.height, rgba) {
        Ok(png_base64) => DecalImageData {
            index,
            error: None,
            width: Some(raster.width),
            height: Some(raster.height),
            png_base64: Some(png_base64),
        },
        Err(error) => DecalImageData::failed(index, error, size),
    }
}

/// 条目 raster 的宽高（元数据，不解像素）。
fn decal_raster_size(
    entry: &sc_properties::DecalEntry,
    package: &Package,
    manager: &PackageManager,
) -> (u32, u32) {
    let Some(raster_key) = entry.raster.clone() else {
        return (1, 1);
    };
    let Some((bytes, type_id, _)) = find_decal_raster(package, manager, Some(raster_key)) else {
        return (1, 1);
    };
    if type_id != RASTER_IMAGE_TYPE {
        return (1, 1);
    }
    match rw4::RasterImage::parse(&bytes) {
        Ok(r) => (r.width, r.height),
        Err(_) => (1, 1),
    }
}

/// 条目 raster 的原始 RGBA 重取（alpha 语义判定用；与
/// decode_decal_entry_rgba 同源但只回像素）。
fn decode_decal_alpha_probe(
    entry: &sc_properties::DecalEntry,
    package: &Package,
    manager: &PackageManager,
) -> Result<Vec<u8>, String> {
    let raster_key = entry.raster.clone().ok_or("no raster")?;
    let Some((bytes, type_id, _)) = find_decal_raster(package, manager, Some(raster_key)) else {
        return Err("raster not found".into());
    };
    if type_id != RASTER_IMAGE_TYPE {
        return Err("not raw raster".into());
    }
    let raster = rw4::RasterImage::parse(&bytes).map_err(|e| e.to_string())?;
    raster.decode_top_mip_rgba().map_err(|e| e.to_string())
}

/// material 资源（RW4）shader-def 槽（slot 0x2D）引用实例（best-effort）。
pub(crate) fn resolve_shader_def_instance(
    material_instance: u32,
    package: &Package,
    manager: &PackageManager,
) -> Option<u32> {
    let lookup = |pkg: &Package| -> Option<u32> {
        let entry = pkg
            .entries()
            .iter()
            .find(|e| e.id.type_id == RW4_MODEL_TYPE && e.id.instance == material_instance)?;
        let data = pkg.read(entry).ok()?;
        let file = rw4::Rw4File::parse(&data).ok()?;
        let section = file
            .sections_of_type(rw4::SectionType::MATERIAL)
            .next()?
            .number;
        match file.decode_material(&data, section).ok()? {
            rw4::MaterialSection::Decoded(material) => material
                .texture_refs
                .iter()
                .find(|r| r.slot == rw4::SHADER_DEF_MARKER)
                .map(|r| r.texture_instance),
            rw4::MaterialSection::Raw(_) => None,
        }
    };
    lookup(package).or_else(|| manager.all_packages().ok()?.iter().find_map(|p| lookup(p)))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalKeyDto {
    pub instance: u32,
    pub type_id: u32,
    pub group: u32,
}

impl From<sc_properties::Key> for DecalKeyDto {
    fn from(key: sc_properties::Key) -> Self {
        Self {
            instance: key.instance,
            type_id: key.type_id,
            group: key.group,
        }
    }
}

/// 条目引用的 Raster 的可用性（不解像素）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalRasterStatus {
    pub found: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pixel_format: Option<u32>,
    /// pixFmt 21 且四色齐全时可解码为 PNG。
    pub decodable: bool,
    pub source_package: Option<String>,
    /// 不可解码时的原因，供 UI 显示占位文案。
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalEntryMeta {
    pub index: usize,
    pub id: Option<DecalKeyDto>,
    pub raster: Option<DecalKeyDto>,
    pub aspect_ratio: Option<f32>,
    /// Color1..4 原始 Vector4（线性分量是 XYZ 的一半）。
    pub colors: [Option<[f32; 4]>; 4],
    /// Color1..4 的预览 RGBA8（线性 → sRGB）。
    pub colors_rgba8: Option<[[u8; 4]; 4]>,
    pub raster_status: DecalRasterStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalArrayLength {
    pub hash: u32,
    pub length: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalDictionaryData {
    pub material: Option<DecalKeyDto>,
    pub texture_size: Option<[f32; 2]>,
    pub atlas_size: Option<[f32; 2]>,
    pub entries: Vec<DecalEntryMeta>,
    pub array_lengths: Vec<DecalArrayLength>,
    /// 所有存在的条目数组长度是否一致（原 SCP 装配的前提）。
    pub uniform_arrays: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalImageData {
    pub index: usize,
    pub error: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub png_base64: Option<String>,
}

impl DecalImageData {
    /// 失败条目；已知尺寸时保留，便于 UI 显示占位。
    fn failed(index: usize, error: impl Into<String>, size: Option<(u32, u32)>) -> Self {
        Self {
            index,
            error: Some(error.into()),
            width: size.map(|(width, _)| width),
            height: size.map(|(_, height)| height),
            png_base64: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalImagesRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    pub indices: Vec<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecalDictionaryRequest {
    pub package_id: u64,
    pub tgi: TgiDto,
    #[serde(default)]
    pub metadata_only: bool,
}

/// 跨包定位条目引用的 Raster：对齐原 SCP 的「全局索引按 instance + 类型查找」，
/// 忽略 Key 自带的 group（原 SCP 同样只比较 instance 与 Raster 类型）。
fn find_decal_raster(
    package: &Package,
    manager: &PackageManager,
    key: Option<sc_properties::Key>,
) -> Option<(Vec<u8>, u32, String)> {
    let key = key?;
    // Decal dictionaries contain both raw Raster resources and RW4 texture
    // wrappers (the latter are used by the hole/interior atlas family).
    find_resource_across_packages_named(
        package,
        manager,
        key.instance,
        &[RASTER_IMAGE_TYPE, RW4_MODEL_TYPE],
    )
}

fn decal_raster_status(
    package: &Package,
    manager: &PackageManager,
    key: Option<sc_properties::Key>,
    colors_available: bool,
) -> DecalRasterStatus {
    let missing = |reason: String| DecalRasterStatus {
        found: false,
        width: None,
        height: None,
        pixel_format: None,
        decodable: false,
        source_package: None,
        reason: Some(reason),
    };

    let rw4_key = key.clone();
    let Some((bytes, type_id, source)) = find_decal_raster(package, manager, key) else {
        return missing("raster resource not found".into());
    };
    if type_id == RW4_MODEL_TYPE {
        return match rw4_key.and_then(|k| decode_lot_surface_png(package, manager, k).ok()) {
            Some(_) => DecalRasterStatus {
                found: true,
                width: None,
                height: None,
                pixel_format: None,
                decodable: true,
                source_package: Some(source),
                reason: None,
            },
            None => DecalRasterStatus {
                found: true,
                width: None,
                height: None,
                pixel_format: None,
                decodable: false,
                source_package: Some(source),
                reason: Some("RW4 decal texture could not be decoded".into()),
            },
        };
    }
    let Ok(raster) = rw4::RasterImage::parse(&bytes) else {
        return DecalRasterStatus {
            found: true,
            width: None,
            height: None,
            pixel_format: None,
            decodable: false,
            source_package: Some(source),
            reason: Some("raster header could not be parsed".into()),
        };
    };

    let reason = if type_id != RASTER_IMAGE_TYPE {
        Some("decal entry resolved to a non-raster resource".into())
    } else if !raster.is_raw_rgba() {
        Some(format!(
            "unsupported raster pixel format {}",
            raster.pixel_format
        ))
    } else if !colors_available {
        Some("decal entry is missing its four colors".into())
    } else {
        None
    };

    DecalRasterStatus {
        found: true,
        width: Some(raster.width),
        height: Some(raster.height),
        pixel_format: Some(raster.pixel_format),
        decodable: reason.is_none(),
        source_package: Some(source),
        reason,
    }
}

fn decal_dictionary_data(
    dictionary: sc_properties::DecalDictionary,
    package: &Package,
    manager: &PackageManager,
    metadata_only: bool,
) -> DecalDictionaryData {
    let entries = dictionary
        .entries
        .iter()
        .map(|entry| {
            let colors_rgba8 = entry.colors_rgba8();
            DecalEntryMeta {
                index: entry.index,
                id: entry.id.map(DecalKeyDto::from),
                raster: entry.raster.map(DecalKeyDto::from),
                aspect_ratio: entry.aspect_ratio,
                colors: entry.colors,
                colors_rgba8,
                raster_status: if metadata_only {
                    // A raster reference is enough to schedule a thumbnail.
                    // Its existence, dimensions and format are checked on demand.
                    DecalRasterStatus {
                        found: false,
                        width: None,
                        height: None,
                        pixel_format: None,
                        decodable: entry.raster.is_some(),
                        source_package: None,
                        reason: None,
                    }
                } else {
                    decal_raster_status(
                        package,
                        manager,
                        entry.raster,
                        colors_rgba8.is_some(),
                    )
                },
            }
        })
        .collect();

    DecalDictionaryData {
        material: dictionary.material.map(DecalKeyDto::from),
        texture_size: dictionary.texture_size,
        atlas_size: dictionary.atlas_size,
        entries,
        array_lengths: dictionary
            .array_lengths
            .into_iter()
            .map(|(hash, length)| DecalArrayLength { hash, length })
            .collect(),
        uniform_arrays: dictionary.uniform_arrays,
    }
}

/// 单条目解码：四色映射量化图 → PNG。
/// decal 掩码 2× 双线性超采样 + 二值阈值化（09-30 深夜）：低分辨率掩码
/// 高倍放大时每掩码像素成为色块（马赛克锯齿）——引擎以线性过滤采样掩码，
/// 高倍放大天然产生半像素过渡；超采样在 CPU 侧复刻该平滑，颜色仍为
/// 精确调色板色（阈值语义与 decode_lot_mask_rgba 的 A>R>G>B 优先序一致）。
fn decode_decal_mask_supersampled(
    raster: &rw4::RasterImage,
    colors: &[[u8; 4]; 4],
) -> Result<Vec<u8>, String> {
    let src = raster
        .decode_top_mip_rgba()
        .map_err(|error| error.to_string())?;
    let (w, h) = (raster.width as usize, raster.height as usize);
    let (ow, oh) = (w * 2, h * 2);
    let mut out = Vec::with_capacity(ow * oh * 4);
    const CHANNEL_TO_COLOR: [(usize, usize); 4] = [(3, 3), (0, 0), (1, 1), (2, 2)];
    for oy in 0..oh {
        let fy = (oy as f32 + 0.5) / 2.0 - 0.5;
        let y0 = (fy.floor().max(0.0) as usize).min(h - 1);
        let y1 = (y0 + 1).min(h - 1);
        let ty = (fy - fy.floor()).clamp(0.0, 1.0);
        for ox in 0..ow {
            let fx = (ox as f32 + 0.5) / 2.0 - 0.5;
            let x0 = (fx.floor().max(0.0) as usize).min(w - 1);
            let x1 = (x0 + 1).min(w - 1);
            let tx = (fx - fx.floor()).clamp(0.0, 1.0);
            // 双线性插值四通道权重
            let mut sample = [0.0f32; 4];
            for (c, ch) in CHANNEL_TO_COLOR.iter().enumerate() {
                let p00 = src[(y0 * w + x0) * 4 + ch.0] as f32;
                let p10 = src[(y0 * w + x1) * 4 + ch.0] as f32;
                let p01 = src[(y1 * w + x0) * 4 + ch.0] as f32;
                let p11 = src[(y1 * w + x1) * 4 + ch.0] as f32;
                let top = p00 * (1.0 - tx) + p10 * tx;
                let bot = p01 * (1.0 - ty) + p11 * ty;
                sample[c] = top * (1.0 - ty) + bot * ty;
            }
            // 同款优先序阈值化：A > R > G > B，≥128 选中
            let mut done = false;
            for (channel, ci) in CHANNEL_TO_COLOR {
                if sample[channel] >= 128.0 {
                    let [r, g, b, _] = colors[ci];
                    out.extend_from_slice(&[r, g, b, 255]);
                    done = true;
                    break;
                }
            }
            if !done {
                out.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    Ok(out)
}

fn decode_decal_entry(
    entry: &sc_properties::DecalEntry,
    package: &Package,
    manager: &PackageManager,
) -> DecalImageData {
    let index = entry.index;
    // 引擎量化合成解码（探针 v5 定稿公式，2026-10-01 用户验证与游戏一致）：
    //   每像素按优先级 A > B > G > R 阈值 ≥128 命中设计层；
    //   命中层颜色 = Color 行（存储为线性一半 → ×2 还原）；
    //   未命中 → 透明。硬边、无插值、无超采样（引擎直通语义）。
    let mut rows = [[0f32; 4]; 4];
    for (ri, c) in entry.colors.iter().enumerate() {
        if let Some(c) = c {
            // 存储值 = 线性分量的一半（C# ScR/2 口径）
            rows[ri] = [
                (c[0] * 2.0 * 255.0).clamp(0.0, 255.0),
                (c[1] * 2.0 * 255.0).clamp(0.0, 255.0),
                (c[2] * 2.0 * 255.0).clamp(0.0, 255.0),
                255.0,
            ];
        }
    }
    // 通道 → 颜色行：R→Color1、G→Color2、B→Color3、A→Color4；
    // 命中优先级 A > B > G > R
    const PRIORITY: [(usize, usize); 4] = [(3, 3), (2, 2), (1, 1), (0, 0)];

    let Some(raster_key) = entry.raster.clone() else {
        return DecalImageData::failed(index, "decal entry has no raster", None);
    };
    let Some((bytes, type_id, _source)) = find_decal_raster(package, manager, Some(raster_key))
    else {
        return DecalImageData::failed(index, "raster resource not found", None);
    };
    if type_id != RASTER_IMAGE_TYPE {
        return DecalImageData::failed(
            index,
            "decal entry did not resolve to a raster resource",
            None,
        );
    }
    let raster = match rw4::RasterImage::parse(&bytes) {
        Ok(raster) => raster,
        Err(error) => {
            return DecalImageData::failed(index, format!("raster parse failed: {error}"), None);
        }
    };
    let src = match raster.decode_top_mip_rgba() {
        Ok(src) => src,
        Err(error) => {
            return DecalImageData::failed(index, error.to_string(), None);
        }
    };

    let mut out = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        let mut hit_row: Option<[f32; 4]> = None;
        for (ch, row) in PRIORITY {
            if px[ch] >= 128 {
                hit_row = Some(rows[row]);
                break;
            }
        }
        match hit_row {
            Some(row) => {
                out.extend_from_slice(&[row[0] as u8, row[1] as u8, row[2] as u8, 255]);
            }
            None => out.extend_from_slice(&[0, 0, 0, 0]),
        }
    }
    match encode_rgba_png(raster.width, raster.height, out) {
        Ok(png_base64) => DecalImageData {
            index,
            error: None,
            width: Some(raster.width),
            height: Some(raster.height),
            png_base64: Some(png_base64),
        },
        Err(error) => DecalImageData::failed(index, error, None),
    }
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_decal_dictionary(
    state: State<'_, AppState>,
    request: DecalDictionaryRequest,
) -> Result<DecalDictionaryData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let tgi = request.tgi.clone();
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, package, manager, _store| {
            if tgi.type_id != PROPERTY_RESOURCE_TYPE {
                return Err(PackageError::InvalidArgument(
                    "decal dictionary requires a property resource".into(),
                ));
            }
            let dictionary = sc_properties::DecalDictionary::parse(data)?;
            let property_file = sc_properties::PropertyFile::parse(data)?;
            if !sc_properties::decal::looks_like_dictionary(&property_file) {
                return Err(PackageError::InvalidArgument(
                    "property has no decal dictionary columns".into(),
                ));
            }
            Ok(decal_dictionary_data(
                dictionary,
                package,
                manager,
                request.metadata_only,
            ))
        },
    )
    .await
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_decal_images(
    state: State<'_, AppState>,
    request: DecalImagesRequest,
) -> Result<Vec<DecalImageData>, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let DecalImagesRequest {
        package_id,
        tgi,
        mut indices,
    } = request;
    indices.truncate(DECAL_IMAGE_BATCH_MAX);
    let guard = tgi.clone();
    read_resource_with(
        manager,
        store,
        package_id,
        tgi,
        move |data, package, manager, _store| {
            if guard.type_id != PROPERTY_RESOURCE_TYPE {
                return Err(PackageError::InvalidArgument(
                    "decal dictionary requires a property resource".into(),
                ));
            }
            let dictionary = sc_properties::DecalDictionary::parse(data)?;
            let total = dictionary.entries.len();
            let mut seen = std::collections::HashSet::new();
            let images = indices
                .into_iter()
                .filter(|index| *index < total && seen.insert(*index))
                .map(|index| decode_decal_entry(&dictionary.entries[index], package, manager))
                .collect();
            Ok(images)
        },
    )
    .await
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_rw4_preview(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<Rw4PreviewData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        |data, _, _, _| rw4_sections(data),
    )
    .await
}

/// Resolve vehicle/prop material diffuse textures, including textures referenced
/// by material slots in other loaded packages.
#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_rw4_material_textures(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<Rw4MaterialTexturesDto, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        |data, package, manager, _| {
            let file = rw4::Rw4File::parse(data)?;
            let mut textures = Vec::new();
            for binding in file.decode_mesh_material_bindings(data) {
                let resources = resolve_material_resources(
                    &file,
                    data,
                    package,
                    manager,
                    binding.material_section,
                );
                if let Some(png) = resources.slot0_png.or(resources.base_color_png) {
                    use base64::{Engine as _, engine::general_purpose::STANDARD};
                    textures.push(Rw4MeshTextureDto {
                        mesh_section: binding.mesh_section,
                        png_base64: STANDARD.encode(png),
                    });
                }
            }
            // Some prop materials have no decoded bindings but keep diffuse maps
            // directly in the model file.
            if textures.is_empty() {
                let fallback_mesh = file
                    .sections_of_type(rw4::SectionType::MESH)
                    .next()
                    .map(|s| s.number);
                for section in file.sections_of_type(rw4::SectionType::TEXTURE) {
                    if let Ok(texture) = file.decode_texture(data, section.number) {
                        if let Ok(rgba) = texture.decode_top_mip_rgba() {
                            if let Ok(png) = encode_rgba_png_bytes(
                                u32::from(texture.width),
                                u32::from(texture.height),
                                rgba,
                            ) {
                                use base64::{Engine as _, engine::general_purpose::STANDARD};
                                if let Some(mesh_section) = fallback_mesh {
                                    textures.push(Rw4MeshTextureDto {
                                        mesh_section,
                                        png_base64: STANDARD.encode(png),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            Ok(Rw4MaterialTexturesDto { textures })
        },
    )
    .await
}

/// ERZ（0x08068AEB）结构预览：走完整布局校验（精确消耗到文件尾），
/// 旧补丁布局（record != 14）返回 UnsupportedLayout 由前端回退 hex。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_erz_preview(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<ErzPreviewData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        |data, _, _, _| {
            let summary = dbpf::erz_parse_summary(data)
                .map_err(|e| PackageError::InvalidArgument(format!("{e}")))?;
            Ok(ErzPreviewData {
                total_length: data.len(),
                layout_major: summary.major,
                layout_minor: summary.minor,
                layout_record: summary.layout,
                flag: summary.flag,
                rule_count: summary.rule_count,
                rule_name_hashes: summary.rule_name_hashes,
                rec_a_count: summary.rec_a_count,
                rec_b_count: summary.rec_b_count,
                rec_c_count: summary.rec_c_count,
                constant_count: summary.constant_count,
                constants: summary
                    .constants
                    .into_iter()
                    .map(|(hash, value)| ErzConstantDto { hash, value })
                    .collect(),
                d_objects: summary.d_objects,
                d_entries: summary.d_entries,
                e_objects: summary.e_objects,
                e_entries: summary.e_entries,
                blob_length: summary.blob_length,
                strings: summary.strings,
                exact: summary.exact,
                layout_supported: summary.layout_supported,
            })
        },
    )
    .await
}

/// EcoGame state resources are gzip-wrapped region snapshots. The state table
/// companion is currently undocumented; expose a bounded big-endian word view
/// so it is useful for inspection without pretending unknown fields are known.
#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_ecogame_preview(
    state: State<'_, AppState>,
    request: ReadResourceDataRequest,
) -> Result<EcoGamePreviewData, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi.clone(),
        move |data, _, _, _| {
            let is_state = request.tgi.type_id == 0x0806_8AED;
            let mut decompressed = Vec::new();
            let compressed = data.starts_with(&[0x1f, 0x8b]);
            if is_state && compressed {
                flate2::read::GzDecoder::new(data)
                    .take(128 * 1024 * 1024 + 1)
                    .read_to_end(&mut decompressed)
                    .map_err(|e| PackageError::InvalidArgument(e.to_string()))?;
            } else if is_state {
                decompressed.extend_from_slice(data);
            }
            let mut out = EcoGamePreviewData {
                type_name: if is_state {
                    "EcoGame State Data".into()
                } else {
                    "EcoGame State Table".into()
                },
                total_length: data.len(),
                compressed,
                decompressed_length: None,
                version: None,
                environment: None,
                map_count: None,
                unit_count: None,
                curve_count: None,
                table_words: Vec::new(),
                exact: false,
                error: None,
            };
            if is_state {
                out.decompressed_length = Some(decompressed.len());
                match sc_properties::region_state::read_state(&decompressed) {
                    Ok(parsed) => {
                        out.version = Some(parsed.version);
                        out.environment = Some(parsed.environment);
                        out.map_count = Some(parsed.maps.len());
                        out.unit_count = Some(parsed.units.len());
                        out.curve_count = Some(parsed.curves.len());
                        out.exact = true;
                    }
                    Err(error) => out.error = Some(error),
                }
            } else {
                out.table_words = data
                    .chunks_exact(4)
                    .take(256)
                    .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                out.exact = data.len() % 4 == 0;
            }
            Ok(out)
        },
    )
    .await
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_rw4_section_detail(
    state: State<'_, AppState>,
    request: Rw4SectionRequest,
) -> Result<Rw4SectionDetail, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    read_resource_with(
        manager,
        store,
        request.package_id,
        request.tgi,
        move |data, _, _, _| rw4_section_detail(data, request.number),
    )
    .await
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn resolve_name(
    state: State<'_, AppState>,
    request: ResolveNameRequest,
) -> Result<NameResolution, CommandError> {
    let manager = Arc::clone(&state.packages);
    crate::host::spawn_blocking(move || {
        let tgi = request.tgi.clone();
        let registry = manager
            .registry(
                &request.main_registry_path,
                request.user_registry_path.as_deref(),
            )
            .map_err(CommandError::from)?;
        Ok(NameResolution {
            type_name: registry.type_name(tgi.type_id),
            group_name: registry.group_name(tgi.group),
            instance_name: registry.instance_name(tgi.instance),
            tgi,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

pub const RESOLVE_NAMES_MAX: usize = 500;
const REGISTRY_DATABASE: &str = "database_main.s3db";
const REGISTRY_USER_DATABASE: &str = "database_user.s3db";
const REGISTRY_SEARCH_DEPTH: usize = 3;

fn find_registry_database(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start.to_path_buf());
    for _ in 0..=REGISTRY_SEARCH_DEPTH {
        let Some(directory) = current else {
            break;
        };
        let candidate = directory.join(REGISTRY_DATABASE);
        if candidate.is_file() {
            return Some(candidate);
        }
        current = directory.parent().map(Path::to_path_buf);
    }
    None
}

fn semantic_instance_name(
    registry: Option<&sc_registry::Registry>,
    instance: u32,
) -> Option<String> {
    let record = registry?.instances().get(&instance)?;
    (!record.name.is_empty()).then(|| record.name.clone())
}

fn registry_candidate(main: PathBuf) -> (PathBuf, Option<String>) {
    let user = main.with_file_name(REGISTRY_USER_DATABASE);
    let user = user.is_file().then(|| user.to_string_lossy().into_owned());
    (main, user)
}

pub(crate) fn bundled_registry_path(app: &AppHandle) -> Option<PathBuf> {
    crate::host::resource(app, "resources/database_main.s3db")
        .filter(|path| path.is_file())
}

/// 组件库 prop bin 语义目录：树/车辆/垃圾桶/代售牌子四类全量条目
/// （resourceID + 分类 + 可放置 RW4 模型）。机制见 crate::prop_models。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn list_prop_bin_catalog(
    state: State<'_, AppState>,
) -> Result<Vec<crate::prop_models::PropBinCatalogEntry>, CommandError> {
    let manager = Arc::clone(&state.packages);
    crate::host::spawn_blocking(move || {
        crate::prop_models::supported_prop_catalog(&manager)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

/// 路径条目目录（工作台 entry 选择器数据源；机制见 crate::prop_models）。
/// 带路径的 property 目录（工作台"目标建筑选择"数据源）。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn list_path_sources(
    state: State<'_, AppState>,
    package_id: u64,
) -> Result<Vec<crate::prop_models::PathSourceSummary>, CommandError> {
    let manager = Arc::clone(&state.packages);
    let bundled_registry = bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        crate::prop_models::path_source_catalog(&manager, package_id, bundled_registry.as_deref())
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn list_path_entries(
    state: State<'_, AppState>,
) -> Result<Vec<crate::prop_models::PathEntrySummary>, CommandError> {
    let manager = Arc::clone(&state.packages);
    let bundled_registry = bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        crate::prop_models::path_entry_catalog(&manager, bundled_registry.as_deref())
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

pub(crate) fn package_registry(
    store: &sc_store::Store,
    manager: &PackageManager,
    package: &Package,
    bundled_main: Option<&Path>,
) -> Option<Arc<sc_registry::Registry>> {
    let mut candidates: Vec<(PathBuf, Option<String>)> = Vec::new();
    let push_candidate = |main: PathBuf, candidates: &mut Vec<_>| {
        let candidate = registry_candidate(main);
        if !candidates.iter().any(|(main, _)| *main == candidate.0) {
            candidates.push(candidate);
        }
    };
    if let Some(path) = find_registry_database(package.path()) {
        push_candidate(path, &mut candidates);
    }
    if let Ok(Some(game_data_path)) = store
        .app_settings()
        .map(|settings| settings.and_then(|settings| settings.game_data_path))
    {
        if let Some(path) = find_registry_database(Path::new(&game_data_path)) {
            push_candidate(path, &mut candidates);
        }
    }
    if let Some(path) = bundled_main {
        push_candidate(path.to_path_buf(), &mut candidates);
    }
    candidates.iter().find_map(|(main, user)| {
        manager
            .registry(&main.to_string_lossy(), user.as_deref())
            .ok()
    })
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn resolve_names(
    state: State<'_, AppState>,
    request: ResolveNamesRequest,
) -> Result<Vec<ResolvedResourceName>, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let bundled_registry = bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        if request.tgis.len() > RESOLVE_NAMES_MAX {
            return Err(CommandError::from(PackageError::LimitExceeded(
                RESOLVE_NAMES_MAX,
            )));
        }
        let package = manager
            .get(request.package_id)
            .map_err(CommandError::from)?;
        let registry = package_registry(&store, &manager, &package, bundled_registry.as_deref());
        Ok(request
            .tgis
            .iter()
            .map(|tgi| ResolvedResourceName {
                tgi: tgi.clone(),
                display_name: semantic_instance_name(registry.as_deref(), tgi.instance),
            })
            .collect())
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn export_image_resource(
    data: Vec<u8>,
    type_id: u32,
    format: ExportFormat,
) -> Result<Vec<u8>, PackageError> {
    let output = match format {
        ExportFormat::Png => image::ImageFormat::Png,
        ExportFormat::Jpg => image::ImageFormat::Jpeg,
        ExportFormat::Gif => image::ImageFormat::Gif,
        _ => return Err(PackageError::UnsupportedExport),
    };
    let same_format = matches!(
        (type_id, format),
        (PNG_TYPE_ID, ExportFormat::Png)
            | (JPG_TYPE_ID, ExportFormat::Jpg)
            | (GIF_TYPE_ID, ExportFormat::Gif)
    );
    if same_format {
        return Ok(data);
    }
    let decoded = image::load_from_memory(&data)?;
    let mut output_data = Cursor::new(Vec::new());
    decoded.write_to(&mut output_data, output)?;
    Ok(output_data.into_inner())
}
fn export_bytes(
    package: &Package,
    tgi: ResourceId,
    format: ExportFormat,
) -> Result<Vec<u8>, PackageError> {
    let entry = package
        .entry(tgi)
        .ok_or(PackageError::ResourceNotFound(tgi))?;
    if u64::from(entry.decompressed_size) > RESOURCE_DECOMPRESSED_MAX {
        return Err(PackageError::DecompressionLimitExceeded(
            RESOURCE_DECOMPRESSED_MAX,
        ));
    }
    let data = package.read(entry)?;
    match format {
        ExportFormat::Raw => Ok(data),
        ExportFormat::Vp6 => {
            if tgi.type_id == VIDEO_TYPE_ID {
                Ok(data)
            } else {
                Err(PackageError::UnsupportedExport)
            }
        }
        ExportFormat::Png | ExportFormat::Jpg | ExportFormat::Gif
            if matches!(tgi.type_id, PNG_TYPE_ID | JPG_TYPE_ID | GIF_TYPE_ID) =>
        {
            export_image_resource(data, tgi.type_id, format)
        }
        ExportFormat::Wav
        | ExportFormat::Mp3
        | ExportFormat::Ogg
        | ExportFormat::Flac
        | ExportFormat::Mp4 => Err(PackageError::UnsupportedExport),
        ExportFormat::Obj | ExportFormat::Glb => {
            let file = rw4::Rw4File::parse(&data)?;
            let section = file
                .sections_of_type(rw4::SectionType::MESH)
                .next()
                .ok_or(PackageError::UnsupportedExport)?;
            let mesh = file.decode_mesh(&data, section.number)?;
            if !mesh.is_exportable() {
                return Err(PackageError::UnsupportedExport);
            }
            if matches!(format, ExportFormat::Obj) {
                Ok(sc_exporter::export_obj(&mesh).into_bytes())
            } else {
                let skeleton = file
                    .sections_of_type(rw4::SectionType::RW4_SKELETON)
                    .next()
                    .map(|section| file.decode_skeleton(&data, section.number))
                    .transpose()?;
                let skeleton_id = skeleton.as_ref().map(|value| value.hierarchy.id);
                let mut animations = Vec::new();
                for section in file.sections_of_type(rw4::SectionType::ANIM) {
                    let animation = file.decode_anim(&data, section.number)?;
                    if skeleton_id.is_none_or(|id| id == animation.skeleton_id) {
                        animations.push(animation);
                    }
                }
                Ok(sc_exporter::export_glb(&mesh, skeleton.as_ref(), &animations).bytes)
            }
        }
        ExportFormat::Png | ExportFormat::Jpg | ExportFormat::Gif
            if matches!(tgi.type_id, PNG_TYPE_ID | JPG_TYPE_ID | GIF_TYPE_ID) =>
        {
            export_image_resource(data, tgi.type_id, format)
        }
        ExportFormat::Gif => Err(PackageError::UnsupportedExport),
        ExportFormat::Png | ExportFormat::Jpg | ExportFormat::Tga | ExportFormat::Dds => {
            let file = rw4::Rw4File::parse(&data)?;
            let section = file
                .sections_of_type(rw4::SectionType::TEXTURE)
                .next()
                .ok_or(PackageError::UnsupportedExport)?;
            let texture = file.decode_texture(&data, section.number)?;
            validate_texture_budget(&texture)?;
            let format = match format {
                ExportFormat::Png => sc_exporter::TextureOutputFormat::Png,
                ExportFormat::Jpg => sc_exporter::TextureOutputFormat::Jpg,
                ExportFormat::Tga => sc_exporter::TextureOutputFormat::Tga,
                ExportFormat::Dds => sc_exporter::TextureOutputFormat::Dds,
                _ => unreachable!(),
            };
            Ok(sc_exporter::export_texture(&texture, format)?)
        }
    }
}

fn validate_texture_budget(texture: &rw4::DecodedTexture) -> Result<(), PackageError> {
    let pixel_bytes = u64::from(texture.width)
        .checked_mul(u64::from(texture.height))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(PackageError::LimitExceeded(
            RESOURCE_DECOMPRESSED_MAX as usize,
        ))?;
    if pixel_bytes > RESOURCE_DECOMPRESSED_MAX
        || texture.blob.len() as u64 > RESOURCE_DECOMPRESSED_MAX
    {
        return Err(PackageError::DecompressionLimitExceeded(
            RESOURCE_DECOMPRESSED_MAX,
        ));
    }
    Ok(())
}

fn validate_output_path(path: &Path) -> Result<(), PackageError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| PackageError::InvalidArgument("output path has no parent".into()))?;
    if !parent.is_dir() {
        return Err(PackageError::InvalidArgument(
            "output directory does not exist".into(),
        ));
    }
    if path.file_name().is_none() {
        return Err(PackageError::InvalidArgument(
            "output path has no file name".into(),
        ));
    }
    if path.exists() {
        return Err(PackageError::OutputExists(
            path.to_string_lossy().into_owned(),
        ));
    }
    Ok(())
}

const AUDIO_TYPE_ID: u32 = 0x0D9E_5710;
const WWISE_BANK_TYPE_ID: u32 = 0x0A4D_8D09;
const VIDEO_TYPE_ID: u32 = 0x3768_40D7;
const PNG_TYPE_ID: u32 = 0x2F7D_0004;
const JPG_TYPE_ID: u32 = 0x3F86_62EA;
const GIF_TYPE_ID: u32 = 0x2F7D_0007;

fn required_tool(tools: &MediaTools, format: ExportFormat) -> Result<&str, PackageError> {
    let tool = match format {
        ExportFormat::Wav => &tools.vgmstream,
        ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac | ExportFormat::Mp4 => {
            &tools.ffmpeg
        }
        _ => return Err(PackageError::UnsupportedExport),
    };
    tool.path
        .as_deref()
        .ok_or(PackageError::ToolNotFound(match format {
            ExportFormat::Wav => "vgmstream",
            ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac | ExportFormat::Mp4 => {
                "ffmpeg"
            }
            _ => "media tool",
        }))
}

fn validate_media_request(tgi: ResourceId, format: ExportFormat) -> Result<(), PackageError> {
    match format {
        ExportFormat::Wav | ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac
            if tgi.type_id == AUDIO_TYPE_ID || tgi.type_id == WWISE_BANK_TYPE_ID =>
        {
            Ok(())
        }
        ExportFormat::Vp6 | ExportFormat::Mp4 if tgi.type_id == VIDEO_TYPE_ID => Ok(()),
        ExportFormat::Wav
        | ExportFormat::Mp3
        | ExportFormat::Ogg
        | ExportFormat::Flac
        | ExportFormat::Vp6
        | ExportFormat::Mp4 => Err(PackageError::UnsupportedExport),
        _ => Ok(()),
    }
}

fn create_temp_file(path: &Path, bytes: &[u8]) -> Result<(), PackageError> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn validate_wave_bytes(data: &[u8]) -> bool {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return false;
    }
    let declared = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let Some(limit) = declared.checked_add(8) else {
        return false;
    };
    if limit < 12 || limit > data.len() {
        return false;
    }
    let mut offset = 12;
    let mut has_fmt = false;
    let mut has_data = false;
    while offset < limit {
        if limit - offset < 8 {
            return false;
        }
        let size = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let Some(end) = offset
            .checked_add(8)
            .and_then(|value| value.checked_add(size))
        else {
            return false;
        };
        let Some(padded_end) = end.checked_add(size & 1) else {
            return false;
        };
        if padded_end > limit {
            return false;
        }
        match &data[offset..offset + 4] {
            b"fmt " if size >= 16 => has_fmt = true,
            b"data" => has_data = true,
            _ => {}
        }
        offset = padded_end;
    }
    offset == limit && has_fmt && has_data
}

fn validate_mp4_bytes(data: &[u8]) -> bool {
    let mut offset = 0usize;
    let mut has_ftyp = false;
    let mut has_media = false;
    while offset < data.len() {
        if data.len() - offset < 8 {
            return false;
        }
        let size32 = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap());
        let size = if size32 == 1 {
            if data.len() - offset < 16 {
                return false;
            }
            u64::from_be_bytes(data[offset + 8..offset + 16].try_into().unwrap())
        } else if size32 == 0 {
            (data.len() - offset) as u64
        } else {
            u64::from(size32)
        };
        if size < 8 || size > (data.len() - offset) as u64 {
            return false;
        }
        match &data[offset + 4..offset + 8] {
            b"ftyp" => has_ftyp = true,
            b"moov" | b"mdat" => has_media = true,
            _ => {}
        }
        offset += size as usize;
    }
    offset == data.len() && has_ftyp && has_media
}

fn validate_media_output(path: &Path, format: ExportFormat) -> Result<(), PackageError> {
    let metadata = fs::metadata(path)?;
    if metadata.len() == 0 || metadata.len() > RESOURCE_DECOMPRESSED_MAX {
        return Err(PackageError::InvalidMediaOutput(
            "media output size is invalid",
        ));
    }
    let mut file = fs::File::open(path)?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;
    let valid = match format {
        ExportFormat::Wav => validate_wave_bytes(&data),
        ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac => {
            validate_audio_output(&data, format)
        }
        ExportFormat::Mp4 => validate_mp4_bytes(&data),
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(PackageError::InvalidMediaOutput(
            "media output signature is invalid",
        ))
    }
}

fn install_media_output(source: &Path, target: &Path) -> Result<usize, PackageError> {
    if let Err(error) = fs::rename(source, target) {
        let _ = fs::remove_file(source);
        return Err(error.into());
    }
    Ok(fs::metadata(target)?.len() as usize)
}

fn validate_audio_output(data: &[u8], format: ExportFormat) -> bool {
    match format {
        ExportFormat::Wav => validate_wave_bytes(data),
        ExportFormat::Mp3 => {
            data.starts_with(b"ID3")
                || (data.len() >= 2 && data[0] == 0xFF && data[1] & 0xE0 == 0xE0)
        }
        ExportFormat::Ogg => data.starts_with(b"OggS"),
        ExportFormat::Flac => data.starts_with(b"fLaC"),
        _ => false,
    }
}

fn media_args(
    format: ExportFormat,
    input: &Path,
    output: &Path,
) -> Result<Vec<OsString>, PackageError> {
    let mut args = vec![
        OsString::from("-y"),
        OsString::from("-nostdin"),
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
    ];
    match format {
        ExportFormat::Wav => {
            args.clear();
            args.extend([
                OsString::from("-o"),
                output.as_os_str().to_owned(),
                input.as_os_str().to_owned(),
            ]);
        }
        ExportFormat::Mp3 => args.extend([
            OsString::from("-i"),
            input.as_os_str().to_owned(),
            OsString::from("-vn"),
            OsString::from("-c:a"),
            OsString::from("libmp3lame"),
            output.as_os_str().to_owned(),
        ]),
        ExportFormat::Ogg => args.extend([
            OsString::from("-i"),
            input.as_os_str().to_owned(),
            OsString::from("-vn"),
            OsString::from("-c:a"),
            OsString::from("libvorbis"),
            output.as_os_str().to_owned(),
        ]),
        ExportFormat::Flac => args.extend([
            OsString::from("-i"),
            input.as_os_str().to_owned(),
            OsString::from("-vn"),
            OsString::from("-c:a"),
            OsString::from("flac"),
            output.as_os_str().to_owned(),
        ]),
        ExportFormat::Mp4 => args.extend([
            OsString::from("-i"),
            input.as_os_str().to_owned(),
            OsString::from("-c:v"),
            OsString::from("libx264"),
            OsString::from("-pix_fmt"),
            OsString::from("yuv420p"),
            OsString::from("-an"),
            output.as_os_str().to_owned(),
        ]),
        _ => return Err(PackageError::UnsupportedExport),
    }
    Ok(args)
}

pub(crate) fn export_media(
    package: &Package,
    tgi: ResourceId,
    media_id: Option<u32>,
    format: ExportFormat,
    target: &Path,
    job_id: u64,
    tools: &MediaTools,
) -> Result<usize, PackageError> {
    let tool_name = match format {
        ExportFormat::Wav => "vgmstream",
        ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac | ExportFormat::Mp4 => "ffmpeg",
        _ => return Err(PackageError::UnsupportedExport),
    };
    let tool_path = required_tool(tools, format)?;
    let entry = package
        .entry(tgi)
        .ok_or(PackageError::ResourceNotFound(tgi))?;
    if u64::from(entry.decompressed_size) > RESOURCE_DECOMPRESSED_MAX {
        return Err(PackageError::DecompressionLimitExceeded(
            RESOURCE_DECOMPRESSED_MAX,
        ));
    }
    let data = package.read(entry)?;
    let (data, input_extension) = if tgi.type_id == WWISE_BANK_TYPE_ID {
        let bank = crate::wwise::WwiseBankData::parse(&data)?;
        let media = bank
            .bank
            .media
            .iter()
            .find(|entry| media_id.is_none_or(|id| id == entry.id))
            .ok_or(crate::wwise::WwiseError::NoMedia)?;
        (bank.wem(media.id)?.to_vec(), "wem")
    } else if tgi.type_id == VIDEO_TYPE_ID {
        (data, "vp6")
    } else {
        (data, "wem")
    };
    let parent = target
        .parent()
        .ok_or_else(|| PackageError::InvalidArgument("output path has no parent".into()))?;
    let file_name = target
        .file_name()
        .ok_or_else(|| PackageError::InvalidArgument("output path has no file name".into()))?
        .to_string_lossy();
    let output_extension = match format {
        ExportFormat::Wav => "wav",
        ExportFormat::Mp3 => "mp3",
        ExportFormat::Ogg => "ogg",
        ExportFormat::Flac => "flac",
        ExportFormat::Mp4 => "mp4",
        _ => return Err(PackageError::UnsupportedExport),
    };
    let input = parent.join(format!(".{file_name}.openscp-{job_id}.{input_extension}"));
    let decoded_wav = parent.join(format!(".{file_name}.openscp-{job_id}.decoded.wav"));
    let output = parent.join(format!(".{file_name}.openscp-{job_id}.{output_extension}"));
    let result = (|| -> Result<usize, PackageError> {
        create_temp_file(&input, &data)?;
        if matches!(
            format,
            ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac
        ) {
            let vgmstream = required_tool(tools, ExportFormat::Wav)?;
            let decode_args = media_args(ExportFormat::Wav, &input, &decoded_wav)?;
            media_tools::run("vgmstream", Path::new(vgmstream), &decode_args)?;
            let encode_args = media_args(format, &decoded_wav, &output)?;
            media_tools::run("ffmpeg", Path::new(tool_path), &encode_args)?;
        } else {
            let args = media_args(format, &input, &output)?;
            media_tools::run(tool_name, Path::new(tool_path), &args)?;
        }
        validate_media_output(&output, format)?;
        install_media_output(&output, target)
    })();
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&decoded_wav);
    if result.is_err() {
        let _ = fs::remove_file(&output);
    }
    result
}

pub(crate) fn write_new_export(path: &Path, bytes: &[u8]) -> Result<(), PackageError> {
    validate_output_path(path)?;
    crate::atomic_fs::write_atomic(path, bytes, false).map_err(PackageError::from)
}

pub(crate) fn write_export(path: &Path, bytes: &[u8]) -> Result<(), PackageError> {
    validate_output_path(path)?;
    crate::atomic_fs::write_atomic(path, bytes, true).map_err(PackageError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn export(
    state: State<'_, AppState>,
    request: ExportRequest,
) -> Result<ExportAccepted, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    let package = manager
        .get(request.package_id)
        .map_err(CommandError::from)?;
    let output_path = PathBuf::from(&request.output_path);
    validate_output_path(&output_path).map_err(CommandError::from)?;
    let tgi = request.tgi.clone().into();
    validate_media_request(tgi, request.format).map_err(CommandError::from)?;
    let tools = media_tools::application_dir()
        .map(|directory| {
            media_tools::resolve_tools(&directory, std::env::var_os("PATH").as_deref())
        })
        .unwrap_or_else(|| media_tools::resolve_tools(Path::new("."), None));
    if matches!(
        request.format,
        ExportFormat::Wav
            | ExportFormat::Mp3
            | ExportFormat::Ogg
            | ExportFormat::Flac
            | ExportFormat::Mp4
    ) {
        required_tool(&tools, request.format).map_err(CommandError::from)?;
        if matches!(
            request.format,
            ExportFormat::Mp3 | ExportFormat::Ogg | ExportFormat::Flac
        ) {
            required_tool(&tools, ExportFormat::Wav).map_err(CommandError::from)?;
        }
    }
    let job_id = manager
        .reserve_job(request.output_path.clone())
        .map_err(CommandError::from)?;
    let accepted = ExportAccepted {
        job_id,
        output_path: request.output_path.clone(),
    };
    let jobs = Arc::clone(&manager);
    crate::host::spawn_blocking(move || {
        let started = Instant::now();
        let operation_id = match store.start_operation("export", &request.output_path, None) {
            Ok(id) => id,
            Err(error) => {
                let _ = jobs.update_job(job_id, "failed", Some(error.to_string()));
                return;
            }
        };
        let _ = jobs.update_job(job_id, "running", None);
        emit_progress(
            &app,
            &store,
            operation_id,
            ExportProgress {
                job_id,
                phase: "running".into(),
                completed: 0,
                total: 1,
                tgi: Some(request.tgi.clone()),
                output_path: request.output_path.clone(),
            },
        );
        let result = match request.format {
            ExportFormat::Wav
            | ExportFormat::Mp3
            | ExportFormat::Ogg
            | ExportFormat::Flac
            | ExportFormat::Mp4 => export_media(
                &package,
                request.tgi.clone().into(),
                request.media_id,
                request.format,
                &output_path,
                job_id,
                &tools,
            ),
            _ => export_bytes(&package, request.tgi.clone().into(), request.format).and_then(
                |bytes| {
                    if bytes.len() as u64 > RESOURCE_DECOMPRESSED_MAX {
                        return Err(PackageError::OutputLimitExceeded(RESOURCE_DECOMPRESSED_MAX));
                    }
                    write_export(&output_path, &bytes).map(|()| bytes.len())
                },
            ),
        };
        match result {
            Ok(bytes_out) => {
                let _ = jobs.update_job(job_id, "succeeded", None);
                finish_operation(
                    &store,
                    operation_id,
                    "success",
                    started,
                    None,
                    i64::try_from(bytes_out).ok(),
                    None,
                );
                emit_progress(
                    &app,
                    &store,
                    operation_id,
                    ExportProgress {
                        job_id,
                        phase: "succeeded".into(),
                        completed: 1,
                        total: 1,
                        tgi: Some(request.tgi),
                        output_path: request.output_path,
                    },
                );
            }
            Err(error) => {
                finish_operation(
                    &store,
                    operation_id,
                    "failed",
                    started,
                    None,
                    None,
                    Some(&json!({"error": error.to_string()})),
                );
                emit_progress(
                    &app,
                    &store,
                    operation_id,
                    ExportProgress {
                        job_id,
                        phase: "failed".into(),
                        completed: 0,
                        total: 1,
                        tgi: Some(request.tgi),
                        output_path: request.output_path,
                    },
                );
                let _ = jobs.update_job(job_id, "failed", Some(error.to_string()));
            }
        }
    });
    Ok(accepted)
}

fn emit_progress(
    app: &AppHandle,
    store: &sc_store::Store,
    operation_id: i64,
    progress: ExportProgress,
) {
    if let Ok(event) = store.append_event(&EventInput {
        operation_id: Some(operation_id),
        level: if progress.phase == "failed" {
            "error".into()
        } else {
            "info".into()
        },
        topic: EXPORT_PROGRESS_EVENT.into(),
        message: progress.phase.clone(),
        payload: serde_json::to_value(&progress).ok(),
    }) {
        let _ = app.emit(EXPORT_PROGRESS_EVENT, &progress);
        let _ = app.emit(ACTIVITY_EVENT, &event);
    }
}

#[cfg(test)]
#[path = "render_fixture.rs"]
mod render_fixture;

#[cfg(test)]
mod lot_payload_tests {
    use super::*;

    /// LOTM v2 金样本：EP1 静态模型 0x63D180B9（1 mesh / 1 material /
    /// 1 assignment）。多材质分组路径无法集成测试——EP1/DLC0/app 全部
    /// 2-mesh 模型均为蒙皮变体、decode_mesh 不支持（见 §21.5 开放问题），
    /// 绑定正确性由 rw4 real_package 金样本（0x41B1BAC0 双 assignment
    /// 字节）保证。
    #[test]
    fn lot_model_payload_v2_groups_meshes_by_assignment() {
        const EP1: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../docs/packages/m3/SimCityDataEP1.package"
        );
        const MODEL: u32 = 0x63D1_80B9;
        let package = match dbpf::Package::open(EP1) {
            Ok(package) => package,
            Err(error) => {
                eprintln!("skipping: {EP1}: {error}");
                return;
            }
        };
        let manager = PackageManager::new();
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id.type_id == RW4_MODEL_TYPE && e.id.instance == MODEL)
            .cloned()
            .expect("golden model in EP1");
        let data = package.read(&entry).unwrap();
        let file = rw4::Rw4File::parse(&data).unwrap();

        let started = std::time::Instant::now();
        let payload = build_lot_model_payload_for_test(&file, &data, &package, &manager, MODEL);
        let elapsed = started.elapsed();

        let read_u32 =
            |offset: usize| u32::from_le_bytes(payload[offset..offset + 4].try_into().unwrap());
        assert_eq!(read_u32(0), LOT_MODEL_PAYLOAD_MAGIC);
        assert_eq!(read_u32(4), 10, "container version 10");
        let mesh_count = read_u32(8) as usize;
        assert_eq!(mesh_count, 1, "1 exportable mesh");

        // 跳过 mesh GLB 段
        let mut offset = 12usize;
        for _ in 0..mesh_count {
            offset += 4 + read_u32(offset) as usize;
        }
        let material_count = read_u32(offset) as usize;
        offset += 4;
        assert_eq!(material_count, 1, "1 material via assignment");
        for _ in 0..material_count {
            for _ in 0..9 {
                // baseColor / normal / roughness / ao / tint / palette / shaderMap / interiorMap / slot0（v10）
                offset += 4 + read_u32(offset) as usize;
            }
            // params f32 + paramCols
            offset += 4 + read_u32(offset) as usize;
            offset += 4;
        }
        let mesh0_material = read_u32(offset) as usize;
        let mesh0_uv_kind = payload[offset + 4];
        offset += 5;
        // 诊断文本
        let diag_len = read_u32(offset) as usize;
        offset += 4;
        let diag = std::str::from_utf8(&payload[offset..offset + diag_len]).unwrap();
        eprintln!(
            "lot payload v9: {mesh_count} mesh, {material_count} material, mesh material = [{mesh0_material}], uv_kind = [{mesh0_uv_kind}], diag {diag_len} bytes, {} bytes in {elapsed:?}",
            payload.len()
        );
        eprintln!("{diag}");
        assert_eq!(mesh0_material, 0, "single mesh binds material 0");
        assert!(diag.contains("mesh #"), "diagnostics list meshes");
        assert!(diag.contains("slot0"), "diagnostics list slot0 params");
    }

    /// Run the exact backend payload chain consumed by Property Viewer over a
    /// final written package. This deliberately starts at DBPF bytes rather
    /// than at the builder's intermediate LOTM or resource pool.
    #[test]
    #[ignore = "requires SC_LOT_MODEL_PACKAGE and SC_LOT_MODEL_INSTANCE"]
    fn written_building40_property_viewer_payload() {
        let path = std::env::var("SC_LOT_MODEL_PACKAGE").expect("final package path");
        let instance = std::env::var("SC_LOT_MODEL_INSTANCE").expect("LOD1 model instance");
        let instance = u32::from_str_radix(instance.trim_start_matches("0x"), 16).unwrap();
        let out_dir = std::env::var("SC_LOT_MODEL_OUT").expect("payload output directory");
        let package = Package::open(&path).unwrap();
        let manager = PackageManager::new();
        let entry = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == RW4_MODEL_TYPE && entry.id.instance == instance)
            .cloned()
            .expect("LOD1 model in final package");
        let data = package.read(&entry).unwrap();
        let file = rw4::Rw4File::parse(&data).unwrap();
        let payload = build_lot_model_payload_for_test(&file, &data, &package, &manager, instance);
        let read_u32 =
            |offset: usize| u32::from_le_bytes(payload[offset..offset + 4].try_into().unwrap());
        assert_eq!(read_u32(0), LOT_MODEL_PAYLOAD_MAGIC);
        assert_eq!(read_u32(4), 10, "Property Viewer container version");
        let mesh_count = read_u32(8) as usize;
        if mesh_count == 0 {
            let material_count = read_u32(12) as usize;
            let mut dropped_offset = 16usize;
            for _ in 0..material_count {
                for _ in 0..9 {
                    dropped_offset += 4 + read_u32(dropped_offset) as usize;
                }
                dropped_offset += 4 + read_u32(dropped_offset) as usize;
                dropped_offset += 4;
            }
            let diag_len = read_u32(dropped_offset) as usize;
            dropped_offset += 4;
            let diag = std::str::from_utf8(&payload[dropped_offset..dropped_offset + diag_len])
                .unwrap();
            panic!(
                "Property Viewer dropped the Building40 mesh but retained {material_count} orphan material(s):\n{diag}"
            );
        }
        assert_eq!(mesh_count, 1, "one complete Building40 GLB must export");
        let mut offset = 12usize;
        let glb_len = read_u32(offset) as usize;
        offset += 4;
        assert!(glb_len > 20 && glb_len <= MESH_GLB_MAX_BYTES);
        assert_eq!(&payload[offset..offset + 4], b"glTF");
        let glb = payload[offset..offset + glb_len].to_vec();
        offset += glb_len;
        let material_count = read_u32(offset) as usize;
        offset += 4;
        assert_eq!(material_count, 1, "Building40 has one material");
        let mut png_lengths = [0usize; 9];
        for length in &mut png_lengths {
            *length = read_u32(offset) as usize;
            offset += 4 + *length;
        }
        // Building40's parameter-table path has no simple diffuse or vehicle
        // slot0 PNG. All seven other payload images must decode from slots 1-5.
        for (index, length) in png_lengths.iter().enumerate() {
            if matches!(index, 0 | 8) {
                assert_eq!(*length, 0, "payload image {index} must stay unused");
            } else {
                assert!(*length > 0, "payload image {index} is empty");
            }
        }
        let params_len = read_u32(offset) as usize;
        offset += 4 + params_len;
        let param_cols = read_u32(offset) as usize;
        offset += 4;
        assert!(params_len > 0 && param_cols > 0, "slot0 parameter table");
        assert_eq!(read_u32(offset), 0, "mesh binds material zero");
        assert!(payload[offset + 4] > 0, "mesh has usable UVs");
        offset += 5;
        let diag_len = read_u32(offset) as usize;
        offset += 4;
        let diag = std::str::from_utf8(&payload[offset..offset + diag_len]).unwrap();
        for slot in 0..=5 {
            assert!(diag.contains(&format!("slot{slot}")), "slot{slot} diagnostic");
        }
        assert!(!diag.contains("跳过"), "viewer must not drop the mesh");
        std::fs::create_dir_all(&out_dir).unwrap();
        std::fs::write(format!("{out_dir}/model.glb"), glb).unwrap();
        std::fs::write(format!("{out_dir}/model.lotm"), &payload).unwrap();
        std::fs::write(format!("{out_dir}/diagnostics.txt"), diag).unwrap();
        eprintln!(
            "Property Viewer payload: {mesh_count} GLB ({glb_len} B), {material_count} material, PNG lengths {png_lengths:?}, params {params_len} B x {param_cols} cols\n{diag}"
        );
    }

    /// LOTM v9 落盘：市政厅族模型 0x01532F56（SimCity_Game；lot 0x457EA9DB /
    /// 0x909BD1C8 / 0x909BD1DB 的 LOD1，6 slot 链：paletteF32 参数表 + 3×
    /// raster + rawBGRA + DXT5）。产出容器 + 诊断文本到 `output/lot_hires/`，
    /// 前端 parseLotModelContainer 可直接消费。运行：
    /// `cargo test -p fluffy-open-scp --release --lib dump_lotm_v9_city_hall -- --nocapture`
    #[test]
    fn dump_lotm_v9_city_hall() {
        const MODEL: u32 = 0x0153_2F56;
        let Some((package, manager, file, data)) = open_game_package(
            MODEL,
            "D:/ea-games/SimCity/SimCityData/SimCity_Game.package",
        ) else {
            eprintln!("skipping: SimCity_Game.package 不可用");
            return;
        };
        let payload = build_lot_model_payload_for_test(&file, &data, &package, &manager, MODEL);
        let read_u32 =
            |offset: usize| u32::from_le_bytes(payload[offset..offset + 4].try_into().unwrap());
        assert_eq!(read_u32(0), LOT_MODEL_PAYLOAD_MAGIC);
        assert_eq!(read_u32(4), 10, "container version 10");
        // 布局（见 build_lot_model_payload 文档）：mesh GLB 段 → 材质 8 PNG +
        // 参数表 → 每 mesh 5 字节绑定 → 诊断文本。
        let mesh_count = read_u32(8) as usize;
        let mut offset = 12usize;
        for _ in 0..mesh_count {
            offset += 4 + read_u32(offset) as usize;
        }
        let material_count = read_u32(offset) as usize;
        offset += 4;
        for _ in 0..material_count {
            for _ in 0..9 {
                offset += 4 + read_u32(offset) as usize;
            }
            offset += 4 + read_u32(offset) as usize;
            offset += 4;
        }
        offset += 5 * mesh_count;
        let diag_len = read_u32(offset) as usize;
        offset += 4;
        let diag = std::str::from_utf8(&payload[offset..offset + diag_len]).unwrap();
        eprintln!("{diag}");

        let out_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../output/lot_hires");
        std::fs::create_dir_all(out_dir).unwrap();
        let container = format!("{out_dir}/lotm_v9_{MODEL:08X}.lotm");
        std::fs::write(&container, &payload).unwrap();
        std::fs::write(format!("{out_dir}/lotm_v9_{MODEL:08X}_diag.txt"), diag).unwrap();
        eprintln!(
            "LOTM v9 容器 -> {container}（{} 字节，{mesh_count} mesh / {material_count} material）",
            payload.len()
        );
    }

    /// 【取证探针】消防局（0x4DE9912B，「对称窗只渲染一半」）材质参数表
    /// 逐列 dump + 顶点 G 列直方图。运行：
    /// `cargo test --release --lib fire_station_params_probe -- --nocapture`
    ///
    /// 待答问题：
    /// 1. 各列 regionXform（row1）是否互不相同（⇒ 窗/墙分属不同图集区域，
    ///    跨列三角形会把 regionXform 插值到无关区域）还是全部相同（⇒ 窗画在
    ///    同一 tile 内，问题在 UV/frac 边界）；
    /// 2. 高频 G 列（墙体）与低频 G 列（窗/门）的 row0 palU / row2 top /
    ///    row3 padding 分布。
    #[test]
    fn fire_station_params_probe() {
        const GAME_DIR: &str = "D:/ea-games/SimCity/SimCityData";
        const MODELS: [u32; 2] = [0x4DE9_912B, 0xA624_D9F9];
        let game_pkg = dbpf::Package::open(&format!("{GAME_DIR}/SimCity_Game.package"));
        let graphics_pkg = dbpf::Package::open(&format!("{GAME_DIR}/SimCity_Graphics.package"));
        let Some(game) = game_pkg.ok() else {
            eprintln!("skipping: SimCity_Game.package 不可用");
            return;
        };
        let manager = PackageManager::new();
        // 跨包解析（slot1-5 在 SimCity_Graphics.package）需要 manager 已注册
        // 全部已加载包（对齐 app 运行态）。insert 返回 Arc，后续用它读包。
        let (game_id, package) = manager.insert(game).unwrap();
        let _ = game_id;
        if let Ok(graphics) = graphics_pkg {
            let _ = manager.insert(graphics);
        }
        for model in MODELS {
            eprintln!("=== 模型 0x{model:08X} ===");
            dump_model_params(&package, &manager, model);
        }
    }

    /// 单模型参数表 + G 直方图 dump（fire_station_params_probe 的辅助）。
    fn dump_model_params(package: &dbpf::Package, manager: &PackageManager, model: u32) {
        let Some(entry) = package
            .entries()
            .iter()
            .find(|e| e.id.type_id == RW4_MODEL_TYPE && e.id.instance == model)
            .cloned()
        else {
            eprintln!("模型 {model:#010x} 不在该包");
            return;
        };
        let data = package.read(&entry).unwrap();
        let file = rw4::Rw4File::parse(&data).unwrap();

        let bindings = file.decode_mesh_material_bindings(&data);
        let mut printed_params = false;
        for binding in &bindings {
            eprintln!(
                "binding: mesh_section={} material_section={}",
                binding.mesh_section, binding.material_section
            );
            let slots: Vec<rw4::TextureSlotRef> = file
                .decode_material(&data, binding.material_section)
                .ok()
                .and_then(|m| match m {
                    rw4::MaterialSection::Decoded(decoded) => {
                        Some(decoded.texture_slots().copied().collect::<Vec<_>>())
                    }
                    rw4::MaterialSection::Raw(_) => {
                        eprintln!(
                            "material #{} 解码为 Raw（slot 列表不可用）",
                            binding.material_section
                        );
                        None
                    }
                })
                .unwrap_or_default();
            for r in &slots {
                eprintln!(
                    "  slot {} → instance 0x{:08X}",
                    r.slot_byte(),
                    r.texture_instance
                );
            }
            // 调试：slot0 实例在当前包的实际条目类型
            let slot0 = slots
                .iter()
                .find(|r| r.slot_byte() == 0)
                .map(|r| r.texture_instance);
            if let Some(instance) = slot0 {
                for e in package
                    .entries()
                    .iter()
                    .filter(|e| e.id.instance == instance)
                {
                    eprintln!(
                        "  条目 0x{instance:08X}: type=0x{:08X} (RW4_MODEL=0x{:08X})",
                        e.id.type_id, RW4_MODEL_TYPE
                    );
                }
                // 逐步解析：read → Rw4File::parse → TEXTURE → decode_texture → decode_palette_f32
                if let Some(e) = package
                    .entries()
                    .iter()
                    .find(|e| e.id.instance == instance && e.id.type_id == RW4_MODEL_TYPE)
                {
                    match package.read(e) {
                        Ok(bytes) => match rw4::Rw4File::parse(&bytes) {
                            Ok(tex_file) => {
                                let sec = tex_file
                                    .sections_of_type(rw4::SectionType::TEXTURE)
                                    .next()
                                    .map(|s| s.number);
                                eprintln!("  Rw4File OK, TEXTURE section = {sec:?}");
                                if let Some(sec) = sec {
                                    match tex_file.decode_texture(&bytes, sec) {
                                        Ok(tex) => match tex.decode_palette_f32() {
                                            Ok(pixels) => eprintln!(
                                                "  palette_f32 OK: {} cols × {} rows",
                                                tex.width,
                                                pixels.len() / usize::from(tex.width)
                                            ),
                                            Err(err) => {
                                                eprintln!("  decode_palette_f32 失败: {err}")
                                            }
                                        },
                                        Err(err) => eprintln!("  decode_texture 失败: {err}"),
                                    }
                                }
                            }
                            Err(err) => eprintln!("  Rw4File::parse 失败: {err}"),
                        },
                        Err(err) => eprintln!("  package.read 失败: {err}"),
                    }
                }
            }
            let resources = resolve_material_resources(
                &file,
                &data,
                &package,
                &manager,
                binding.material_section,
            );
            eprintln!(
                "material #{} paramCols={} params_bytes={}",
                binding.material_section,
                resources.param_cols,
                resources.params_f32.as_ref().map_or(0, |p| p.len())
            );
            if let Some(params) = &resources.params_f32 {
                let cols = resources.param_cols;
                let floats: Vec<f32> = params
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                // 布局 row-major：texel(x=col, y=row) → floats[(row*cols+col)*4+c]
                eprintln!(
                    "col | row0 palU palU2 interior | row1 regionXform(sx,sy,ox,oy) | row2 top(sx,sy,ox,oy) | row3 padX padY invZX invZY"
                );
                for col in 0..cols {
                    let at = |row: usize, comp: usize| -> f32 {
                        floats
                            .get((row * cols + col) * 4 + comp)
                            .copied()
                            .unwrap_or(f32::NAN)
                    };
                    eprintln!(
                        "{col:>3} | {:+.4} {:+.4} {:+.4} | ({:+.4},{:+.4})@({:+.4},{:+.4}) | ({:+.4},{:+.4})@({:+.4},{:+.4}) | {:+.3} {:+.3} {:+.3} {:+.3}",
                        at(0, 0),
                        at(0, 1),
                        at(0, 2),
                        at(1, 0),
                        at(1, 1),
                        at(1, 2),
                        at(1, 3),
                        at(2, 0),
                        at(2, 1),
                        at(2, 2),
                        at(2, 3),
                        at(3, 0),
                        at(3, 1),
                        at(3, 2),
                        at(3, 3),
                    );
                }
                printed_params = true;
            }
        }
        // 顶点 G 直方图（选列分布）
        for section in file.sections_of_type(rw4::SectionType::MESH) {
            let Ok(mesh) = file.decode_mesh(&data, section.number) else {
                continue;
            };
            if !mesh.is_exportable() {
                continue;
            }
            let mut histogram: std::collections::BTreeMap<u8, usize> = Default::default();
            for v in &mesh.vertices {
                *histogram.entry(v.d3d_color_g().unwrap_or(0)).or_default() += 1;
            }
            eprintln!(
                "mesh #{}: {} verts, G 直方图（列: 顶点数）= {:?}",
                section.number,
                mesh.vertices.len(),
                histogram
            );
            // 四通道直方图（引擎读 In.color.r —— D3DCOLOR 字节序疑点定谳用）
            let mut rh: std::collections::BTreeMap<u8, usize> = Default::default();
            let mut bh: std::collections::BTreeMap<u8, usize> = Default::default();
            let mut ah: std::collections::BTreeMap<u8, usize> = Default::default();
            for v in &mesh.vertices {
                for (el, val) in &v.components {
                    if let rw4::ComponentValue::D3DColor { b, g, r, a } = val {
                        let _ = el;
                        *rh.entry(*r).or_default() += 1;
                        *bh.entry(*b).or_default() += 1;
                        *ah.entry(*a).or_default() += 1;
                        let _ = g;
                    }
                }
            }
            eprintln!("  R 直方图 = {rh:?}");
            eprintln!("  B 直方图 = {bh:?}");
            eprintln!("  A 直方图 = {ah:?}");
        }
    }

    /// 【半边窗定谳探针】逐列采样子矩形：对每个 G 列，取该列顶点的
    /// facade UV（Float4.xy=uv2 / .zw=uv3）范围 × 该列 regionXform/top，
    /// 算出实际采样落在 tint 图集的子矩形；并把 slot1 tint 图集 dump 成
    /// PNG 供目视比对（窗/门图形画在图集哪里）。
    /// `cargo test --release --lib half_window_probe -- --nocapture`
    #[test]
    fn half_window_probe() {
        // 模型 1：消防局 0x4DE9912B（SimCity_Game）；模型 2：DLC 三门建筑
        // 0x3F31B27E（SimCity_DLC0，三门一整两半）。
        for (model, package_path) in [
            (
                0x4DE9_912B,
                "D:/ea-games/SimCity/SimCityData/SimCity_Game.package",
            ),
            (
                0x3F31_B27E,
                "D:/ea-games/SimCity/SimCityData/SimCity_DLC0.package",
            ),
        ] {
            eprintln!("############ 模型 0x{model:08X} ############");
            let Some((package, manager, file, data)) = open_game_package(model, package_path)
            else {
                eprintln!("skipping {package_path}");
                continue;
            };
            let bindings = file.decode_mesh_material_bindings(&data);
            let Some(binding) = bindings.first() else {
                continue;
            };
            let resources = resolve_material_resources(
                &file,
                &data,
                &package,
                &manager,
                binding.material_section,
            );
            let Some(params) = &resources.params_f32 else {
                eprintln!("no params");
                continue;
            };
            let cols = resources.param_cols;
            let floats: Vec<f32> = params
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect();
            let at = |col: usize, row: usize, comp: usize| -> f32 {
                floats
                    .get((row * cols + col) * 4 + comp)
                    .copied()
                    .unwrap_or(f32::NAN)
            };
            if let Some(tint_png) = &resources.tint_png {
                let tint_path =
                    format!("D:/rust/packages/fluffy-open-scp/tmp/probe_{model:08X}_tint.png");
                let _ = std::fs::write(&tint_path, tint_png);
                eprintln!("tint atlas → {tint_path}");
            }
            if let Some(bake) = &resources.bake {
                let (w, h) = (bake.tint_w as u32, bake.tint_h as u32);
                let mut img = image::RgbaImage::from_fn(w, h, |x, y| {
                    let i = ((y as usize) * bake.tint_w + x as usize) * 4;
                    image::Rgba([
                        bake.tint_rgba[i],
                        bake.tint_rgba[i + 1],
                        bake.tint_rgba[i + 2],
                        255,
                    ])
                });
                for col in 0..cols {
                    let (sx, sy, ox, oy) =
                        (at(col, 1, 0), at(col, 1, 1), at(col, 1, 2), at(col, 1, 3));
                    let (tx, ty, tox, toy) =
                        (at(col, 2, 0), at(col, 2, 1), at(col, 2, 2), at(col, 2, 3));
                    draw_region_rect(&mut img, w, h, ox, oy, sx, sy, [255, 0, 0]);
                    draw_region_rect(&mut img, w, h, tox, toy, tx, ty, [0, 255, 0]);
                }
                let regions_path =
                    format!("D:/rust/packages/fluffy-open-scp/tmp/probe_{model:08X}_regions.png");
                let _ = img.save(&regions_path);
                eprintln!("region overlay → {regions_path}");
            }
            // 逐列：顶点 uv 范围 → 采样子矩形
            for section in file.sections_of_type(rw4::SectionType::MESH) {
                let Ok(mesh) = file.decode_mesh(&data, section.number) else {
                    continue;
                };
                if !mesh.is_exportable() {
                    continue;
                }
                struct ColRange {
                    count: u32,
                    uv2_min: [f32; 2],
                    uv2_max: [f32; 2],
                    uv3_min: [f32; 2],
                    uv3_max: [f32; 2],
                }
                let mut ranges: std::collections::BTreeMap<u8, ColRange> = Default::default();
                for v in &mesh.vertices {
                    let g = v.d3d_color_g().unwrap_or(0);
                    let Some(f4) = v.components.iter().find_map(|(_, val)| match val {
                        rw4::ComponentValue::Float4(f) => Some(*f),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let entry = ranges.entry(g).or_insert(ColRange {
                        count: 0,
                        uv2_min: [f32::MAX; 2],
                        uv2_max: [f32::MIN; 2],
                        uv3_min: [f32::MAX; 2],
                        uv3_max: [f32::MIN; 2],
                    });
                    entry.count += 1;
                    for k in 0..2 {
                        entry.uv2_min[k] = entry.uv2_min[k].min(f4[k]);
                        entry.uv2_max[k] = entry.uv2_max[k].max(f4[k]);
                        entry.uv3_min[k] = entry.uv3_min[k].min(f4[2 + k]);
                        entry.uv3_max[k] = entry.uv3_max[k].max(f4[2 + k]);
                    }
                }
                eprintln!("=== 逐列：uv 范围（span≥1 即 frac 回卷）===");
                eprintln!("g | n | wrap | uv2 范围/span × row1 | uv3 范围 × row2 | pad");
                for (g, r) in &ranges {
                    let col = *g as usize;
                    if col >= cols {
                        continue;
                    }
                    let (sx, sy, ox, oy) =
                        (at(col, 1, 0), at(col, 1, 1), at(col, 1, 2), at(col, 1, 3));
                    let (tx, ty, tox, toy) =
                        (at(col, 2, 0), at(col, 2, 1), at(col, 2, 2), at(col, 2, 3));
                    let (px, py) = (at(col, 3, 0), at(col, 3, 1));
                    let span_x = r.uv2_max[0] - r.uv2_min[0];
                    let span_y = r.uv2_max[1] - r.uv2_min[1];
                    let wraps = if span_x >= 1.0 || span_y >= 1.0 {
                        "WRAP"
                    } else {
                        "    "
                    };
                    eprintln!(
                        "g={g:>2} n={:>4} {wraps} | uv2 x[{:+.3},{:+.3}] y[{:+.3},{:+.3}] span({:+.2},{:+.2}) × row1({:+.3},{:+.3})@({:+.3},{:+.3}) | uv3 x[{:+.3},{:+.3}] y[{:+.3},{:+.3}] × row2({:+.3},{:+.3})@({:+.3},{:+.3}) | pad=({:+.1},{:+.1})",
                        r.count,
                        r.uv2_min[0],
                        r.uv2_max[0],
                        r.uv2_min[1],
                        r.uv2_max[1],
                        span_x,
                        span_y,
                        sx,
                        sy,
                        ox,
                        oy,
                        r.uv3_min[0],
                        r.uv3_max[0],
                        r.uv3_min[1],
                        r.uv3_max[1],
                        tx,
                        ty,
                        tox,
                        toy,
                        px,
                        py,
                    );
                }
            }
        }
    }

    /// 在图集上画区域框（边框 + 十字中心线）。
    fn draw_region_rect(
        img: &mut image::RgbaImage,
        w: u32,
        h: u32,
        x0: f32,
        y0: f32,
        rw: f32,
        rh: f32,
        color: [u8; 3],
    ) {
        let (bx, by) = ((x0 * w as f32) as i32, (y0 * h as f32) as i32);
        let (bw, bh) = ((rw * w as f32) as i32, (rh * h as f32) as i32);
        for t in 0..2i32 {
            for x in bx..(bx + bw).min(w as i32) {
                for y in [by + t, by + bh - 1 - t, by + bh / 2] {
                    if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                        img.get_pixel_mut(x as u32, y as u32).0 =
                            [color[0], color[1], color[2], 255];
                    }
                }
            }
            for y in by..(by + bh).min(h as i32) {
                for x in [bx + t, bx + bw - 1 - t, bx + bw / 2] {
                    if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                        img.get_pixel_mut(x as u32, y as u32).0 =
                            [color[0], color[1], color[2], 255];
                    }
                }
            }
        }
    }

    /// 打开游戏包并注册跨包依赖（探针共用）。
    fn open_game_package(
        model: u32,
        package_path: &str,
    ) -> Option<(
        std::sync::Arc<dbpf::Package>,
        PackageManager,
        rw4::Rw4File,
        Vec<u8>,
    )> {
        let graphics =
            dbpf::Package::open("D:/ea-games/SimCity/SimCityData/SimCity_Graphics.package").ok();
        let source = dbpf::Package::open(package_path).ok()?;
        let manager = PackageManager::new();
        let (_gid, package) = manager.insert(source).ok()?;
        if let Some(graphics) = graphics {
            let _ = manager.insert(graphics);
        }
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id.type_id == RW4_MODEL_TYPE && e.id.instance == model)
            .cloned()?;
        let data = package.read(&entry).ok()?;
        let file = rw4::Rw4File::parse(&data).ok()?;
        Some((package, manager, file, data))
    }
}

/// D3 diagnostic: run the viewer's material-slot resolution over every
/// MATERIAL section of the compiled university model and dump what the
/// frontend would receive (per-slot texture PNGs, params table, bake).
#[cfg(test)]
mod material_diag {
    use super::*;

    #[test]
    #[ignore = "diagnostic for the built university package"]
    fn diag_university_material_slot_resolution() {
        let fixture = std::path::PathBuf::from(
            std::env::var("SC_ASSET_FIXTURE_ROOT").expect("set SC_ASSET_FIXTURE_ROOT"),
        );
        let mut package_path = None;
        for hash in fs::read_dir(fixture.join("university-export/.build"))
            .expect("build dir")
            .flatten()
        {
            let candidate = hash.path().join("packages/university-lab.package");
            if candidate.is_file() {
                package_path = Some(candidate);
            }
        }
        let package_path = package_path.expect("built university package");
        let package = Package::open(&package_path).unwrap();
        let manager = PackageManager::new();
        let lot = ResourceId {
            type_id: 0x00B1B104,
            group: 0x58F0C000,
            instance: 0x2063CCDD,
        };
        let lot_file =
            sc_properties::PropertyFile::parse(&package.read(package.entry(lot).unwrap()).unwrap())
                .unwrap();
        let sc_properties::Value::Key(model_key) = lot_file
            .get(sc_properties::LOD1_MODEL_HASH)
            .and_then(|p| p.scalar().cloned())
            .unwrap()
        else {
            panic!("LOD1 key");
        };
        let bytes = package
            .read(
                package
                    .entry(ResourceId {
                        type_id: model_key.type_id,
                        group: model_key.group,
                        instance: model_key.instance,
                    })
                    .unwrap(),
            )
            .unwrap();
        let file = rw4::Rw4File::parse(&bytes).unwrap();
        let bindings = file.decode_mesh_material_bindings(&bytes);
        let mut uv_kinds: Vec<(u32, u8)> = Vec::new();
        for section in file.sections_of_type(rw4::SectionType::MESH) {
            let decoded = file.decode_mesh(&bytes, section.number).unwrap();
            uv_kinds.push((section.number, mesh_uv_kind(&decoded)));
        }
        let mut printed = 0;
        for section in file.sections_of_type(rw4::SectionType::MATERIAL) {
            let resources =
                resolve_material_resources(&file, &bytes, &package, &manager, section.number);
            let slots: Vec<String> = match file.decode_material(&bytes, section.number) {
                Ok(rw4::MaterialSection::Decoded(m)) => m
                    .texture_slots()
                    .map(|r| format!("s{}={:08X}", r.slot_byte(), r.texture_instance))
                    .collect(),
                _ => Vec::new(),
            };
            println!(
                "material #{:<4} refs[{}] bake={} params_cols={} base={} tint={} palette={} shader={} interior={} normal={}",
                section.number,
                slots.join(" "),
                resources.bake.is_some(),
                resources.param_cols,
                resources.base_color_png.is_some(),
                resources.tint_png.is_some(),
                resources.palette_png.is_some(),
                resources.shader_png.is_some(),
                resources.interior_png.is_some(),
                resources.normal_png.is_some(),
            );
            if !std::env::var("SC_MATERIAL_DUMP")
                .unwrap_or_default()
                .is_empty()
                || printed < 6
            {
                println!("  diag: {}", resources.diag.replace('\n', " | "));
                let dump_dir =
                    std::path::PathBuf::from(std::env::var("SC_MATERIAL_DUMP").unwrap_or_default());
                if !dump_dir.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(&dump_dir);
                    let write = |name: &str, bytes: &Option<Vec<u8>>| {
                        if let Some(bytes) = bytes {
                            let _ = fs::write(dump_dir.join(name), bytes);
                        }
                    };
                    write(&format!("m{printed}_tint.png"), &resources.tint_png);
                    write(&format!("m{printed}_palette.png"), &resources.palette_png);
                    write(&format!("m{printed}_shader.png"), &resources.shader_png);
                    write(&format!("m{printed}_interior.png"), &resources.interior_png);
                    write(&format!("m{printed}_normal.png"), &resources.normal_png);
                }
            }
            printed += 1;
        }
        let kind_hist: std::collections::BTreeMap<u8, usize> =
            uv_kinds.iter().fold(Default::default(), |mut acc, (_, k)| {
                *acc.entry(*k).or_default() += 1;
                acc
            });
        println!("mesh uv_kind histogram: {kind_hist:?}");
    }

    /// 第三方包验收诊断：对 `SC5_NightHouse_Test_0_5_0.package` 内每个建筑
    /// 模型跑查看器生产链路（uv_kind + 材质槽解析 + 烘焙），打印前端将收到的
    /// 材质/贴图清单。用法：
    /// 商业样本场景 prop 模型的材质取证：dump payload 各槽位 PNG 并打印
    /// 尺寸/alpha/不透明像素均色，定位"树叶发白"是贴图源还是材质装配。
    /// 用法：
    /// `SC_TREE_DUMP=<dir> cargo test diag_scene_prop_payload_materials --lib -- --ignored --nocapture`
    /// 打开游戏包并定位单个模型资源（material_diag 本地版）。
    fn open_model_package(
        model: u32,
        package_path: &str,
    ) -> Option<(
        std::sync::Arc<dbpf::Package>,
        PackageManager,
        rw4::Rw4File,
        Vec<u8>,
    )> {
        let source = dbpf::Package::open(package_path).ok()?;
        let manager = PackageManager::new();
        let (_gid, package) = manager.insert(source).ok()?;
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id.type_id == RW4_MODEL_TYPE && e.id.instance == model)
            .cloned()?;
        let data = package.read(&entry).ok()?;
        let file = rw4::Rw4File::parse(&data).ok()?;
        Some((package, manager, file, data))
    }

    #[test]
    #[ignore = "diagnostic for the workbench scene prop models"]
    fn diag_scene_prop_payload_materials() {
        let dump_dir =
            std::path::PathBuf::from(std::env::var("SC_TREE_DUMP").expect("set SC_TREE_DUMP"));
        fs::create_dir_all(&dump_dir).unwrap();
        let graphics = "D:/ea-games/SimCity/SimCityData/SimCity_Graphics.package";
        let game = "D:/ea-games/SimCity/SimCityData/SimCity_Game.package";
        let models: [(&str, u32); 4] = [
            ("tree_0x14984C68", 0x1498_4C68),
            ("prop_0xD15E6C57", 0xD15E_6C57),
            ("prop_0x4E15EC0E", 0x4E15_EC0E),
            ("truck_0xDE3A1E85", 0xDE3A_1E85), // Alloy Truck 3728069957
        ];
        for (name, model) in models {
            let Some((package, manager, file, data)) =
                open_model_package(model, graphics).or_else(|| open_model_package(model, game))
            else {
                println!("{name} ({model:08X}): model not found in Graphics/Game");
                continue;
            };
            let payload = build_lot_model_payload_for_test(&file, &data, &package, &manager, model);
            let out = dump_dir.join(name);
            fs::create_dir_all(&out).unwrap();
            println!(
                "{name} ({model:08X}): payload {} bytes, materials {}",
                payload.len(),
                file.sections_of_type(rw4::SectionType::MATERIAL).count()
            );
            let manager = &manager;
            let package = &package;
            for section in file.sections_of_type(rw4::SectionType::MATERIAL) {
                let resources =
                    resolve_material_resources(&file, &data, package, manager, section.number);
                let save = |label: &str, png: &Option<Vec<u8>>| {
                    let Some(bytes) = png else {
                        println!("  m#{} {label}: none", section.number);
                        return;
                    };
                    fs::write(
                        out.join(format!("m{}_{}.png", section.number, label)),
                        bytes,
                    )
                    .unwrap();
                    let Ok(img) = image::load_from_memory(bytes) else {
                        println!("  m#{} {label}: undecodable png", section.number);
                        return;
                    };
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let mut min_a = 255u8;
                    let mut opaque = 0u64;
                    let mut sum = [0u64; 3];
                    for px in rgba.pixels() {
                        min_a = min_a.min(px.0[3]);
                        if px.0[3] >= 128 {
                            opaque += 1;
                            for c in 0..3 {
                                sum[c] += px.0[c] as u64;
                            }
                        }
                    }
                    let mean = |c: usize| if opaque > 0 { sum[c] / opaque } else { 0 };
                    println!(
                        "  m#{}) {label}: {}x{} min_alpha={min_a} opaque_px={opaque} mean_rgb=({},{},{})",
                        section.number,
                        w,
                        h,
                        mean(0),
                        mean(1),
                        mean(2),
                    );
                };
                save("slot0", &resources.slot0_png);
                save("base", &resources.base_color_png);
                save("normal", &resources.normal_png);
                save("rough", &resources.roughness_png);
                save("shader", &resources.shader_png);
            }
        }
    }

    /// `SC_NIGHTHOUSE_PACKAGE=<path> cargo test diag_third_party_package_payload --lib -- --ignored --nocapture`
    #[test]
    #[ignore = "diagnostic for a third-party package"]
    fn diag_third_party_package_payload() {
        let package_path = std::env::var("SC_NIGHTHOUSE_PACKAGE")
            .expect("set SC_NIGHTHOUSE_PACKAGE to the .package path");
        let package = Package::open(&package_path).unwrap();
        let manager = PackageManager::new();
        for entry in package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == RW4_MODEL_TYPE)
        {
            let data = match package.read(entry) {
                Ok(d) => d,
                Err(err) => {
                    println!("model {:08X}: read error {err}", entry.id.instance);
                    continue;
                }
            };
            let file = match rw4::Rw4File::parse(&data) {
                Ok(f) => f,
                Err(err) => {
                    println!("model {:08X}: parse error {err}", entry.id.instance);
                    continue;
                }
            };
            if file
                .sections_of_type(rw4::SectionType::MESH)
                .next()
                .is_none()
            {
                continue; // 贴图包裹资源，跳过
            }
            let payload = build_lot_model_payload_for_test(
                &file,
                &data,
                &package,
                &manager,
                entry.id.instance,
            );
            let mesh_count = file
                .sections_of_type(rw4::SectionType::MESH)
                .filter(|s| {
                    file.decode_mesh(&data, s.number)
                        .map(|m| m.is_exportable())
                        .unwrap_or(false)
                })
                .count();
            let diag_start = payload
                .windows(4)
                .position(|w| w == b"mesh")
                .map(|p| p.min(payload.len()));
            println!(
                "model {:08X}: {} exportable meshes, payload {} bytes{}",
                entry.id.instance,
                mesh_count,
                payload.len(),
                diag_start
                    .map(|p| format!(" (diag at {p})"))
                    .unwrap_or_default(),
            );
            for section in file.sections_of_type(rw4::SectionType::MATERIAL) {
                let resources =
                    resolve_material_resources(&file, &data, &package, &manager, section.number);
                let slots: Vec<String> = match file.decode_material(&data, section.number) {
                    Ok(rw4::MaterialSection::Decoded(m)) => m
                        .texture_slots()
                        .map(|r| format!("s{}={:08X}", r.slot_byte(), r.texture_instance))
                        .collect(),
                    _ => Vec::new(),
                };
                println!(
                    "  material #{}: refs[{}] bake={} params_cols={} base={} tint={} palette={} shader={} interior={} normal={}",
                    section.number,
                    slots.join(" "),
                    resources.bake.is_some(),
                    resources.param_cols,
                    resources.base_color_png.is_some(),
                    resources.tint_png.is_some(),
                    resources.palette_png.is_some(),
                    resources.shader_png.is_some(),
                    resources.interior_png.is_some(),
                    resources.normal_png.is_some(),
                );
                println!("    diag: {}", resources.diag.replace('\n', " | "));
            }
            for section in file.sections_of_type(rw4::SectionType::MESH) {
                if let Ok(mesh) = file.decode_mesh(&data, section.number) {
                    println!(
                        "  mesh #{}: uv_kind={} verts={} tris={}",
                        section.number,
                        mesh_uv_kind(&mesh),
                        mesh.vertices.len(),
                        mesh.triangles.len()
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {

    /// Plugin-authored facade meshes: all-vertex FLOAT4 with small UVs plus a
    /// D3DCOLOR must classify as tint (kind2) — the COLOR column is the facade
    /// signature; without COLOR the small-FLOAT4 mesh stays on the simple path.
    #[test]
    fn mesh_uv_kind_accepts_color_as_facade_signature() {
        use rw4::{DeclarationType, VertexElement};
        let element = |usage: rw4::DeclarationUsage, offset: u16| VertexElement {
            unknown1: 0,
            offset,
            decl_type: match usage {
                rw4::DeclarationUsage::TexCoord => DeclarationType::Float4,
                rw4::DeclarationUsage::Color => DeclarationType::D3DColor,
                _ => unreachable!(),
            },
            usage,
            index: if usage == rw4::DeclarationUsage::TexCoord {
                1
            } else {
                0
            },
            unknown2: 0,
            unknown3: 0,
            unknown4: 0,
        };
        let vertex = |color: Option<u8>| rw4::DecodedVertex {
            components: vec![
                (
                    element(rw4::DeclarationUsage::TexCoord, 0),
                    rw4::ComponentValue::Float4([0.5, 0.5, 0.0, 0.0]),
                ),
                (
                    element(rw4::DeclarationUsage::Color, 16),
                    rw4::ComponentValue::D3DColor {
                        a: 255,
                        r: 0,
                        g: color.unwrap_or(0),
                        b: 0,
                    },
                ),
            ],
        };
        let with_color = rw4::DecodedMesh {
            number: 0,
            header: rw4::MeshHeader {
                tri_section: 0,
                triangle_count: 0,
                start_index: 0,
                index_count: 0,
                min_vertex_index: 0,
                vertex_count: 0,
                vertex_section: 0,
            },
            triangles: vec![],
            vertices: vec![vertex(Some(0)), vertex(Some(0))],
        };
        assert_eq!(mesh_uv_kind(&with_color), 2, "COLOR + all-FLOAT4 = facade");
        let mut without_color = with_color.clone();
        for v in &mut without_color.vertices {
            v.components
                .retain(|(e, _)| e.usage != rw4::DeclarationUsage::Color);
        }
        assert_eq!(mesh_uv_kind(&without_color), 1, "no COLOR stays simple");
    }
    use super::*;
    use dbpf::{OverlayEntry, write_uncompressed_overlay};

    /// 手动取证（GLB Worker 贴图乱码，2026-10-08）：扫 EP1/Game/Graphics 包里
    /// 带 facade 世界投影 UV（GLB 含 TEXCOORD_2 = EP1 FLOAT4 TexCoord 特征）
    /// 的建筑模型，把**真实载荷**（build_lot_model_payload_for_test 全量产出）
    /// 落盘供前端 roundtrip 测试消费。
    /// cargo test -p fluffy-open-scp --release dump_ep1_facade_payloads -- --ignored --nocapture
    #[test]
    #[ignore]
    fn dump_ep1_facade_payloads() {
        let paths = [
            r"D:\ea-games\SimCity\SimCityData\SimCity_DLC0.package",
            r"D:\ea-games\SimCity\SimCityData\SimCityDataEP1.package",
            r"D:\ea-games\SimCity\SimCityData\SimCity_Game.package",
            r"D:\ea-games\SimCity\SimCityData\SimCity_Graphics.package",
        ];
        let manager = PackageManager::new();
        std::fs::create_dir_all("tmp/gltf_fixture").expect("mkdir");
        let mut dumped = 0usize;
        let mut scanned = 0usize;
        let mut with_payload = 0usize;
        let mut with_uv1 = 0usize;
        'outer: for path in paths {
            let Ok(package) = Package::open(path) else {
                continue;
            };
            let arc = manager.insert(package).expect("insert").1;
            let entries: Vec<_> = arc
                .entries()
                .iter()
                .filter(|e| e.id.type_id == RW4_MODEL_TYPE)
                .cloned()
                .collect();
            for entry in entries {
                if dumped >= 3 {
                    break 'outer;
                }
                let Ok(data) = arc.read(&entry) else { continue };
                let Ok(file) = rw4::Rw4File::parse(&data) else {
                    continue;
                };
                let payload = build_lot_model_payload_for_test(
                    &file,
                    &data,
                    &arc,
                    &manager,
                    entry.id.instance,
                );
                scanned += 1;
                if !payload.windows(11).any(|w| w == b"TEXCOORD_1") {
                    continue;
                }
                with_uv1 += 1;
                let has_facade_uv = payload.windows(11).any(|window| window == b"TEXCOORD_2");
                if !has_facade_uv {
                    continue;
                }
                with_payload += 1;
                let out = format!("tmp/gltf_fixture/ep1_{:08X}.bin", entry.id.instance);
                std::fs::write(&out, &payload).expect("write payload");
                println!(
                    "EP1 facade payload {:08X}: bytes={} -> {}",
                    entry.id.instance,
                    payload.len(),
                    out,
                );
                dumped += 1;
            }
        }
        println!(
            "dumped {dumped}; scanned {scanned}; with_payload {with_payload}; with_uv1 {with_uv1}"
        );
    }

    #[test]
    fn lot_albedo_threshold_priority_and_base_tile() {
        // 消防局 LC1 的线性值经 sRGB 编码后应为 (82,87,81)（2026-09-13 对拍）。
        assert_eq!(linear_to_srgb_byte(0.0836), 82);
        assert_eq!(linear_to_srgb_byte(0.0958), 87);
        assert_eq!(linear_to_srgb_byte(0.0815), 81);
        // 2×1 mask：像素 0 = R+G 同时 >0.5（优先级瀑布 A>B>G>R → G 胜出，
        // 平色直出、无 tile 相乘）；像素 1 = 全通道 <0.5 → 底图格。
        let raw = vec![255, 255, 0, 0, 0, 0, 0, 0];
        let mut colors = FALLBACK_LOT_COLORS_TEST;
        colors[1] = [10, 20, 30, 1];
        // 底图格 = cell 8（8×8 图集 = 4×4 格 × 每格 2px，cell 8 在 row2/col0）。
        // 每像素填不同颜色验证 U 镜像：cell 内 (sx,sy) 的色值 = 10*sx + sy。
        let mut surface = test_surface_pixels();
        for y in 0..2 {
            for x in 0..2 {
                let base8 = ((4 + y) * 8 + x) * 4;
                let value = (10 * x + y) as u8;
                surface[base8] = value;
                surface[base8 + 1] = value;
                surface[base8 + 2] = value;
            }
        }
        let borders = [[156u8; 3]; 4];
        let out = compose_lot_albedo_rgba(
            &raw,
            2,
            1,
            colors,
            borders,
            [0.0; 4],
            Some(&SurfacePixels {
                width: 8,
                height: 8,
                rgba: surface,
            }),
            8,
        )
        .expect("compose albedo");
        assert_eq!(&out[0..3], &[10, 20, 30], "G 胜出 → LotColor 平色直出");
        // 像素 1 中心 u=0.75 → 镜像 0.25 → cell sx=0；v=0.5 → sy=1 → 色 10*0+1。
        assert_eq!(&out[4..8], &[1, 1, 1, 255], "未覆盖区铺底图格（U 镜像）");
        // 默认模式不采样图集，未覆盖区使用中性纯色。
        let out = compose_lot_albedo_rgba(&raw, 2, 1, colors, borders, [0.0; 4], None, 8)
            .expect("compose albedo");
        assert_eq!(&out[4..8], &[92, 113, 100, 255]);
    }

    #[test]
    fn lot_albedo_border_band_and_waterfall() {
        // 边框带：值 ∈ (0.5−bw, 0.5+bw] → LotBorderColor 平色；主区 > 0.5+bw。
        // mask 2×1：像素 0 = R 通道 0.549（bw=0.1 → 0.4 < 0.549 ≤ 0.6 → 边框带）；
        // 像素 1 = R 通道 0.8（> 0.6 → 主区平色）。
        let raw = vec![140, 0, 0, 0, 204, 0, 0, 0];
        let mut colors = FALLBACK_LOT_COLORS_TEST; // LC1 = 黑（回退）
        colors[0] = [10, 20, 30, 1];
        let mut borders = [[156u8; 3]; 4];
        borders[0] = [200, 210, 220];
        let out =
            compose_lot_albedo_rgba(&raw, 2, 1, colors, borders, [0.1, 0.0, 0.0, 0.0], None, 8)
                .expect("compose albedo");
        assert_eq!(&out[0..3], &[200, 210, 220], "边框带 → LotBorderColor 平色");
        assert_eq!(&out[4..7], &[10, 20, 30], "主区 → LotColor 平色");
        // 优先级瀑布：R+G 同时过阈 → G 胜（w→z→y→x）。
        let raw = vec![255, 255, 0, 0];
        let out = compose_lot_albedo_rgba(&raw, 1, 1, colors, borders, [0.0; 4], None, 8)
            .expect("compose albedo");
        assert_eq!(&out[0..3], &colors[1][0..3]);
        // bw = 0 时 (0.5, 0.5] 为空集 → 无边框带（值 0.502 直接主区）。
        let raw = vec![128, 0, 0, 0];
        let out = compose_lot_albedo_rgba(&raw, 1, 1, colors, borders, [0.0; 4], None, 8)
            .expect("compose albedo");
        assert_eq!(&out[0..3], &[10, 20, 30]);
    }

    #[test]
    fn lot_base_tile_three_level_source() {
        let prop = |hash: u32, value: sc_properties::Value| sc_properties::Property {
            hash,
            prop_type: sc_properties::PropType::Int32,
            kind: sc_properties::Kind::Scalar(value),
            encoding: sc_properties::PropertyEncoding::default(),
        };
        let document_of = |values: Vec<sc_properties::Property>| {
            sc_properties::LotEditorDocument::from_property_file(sc_properties::PropertyFile {
                values,
                claimed_count: 0,
            })
        };
        // ① FD6 Int32 直给。
        let document = document_of(vec![prop(0x0CCB_7FD6, sc_properties::Value::Int32(5))]);
        assert_eq!(lot_base_tile(&document), (5, "0x0CCB7FD6"));
        // ② FD6 缺失 → FD2/FD3 推导：x: min(0.75,0.9)=0.75 → round(3.0625)=3；
        //    y: min(0.5,0.25)=0.25 → round(1.0625)=1 → 3+1*4=7。
        let document = document_of(vec![
            prop(0x0CCB_7FD2, sc_properties::Value::Vector2([0.75, 0.5])),
            prop(0x0CCB_7FD3, sc_properties::Value::Vector2([0.9, 0.25])),
        ]);
        assert_eq!(lot_base_tile(&document), (7, "0x0CCB7FD2/FD3 推导"));
        // ③ 全缺 → 默认 8。
        let document = document_of(Vec::new());
        assert_eq!(lot_base_tile(&document), (8, "默认"));
    }

    /// 8×8 测试图集：4×4 格，每格 2×2 像素。
    fn test_surface_pixels() -> Vec<u8> {
        vec![255; 8 * 8 * 4]
    }

    #[test]
    fn tgi_filter_matches_hex_prefix_and_segments() {
        let entry = dbpf::IndexEntry {
            id: dbpf::ResourceId {
                type_id: 0x2F4E_681B,
                group: 0,
                instance: 0x1A2B,
            },
            unknown: 0,
            offset: 0,
            compressed_size: 0,
            decompressed_size: 0,
            flags: 0,
            compressed: false,
        };
        assert!(resource_matches(&entry, "0x2f4e681b"));
        assert!(resource_matches(&entry, "2f4e681b"));
        assert!(resource_matches(&entry, "0x2f4e681b:0:1a2b"));
        assert!(resource_matches(&entry, "2f4e681b:0:0x1a2b"));
        assert!(resource_matches(&entry, "793667611")); // type 十进制
        assert!(!resource_matches(&entry, "0x2f4e681c"));
        assert!(!resource_matches(&entry, "0x2f4e681b:0:1a2c"));
        // 单值匹配任意分量：00b1b104:098a44f2:0bbb7cef 应命中 instance
        let b1b104 = dbpf::IndexEntry {
            id: dbpf::ResourceId {
                type_id: 0x00B1_B104,
                group: 0x098A_44F2,
                instance: 0x0BBB_7CEF,
            },
            unknown: 0,
            offset: 0,
            compressed_size: 0,
            decompressed_size: 0,
            flags: 0,
            compressed: false,
        };
        assert!(resource_matches(&b1b104, "0x0bbb7cef"));
        assert!(resource_matches(&b1b104, "0x098a44f2"));
    }

    #[test]
    fn greyscale_header_matches_real_samples() {
        // app.package 0x03e421ec 实测：20B 大端头 [0, w, h, 1, byte_count] + 像素。
        let mut data = Vec::new();
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&4u32.to_be_bytes());
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&8u32.to_be_bytes());
        data.extend_from_slice(&[10, 40, 90, 200, 0, 30, 80, 160]);
        let decoded = decode_greyscale(&data).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(decoded.image_kind, "greyscale");
        assert!(!decoded.png_base64.is_empty());
    }

    #[test]
    fn greyscale_rgba_variant_decodes() {
        // 0x03e421ed（"32-bit"）channel_code=2，实为 RGBA。
        let mut data = Vec::new();
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&4u32.to_be_bytes());
        data.extend_from_slice(&[0xf9, 0x8a, 0x7e, 0xff]);
        let decoded = decode_greyscale(&data).unwrap();
        assert_eq!((decoded.width, decoded.height), (1, 1));
    }

    #[test]
    fn greyscale_16bit_variant_decodes() {
        // Game 包 0x03e421f0 实测（instance 0x2096ae79）：256²、channel_code=7、
        // 大端 u16 单通道，总长 20 + 256×256×2 = 131092。
        let mut data = Vec::new();
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&7u32.to_be_bytes());
        data.extend_from_slice(&4u32.to_be_bytes());
        data.extend_from_slice(&[0x1a, 0x73, 0x8a, 0x72]); // 首个真实样本像素
        let decoded = decode_greyscale(&data).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 1));
        assert_eq!(decoded.image_kind, "greyscale");
    }

    #[test]
    fn cursor_sample_decodes() {
        // app.package 0x02393756 实测头：ICO 目录 type=2、BITMAPINFOHEADER 32bpp。
        // 2×2 32bpp：stride = ((2*32+31)/32)*4 = 8，xor_len = 16。
        let mut data = Vec::new();
        data.extend_from_slice(&[0, 0, 2, 0, 1, 0]); // ICONDIR: cursor, 1 entry
        data.extend_from_slice(&[2, 2, 1, 0, 1, 0, 32, 0]); // entry: 2x2, 32bpp
        data.extend_from_slice(&57u32.to_le_bytes()); // size（含 AND mask）
        data.extend_from_slice(&22u32.to_le_bytes()); // offset = 6+16
        data.extend_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
        data.extend_from_slice(&2i32.to_le_bytes());
        data.extend_from_slice(&(-2i32).to_le_bytes());
        data.extend_from_slice(&[1, 0]); // planes
        data.extend_from_slice(&32u16.to_le_bytes()); // bpp
        data.extend_from_slice(&[0; 24]);
        // 2 行 × 8 字节 BGRA（bottom-up，行尾补齐）
        data.extend_from_slice(&[0x10, 0x20, 0x30, 0xff, 0x40, 0x50, 0x60, 0xff]);
        data.extend_from_slice(&[0x7e, 0x8a, 0xf9, 0xff, 0, 0, 0, 0]);
        data.push(0); // AND mask 1 字节
        let decoded = decode_cursor(&data).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.image_kind, "cursor");
    }

    /// 真实样本验证：样本目录由 dbpf examples/scan_preview_gaps 生成，
    /// 经 OPENSCP_PREVIEW_SAMPLES 指定（无则跳过）。
    #[test]
    #[ignore = "需要 OPENSCP_PREVIEW_SAMPLES 指向 dump 目录"]
    fn real_dump_samples_decode() {
        let Ok(dir) = std::env::var("OPENSCP_PREVIEW_SAMPLES") else {
            return;
        };
        let dir = PathBuf::from(dir);
        assert!(dir.is_dir(), "sample dir not found: {dir:?}");
        let mut decoded = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let data = std::fs::read(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let result = if name.starts_with("cursor_") {
                decode_cursor(&data).map(|d| (d.width, d.height))
            } else if name.starts_with("grey8_") || name.starts_with("grey32_") {
                decode_greyscale(&data).map(|d| (d.width, d.height))
            } else {
                continue;
            };
            match result {
                Ok(dims) => {
                    println!("{name}: {dims:?}");
                    decoded += 1;
                }
                Err(error) => panic!("{name}: {error}"),
            }
        }
        assert!(decoded >= 7, "expected real samples, decoded {decoded}");
    }

    #[test]
    fn tga_uncompressed_24bpp_decodes() {
        let mut data = vec![0, 0, 2]; // no id, no cmap, uncompressed truecolor
        data.extend_from_slice(&[0; 9]); // cmap spec + origin
        data.extend_from_slice(&1u16.to_le_bytes()); // w
        data.extend_from_slice(&1u16.to_le_bytes()); // h
        data.push(24); // bpp
        data.push(0); // desc: bottom-up
        data.extend_from_slice(&[0x7e, 0x8a, 0xf9]); // BGR
        let decoded = decode_tga(&data).unwrap();
        assert_eq!((decoded.width, decoded.height), (1, 1));
        assert_eq!(decoded.image_kind, "tga");
    }

    fn test_package_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("openscp-m5-{label}-{}.package", std::process::id()))
    }

    fn test_package(label: &str) -> (PathBuf, Package) {
        let path = test_package_path(label);
        let entries = [
            OverlayEntry::new(
                ResourceId {
                    type_id: 1,
                    group: 2,
                    instance: 3,
                },
                b"abcd",
            ),
            OverlayEntry::new(
                ResourceId {
                    type_id: 4,
                    group: 5,
                    instance: 6,
                },
                b"efgh",
            ),
        ];
        fs::write(&path, write_uncompressed_overlay(&entries).unwrap()).unwrap();
        let package = Package::open(&path).unwrap();
        (path, package)
    }

    #[test]
    fn page_limits_are_enforced() {
        assert_eq!(page_limit(None).unwrap(), RESOURCE_PAGE_DEFAULT_LIMIT);
        assert!(matches!(
            page_limit(Some(0)),
            Err(PackageError::InvalidArgument(_))
        ));
        assert!(matches!(
            page_limit(Some(RESOURCE_PAGE_MAX_LIMIT + 1)),
            Err(PackageError::LimitExceeded(_))
        ));
    }

    #[test]
    fn property_patches_replace_existing_values_without_changing_shape() {
        let mut file = sc_properties::PropertyFile {
            values: vec![sc_properties::Property {
                hash: 1,
                prop_type: sc_properties::PropType::UInt32,
                kind: sc_properties::Kind::Scalar(sc_properties::Value::UInt32(7)),
                encoding: sc_properties::PropertyEncoding::default(),
            }],
            claimed_count: 1,
        };
        let changed = apply_property_patches(
            &mut file,
            &[PropertyPatch {
                hash: 1,
                value: PropertyPatchValue::UInt32(42),
            }],
        )
        .unwrap();
        assert_eq!(changed, [1]);
        assert_eq!(
            file.get(1).unwrap().scalar(),
            Some(&sc_properties::Value::UInt32(42))
        );
    }

    #[test]
    fn property_patches_reject_duplicate_and_shape_changes() {
        let mut file = sc_properties::PropertyFile {
            values: vec![sc_properties::Property {
                hash: 1,
                prop_type: sc_properties::PropType::UInt32,
                kind: sc_properties::Kind::Scalar(sc_properties::Value::UInt32(7)),
                encoding: sc_properties::PropertyEncoding::default(),
            }],
            claimed_count: 1,
        };
        let duplicate = vec![
            PropertyPatch {
                hash: 1,
                value: PropertyPatchValue::UInt32(1),
            },
            PropertyPatch {
                hash: 1,
                value: PropertyPatchValue::UInt32(2),
            },
        ];
        assert!(matches!(
            apply_property_patches(&mut file, &duplicate),
            Err(PackageError::InvalidArgument(_))
        ));
        assert!(matches!(
            apply_property_patches(
                &mut file,
                &[PropertyPatch {
                    hash: 1,
                    value: PropertyPatchValue::Array(Vec::new())
                }]
            ),
            Err(PackageError::InvalidArgument(_))
        ));
    }

    #[test]
    fn lot_document_extracts_editor_references_and_preserves_unknowns() {
        let file = sc_properties::PropertyFile {
            values: vec![
                sc_properties::Property {
                    hash: sc_properties::LOD1_MODEL_HASH,
                    prop_type: sc_properties::PropType::Key,
                    kind: sc_properties::Kind::Scalar(sc_properties::Value::Key(
                        sc_properties::Key {
                            instance: 2,
                            type_id: 3,
                            group: 4,
                        },
                    )),
                    encoding: sc_properties::PropertyEncoding::default(),
                },
                sc_properties::Property {
                    hash: 0xDEAD_BEEF,
                    prop_type: sc_properties::PropType::UInt32,
                    kind: sc_properties::Kind::Scalar(sc_properties::Value::UInt32(9)),
                    encoding: sc_properties::PropertyEncoding::default(),
                },
            ],
            claimed_count: 2,
        };
        let document = sc_properties::LotEditorDocument::from_property_file(file.clone());
        assert_eq!(document.model.unwrap().instance, 2);
        assert_eq!(document.unknown_property_count, 1);
        assert_eq!(document.into_property_file(), file);
    }

    #[test]
    fn media_formats_match_original_contract() {
        let audio = ResourceId {
            type_id: AUDIO_TYPE_ID,
            group: 0,
            instance: 0,
        };
        let video = ResourceId {
            type_id: VIDEO_TYPE_ID,
            group: 0,
            instance: 0,
        };
        let bank = ResourceId {
            type_id: WWISE_BANK_TYPE_ID,
            group: 0,
            instance: 0,
        };
        assert!(validate_media_request(audio, ExportFormat::Wav).is_ok());
        assert!(validate_media_request(video, ExportFormat::Vp6).is_ok());
        assert!(validate_media_request(video, ExportFormat::Mp4).is_ok());
        assert!(validate_media_request(bank, ExportFormat::Wav).is_ok());
        assert!(matches!(
            validate_media_request(audio, ExportFormat::Mp4),
            Err(PackageError::UnsupportedExport)
        ));
    }

    #[test]
    fn ffmpeg_arguments_drop_audio_and_use_h264() {
        let args = media_args(
            ExportFormat::Mp4,
            Path::new("input.vp6"),
            Path::new("output.mp4"),
        )
        .unwrap();
        let args = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            args,
            [
                "-y",
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-i",
                "input.vp6",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-an",
                "output.mp4"
            ]
        );
    }
    #[test]
    fn media_output_signatures_are_checked() {
        let path =
            std::env::temp_dir().join(format!("openscp-media-output-{}.tmp", std::process::id()));
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&36u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&0u32.to_le_bytes());
        fs::write(&path, wav).unwrap();
        assert!(validate_media_output(&path, ExportFormat::Wav).is_ok());
        fs::write(&path, b"not-media").unwrap();
        assert!(matches!(
            validate_media_output(&path, ExportFormat::Wav),
            Err(PackageError::InvalidMediaOutput(_))
        ));
        fs::write(
            &path,
            [
                &16u32.to_be_bytes()[..],
                b"ftyp",
                b"isom",
                b"\x00\x00\x00\x00",
                &8u32.to_be_bytes()[..],
                b"mdat",
            ]
            .concat(),
        )
        .unwrap();
        assert!(validate_media_output(&path, ExportFormat::Mp4).is_ok());
        let _ = fs::remove_file(path);
    }
    #[test]
    fn byte_limits_are_fixed() {
        assert_eq!(RESOURCE_BYTES_MAX, 4096);
        assert_eq!(RESOURCE_DECOMPRESSED_MAX, 256 * 1024 * 1024);
    }

    #[test]
    fn package_handles_can_be_closed_and_jobs_are_queryable() {
        let (path, package) = test_package("lifecycle");
        let manager = PackageManager::new();
        let (package_id, _) = manager.insert(package).unwrap();
        assert!(manager.get(package_id).is_ok());
        manager.close(package_id).unwrap();
        assert!(matches!(
            manager.get(package_id),
            Err(PackageError::PackageNotFound(_))
        ));
        let job_id = manager.reserve_job("output.bin".into()).unwrap();
        manager
            .update_job(job_id, "failed", Some("test failure".into()))
            .unwrap();
        let status = manager.job(job_id).unwrap();
        assert_eq!(status.phase, "failed");
        assert_eq!(status.error.as_deref(), Some("test failure"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn texture_budget_uses_checked_dimensions() {
        let texture = rw4::DecodedTexture {
            texture_type: rw4::TEXTURE_TYPE_RAW_BGRA,
            unknown1: 0,
            width: 16_000,
            height: 16_000,
            mipmap_info: 0,
            data_section: 0,
            blob: Vec::new(),
        };
        assert!(matches!(
            validate_texture_budget(&texture),
            Err(PackageError::DecompressionLimitExceeded(_))
        ));
    }
    #[test]
    fn resource_pages_filter_and_slice_entries() {
        let (path, package) = test_package("page");
        let page = resource_page(&package, 0, 1, Some("00000001"), None, Vec::new(), None).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].tgi.instance, 3);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn extract_semantic_card_vehicle() {
        // 键面取自 Agent 簇普查实证（Agent Name / Vehicle Models / scLight 列族）。
        let file = sc_properties::PropertyFile {
            claimed_count: 0,
            values: vec![
                prop_of(
                    0x0E28_B5D5,
                    sc_properties::Value::Text(sc_properties::Text {
                        table_id: 0x0ED9_C82B,
                        instance_id: 7,
                    }),
                ),
                prop_of(
                    0x0D8_97169,
                    sc_properties::Value::Key(sc_properties::Key {
                        type_id: 0x2F4E_681B,
                        group: 0,
                        instance: 0x79A5_6B0D,
                    }),
                ),
                prop_of(0x0CAA_8F10, sc_properties::Value::Bool(true)),
                prop_of(
                    0x0CAA_8F17,
                    sc_properties::Value::String8("headlightCar".into()),
                ),
            ],
        };
        let card = extract_semantic_card(&file, sc_properties::PropertySemantic::Agent, None)
            .expect("vehicle card");
        match card {
            SemanticCardData::Vehicle {
                name,
                models,
                light_count,
                light_names,
                ..
            } => {
                assert_eq!(name.len(), 1);
                assert_eq!(models.len(), 1);
                assert_eq!(models[0].type_id, 0x2F4E_681B);
                assert_eq!(light_count, Some(1));
                assert_eq!(light_names, vec!["headlightCar".to_string()]);
            }
            _ => panic!("expected vehicle card"),
        }
    }

    fn prop_of(hash: u32, value: sc_properties::Value) -> sc_properties::Property {
        sc_properties::Property {
            hash,
            prop_type: sc_properties::PropType::Key,
            kind: sc_properties::Kind::Scalar(value),
            encoding: sc_properties::PropertyEncoding::default(),
        }
    }

    #[test]
    fn extract_semantic_card_resource_entry() {
        // 键面取自 0xE800 簇普查实证：装载槽 = Key[5] + 4 列平行 int32（-1 哨兵）。
        let file = sc_properties::PropertyFile {
            claimed_count: 0,
            values: vec![
                prop_of(
                    0x0D9B_DA82,
                    sc_properties::Value::Key(sc_properties::Key {
                        type_id: 0,
                        group: 0,
                        instance: 0xCAC2_A973,
                    }),
                ),
                prop_of(0x0D9B_DA83, sc_properties::Value::Int32(-1)),
                prop_of(0x0D9B_DA84, sc_properties::Value::Int32(42)),
                prop_of(0x0D9B_DA87, sc_properties::Value::Int32(-1)),
                prop_of(0x0D9B_DA88, sc_properties::Value::Int32(7)),
                prop_of(0x0D6D_BF4A, sc_properties::Value::Bool(true)),
            ],
        };
        let card =
            extract_semantic_card(&file, sc_properties::PropertySemantic::ResourceEntry, None)
                .expect("resource entry card");
        match card {
            SemanticCardData::ResourceEntry { slots, enabled, .. } => {
                assert_eq!(slots.len(), 1);
                assert_eq!(slots[0].resource.instance_id, 0xCAC2_A973);
                // -1 哨兵 → None；实际值保留
                assert_eq!(slots[0].values, vec![None, Some(42), None, Some(7)]);
                assert_eq!(enabled, Some(true));
            }
            _ => panic!("expected resource entry card"),
        }
    }

    #[test]
    fn extract_semantic_card_resource_def() {
        let file = sc_properties::PropertyFile {
            claimed_count: 0,
            values: vec![prop_of(
                0x0E9C_F564,
                sc_properties::Value::Text(sc_properties::Text {
                    table_id: 0x0E40_B71D,
                    instance_id: 9,
                }),
            )],
        };
        let card = extract_semantic_card(&file, sc_properties::PropertySemantic::ResourceDef, None)
            .expect("resource def card");
        match card {
            SemanticCardData::ResourceDef { resource_name, .. } => {
                assert_eq!(resource_name.len(), 1);
            }
            _ => panic!("expected resource def card"),
        }
    }

    #[test]
    fn semantic_card_serializes_camel_case_fields() {
        // 前端 SemanticCard 按 camelCase 读字段（failedTitles/durationSeconds…），
        // enum 级 rename_all 只改变体名，字段必须逐变体标注——本测试钉死线上格式。
        let card = SemanticCardData::SimAction {
            parent: None,
            titles: vec![],
            failed_titles: vec![],
        };
        let json = serde_json::to_value(&card).unwrap();
        assert_eq!(json["kind"], "sim-action");
        assert!(json.get("failedTitles").is_some(), "{json}");
        assert!(json.get("failed_titles").is_none(), "{json}");

        let card = SemanticCardData::Alert {
            parent: None,
            icon: None,
            texts: vec![],
            duration_seconds: Some(5.0),
        };
        let json = serde_json::to_value(&card).unwrap();
        assert_eq!(json["kind"], "alert");
        assert!(json.get("durationSeconds").is_some(), "{json}");
    }

    #[test]
    fn extract_semantic_card_alert() {
        // 实证 098A44F2:7FA499AA AlertPowerCriticalOilCrude 的键面。
        let file = sc_properties::PropertyFile {
            claimed_count: 0,
            values: vec![
                sc_properties::Property {
                    hash: 0x00B2_CCCB,
                    prop_type: sc_properties::PropType::Key,
                    kind: sc_properties::Kind::Scalar(sc_properties::Value::Key(
                        sc_properties::Key {
                            type_id: 0,
                            group: 0x0FC6_CC94,
                            instance: 0xC50B_96EB,
                        },
                    )),
                    encoding: sc_properties::PropertyEncoding::default(),
                },
                sc_properties::Property {
                    hash: 0x0A17_61F9,
                    prop_type: sc_properties::PropType::Key,
                    kind: sc_properties::Kind::Scalar(sc_properties::Value::Key(
                        sc_properties::Key {
                            type_id: 0x2F7D_0004,
                            group: 0,
                            instance: 0xB5D3_77C5,
                        },
                    )),
                    encoding: sc_properties::PropertyEncoding::default(),
                },
                sc_properties::Property {
                    hash: 0x0F22_1111,
                    prop_type: sc_properties::PropType::Text,
                    kind: sc_properties::Kind::Array(vec![sc_properties::Value::Text(
                        sc_properties::Text {
                            table_id: 0x0D91_75F2,
                            instance_id: 1,
                        },
                    )]),
                    encoding: sc_properties::PropertyEncoding::default(),
                },
                sc_properties::Property {
                    hash: 0x098B_D066,
                    prop_type: sc_properties::PropType::Float,
                    kind: sc_properties::Kind::Scalar(sc_properties::Value::Float(5.0)),
                    encoding: sc_properties::PropertyEncoding::default(),
                },
            ],
        };
        let card = extract_semantic_card(&file, sc_properties::PropertySemantic::Alert, None)
            .expect("alert card");
        match card {
            SemanticCardData::Alert {
                parent,
                icon,
                texts,
                duration_seconds,
            } => {
                let parent = parent.expect("parent ref");
                assert_eq!(parent.group_id, 0x0FC6_CC94);
                let icon = icon.expect("icon ref");
                assert_eq!(icon.type_id, 0x2F7D_0004);
                assert_eq!(icon.instance_id, 0xB5D3_77C5);
                assert_eq!(texts.len(), 1);
                assert_eq!(texts[0].table_id, 0x0D91_75F2);
                // locale 未提供时引用保留、文案为空
                assert_eq!(texts[0].text, None);
                assert_eq!(duration_seconds, Some(5.0));
            }
            _ => panic!("expected alert card"),
        }
    }

    #[test]
    fn extract_semantic_card_skips_other_tags() {
        let file = sc_properties::PropertyFile {
            claimed_count: 0,
            values: vec![],
        };
        assert!(
            extract_semantic_card(&file, sc_properties::PropertySemantic::Unit, None).is_none()
        );
        assert!(
            extract_semantic_card(&file, sc_properties::PropertySemantic::Other, None).is_none()
        );
    }

    #[test]
    fn resource_page_tags_property_semantic() {
        // 随机 group 的 Unit 副本（实证 40B7A83D:E8D0CAFA 族）：低 16 位无归属，
        // 靠 Parent 指向 0xC000 家族继承为 Unit；查表快路径则无需解析。
        let file = sc_properties::PropertyFile {
            claimed_count: 0,
            values: vec![sc_properties::Property {
                hash: sc_properties::PARENT_HASH,
                prop_type: sc_properties::PropType::Key,
                kind: sc_properties::Kind::Scalar(sc_properties::Value::Key(sc_properties::Key {
                    type_id: 0x00B1_B104,
                    group: 0x40E1_C000,
                    instance: 0x2092_116E,
                })),
                encoding: sc_properties::PropertyEncoding::default(),
            }],
        };
        let payload = file.encode_canonical().unwrap();
        let path = test_package_path("semantic");
        let entries = [
            OverlayEntry::new(
                ResourceId {
                    type_id: 0x00B1_B104,
                    group: 0x40B7_A83D,
                    instance: 0xE8D0_CAFA,
                },
                payload.clone(),
            ),
            // group 低 16 位已归属 Agent：即使内容不是合法 property 也按表打标。
            OverlayEntry::new(
                ResourceId {
                    type_id: 0x00B1_B104,
                    group: 0x48E1_C600,
                    instance: 0x0B27_42C0,
                },
                b"not-a-property",
            ),
        ];
        fs::write(&path, write_uncompressed_overlay(&entries).unwrap()).unwrap();
        let package = Package::open(&path).unwrap();
        let page = resource_page(&package, 0, 10, None, None, Vec::new(), None).unwrap();
        let unit = page.items[0].semantic.as_ref().expect("unit replica tag");
        assert_eq!(unit.id, "unit");
        assert_eq!(unit.label_zh, "资产单元");
        assert_eq!(unit.label_en, "Unit");
        let agent = page.items[1].semantic.as_ref().expect("agent group tag");
        assert_eq!(agent.id, "agent");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn type_counts_aggregate_and_type_filter_paginates() {
        let (path, package) = test_package("types");
        let counts = type_counts(&package, None);
        assert_eq!(counts.len(), 2);
        assert!(
            counts.iter().all(|entry| {
                entry.count == 1 && entry.name == format!("{:08X}", entry.type_id)
            })
        );
        let page = resource_page(&package, 0, 10, None, Some(4), counts, None).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].tgi.type_id, 4);
        let empty = resource_page(&package, 0, 10, None, Some(99), Vec::new(), None).unwrap();
        assert_eq!(empty.total, 0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn resource_range_is_bounded() {
        let (path, package) = test_package("read");
        let tgi = ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        };
        let result = read_resource(&package, tgi, 1, 2).unwrap();
        assert_eq!(result.bytes, b"bc");
        assert!(matches!(
            read_resource(&package, tgi, 3, 2),
            Err(PackageError::InvalidRange)
        ));
        assert!(matches!(
            read_resource(&package, tgi, 0, RESOURCE_BYTES_MAX + 1),
            Err(PackageError::LimitExceeded(_))
        ));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn raw_export_uses_logical_resource_bytes() {
        let (path, package) = test_package("export");
        let tgi = ResourceId {
            type_id: 4,
            group: 5,
            instance: 6,
        };
        assert_eq!(
            export_bytes(&package, tgi, ExportFormat::Raw).unwrap(),
            b"efgh"
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn export_writes_via_sibling_temporary_file() {
        let (package_path, package) = test_package("output");
        let target = test_package_path("output-result");
        let bytes = export_bytes(
            &package,
            ResourceId {
                type_id: 1,
                group: 2,
                instance: 3,
            },
            ExportFormat::Raw,
        )
        .unwrap();
        write_export(&target, &bytes).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"abcd");
        let _ = fs::remove_file(package_path);
        let _ = fs::remove_file(target);
    }

    #[test]
    fn export_progress_is_serializable() {
        let progress = ExportProgress {
            job_id: 1,
            phase: "running".into(),
            completed: 0,
            total: 1,
            tgi: None,
            output_path: "out.bin".into(),
        };
        assert_eq!(serde_json::to_value(progress).unwrap()["total"], 1);
    }

    #[test]
    fn registry_discovery_walks_ancestors_and_names_fall_back() {
        let root = test_package_path("registry-root");
        let nested = root.join("SimCityData");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("database_main.s3db"), b"stub").unwrap();
        assert_eq!(
            find_registry_database(&nested),
            Some(root.join("database_main.s3db"))
        );
        assert_eq!(
            find_registry_database(Path::new("Q:/definitely/missing")),
            None
        );
        assert_eq!(semantic_instance_name(None, 7), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn perf_type_counts_and_first_page_on_real_package() {
        let Some(path) = std::env::var_os("OPENSCP_PERF_PACKAGE").map(PathBuf::from) else {
            return;
        };
        let package = Package::open(&path).unwrap();
        let registry = path
            .parent()
            .and_then(|parent| {
                parent
                    .ancestors()
                    .find(|dir| dir.join("database_main.s3db").is_file())
            })
            .and_then(|dir| sc_registry::Registry::open(dir.join("database_main.s3db")).ok());
        let started = Instant::now();
        let counts = type_counts(&package, registry.as_ref());
        let counts_elapsed = started.elapsed();
        let started = Instant::now();
        let page = resource_page(&package, 0, 100, None, None, counts, None).unwrap();
        let page_elapsed = started.elapsed();
        for entry in &page.type_counts {
            println!(
                "type {:08X} {:>6}  {}",
                entry.type_id, entry.count, entry.name
            );
        }
        println!(
            "type_counts: {} types in {counts_elapsed:?}; first page: {} items in {page_elapsed:?}",
            page.type_counts.len(),
            page.items.len()
        );
    }

    #[test]
    fn image_resource_data_matches_file_signature() {
        let Some(path) = std::env::var_os("OPENSCP_PERF_PACKAGE").map(PathBuf::from) else {
            return;
        };
        let package = Package::open(&path).unwrap();
        let png = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == 0x2F7D_0004)
            .expect("png entry");
        let data = package.read(png).unwrap();
        assert_eq!(&data[..4], &[0x89, 0x50, 0x4E, 0x47]);
        let jpg = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == 0x3F86_62EA)
            .expect("jpg entry");
        let data = package.read(jpg).unwrap();
        assert_eq!(&data[..3], &[0xFF, 0xD8, 0xFF]);
        let gif = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == 0x2F7D_0007)
            .expect("gif entry");
        let data = package.read(gif).unwrap();
        assert!(data.starts_with(b"GIF8"));
    }

    #[test]
    fn property_and_rw4_previews_parse_real_package() {
        let Some(path) = std::env::var_os("OPENSCP_PERF_PACKAGE").map(PathBuf::from) else {
            return;
        };
        let package = Package::open(&path).unwrap();
        let property = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == 0x00B1_B104)
            .expect("property entry");
        let data = package.read(property).unwrap();
        let preview = property_preview(&data, property.id.group, None, None).unwrap();
        assert!(!preview.entries.is_empty());
        assert!(preview.semantic.is_some());
        assert!(preview.entries.iter().any(|entry| !entry.value.is_empty()));

        let model = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == 0x2F4E_681B)
            .expect("rw4 entry");
        let data = package.read(model).unwrap();
        let preview = rw4_sections(&data).unwrap();
        assert!(!preview.sections.is_empty());
        let first = preview.sections[0].number;
        let detail = rw4_section_detail(&data, first).unwrap();
        assert_eq!(detail.number, first);
    }

    #[test]
    fn perf_real_media_exports_when_tools_are_configured() {
        let Some(audio_package_path) =
            std::env::var_os("OPENSCP_PERF_AUDIO_PACKAGE").map(PathBuf::from)
        else {
            return;
        };
        let Some(video_package_path) =
            std::env::var_os("OPENSCP_PERF_VIDEO_PACKAGE").map(PathBuf::from)
        else {
            return;
        };
        let tools =
            media_tools::resolve_tools(Path::new("missing"), std::env::var_os("PATH").as_deref());
        if !tools.ffmpeg.available || !tools.vgmstream.available {
            return;
        }
        let package = Package::open(&audio_package_path).unwrap();
        let audio = package
            .entries()
            .iter()
            .find(|entry| entry.id.type_id == AUDIO_TYPE_ID)
            .expect("audio entry");
        let audio_output = test_package_path("real-audio-wav");
        let _ = fs::remove_file(&audio_output);
        let audio_started = Instant::now();
        let audio_bytes = export_media(
            &package,
            audio.id,
            None,
            ExportFormat::Wav,
            &audio_output,
            991,
            &tools,
        )
        .unwrap();
        println!(
            "Wwise WAV: {audio_bytes} bytes in {:?}",
            audio_started.elapsed()
        );
        assert!(audio_bytes > 44);
        let _ = fs::remove_file(&audio_output);

        let video_package = Package::open(&video_package_path).unwrap();
        let video = video_package
            .entries()
            .iter()
            .find(|entry| {
                entry.id.type_id == VIDEO_TYPE_ID && entry.decompressed_size < 16 * 1024 * 1024
            })
            .expect("small VP6 entry");
        let video_output = test_package_path("real-video-mp4");
        let _ = fs::remove_file(&video_output);
        let video_started = Instant::now();
        let video_bytes = export_media(
            &video_package,
            video.id,
            None,
            ExportFormat::Mp4,
            &video_output,
            992,
            &tools,
        )
        .unwrap();
        println!(
            "VP6 MP4: {video_bytes} bytes in {:?}",
            video_started.elapsed()
        );
        assert!(video_bytes > 0);
        let _ = fs::remove_file(&video_output);
    }
}

#[cfg(test)]
mod hole_tex_probe {
    use super::*;

    /// 【破洞纹理内容验证】解码破洞 atlas 的 raster（RW4 纹理资源），
    /// dump PNG 目视——确认内容是焦痕环还是房间图。
    #[test]
    fn dump_hole_texture() {
        let game_dir = "D:/ea-games/SimCity/SimCityData";
        let game = dbpf::Package::open(&format!("{game_dir}/SimCity_Game.package")).unwrap();
        let graphics =
            dbpf::Package::open(&format!("{game_dir}/SimCity_Graphics.package")).unwrap();
        let app = dbpf::Package::open(&format!("{game_dir}/SimCity_App.package")).unwrap();
        let manager = PackageManager::new();
        let (_gid, package) = manager.insert(game).unwrap();
        let _ = manager.insert(graphics);
        let _ = manager.insert(app);
        // 破洞 atlas 条目的 raster 实例（half_window_probe 实测）
        for instance in [0x6578_56F3u32, 1702385392, 1702385393, 1702385398] {
            let key = sc_properties::Key {
                instance,
                type_id: 0,
                group: 0,
            };
            match decode_lot_surface_png(&package, &manager, key) {
                Ok((png, _)) => {
                    let path =
                        format!("D:/rust/packages/fluffy-open-scp/tmp/hole_{instance:08X}.png");
                    std::fs::write(&path, png).unwrap();
                    eprintln!("decoded → {path}");
                }
                Err(message) => eprintln!("0x{instance:08X}: {message}"),
            }
        }
    }
}

#[cfg(test)]
mod hole_pkg_scan {
    use super::*;

    /// 扫描全部游戏包定位破洞 raster 资源归属。
    #[test]
    fn scan_hole_raster_location() {
        let game_dir = "D:/ea-games/SimCity/SimCityData";
        let targets = [0x6578_56F3u32, 0x6578_56F0, 0x2C61_FE2E];
        for entry in std::fs::read_dir(game_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("package") {
                continue;
            }
            let Ok(package) = dbpf::Package::open(&path) else {
                continue;
            };
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            for target in targets {
                for e in package.entries() {
                    if e.id.instance == target {
                        println!(
                            "{name}: 0x{target:08X} → type=0x{:08X} group=0x{:08X}",
                            e.id.type_id, e.id.group
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod decal_taxonomy_scan {
    use super::*;
    use std::collections::HashMap;

    /// 【decal 分类学取证】三 category（lot 属性 0x0D109050/51/52）× 字典
    /// material 的交叉分布——找全息浮空族的数据判据（2026-10-04 四轮：
    /// 全息广告被误投影、招牌仍上背墙，需要数据侧族判据）。
    /// `cargo test --release --lib decal_taxonomy_scan -- --nocapture`
    #[test]
    fn scan_category_material() {
        let game_dir = "D:/ea-games/SimCity/SimCityData";
        let manager = PackageManager::new();
        let mut owned: Vec<_> = Vec::new();
        for entry in std::fs::read_dir(game_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("package") {
                continue;
            }
            let Ok(package) = dbpf::Package::open(&path) else {
                continue;
            };
            owned.push((
                path.file_name().unwrap().to_string_lossy().into_owned(),
                package,
            ));
        }
        let all: Vec<&Package> = owned.iter().map(|(_, p)| p).collect();
        let atlases = collect_decal_atlases(&all);

        // 字典清单：group/instance、material、纹理尺寸、条目与颜色统计
        println!("==== 字典清单（{} 个）====", atlases.len());
        for dict in &atlases {
            let with_colors = dict
                .entries
                .iter()
                .filter(|e| e.colors.iter().any(Option::is_some))
                .count();
            println!(
                "  material=0x{:08X} texSize={:?} atlas={:?} entries={} (带色 {} / 无色 {})",
                dict.material.map(|k| k.instance).unwrap_or(0),
                dict.texture_size,
                dict.atlas_size,
                dict.entries.len(),
                with_colors,
                dict.entries.len() - with_colors,
            );
        }

        // lot 扫描：三 category → (字典 material, 条目带色否) 计数 + 样本
        let mut cat_material: [HashMap<(u32, bool), usize>; 3] = Default::default();
        let mut samples: HashMap<(u32, u32, bool), Vec<String>> = HashMap::new();
        let mut lots_with_decals = 0usize;
        for (name, package) in &owned {
            for e in package.entries() {
                if e.id.type_id != 0x00B1_B104 {
                    continue;
                }
                // 跳过字典自身（GroupContainer 低 16 位命中图集家族）
                if sc_properties::is_decal_dictionary_group(e.id.group) {
                    continue;
                }
                let Ok(bytes) = package.read(e) else { continue };
                let Ok(file) = sc_properties::PropertyFile::parse(&bytes) else {
                    continue;
                };
                let mut has_decal = false;
                for category in 0..3u32 {
                    let Some(prop) = file.get(0x0D10_9050 + category) else {
                        continue;
                    };
                    let sc_properties::Kind::Array(ids) = &prop.kind else {
                        continue;
                    };
                    for value in ids.iter() {
                        let sc_properties::Value::Key(key) = value else {
                            continue;
                        };
                        let found = atlases.iter().find_map(|dict| {
                            dict.entries
                                .iter()
                                .find(|en| en.id.map(|k| k.instance) == Some(key.instance))
                                .map(|en| (dict, en))
                        });
                        let Some((dict, en)) = found else { continue };
                        has_decal = true;
                        let material = dict.material.map(|k| k.instance).unwrap_or(0);
                        let colored = en.colors.iter().any(Option::is_some);
                        *cat_material[category as usize]
                            .entry((material, colored))
                            .or_default() += 1;
                        let sample_key = (category, material, colored);
                        let list = samples.entry(sample_key).or_default();
                        if list.len() < 3 {
                            list.push(format!(
                                "{name}:lot 0x{:08X} entry 0x{:08X}",
                                e.id.instance, key.instance
                            ));
                        }
                    }
                }
                if has_decal {
                    lots_with_decals += 1;
                }
            }
        }
        println!(
            "==== category × (material, 带色) 分布（{} lot 含 decal）====",
            lots_with_decals
        );
        for (category, map) in cat_material.iter().enumerate() {
            let mut rows: Vec<_> = map.iter().collect();
            rows.sort_by(|a, b| b.1.cmp(a.1));
            for ((material, colored), count) in rows {
                println!(
                    "  cat{category} material=0x{material:08X} colored={colored} → {count} 次"
                );
                for s in samples
                    .get(&(category as u32, *material, *colored))
                    .into_iter()
                    .flatten()
                {
                    println!("      样本 {s}");
                }
            }
        }
    }
}

#[cfg(test)]
mod decal_atlas_dump {
    use super::*;

    /// 【全量取证】三个 decal atlas 的全部条目批量转 PNG：
    /// 四色解码版（pal_/）+ 原始 raster（raw_/，无调色板直出）。
    /// `cargo test --release --lib decal_atlas_dump -- --nocapture`
    #[test]
    fn decal_atlas_dump() {
        let game_dir = "D:/ea-games/SimCity/SimCityData";
        let manager = PackageManager::new();
        for name in [
            "SimCity_Game",
            "SimCity_Graphics",
            "SimCity_App",
            "SimCityDataEP1",
            "SimCity_DLC0",
        ] {
            if let Ok(package) = dbpf::Package::open(&format!("{game_dir}/{name}.package")) {
                let _ = manager.insert(package);
            }
        }
        let packages = manager.all_packages().unwrap_or_default();
        let refs: Vec<&Package> = packages.iter().map(|p| p.as_ref()).collect();
        let atlases = collect_decal_atlases(&refs);
        let out_root = "D:/rust/packages/fluffy-open-scp/tmp/decal_all";
        let _ = std::fs::create_dir_all(out_root);
        for atlas in &atlases {
            let tag = atlas
                .material
                .as_ref()
                .map(|k| format!("{:08X}", k.instance))
                .unwrap_or_else(|| "unknown".into());
            let dir = format!("{out_root}/{tag}");
            let _ = std::fs::create_dir_all(&dir);
            eprintln!("atlas material={tag} entries={}", atlas.entries.len());
            for entry in &atlas.entries {
                let Some(raster_key) = entry.raster.clone() else {
                    continue;
                };
                let index = entry.index;
                // 四色解码（有 Color1-4 的条目）
                let decoded = decode_decal_entry(entry, &refs[0], &manager);
                if let Some(png) = decoded.png_base64 {
                    use base64::Engine as _;
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&png) {
                        let _ = std::fs::write(format!("{dir}/pal_{index:03}.png"), bytes);
                    }
                } else {
                    // 无四色条目：raster 原始解码（RW4 纹理走 surface 解码）
                    if let Ok((png, _)) =
                        decode_lot_surface_png(&refs[0], &manager, raster_key.clone())
                    {
                        use base64::Engine as _;
                        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&png) {
                            let _ = std::fs::write(format!("{dir}/raw_{index:03}.png"), bytes);
                        }
                    }
                    // 裸 raster（非 RW4）也试一次原始 RGBA
                    if let Some((bytes, type_id, _)) =
                        find_decal_raster(&refs[0], &manager, Some(raster_key.clone()))
                    {
                        if type_id == RASTER_IMAGE_TYPE {
                            if let Ok(raster) = rw4::RasterImage::parse(&bytes) {
                                if let Ok(rgba) = raster.decode_top_mip_rgba() {
                                    if let Ok(png) =
                                        encode_rgba_png(raster.width, raster.height, rgba)
                                    {
                                        use base64::Engine as _;
                                        if let Ok(raw_bytes) =
                                            base64::engine::general_purpose::STANDARD.decode(&png)
                                        {
                                            let _ = std::fs::write(
                                                format!("{dir}/rawraster_{index:03}.png"),
                                                raw_bytes,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            eprintln!("atlas {tag} dump complete");
        }
    }
}

#[cfg(test)]
mod decal_resolve_diag {
    use super::*;

    /// 诊断：真实 lot（DLC0 0xD73EBBDB）的 decal DTO 产出（贴花退化 gizmo 排查）。
    #[test]
    fn decal_resolve_dto_outcomes() {
        let game_path = std::env::var("DECAL_DIAG_GAME")
            .unwrap_or_else(|_| "D:/ea-games/SimCity/SimCityData/SimCity_Game.package".into());
        let dlc_path = std::env::var("DECAL_DIAG_PRIMARY").unwrap_or_else(|_| game_path.clone());
        const GAME: &str = "";
        const DLC0: &str = "";
        let _ = (GAME, DLC0);
        const GRAPHICS: &str = "D:/ea-games/SimCity/SimCityData/SimCity_Graphics.package";
        const EP1: &str = "D:/ea-games/SimCity/SimCityData/SimCityDataEP1.package";
        const APP: &str = "D:/ea-games/SimCity/SimCityData/SimCity_App.package";
        let dlc0 = match dbpf::Package::open(&dlc_path) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("skipping: {e}");
                return;
            }
        };
        let manager = PackageManager::new();
        let (_dlc_id, dlc0) = manager.insert(dlc0).expect("insert dlc0");
        for path in [game_path.as_str(), GRAPHICS, EP1, APP] {
            let p = dbpf::Package::open(path).expect(path);
            manager.insert(p).expect("insert");
        }
        let game = dbpf::Package::open(&game_path).expect("game");
        let lot_target: u32 = std::env::var("DECAL_DIAG_LOT")
            .ok()
            .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0xD73E_BBDB);
        let lot_entry = game
            .entries()
            .iter()
            .find(|e| e.id.type_id == 0x00B1_B104 && e.id.instance == lot_target)
            .cloned()
            .expect("lot property");
        let data = game.read(&lot_entry).unwrap();
        let properties = sc_properties::PropertyFile::parse_with_limits(
            &data,
            sc_properties::ParseLimits::default(),
        )
        .unwrap();
        let properties = flatten_lot_parents(properties, &game, &manager);
        let (textures, diag) = resolve_decal_textures(&properties, &dlc0, &manager);
        for line in &diag {
            println!("diag: {line}");
        }
        // 并排打印 assemble_units 的单元键（前端配对口径）
        let mut props2 = sc_properties::PropertyFile::parse_with_limits(
            &game.read(&lot_entry).unwrap(),
            sc_properties::ParseLimits::default(),
        )
        .unwrap();
        props2 = flatten_lot_parents(props2, &game, &manager);
        let document = sc_properties::LotEditorDocument::from_property_file(props2);
        let units = document.assemble_units();
        for u in &units.units {
            if let sc_properties::LotUnit::Decal {
                index,
                category,
                scale,
                ..
            } = u
            {
                println!("unit  cat{category} idx{index} scale={scale:?}");
            }
        }
        for t in &textures {
            if let Some(png) = &t.png {
                let path = format!(
                    "../tmp/decal_omegaco/dto_cat{}_idx{}.png",
                    t.category, t.index
                );
                use base64::Engine as _;
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(png) {
                    std::fs::write(&path, &bytes).expect("write png");
                    println!("wrote {} ({}B)", path, bytes.len());
                } else {
                    println!("png base64 DECODE FAILED cat{} idx{}", t.category, t.index);
                }
            }
            println!(
                "cat{} idx{} id {:08X} atlas={:?} png={}B err={:?} variant={:?} material={:?}",
                t.category,
                t.index,
                t.id_instance,
                t.atlas_instance,
                t.png.as_ref().map(|p| p.len()).unwrap_or(0),
                t.error,
                t.variant,
                t.material_instance,
            );
        }
    }
}

// ---- 组件库道具目录（低代码管线：放置组件的数据源）----

/// 已打开包中的命名 RW4 模型（组件库「道具」页条目）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogEntry {
    pub package_id: u64,
    pub package_path: String,
    pub instance: u32,
    pub group: u32,
    pub name: String,
    pub size: u64,
}

/// 扫描全部已打开包的 RW4 模型，仅保留 registry 命名条目（过滤纯 hex
/// 噪声实例名），按名排序、上限 400。前端拖拽放置后按 packageId+instance
/// 直接取 LOTM 载荷渲染。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn list_model_catalog(
    state: State<'_, AppState>,
) -> Result<Vec<ModelCatalogEntry>, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    let bundled_registry = bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        let all = manager.all_packages_with_ids()?;
        let mut entries: Vec<ModelCatalogEntry> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (package_id, package) in &all {
            let registry = package_registry(&store, &manager, package, bundled_registry.as_deref());
            for entry in package
                .entries()
                .iter()
                .filter(|e| e.id.type_id == 0x2F4E_681B)
            {
                if !seen.insert((*package_id, entry.id.group, entry.id.instance)) {
                    continue;
                }
                let Some(name) = registry.as_deref().and_then(|registry| {
                    let record = registry.instances().get(&entry.id.instance)?;
                    let trimmed = record.name.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                }) else {
                    continue;
                };
                // 过滤纯 hex 噪声名（至少一个非十六进制字母字符，如
                // "Lside corner"/"GI_Simm_*"；"0AB4DFE1" 形噪声被滤掉）
                if !name
                    .chars()
                    .any(|c| c.is_alphabetic() && !c.is_ascii_hexdigit())
                {
                    continue;
                }
                entries.push(ModelCatalogEntry {
                    package_id: *package_id,
                    package_path: package.path().to_string_lossy().into_owned(),
                    instance: entry.id.instance,
                    group: entry.id.group,
                    name,
                    size: u64::from(entry.decompressed_size),
                });
            }
        }
        entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        entries.truncate(400);
        Ok(entries)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}
