/** Source pixels shared by the CSS viewfinder and the exported canvas. */
export function cropRect(
  width: number,
  height: number,
  ratio: number,
  zoom: number,
  cx: number,
  cy: number,
) {
  const w = Math.min(width, height * ratio) / zoom;
  const h = Math.min(height, width / ratio) / zoom;
  return {
    x: Math.max(0, Math.min(width - w, cx - w / 2)),
    y: Math.max(0, Math.min(height - h, cy - h / 2)),
    w,
    h,
  };
}
