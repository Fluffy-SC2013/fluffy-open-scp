import { simplifyBuildingMesh } from "./simplifyBuildingMesh";

self.onmessage = async ({
  data,
}: MessageEvent<{ glbs: ArrayBuffer[]; level: 2 | 3 | 4 }>) => {
  try {
    const meshes: string[] = [];
    let reduced = false;
    for (const glb of data.glbs) {
      const next = await simplifyBuildingMesh(glb, data.level);
      reduced ||= next !== glb;
      const bytes = new Uint8Array(next);
      const chunks: string[] = [];
      for (let i = 0; i < bytes.length; i += 0x8000) {
        chunks.push(String.fromCharCode(...bytes.subarray(i, i + 0x8000)));
      }
      meshes.push(btoa(chunks.join("")));
    }
    self.postMessage(reduced ? meshes : []);
  } catch {
    self.postMessage(null);
  }
};
