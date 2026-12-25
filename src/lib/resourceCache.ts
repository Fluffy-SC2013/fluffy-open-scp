/** Immutable results only. Outstanding work is shared, never counted as a cache hit after clear. */
export function resourceCache<T>(limitBytes: number, limitEntries: number, size: (value: T) => number) {
  const values = new Map<string, { value: T; bytes: number }>();
  const pending = new Map<string, Promise<T>>();
  let used = 0;

  function get(key: string, load: () => Promise<T>): Promise<T> {
    const hit = values.get(key);
    if (hit) {
      values.delete(key);
      values.set(key, hit);
      return Promise.resolve(hit.value);
    }
    const started = pending.get(key);
    if (started) return started;
    const request = load().then(value => {
      if (pending.get(key) !== request) return value;
      const bytes = size(value) + key.length * 2;
      if (bytes <= limitBytes && limitEntries > 0) {
        while (used + bytes > limitBytes || values.size >= limitEntries) {
          const oldest = values.keys().next().value!;
          used -= values.get(oldest)!.bytes;
          values.delete(oldest);
        }
        values.set(key, { value, bytes });
        used += bytes;
      }
      return value;
    }).finally(() => {
      if (pending.get(key) === request) pending.delete(key);
    });
    pending.set(key, request);
    return request;
  }

  function clear() {
    values.clear();
    pending.clear();
    used = 0;
  }

  return { get, clear };
}
