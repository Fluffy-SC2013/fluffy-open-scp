import { computed, shallowRef } from "vue";
import { defineStore } from "pinia";
import { createDataSource, localDemoConfig } from "@/api/data-source";
import { isTauri, tauriApi } from "@/api";
import type {
  GameFolder,
  OpenPackageResponse,
  PackageFile,
  ResourcePage,
  ResourcePreview,
  ResourceSummary,
  Tgi,
} from "@/api/tauri";
import { useToast } from "@/composables/useToast";
import { i18n } from "@/locales";

const PAGE_SIZE = 100;

/**
 * 资源浏览器的全局状态：打开的 package、当前页、筛选与预览。
 * 放在 Pinia 里是为了在页面切换后保留（打开的 tab 记录不丢失），
 * 生命周期与 App 相同；package 句柄在关闭时显式释放。
 */
export const useGamePackagesStore = defineStore("gamePackages", () => {
  const source = createDataSource();
  const toast = useToast();
  const root = shallowRef("D:/ea-games/SimCity");
  const folders = shallowRef<GameFolder[]>([]);
  const files = shallowRef<PackageFile[]>([]);
  const opened = shallowRef<OpenPackageResponse[]>([]);
  const activePackageId = shallowRef<number | null>(null);
  const activePage = shallowRef<ResourcePage | null>(null);
  const typeFilter = shallowRef<number | null>(null);
  const selected = shallowRef<ResourceSummary | null>(null);
  const names = shallowRef<Record<string, string>>({});
  const preview = shallowRef<ResourcePreview | null>(null);
  const previewLoading = shallowRef(false);
  const previewError = shallowRef("");
  const loadingFolders = shallowRef(false);
  const loadingFiles = shallowRef(false);
  const loadingPackage = shallowRef(false);
  const filter = shallowRef("");
  const selectedFolder = shallowRef("");
  let folderRequest = 0;
  let fileRequest = 0;
  let openRequest = 0;
  const opening = new Map<string, Promise<OpenPackageResponse>>();
  let pageRequest = 0;
  let previewRequest = 0;
  const demo = shallowRef(
    localDemoConfig() !== null || !("__TAURI_INTERNALS__" in window),
  );
  const activePackage = computed(
    () =>
      opened.value.find(
        (item) => item.package.packageId === activePackageId.value,
      ) ?? null,
  );
  const category = computed(() =>
    typeFilter.value === null ? "all" : String(typeFilter.value),
  );
  const currentPage = computed(
    () => Math.floor((activePage.value?.offset ?? 0) / PAGE_SIZE) + 1,
  );
  const totalPages = computed(() => {
    const page = activePage.value;
    if (!page || page.total === 0) return 1;
    return Math.max(1, Math.ceil(page.total / (page.limit || PAGE_SIZE)));
  });
  const canPrev = computed(() => (activePage.value?.offset ?? 0) > 0);
  const canNext = computed(() => currentPage.value < totalPages.value);

  async function loadFolders(path = root.value) {
    const ticket = ++folderRequest;
    loadingFolders.value = true;
    try {
      const next = await source.listGameTree(path);
      if (ticket === folderRequest) folders.value = next;
    } catch {
      if (ticket !== folderRequest) return;
      toast.error(i18n.global.t("directories.invalidData"));
    } finally {
      if (ticket === folderRequest) loadingFolders.value = false;
    }
  }
  /** 首次进入资源页时按持久化设置初始化目录树（已加载过则跳过）。 */
  async function initFromSettings() {
    if (folders.value.length || loadingFolders.value) return;
    try {
      if (!isTauri()) return;
      const settings = await tauriApi.settings.get();
      const path = settings.gameDataPath;
      if (path) {
        root.value = path;
        await loadFolders(path);
      }
    } catch {
      // 设置读取失败时保持硬编码默认，用户仍可手动导入
    }
  }
  async function selectFolder(path: string) {
    selectedFolder.value = path;
    const ticket = ++fileRequest;
    loadingFiles.value = true;
    try {
      const next = await source.listPackageFiles(path);
      if (ticket === fileRequest) files.value = next;
    } catch {
      if (ticket !== fileRequest) return;
      files.value = [];
      toast.error("无法读取文件夹内容");
    } finally {
      if (ticket === fileRequest) loadingFiles.value = false;
    }
  }
  function acquireFile(file: PackageFile) {
    let pending = opening.get(file.path);
    if (!pending) {
      pending = source.openPackage(file.path).catch(async (error) => {
        // EcoGame auto-registration shares the 32-package pool. Only evict it
        // when the open actually hits the cap; releasing on every open would
        // invalidate a property editor that is still using those packages.
        if (
          !/too many open packages|package limit|PackageLimitExceeded/i.test(
            String(error),
          )
        ) {
          throw error;
        }
        await source.releasePropModelPackages().catch(() => {});
        return source.openPackage(file.path);
      }).finally(() => opening.delete(file.path));
      opening.set(file.path, pending);
    }
    return pending;
  }
  async function openFile(file: PackageFile) {
    const request = ++openRequest;
    loadingPackage.value = true;
    try {
      const existing = opened.value.find((item) => item.package.path === file.path);
      const result = existing ?? await acquireFile(file);
      if (!opened.value.includes(result)) opened.value = [...opened.value, result];
      if (request === openRequest) activatePackage(result);
    } catch (error) {
      console.warn("[packages] open failed:", error);
      toast.error("Package 无法解析");
    } finally {
      if (request === openRequest) loadingPackage.value = false;
    }
  }
  /** TGI 搜索：更新过滤词并回到第一页（空串清除）。 */
  async function applyFilter(value: string) {
    if (filter.value === value) return;
    filter.value = value;
    if (activePackage.value) await loadPage(0);
  }

  async function loadPage(offset = 0) {
    const packageId = activePackage.value?.package.packageId;
    if (packageId === undefined) return;
    const request = ++pageRequest;
    const isCurrent = () =>
      request === pageRequest && packageId === activePackageId.value;
    loadingPackage.value = true;
    try {
      const page = await source.listResources(
        packageId,
        offset,
        PAGE_SIZE,
        filter.value || undefined,
        typeFilter.value ?? undefined,
      );
      if (!isCurrent()) return;
      activePage.value = page;
      void loadNames(packageId, page);
    } catch {
      if (isCurrent()) toast.error("资源列表加载失败");
    } finally {
      if (request === pageRequest) loadingPackage.value = false;
    }
  }
  async function chooseCategory(key: string) {
    typeFilter.value = key === "all" ? null : Number(key);
    await loadPage(0);
  }
  async function prevPage() {
    const page = activePage.value;
    if (page && canPrev.value)
      await loadPage(Math.max(0, page.offset - page.limit));
  }
  async function nextPage() {
    const page = activePage.value;
    if (page && canNext.value) await loadPage(page.offset + page.limit);
  }
  function tgiKey(tgi: Tgi) {
    return `${tgi.typeId}:${tgi.group}:${tgi.instance}`;
  }
  async function loadNames(
    packageId: number,
    page: ResourcePage | null,
  ): Promise<void> {
    if (!page) return;
    // Only retain the current page, including negative lookups.
    const current = names.value;
    const next: Record<string, string> = {};
    const missing = page.items.filter((item) => {
      const key = tgiKey(item.tgi);
      next[key] = current[key] ?? "";
      return !Object.hasOwn(current, key);
    });
    if (!missing.length) {
      names.value = next;
      return;
    }
    try {
      const resolved = await source.resolveNames(
        packageId,
        missing.map((item) => item.tgi),
      );
      if (packageId !== activePackageId.value || page !== activePage.value) return;
      for (const entry of resolved) {
        if (entry.displayName) next[tgiKey(entry.tgi)] = entry.displayName;
      }
      names.value = next;
    } catch {
      // 名称解析失败不影响资源表，保留 TGI 回退显示
    }
  }
  function releasePreviewUrl() {
    if (
      preview.value?.kind === "image" &&
      preview.value.src.startsWith("blob:")
    ) {
      URL.revokeObjectURL(preview.value.src);
    }
  }
  async function selectResource(resource: ResourceSummary) {
    selected.value = resource;
    releasePreviewUrl();
    preview.value = null;
    previewError.value = "";
    if (!activePackage.value) return;
    const request = ++previewRequest;
    previewLoading.value = true;
    try {
      const result = await source.previewResource(
        activePackage.value.package.packageId,
        resource,
      );
      if (request === previewRequest) preview.value = result;
      else if (result.kind === "image" && result.src.startsWith("blob:"))
        URL.revokeObjectURL(result.src);
    } catch {
      if (request === previewRequest) {
        previewError.value = "资源预览失败";
        toast.error("资源读取失败");
      }
    } finally {
      if (request === previewRequest) previewLoading.value = false;
    }
  }
  async function closePackage(id: number) {
    const index = opened.value.findIndex((item) => item.package.packageId === id);
    const closed = opened.value[index];
    if (!closed) return;
    opened.value = opened.value.filter((item) => item.package.packageId !== id);
    if (activePackageId.value === id) {
      activatePackage(opened.value[index] ?? opened.value.at(-1));
    }
    try {
      await source.closePackage(id);
    } catch (error) {
      // The backend may already have released this handle.
      if ((error as { code?: string } | null)?.code === "not_found") return;
      const current = [...opened.value];
      current.splice(index, 0, closed);
      opened.value = current;
      if (activePackageId.value === null) activatePackage(closed);
      toast.error(i18n.global.t("package.closeFailed"));
    }
  }
  function activatePackage(item: OpenPackageResponse | undefined) {
    pageRequest++;
    openRequest++;
    loadingPackage.value = false;
    if (activePackageId.value !== item?.package.packageId) names.value = {};
    activePackageId.value = item?.package.packageId ?? null;
    activePage.value = item?.resources ?? null;
    if (item) void loadNames(item.package.packageId, item.resources);
    typeFilter.value = null;
    selected.value = null;
    previewRequest += 1;
    previewLoading.value = false;
    previewError.value = "";
    releasePreviewUrl();
    preview.value = null;
  }
  function choosePackage(id: number) {
    const item = opened.value.find((entry) => entry.package.packageId === id);
    if (item) activatePackage(item);
  }
  function tgiLabel(resource: ResourceSummary) {
    return [resource.tgi.typeId, resource.tgi.group, resource.tgi.instance]
      .map((value) => value.toString(16).padStart(8, "0"))
      .join(":");
  }
  function resourceLabel(resource: ResourceSummary) {
    return (
      names.value[tgiKey(resource.tgi)] ||
      `0x${resource.tgi.instance.toString(16).padStart(8, "0")}`
    );
  }
  function typeNameOf(resource: ResourceSummary) {
    const found = activePage.value?.typeCounts.find(
      (entry) => entry.typeId === resource.tgi.typeId,
    );
    return (
      found?.name ?? resource.tgi.typeId.toString(16).padStart(8, "0").toUpperCase()
    );
  }

  return {
    root,
    folders,
    files,
    opened,
    activePackageId,
    activePackage,
    activePage,
    category,
    currentPage,
    totalPages,
    canPrev,
    canNext,
    selected,
    resourceLabel,
    typeNameOf,
    preview,
    previewLoading,
    previewError,
    loadingFolders,
    loadingFiles,
    loadingPackage,
    filter,
    applyFilter,
    selectedFolder,
    demo,
    loadFolders,
    initFromSettings,
    selectFolder,
    openFile,
    loadPage,
    prevPage,
    nextPage,
    chooseCategory,
    selectResource,
    closePackage,
    choosePackage,
    tgiLabel,
  };
});
