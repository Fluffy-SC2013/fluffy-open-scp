export function generateLod(
  glbs: ArrayBuffer[],
  level: 2 | 3 | 4,
): Promise<string[]> {
  const worker = new Worker(
    new URL("./lodGenerator.worker.ts", import.meta.url),
    { type: "module" },
  );
  return new Promise<string[]>((resolve, reject) => {
    worker.onmessage = ({ data }) =>
      data ? resolve(data) : reject(new Error("Invalid mesh"));
    worker.onerror = reject;
    worker.onmessageerror = reject;
    // Keep the original buffers attached to the live editor.
    worker.postMessage({ glbs, level });
  }).finally(() => worker.terminate());
}
