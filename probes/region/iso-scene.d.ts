/** @summary Render a snapshot of the editor's map fields without mutating its viewer. */
export function renderIso(input: {
  data: import("../../src/lib/region-map").Region3DData & {
    legend: Array<{ rail: boolean; polyline: true; points: number[][] }>;
  };
  textures: Record<string, string>;
  editor: true;
}): Promise<Record<string, string>>;
