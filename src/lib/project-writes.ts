// Guards build/rename entry points until project-owned form writes have settled.
const writes = new Map<string, () => Promise<void>>();
export function registerProjectWrite(project: string, flush: () => Promise<void>) {
  writes.set(project, flush);
  return () => { if (writes.get(project) === flush) writes.delete(project); };
}
export async function flushProjectWrites(project: string) {
  await writes.get(project)?.();
}
