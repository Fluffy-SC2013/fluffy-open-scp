/** Project query/hash state belongs to one document, not separate shell tabs. */
export function appTabIdentity(fullPath: string): string {
  const path = fullPath.split(/[?#]/, 1)[0]!;
  return /^\/studio\/projects\/[^/]+\/?$/.test(path)
    ? path.replace(/\/$/, "")
    : fullPath;
}
