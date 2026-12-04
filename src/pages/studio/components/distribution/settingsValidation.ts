/** Mirrors mod_project.rs name validation and the native absolute-path contract. */
export function projectNameError(value: string): string {
  const name = value.trim();
  if (!name) return "distribution.nameRequired";
  if (new TextEncoder().encode(name).length > 80)
    return "distribution.nameTooLong";
  if (
    name.startsWith(".") ||
    /[<>:"/\\|?*]/u.test(name) ||
    Array.from(name).some(
      (c) =>
        c.charCodeAt(0) < 32 ||
        (c.charCodeAt(0) >= 127 && c.charCodeAt(0) <= 159),
    )
  )
    return "distribution.nameInvalid";
  return "";
}
export function deploymentDirectoryError(value: string): string {
  const path = value.trim();
  if (!path) return "";
  if (
    Array.from(path).some((c) => c.charCodeAt(0) < 32) ||
    !(
      /^[a-z]:[\\/]/i.test(path) ||
      /^\\\\[^\\]+\\[^\\]+/.test(path) ||
      path.startsWith("/")
    )
  )
    return "distribution.directoryInvalid";
  return "";
}
