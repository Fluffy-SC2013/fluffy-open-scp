import type { BuildJobDto, StageEventDto } from "@/api/tauri";

export function failedEventText(event?: StageEventDto | null): string {
  return event?.kind.type === "failed" && typeof event.detail === "string" ? event.detail : "";
}

// Use the very same text for the localized summary and expandable diagnostic.
// Some saved jobs only contain the error on their failed event.
export function buildFailureRecord(job: Pick<BuildJobDto, "events" | "error">) {
  const failed = job.events?.filter(event => event.kind.type === "failed").at(-1);
  const error = job.error?.trim() ? job.error : failedEventText(failed);
  return { error, phase: failed?.stage ?? error.match(/^\[([\w:-]+)\]/)?.[1] };
}
