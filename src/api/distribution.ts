import { command } from "./tauri";
export interface ScmodManifest {
  description?: Record<string, string>;
  avatar?: string;
  gallery?: GalleryImage[];
  id: string;
  version: string;
  name: Record<string, string>;
  authors?: { name: string }[];
  content_kinds: string[];
  runtime: {
    game: { id: string; build_ids: string[]; required_products: string[] };
    requires: { id: string; version: string }[];
  };
  files: { path: string; size: number; sha256: string; target: string }[];
}
export interface ScmodPreview {
  path: string;
  sha256: string;
  size: number;
  manifest: ScmodManifest;
  packageCount: number;
}
export interface InstalledScmod {
  id: string;
  directory: string;
  archiveSha256: string;
  installedAt: string | null;
  sourceArchive: string | null;
  manifest: ScmodManifest | null;
  files: { name: string; sha256: string; size: number; present: boolean }[];
}
export interface ScmodLibrary {
  directory: string;
  installed: InstalledScmod[];
  warnings: string[];
}
export interface DistributionStatus {
  version?: string;
  presentation?: ModPresentation;
  enabled: boolean;
  revision: string;
  deploymentDirectory: string;
  saveDirectory?: string;
  artifact: string | null;
  installable: boolean;
  requiresSaveDirectory?: boolean;
}
export interface GalleryImage {
  path: string;
  caption?: Record<string, string>;
}
export interface ModPresentation {
  avatar: string | null;
  gallery: GalleryImage[];
}
/** A legacy community file accepted for SCMOD conversion. */
export interface LegacySource {
  path: string;
  name: string;
  kind: "package" | "egb";
  sha256: string;
  size: number;
}
export interface ConvertRequest {
  sources: string[];
  id: string;
  version: string;
  name: Record<string, string>;
  description: Record<string, string>;
  authors: string[];
  kind: string;
  avatar: string | null;
  gallery: GalleryImage[];
  destination: string;
}
export interface ConvertResult {
  path: string;
  sha256: string;
  size: number;
  fileCount: number;
}
export const distributionApi = {
  library: () => command<ScmodLibrary>("distribution_library"),
  inspect: (path: string) =>
    command<ScmodPreview>("distribution_inspect_file", { path }),
  scanFolder: (path: string) =>
    command<string[]>("distribution_scan_folder", { path }),
  /** Archives declaring save-family members need a save root for this install. */
  installFile: (
    path: string,
    expectedSha256: string,
    expectedDirectory: string,
    saveDirectory?: string,
  ) =>
    command<{ directory: string; installed: string[]; archive: string }>(
      "distribution_install_file",
      {
        path,
        expectedSha256,
        expectedDirectory,
        ...(saveDirectory ? { saveDirectory } : {}),
      },
    ),
  convertInspect: (path: string) =>
    command<LegacySource>("distribution_convert_inspect", { path }),
  convertScan: (path: string) =>
    command<string[]>("distribution_convert_scan", { path }),
  convertImage: (path: string) =>
    command<{ path: string; data: string }>("distribution_convert_image", {
      path,
    }),
  convertBuild: (request: ConvertRequest) =>
    command<ConvertResult>("distribution_convert_build", { request }),
  status: (project: string) =>
    command<DistributionStatus>("distribution_status", { project }),
  save: (request: {
    version?: string;
    project: string;
    revision: string;
    enabled: boolean;
    deploymentDirectory: string;
    saveDirectory?: string;
    presentation?: ModPresentation;
  }) => command<DistributionStatus>("distribution_save", { request }),
  install: (project: string, expectedArtifact: string) =>
    command<{ directory: string; installed: string[]; archive: string }>(
      "distribution_install",
      { project, expectedArtifact },
    ),
};
