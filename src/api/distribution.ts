import { command } from "./tauri";
export interface ScmodManifest {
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
  enabled: boolean;
  revision: string;
  deploymentDirectory: string;
  artifact: string | null;
  installable: boolean;
}
export const distributionApi = {
  library: () => command<ScmodLibrary>("distribution_library"),
  inspect: (path: string) =>
    command<ScmodPreview>("distribution_inspect_file", { path }),
  scanFolder: (path: string) =>
    command<string[]>("distribution_scan_folder", { path }),
  installFile: (
    path: string,
    expectedSha256: string,
    expectedDirectory: string,
  ) =>
    command<{ directory: string; installed: string[]; archive: string }>(
      "distribution_install_file",
      { path, expectedSha256, expectedDirectory },
    ),
  status: (project: string) =>
    command<DistributionStatus>("distribution_status", { project }),
  save: (request: {
    project: string;
    revision: string;
    enabled: boolean;
    deploymentDirectory: string;
  }) => command<DistributionStatus>("distribution_save", { request }),
  install: (project: string, expectedArtifact: string) =>
    command<{ directory: string; installed: string[]; archive: string }>(
      "distribution_install",
      { project, expectedArtifact },
    ),
};
