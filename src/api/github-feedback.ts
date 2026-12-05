import { command } from "./tauri";
export interface GithubUser { login: string; id: number }
export interface FeedbackStatus { configured: boolean; repository: string; repositoryUrl: string; user: GithubUser | null; version: string; os: string; arch: string }
export interface DeviceLogin { id: number; userCode: string; verificationUri: string; expiresIn: number; interval: number }
export interface CreatedIssue { number: number; url: string }
export interface IssueSubmission { title: string; body: string; retryUncertain?: boolean }
export type PollResult = { status: "pending"; retryAfter: number } | { status: "authorized"; user: GithubUser };
export const githubFeedback = {
  status: () => command<FeedbackStatus>("feedback_github_status"),
  start: () => command<DeviceLogin>("feedback_github_start"),
  poll: (id: number) => command<PollResult>("feedback_github_poll", { id }),
  cancel: (id: number) => command<void>("feedback_github_cancel", { id }),
  disconnect: () => command<void>("feedback_github_disconnect"),
  create: (request: IssueSubmission) => command<CreatedIssue>("feedback_github_create_issue", { request }),
  open: (target: "authorize" | "issues" | "issue", number?: number) => command<void>("feedback_github_open", { target, number }),
};
export function feedbackError(error: unknown): string {
  if (error && typeof error === "object" && "code" in error && typeof error.code === "string" && /^github_[a-z_]+$/.test(error.code)) return error.code;
  return "unknown";
}
