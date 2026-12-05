export function buildQueueErrorKey(error: string): string | undefined {
  const filterCode = error.match(/filter_[a-z_]+/)?.[0];
  if (filterCode) return `filterStudio.errors.${filterCode}`;
  if (/camera_project_save_required/.test(error)) return "studio.camera.saveRequired";
  if (/camera_source_changed|camera_project_snapshot_changed/.test(error)) return "studio.camera.sourceChanged";
  if (/\broad_mesh_raster_invalid\b/.test(error)) {
    return "roadAsset.project.meshRasterInvalid";
  }
  if (/\broad_piece_variant_missing\b/.test(error)) {
    return "roadAsset.project.pieceVariantMissing";
  }
  switch (error) {
    case "BUILD_QUEUE_TIMEOUT":
      return "studio.assetWorkbench.buildQueueTimeout";
    case "BUILD_QUEUE_INTERRUPTED":
      return "studio.assetWorkbench.buildQueueInterrupted";
  }
}
