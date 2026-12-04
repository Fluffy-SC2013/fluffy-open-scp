import { open, save } from "@tauri-apps/plugin-dialog";
import axios from "axios";
import { registerInterceptors } from "./interceptors";
import {
  command,
  subscribe,
  type ActivityEvent,
  type ExportProgress,
  type ExportStatus,
  type GameDirectoryDetection,
  type GameFolder,
  type MarkdownDocument,
  type MediaTools,
  type ImageRgbaResponse,
  type RasterRgbaResponse,
  type SaveRasterOverlayResult,
  type ModProjectGroup,
  type ModProjectRepoSummary,
  type ModProjectStats,
  type ModProjectView,
  type OpenPackageResponse,
  type Operation,
  type PackageFile,
  type PackageHistory,
  type PackageStatistics,
  type OverrideScanResponse,
  type LocaleTablesResponse,
  type LocaleItemsResponse,
  type LocaleTableEdit,
  type LocaleTgi,
  type WriteLocaleOverlayResponse,
  type ResourceBytes,
  type ResourceData,
  type LotEditorSession,
  type PropertyDocumentSummary,
  type LotMaterialResponse,
  type CodeTreeResponse,
  type CodeTextDocument,
  type CodePackageInfo,
  type CodePackageEntry,
  type CodeResourcePreview,
  type CodeManifestResponse,
  type RegisterDecalEntryResult,
  type CreateLotOverlayResult,
  type CompanionPropertyRef,
  type RasterPreviewData,
  type RasterChannel,
  type GenericImagePreviewData,
  type ResourceAnnotation,
  type ResourceAnnotationInput,
  type AnnotationTopicStat,
  type EffectAnnotation,
  type EffectAnnotationInput,
  type EffectTagStat,
  type PropertyResourceData,
  type DecalDictionaryData,
  type DecalImageData,
  type Rw4ResourceData,
  type Rw4MaterialTexturesData,
  type ErzResourceData,
  type EcoGameResourceData,
  type Rw4SectionDetail,
  type ResourcePage,
  type ResolvedResourceName,
  type RenderTelemetryEntry,
  type RenderTelemetrySummary,
  type SettingsStatus,
  type GameProcessInfo,
  type DeployGameModResult,
  type SetupStatusResponse,
  type StudioConfigStatus,
  type TelemetryClearResult,
  type Tgi,
  type WorkspaceEntry,
  type WorkspaceStatus,
  type LegacySyncOutcome,
  type LegacySyncStatus,
  type ResolvedPropModel,
  type PropBinCatalogEntry,
  type PathEntrySummary,
  type PathSourceSummary,
} from "./tauri";
import type { WwiseBankReport } from "./wwise-bank";
import type { UnlistenFn } from "@tauri-apps/api/event";

export type {
  ActivityEvent,
  AudioPreview,
  ExportProgress,
  ExportStatus,
  GameDirectoryDetection,
  GameFolder,
  MarkdownDocument,
  MediaTools,
  ModDailyCount,
  ModGroupCount,
  ModProject,
  ModProjectGroup,
  ModProjectStats,
  ModProjectView,
  ModStatusCount,
  OpenPackageResponse,
  ImageRgbaResponse,
  RasterRgbaResponse,
  SaveRasterOverlayResult,
  Operation,
  PackageFile,
  PackageHistory,
  ResourceBytes,
  ResourceData,
  PropertyResourceData,
  Rw4ResourceData,
  ErzResourceData,
  Rw4SectionDetail,
  ResourcePage,
  ResourcePreview,
  ResourceSummary,
  ResolvedResourceName,
  SettingsStatus,
  SetupStatusResponse,
  StudioConfigStatus,
  Tgi,
  WorkspaceEntry,
  WorkspaceStatus,
  LegacySyncOutcome,
  LegacySyncStatus,
} from "./tauri";
export const $request = axios.create({ baseURL: "/api/v1", timeout: 15_000 });
registerInterceptors($request);

