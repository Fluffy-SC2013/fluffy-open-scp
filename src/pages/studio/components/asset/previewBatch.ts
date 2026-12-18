import { lodPreview, readLod } from "./lodPreview";

type Card = Awaited<ReturnType<typeof lodPreview>>;
const cache = new Map<string, Promise<Card>>();

export function previewAsset(project: string, path: string) {
  const key = JSON.stringify([project, path]);
  const cached = cache.get(key);
  if (cached) return cached;
  const result = readLod(project, path).then(lodPreview);
  // Only immutable, content-addressed assets can survive a tab change.
  if (/[a-f0-9]{64}\.lotm$/i.test(path)) {
    if (cache.size >= 32) cache.delete(cache.keys().next().value!);
    cache.set(key, result);
    void result.catch(() => { if (cache.get(key) === result) cache.delete(key); });
  }
  return result;
}

export async function previewBatch<T>(items: T[], run: (item: T) => Promise<void>, stopped: () => boolean) {
  let cursor = 0;
  async function worker() {
    while (!stopped() && cursor < items.length) await run(items[cursor++]);
  }
  await Promise.all(Array.from({length: Math.min(3, items.length)}, worker));
}
