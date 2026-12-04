import { command, type Tgi } from "./tauri";

export interface MusicClip {
  trackId: number;
  sourceId: number;
  playAt: number;
  beginTrim: number;
  endTrim: number;
  sourceDuration: number;
}
export interface AudioBinding {
  property: number;
  row: number;
  id: number;
  role: string;
}
export interface AudioSource {
  plugin: number;
  stream: number;
  sourceId: number;
  fileId: number;
  offset: number;
  memorySize: number;
}
export interface AudioObject {
  id: number;
  kind: number;
  references: number[];
  sources: AudioSource[];
  clips: MusicClip[];
  opaque: boolean;
  parentId: number | null;
  outputBus: number | null;
}
export interface MediaLocation {
  sourceId: number;
  packagePath: string;
  tgi: Tgi;
  embeddedMediaId: number | null;
}
export interface AudioDiscovery {
  bindings: { packagePath: string; owner: Tgi; binding: AudioBinding }[];
  audio: {
    eventId: number;
    packagePath: string;
    bank: Tgi;
    objectId: number;
    kind: number;
    sources: AudioSource[];
    clips: MusicClip[];
    opaque: boolean;
    media: MediaLocation[];
  }[];
  diagnostics: string[];
}
export interface AudioImportRequest {
  inputPath: string;
  outputPath: string;
  channels: 1 | 2;
  sampleRate: 32000 | 44100 | 48000;
  clip?: MusicClip | null;
}
export interface AudioImportResult {
  outputPath: string;
  sha256: string;
  pcm: { channels: number; sampleRate: number; frames: number };
  codec: string;
  validation: string;
  sourceFrameAdjustment: number;
  clipWindow: {
    startSample: number;
    durationSamples: number;
    timelineStartMs: number;
    repeatsSource: boolean;
  } | null;
}
export interface AudioWriteRequest {
  packagePath: string;
  outputPath: string;
  expectedSha256: string;
  banks: {
    tgi: Tgi;
    replacements: { mediaId: number; wemPath: string }[];
    clips: { trackId: number; index: number; clip: MusicClip }[];
  }[];
  properties: {
    tgi: Tgi;
    bindings: {
      property: number;
      row: number;
      expectedId: number;
      eventId: number;
    }[];
  }[];
  imports?: { tgi: Tgi; path: string }[];
  registrations?: { tgi: Tgi; bankIds: number[] }[];
  dependencyPackages: string[];
  overlayOnly?: boolean;
}
export const audioNative = {
  import: (request: AudioImportRequest) =>
    command<AudioImportResult>("audio_import", { request }),
  readBank: (path: string) =>
    command<{
      bankId: number;
      media: { id: number; offset: number; size: number }[];
      objects: AudioObject[];
    }>("audio_read_bank", { path }),
  discover: (packagePaths: string[], root: Tgi, rootPackagePath?: string) =>
    command<AudioDiscovery>("audio_discover", {
      request: { packagePaths, root, rootPackagePath },
    }),
  extract: (request: {
    packagePath: string;
    tgi: Tgi;
    mediaId?: number | null;
    outputPath: string;
  }) => command<string>("audio_extract_media", { request }),
  authorBank: (request: {
    templatePath: string;
    templateSha256: string;
    templateSound: number;
    wemPath: string;
    outputPath: string;
    ids: [number, number, number, number, number, number];
  }) =>
    command<{
      bankId: number;
      outputBus: number;
      sha256: string;
      outputPath: string;
      validation: string;
    }>("audio_author_bank", { request }),
  writePackage: (request: AudioWriteRequest) =>
    command<{
      outputPath: string;
      sha256: string;
      changedResources: number;
      totalResources: number;
      validation: string;
    }>("audio_write_package", { request }),
};