export const tauriApi = {
  settings: {
    get: () => command<SettingsStatus>("settings_get"),
    setGameDirectory: (path: string) =>
      command<SettingsStatus>("settings_set_game_directory", {
        request: { path },
      }),
    detectGameDirectory: () =>
      command<GameDirectoryDetection>("game_directory_detect"),
  },
  studio: {
    setupStatus: () => command<SetupStatusResponse>("setup_status"),
    legacyStatus: () => command<LegacySyncStatus>("studio_legacy_status"),
    syncLegacy: () => command<LegacySyncOutcome>("studio_sync_legacy"),
    completeOnboarding: () =>
      command<StudioConfigStatus>("studio_complete_onboarding"),
    projects: {
      list: () => command<ModProjectView[]>("mod_project_list"),
      create: (
        name: string,
        groupId?: number,
        description?: string,
        author?: string,
        modType?: string,
      ) =>
        command<ModProjectView>("mod_project_create", {
          request: { name, groupId, description, author, modType },
        }),
      update: (
        id: number,
        fields: {
          name: string;
          groupId?: number;
          description?: string;
          status: string;
        },
      ) =>
        command<ModProjectView>("mod_project_update", {
          request: { id, ...fields },
        }),
      remove: (id: number) =>
        command<void>("mod_project_delete", { request: { id } }),
      /** 详情页：Releases / Languages / package.json 元数据。 */
      repoSummary: (project: string) =>
        command<ModProjectRepoSummary>("mod_project_repo_summary", {
          request: { project },
        }),
    },
    groups: {
      list: () => command<ModProjectGroup[]>("mod_group_list"),
      create: (name: string) =>
        command<ModProjectGroup>("mod_group_create", { request: { name } }),
      rename: (id: number, name: string) =>
        command<ModProjectGroup>("mod_group_rename", { request: { id, name } }),
      remove: (id: number) =>
        command<void>("mod_group_delete", { request: { id } }),
    },
    stats: () => command<ModProjectStats>("mod_project_stats"),
  },
  // ── P2 构建队列(OpenSCP Actions 页) ──
  buildQueue: {
    /** 一键构建：自动发现 schema，并把工作台逻辑图编译进 semantics 后入队。 */
    enqueueProject: async (project: string, label?: string) => {
      await (await import("@/lib/project-writes")).flushProjectWrites(project);
      return command<{
        jobId: string;
        schema: string;
        logic?: {
          menu: boolean;
          labor: boolean;
          behaviors: number;
          warnings: string[];
        } | null;
      }>("build_queue_enqueue_project", { root: project, label });
    },
    list: (project: string) =>
      command<import("@/api/tauri").BuildJobDto[]>("build_queue_list", { root: project }),
    detail: (project: string, jobId: string) =>
      command<import("@/api/tauri").BuildJobDto | null>("build_queue_detail", {
        root: project,
        jobId,
      }),
  },
  workspace: {
    get: () => command<WorkspaceStatus>("workspace_get"),
    pickImageFile: (title = "选择图片") =>
      open({
        multiple: false,
        title,
        filters: [
          { name: "图片", extensions: ["png", "jpg", "jpeg"] },
          { name: "All", extensions: ["*"] },
        ],
      }).then((path) => (typeof path === "string" ? path : null)),
    pickDirectory: (title = "选择 OpenSCP 文档工作区") =>
      open({ directory: true, multiple: false, title }).then((path) =>
        typeof path === "string" ? path : null,
      ),
    setRoot: (path: string) =>
      command<WorkspaceStatus>("workspace_set_root", { request: { path } }),
    legacyStatus: () => command<LegacySyncStatus>("workspace_legacy_status"),
    syncLegacy: () => command<LegacySyncOutcome>("workspace_sync_legacy"),
    list: () => command<WorkspaceEntry[]>("workspace_list"),
    createFolder: (relativePath: string) =>
      command<WorkspaceEntry[]>("workspace_create_folder", {
        request: { relativePath },
      }),
    readMarkdown: (relativePath: string) =>
      command<MarkdownDocument>("workspace_read_markdown", {
        request: { relativePath },
      }),
    writeMarkdown: (
      relativePath: string,
      content: string,
      expectedRevision?: string,
    ) =>
      command<MarkdownDocument>("workspace_write_markdown", {
        request: { relativePath, content, expectedRevision },
      }),
    createMarkdown: (relativePath: string, content: string) =>
      command<MarkdownDocument>("workspace_create_markdown", {
        request: { relativePath, content },
      }),
    rename: (relativePath: string, newName: string) =>
      command<WorkspaceEntry[]>("workspace_rename", {
        request: { relativePath, newName },
      }),
    move: (relativePath: string, targetDirectory: string) =>
      command<WorkspaceEntry[]>("workspace_move", {
        request: { relativePath, targetDirectory },
      }),
    // ── Code 工作台（模组项目文件夹的通用文件） ──
    codeTree: (project: string) =>
      command<CodeTreeResponse>("code_tree", { request: { project } }),
    vanillaVariantLookup: (request: { gameData: string; scripts: string; menu?: string; tgi?: string }) =>
      command<Array<{ name: string; unit: string; lot: string; primary: boolean; matched: boolean }>>(
        "vanilla_variant_lookup", { request },
      ),
    vanillaVariantRegister: (request: {
      project: string; gameData: string; scripts: string; unit: string; lot: string;
    }) => command<{ gameData: string; scripts: string; packagePath: string; unit: string; lot: string }>(
      "vanilla_variant_register", { request },
    ),
    vanillaVariantUtilityFields: (project: string) =>
      command<Record<string, { hash: string; original: number; value: number; consumerBound: boolean }>>(
        "vanilla_variant_utility_fields", { project },
      ),
    vanillaVariantPowerFields: (project: string) =>
      command<Record<string, Record<string, { hash: string; original: number; value: number }>> | null>(
        "vanilla_variant_power_fields", { project },
      ),
    codeReadText: (project: string, relativePath: string) =>
      command<CodeTextDocument>("code_read_text", {
        request: { project, relativePath },
      }),
    codeWriteText: (
      project: string,
      relativePath: string,
      content: string,
      expectedRevision?: string,
    ) =>
      command<CodeTextDocument>("code_write_text", {
        request: { project, relativePath, content, expectedRevision },
      }),
    /** 在系统资源管理器中打开项目目录或定位项目文件。 */
    codeOpenInExplorer: (project: string, relativePath?: string) =>
      command<void>("code_open_in_explorer", { request: { project, relativePath } }),
    codeDeleteFile: (project: string, relativePath: string) =>
      command<void>("code_delete_file", {
        request: { project, relativePath },
      }),
    codePackageInfo: (project: string, relativePath: string) =>
      command<CodePackageInfo>("code_package_info", {
        request: { project, relativePath },
      }),
    /** 工作台文档 → package.json dependencies 同步（pathEntries 等）。 */
    syncAssetDependencies: (project: string, document: string) =>
      command<Record<string, unknown>>("sync_asset_dependencies", {
        project,
        document,
      }),
    codePackageEntries: (project: string, relativePath: string) =>
      command<CodePackageEntry[]>("code_package_entries", {
        request: { project, relativePath },
      }),
    codeResourcePreview: (
      project: string,
      relativePath: string,
      typeId: number,
      groupId: number,
      instanceId: number,
    ) =>
      command<CodeResourcePreview>("code_resource_preview", {
        request: { project, relativePath },
        typeId,
        groupId,
        instanceId,
      }),
    codeManifest: (project: string) =>
      command<CodeManifestResponse>("code_manifest", { request: { project } }),
    deployGameMod: (project: string, artifact: string) =>
      command<DeployGameModResult>("deploy_game_mod", {
        request: { project, artifact },
      }),
    deployUiOverlay: (dataBase64: string) =>
      command<DeployGameModResult>("deploy_ui_overlay", {
        request: { dataBase64 },
      }),
    gameProcesses: () => command<GameProcessInfo[]>("game_processes"),
    launchGame: () => command<GameProcessInfo>("launch_game"),
  },
  raster: {
    readLotPreviewAtlases: () =>
      command<{
        lotSurfacePng: string;
        lotNormalAtlasPng: string | null;
      } | null>("read_lot_preview_atlases"),
    catalog: (packageId: number, profile: string) =>
      command<import("@/lib/raster-editor/catalog").RasterCatalogEntry[]>(
        "list_raster_catalog",
        { packageId, profile },
      ),
    readSource: (packageId: number, tgi: Tgi, parameters = false) =>
      command<{
        width: number;
        height: number;
        rgbaBase64: string | null;
        parameters: { cols: number; values: number[] } | null;
      }>("read_raster_source", { packageId, tgi, parameters }),
    readImageRgba: (path: string) =>
      command<ImageRgbaResponse>("read_image_rgba", { request: { path } }),
    readRgba: (packageId: number, tgi: Tgi) =>
      command<RasterRgbaResponse>("read_raster_rgba", {
        request: { packageId, tgi },
      }),
    saveOverlay: (request: {
      width: number;
      height: number;
      rgbaBase64: string;
      tgi: Tgi;
      outputPath: string;
      generateMips: boolean;
      /** 覆盖现有 lot 时填源 lot property，同包写入整份副本。 */
      companionProperty?: CompanionPropertyRef;
    }) => command<SaveRasterOverlayResult>("save_raster_overlay", { request }),
    listPropertyDocuments: (packageId: number, kind: "lot" | "decal") =>
      // 后端是裸参数（package_id, kind），不是 request 结构体——参数必须平铺。
      command<PropertyDocumentSummary[]>("list_property_documents", {
        packageId,
        kind,
      }),
    readLotMaterial: (packageId: number, tgi: Tgi) =>
      // 裸参数口径，同 list_property_documents。
      command<LotMaterialResponse>("read_lot_material", { packageId, tgi }),
    registerDecalEntry: (request: {
      width: number;
      height: number;
      rgbaBase64: string;
      generateMips: boolean;
      atlas: CompanionPropertyRef;
      rasterTgi: Tgi;
      entryId: Tgi;
      aspectRatio: number;
      colors: [number, number, number, number][];
      expectedMaterialInstance?: number;
      baseTile?: number;
      borderColors?: [number, number, number][];
      borderPatternIndices?: number[];
      borderWidths?: number[];
      replaceInstance?: number;
      outputPath: string;
    }) =>
      command<RegisterDecalEntryResult>("register_decal_entry", { request }),
    createLotOverlay: (request: {
      width: number;
      height: number;
      rgbaBase64: string;
      generateMips: boolean;
      rasterTgi: Tgi;
      lotTgi: Tgi;
      lotSize?: [number, number];
      /** LotColor1-4：sRGB RGB + 图集 tile 索引 0-15。 */
      colors: [number, number, number, number][];
      /** 底图格索引（缺省由后端使用默认值）。 */
      baseTile?: number;
      /** LotBorderColor1-4。 */
      borderColors?: [number, number, number][];
      /** 边框带图案索引。 */
      borderPatternIndices?: number[];
      /** 边框带半宽。 */
      borderWidths?: number[];
      colorHeights?: number[];
      borderHeights?: number[];
      outputPath: string;
    }) => command<CreateLotOverlayResult>("create_lot_overlay", { request }),
  },
  packages: {
    statistics: (paths: string[]) =>
      command<PackageStatistics>("package_statistics", {
        request: { paths },
      }),
    overrideScan: (roots: string[]) =>
      command<OverrideScanResponse>("override_scan", {
        request: { roots },
      }),
    locale: {
      tables: async (packageId: number) =>
        (await command<LocaleTablesResponse>("locale_tables", { packageId }))
          .tables,
      items: (packageId: number, tgi: LocaleTgi) =>
        command<LocaleItemsResponse>("locale_items", {
          request: { packageId, tgi },
        }),
      writeOverlay: (edits: LocaleTableEdit[], outputPath: string) =>
        command<WriteLocaleOverlayResponse>("write_locale_overlay", {
          request: { edits, outputPath },
        }),
    },
    listGameTree: (root: string) =>
      command<GameFolder[]>("list_game_tree", { request: { root } }),
    listPackageFiles: (root: string) =>
      command<PackageFile[]>("list_package_files", { request: { root } }),
    open: (path: string) =>
      command<OpenPackageResponse>("open_package", { request: { path } }),
    listResources: (
      packageId: number,
      offset: number,
      limit: number,
      filter?: string,
      typeId?: number,
    ) =>
      command<ResourcePage>("list_resources", {
        request: { packageId, offset, limit, filter, typeId },
      }),
    readBytes: (packageId: number, tgi: Tgi, offset: number, length: number) =>
      command<ResourceBytes>("read_resource_bytes", {
        request: { packageId, tgi, offset, length },
      }),
    readData: (packageId: number, tgi: Tgi) =>
      command<ResourceData>("read_resource_data", {
        request: { packageId, tgi },
      }),
    readResourceText: (packageId: number, tgi: Tgi) =>
      command<ArrayBuffer>("read_resource_text", {
        request: { packageId, tgi },
      }),
    readResourceTextRange: (
      packageId: number,
      tgi: Tgi,
      offset: number,
      length: number,
    ) =>
      command<ArrayBuffer>("read_resource_text_range", {
        request: { packageId, tgi },
        offset,
        length,
      }),
    readPropertyPreview: (packageId: number, tgi: Tgi, lang?: string) =>
      command<PropertyResourceData>("read_property_preview", {
        request: { packageId, tgi, lang },
      }),
    readDecalDictionary: (packageId: number, tgi: Tgi, metadataOnly = false) =>
      command<DecalDictionaryData>("read_decal_dictionary", {
        request: { packageId, tgi, metadataOnly },
      }),
    readDecalImages: (packageId: number, tgi: Tgi, indices: number[]) =>
      command<DecalImageData[]>("read_decal_images", {
        request: { packageId, tgi, indices },
      }),
    readLotEditorSession: (packageId: number, tgi: Tgi) =>
      command<LotEditorSession>("read_lot_editor_session", {
        request: { packageId, tgi },
      }),
    readLotModelMeshes: (packageId: number, tgi: Tgi) =>
      command<ArrayBuffer>("read_lot_model_meshes", {
        request: { packageId, tgi },
      }),
    /** 导出 LOD 模型为可编辑 .blend（网格 + 六槽材质，贴图打包进文件）。 */
    exportLotModelBlend: (
      packageId: number,
      tgi: Tgi,
      path: string,
      assetName?: string,
    ) =>
      command<void>("export_lot_model_blend", {
        request: { packageId, tgi, path, assetName },
      }),
    resolvePropModels: (resourceIds: number[]) =>
      command<{ resolutions: ResolvedPropModel[] }>("resolve_prop_models", {
        request: { resourceIds },
      }),
    releasePropModelPackages: () =>
      command<number>("release_prop_model_packages", {}),
    readSimParts: () => command<ArrayBuffer>("read_sim_parts", {}),
    buildPeSchema: (request: unknown) =>
      command<{ schemaJson: string }>("build_pe_schema", { request }),
    listModelCatalog: () =>
      command<
        {
          packageId: number;
          packagePath: string;
          instance: number;
          group: number;
          name: string;
          size: number;
        }[]
      >("list_model_catalog", {}),
    listPropBinCatalog: () =>
      command<PropBinCatalogEntry[]>("list_prop_bin_catalog", {}),
    listPathEntries: () => command<PathEntrySummary[]>("list_path_entries", {}),
    listPathSources: (packageId: number) =>
      command<PathSourceSummary[]>("list_path_sources", { packageId }),
    readRasterPreview: (packageId: number, tgi: Tgi, channel?: RasterChannel) =>
      command<RasterPreviewData>("read_raster_preview", {
        request: { packageId, tgi, channel },
      }),
    readImagePreview: (packageId: number, tgi: Tgi) =>
      command<GenericImagePreviewData>("read_image_preview", {
        request: { packageId, tgi },
      }),
    readRw4Preview: (packageId: number, tgi: Tgi) =>
      command<Rw4ResourceData>("read_rw4_preview", {
        request: { packageId, tgi },
      }),
    readRw4MaterialTextures: (packageId: number, tgi: Tgi) =>
      command<Rw4MaterialTexturesData>("read_rw4_material_textures", {
        request: { packageId, tgi },
      }),
    readErzPreview: (packageId: number, tgi: Tgi) =>
      command<ErzResourceData>("read_erz_preview", {
        request: { packageId, tgi },
      }),
    readEcoGamePreview: (packageId: number, tgi: Tgi) =>
      command<EcoGameResourceData>("read_ecogame_preview", {
        request: { packageId, tgi },
      }),
    readRw4Section: (packageId: number, tgi: Tgi, number: number) =>
      command<Rw4SectionDetail>("read_rw4_section_detail", {
        request: { packageId, tgi, number },
      }),
    resolveNames: (packageId: number, tgis: Tgi[]) =>
      command<ResolvedResourceName[]>("resolve_names", {
        request: { packageId, tgis },
      }),
    readWwiseBank: (packageId: number, tgi: Tgi) =>
      command<WwiseBankReport>("read_wwise_bank", {
        request: { packageId, tgi },
      }),
    close: (packageId: number) => command<void>("close_package", { packageId }),
    export: (
      packageId: number,
      tgi: Tgi,
      format: string,
      outputPath: string,
      mediaId?: number,
    ) =>
      command<{ jobId: number; outputPath: string }>("export", {
        request: { packageId, tgi, format, outputPath, mediaId },
      }),
    exportStatus: (jobId: number) =>
      command<ExportStatus>("export_status", { jobId }),
    saveFile: (defaultPath: string, extension: string) =>
      save({
        defaultPath,
        filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
      }),
    mediaTools: () => command<MediaTools>("detect_media_tools"),
  },
  annotations: {
    create: (input: ResourceAnnotationInput) =>
      command<ResourceAnnotation>("annotation_create", { input }),
    update: (id: number, topic: string, title: string, content: string) =>
      command<ResourceAnnotation>("annotation_update", {
        request: { id, topic, title, content },
      }),
    remove: (id: number) => command<void>("annotation_delete", { id }),
    forTgi: (tgi: Tgi) =>
      command<ResourceAnnotation[]>("annotations_for_tgi", {
        request: {
          typeId: tgi.typeId,
          groupId: tgi.group,
          instance: tgi.instance,
        },
      }),
    list: (limit = 1000) =>
      command<ResourceAnnotation[]>("annotations_list", { limit }),
    topicStats: () => command<AnnotationTopicStat[]>("annotation_topic_stats"),
  },
  effectAnnotations: {
    create: (input: EffectAnnotationInput) =>
      command<EffectAnnotation>("effect_annotation_create", { input }),
    remove: (id: number) => command<void>("effect_annotation_delete", { id }),
    list: (limit = 1000) =>
      command<EffectAnnotation[]>("effect_annotations_list", { limit }),
    forEffect: (tgi: Tgi) =>
      command<EffectAnnotation[]>("effect_annotations_for_effect", {
        request: {
          typeId: tgi.typeId,
          groupId: tgi.group,
          instance: tgi.instance,
        },
      }),
    forSource: (tgi: Tgi) =>
      command<EffectAnnotation[]>("effect_annotations_for_source", {
        request: {
          typeId: tgi.typeId,
          groupId: tgi.group,
          instance: tgi.instance,
        },
      }),
    tagStats: () => command<EffectTagStat[]>("effect_annotation_tag_stats"),
  },
  activity: {
    operations: (limit = 100) =>
      command<Operation[]>("activity_list_operations", { limit }),
    events: (limit = 100) =>
      command<ActivityEvent[]>("activity_list_events", { limit }),
    packages: (limit = 100) =>
      command<PackageHistory[]>("activity_list_packages", { limit }),
  },
  renderTelemetry: {
    record: (entries: RenderTelemetryEntry[]) =>
      command<number>("render_telemetry_record", { request: { entries } }),
    summary: (days = 7) =>
      command<RenderTelemetrySummary>("render_telemetry_summary", { days }),
    clear: () => command<TelemetryClearResult>("render_telemetry_clear"),
  },
};

export const onExportProgress = (
  callback: (event: ExportProgress) => void,
): Promise<UnlistenFn> => subscribe("export:progress", callback);
export const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
