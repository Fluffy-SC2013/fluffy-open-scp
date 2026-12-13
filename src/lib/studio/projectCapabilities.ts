/** Read-only adapter over existing workbench rules; never rewrites a manifest. */
export function projectCaptureAvailable(kind: string | undefined): boolean {
  return kind !== undefined && !["road", "camera", "picture_filter", "numeric_tuning"].includes(kind);
}
export function isEngineManifest(value: Record<string, unknown>): boolean {
  const engine = value.engine as { enabled?: boolean; version?: number } | undefined;
  return value.format === "openscp.mod" && value.manifest_version === 2
    && value.origin === "openscp" && engine?.enabled === true && engine.version === 1;
}

export function projectCapabilities(
  manifest: Record<string, unknown>,
  context: { manifestReady: boolean; folderPath?: string | null } = { manifestReady: true },
) {
  const rawKind = manifest.mod_type ?? manifest.modType;
  const workflow = manifest.workflow;
  const kind = typeof rawKind === "string" ? rawKind.toLowerCase()
    : ["map", "whole-region", "generated"].includes(String(workflow)) ? "map" : "assets";
  const engine = isEngineManifest(manifest);
  const filter = kind === "picture_filter";
  const camera = kind === "camera";
  const numeric = kind === "numeric_tuning";
  const road = engine && kind === "road";
  const mapResources = kind === "map_resources";
  const variant = kind === "vanilla_variant";
  const source = manifest.vanillaVariant as { packagePath?: unknown; lot?: unknown } | undefined;
  const variantSource = typeof source?.packagePath === "string" && typeof source.lot === "string"
    ? { packagePath: source.packagePath, lot: source.lot } : undefined;
  const mapEditor = kind === "map" && (!engine || workflow === "half-coast" || Boolean(manifest.map_editor));
  // Capture historically uses the saved native kind (including road's build alias).
  const build = manifest.build as { kind?: unknown } | undefined;
  const captureKind = build?.kind === "road" ? "road" : String(manifest.mod_type ?? "");
  return {
    kind, engine, filter, camera, numeric, road, mapResources, variant, variantSource, mapEditor,
    captureKind,
    capture: projectCaptureAvailable(captureKind),
    buildAvailable: context.manifestReady && Boolean(context.folderPath)
      && Boolean(kind === "assets" || filter || camera || numeric || mapEditor || road || mapResources || (variant && variantSource)),
  };
}
