import type { Tgi } from "./tauri";

/** Where a SoundBank source's media lives. */
export type WwiseStorage = "embedded" | "streamed";
/**
 * `ready`: located and playable. `generated`: a plugin synthesises the sound, so
 * there is no media file. `missing`: not found in the opened or retail audio
 * packages. `unsupported`: a stream type the export path does not decode.
 */
export type WwiseSourceState =
  "ready" | "generated" | "missing" | "unsupported";

export interface WwiseMediaEntry {
  id: number;
  offset: number;
  size: number;
}

export interface WwiseLocation {
  packageId: number;
  /** File name of the package holding the media. */
  package: string;
  /** Resource to export from: the bank for embedded media, the WEM itself for a stream. */
  tgi: Tgi;
  /** DIDX entry inside `tgi` for embedded media; `null` for a standalone WEM. */
  mediaId: number | null;
  /** WEM size in bytes. */
  size: number;
  /** Name of the companion media bank, when the structure bank declares one. */
  bank: string | null;
  /** Number of searched packages that carry the same media. */
  candidates: number;
}

export interface WwiseSource {
  sourceId: number;
  /** First object referencing the media; `0` for a media bank's DIDX entry. */
  objectId: number;
  /** Wwise object type of `objectId` (2 Sound, 11 MusicTrack); `0` for DIDX entries. */
  objectKind: number;
  /** Number of objects referencing the media. */
  references: number;
  storage: WwiseStorage;
  state: WwiseSourceState;
  location: WwiseLocation | null;
}

/** Response of `read_wwise_bank`. A bank with its own `DATA` reports its DIDX index in `media`. */
export interface WwiseBankReport {
  version: number | null;
  media: WwiseMediaEntry[];
  dataSize: number;
  sources?: WwiseSource[];
  /** Developer-facing notes about media that could not be located. */
  diagnostics?: string[];
}

/** What the export command needs to decode one source to WAV. */
export interface AudioExportTarget {
  packageId: number;
  tgi: Tgi;
  mediaId?: number;
}

export const WWISE_OBJECT_MUSIC_TRACK = 11;

export function isPlayableSource(source: WwiseSource): boolean {
  return source.state === "ready" && source.location !== null;
}

export function audioExportTarget(location: WwiseLocation): AudioExportTarget {
  return {
    packageId: location.packageId,
    tgi: location.tgi,
    ...(location.mediaId === null ? {} : { mediaId: location.mediaId }),
  };
}
