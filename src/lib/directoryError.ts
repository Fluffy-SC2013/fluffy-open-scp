import { i18n } from "@/locales";
export function directoryErrorKey(cause: unknown): string {
  const message = cause && typeof cause === "object" && "message" in cause
    ? String(cause.message) : String(cause);
  if (cause && typeof cause === "object" && "code" in cause &&
      ["simcity_data_required", "not_found", "invalid_type", "path_forbidden"].includes(String(cause.code))) {
    return "directories.invalidData";
  }
  return message;
}
export function directoryError(cause: unknown): string {
  const message = directoryErrorKey(cause);
  return i18n.global.te(message) ? i18n.global.t(message) : message;
}
