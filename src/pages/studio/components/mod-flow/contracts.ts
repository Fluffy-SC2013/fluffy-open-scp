export interface FlowNode {
  id: string;
  schema: string;
  kind: string;
  position: [number, number];
}
export interface FlowSchema {
  schema_version: number;
  id: string;
  kind: string;
  config: Record<string, string | number>;
}
export interface FlowDiagnostic {
  node: string | null;
  code: string;
  detail: string;
}
export interface FlowIM {
  version: number;
  manifest_hash: string;
  order: string[];
  schemas: FlowSchema[];
  inputs: Record<string, string>;
}
export interface FlowState {
  manifest: Record<string, unknown>;
  revision: string;
  nodes: FlowNode[];
  schemas: FlowSchema[];
  diagnostics: FlowDiagnostic[];
  im: FlowIM | null;
}
export { isEngineManifest } from "@/lib/studio/projectCapabilities";
