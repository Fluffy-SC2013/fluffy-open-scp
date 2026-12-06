export type FeedbackKind = "bug" | "feature" | "question";
export interface FeedbackDraft { kind: FeedbackKind; title: string; description: string; steps: string; includeEnvironment: boolean }
export interface Environment { version: string; os: string; arch: string }
type Translate = (key: string) => string;
export function emptyFeedback(): FeedbackDraft { return { kind: "bug", title: "", description: "", steps: "", includeEnvironment: true }; }
export function issueBody(draft: FeedbackDraft, environment: Environment | undefined, t: Translate): string {
  const blocks = [`## ${t(`githubFeedback.kinds.${draft.kind}`)}`, draft.description.trim()];
  if (draft.kind === "bug" && draft.steps.trim()) blocks.push(`## ${t("githubFeedback.steps")}`, draft.steps.trim());
  if (draft.includeEnvironment && environment) blocks.push(`## ${t("githubFeedback.environment")}`, `- OpenSCP: ${environment.version}
- OS: ${environment.os} (${environment.arch})`);
  return blocks.filter(Boolean).join("\n\n");
}
