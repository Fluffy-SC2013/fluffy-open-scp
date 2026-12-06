import {
  WWISE_OBJECT_MUSIC_TRACK,
  isPlayableSource,
  type WwiseSource,
  type WwiseSourceState,
  type WwiseStorage,
} from "@/api/wwise-bank";

/** Rows rendered at once; larger banks are narrowed with the filter. */
export const AUDIO_SOURCE_PAGE_SIZE = 200;

export type AudioSourceKind = "music" | "sound" | "media";

export interface AudioSourceRow {
  /** Identity of the media, independent of its list position. */
  key: string;
  source: WwiseSource;
  playable: boolean;
  /** `0x`-prefixed source ID. */
  id: string;
  /** Source ID without padding, so a partial ID such as `0x77` still matches. */
  idDigits: string;
  kind: AudioSourceKind;
  storage: WwiseStorage;
  state: WwiseSourceState;
  /** File name of the package holding the media. */
  package: string | null;
  /** Companion media bank name, when the structure bank declares one. */
  bank: string | null;
  /** WEM size in bytes; `null` when the media was not located. */
  size: number | null;
  /** Objects referencing the media. */
  references: number;
  /** Searched packages carrying the same media. */
  candidates: number;
}

export function hexId(value: number): string {
  return `0x${(value >>> 0).toString(16).padStart(8, "0")}`;
}

export function audioSourceKey(source: WwiseSource): string {
  const location = source.location;
  if (!location)
    return `unresolved:${source.storage}:${hexId(source.sourceId)}`;
  const media = location.mediaId === null ? "stream" : hexId(location.mediaId);
  const { typeId, group, instance } = location.tgi;
  return `${location.packageId}:${hexId(typeId)}:${hexId(group)}:${hexId(instance)}:${media}`;
}

export function toAudioSourceRows(
  sources: readonly WwiseSource[],
): AudioSourceRow[] {
  return sources.map((source) => ({
    key: audioSourceKey(source),
    source,
    playable: isPlayableSource(source),
    id: hexId(source.sourceId),
    idDigits: (source.sourceId >>> 0).toString(16),
    kind:
      source.objectKind === WWISE_OBJECT_MUSIC_TRACK
        ? "music"
        : source.objectKind === 0
          ? "media"
          : "sound",
    storage: source.storage,
    state: source.state,
    package: source.location?.package ?? null,
    bank: source.location?.bank ?? null,
    size: source.location?.size ?? null,
    references: source.references,
    candidates: source.location?.candidates ?? 0,
  }));
}

/** Case-insensitive match on the source ID, companion bank and package name. */
export function filterAudioSourceRows(
  rows: readonly AudioSourceRow[],
  query: string,
): AudioSourceRow[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...rows];
  const digits = needle.startsWith("0x") ? needle.slice(2) : needle;
  return rows.filter(
    (row) =>
      [row.id, row.bank ?? "", row.package ?? ""].some((text) =>
        text.toLowerCase().includes(needle),
      ) ||
      (digits !== "" && row.idDigits.includes(digits)),
  );
}

export function formatSourceSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(kb < 10 ? 1 : 0)} KB`;
  const mb = kb / 1024;
  return `${mb.toFixed(mb < 10 ? 1 : 0)} MB`;
}
