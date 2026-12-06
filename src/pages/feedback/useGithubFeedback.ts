import { computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, shallowRef } from "vue";
import { githubFeedback, feedbackError, type DeviceLogin, type FeedbackStatus } from "@/api/github-feedback";
/** Device polling is cancelled on navigation; access tokens stay in the desktop process. */
export function useGithubFeedback() {
  const status = shallowRef<FeedbackStatus>();
  const flow = shallowRef<DeviceLogin>();
  const error = shallowRef("");
  const loading = shallowRef(false);
  const starting = shallowRef(false);
  const paused = shallowRef(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let generation = 0;
  let active = true;
  function stopTimer() { if (timer !== undefined) clearTimeout(timer); timer = undefined; }
  async function refresh() {
    if (loading.value || !active) return;
    loading.value = true;
    try { const value = await githubFeedback.status(); if (active) status.value = value; }
    catch (cause) { if (active) error.value = feedbackError(cause); }
    finally { loading.value = false; }
  }
  function schedule(id: number, current: number, seconds: number) {
    stopTimer(); timer = setTimeout(() => { void poll(id, current); }, Math.max(1, seconds) * 1000);
  }
  async function poll(id: number, current: number) {
    if (!active || current !== generation) return;
    try {
      const value = await githubFeedback.poll(id);
      if (!active || current !== generation) return;
      if (value.status === "authorized") {
        if (status.value) status.value = { ...status.value, user: value.user };
        flow.value = undefined; error.value = "";
      } else schedule(id, current, value.retryAfter);
    } catch (cause) {
      if (!active || current !== generation) return;
      error.value = feedbackError(cause);
      if (["github_auth_expired", "github_auth_denied", "github_auth_cancelled", "github_configuration", "github_auth_failed", "github_auth_required", "github_forbidden"].includes(error.value)) {
        flow.value = undefined;
        try { await githubFeedback.cancel(id); } catch { /* Expiry also bounds abandoned authorization. */ }
      }
      else paused.value = true;
    }
  }
  async function cancel() {
    generation += 1; stopTimer(); error.value = "";
    const previous = flow.value; flow.value = undefined; starting.value = false; paused.value = false;
    if (previous) { try { await githubFeedback.cancel(previous.id); } catch { /* Cancellation is also bounded by GitHub expiry. */ } }
  }
  async function begin() {
    await cancel(); const current = generation;
    starting.value = true; error.value = "";
    try {
      const value = await githubFeedback.start();
      if (!active || current !== generation) { await githubFeedback.cancel(value.id); return; }
      flow.value = value; schedule(value.id, current, value.interval);
      try { await githubFeedback.open("authorize"); } catch (cause) { error.value = feedbackError(cause); }
    } catch (cause) { if (active && current === generation) error.value = feedbackError(cause); }
    finally { if (current === generation) starting.value = false; }
  }
  function retry() { if (flow.value) { error.value = ""; paused.value = false; schedule(flow.value.id, generation, 1); } }
  async function disconnect() {
    try { await githubFeedback.disconnect(); if (status.value) status.value = { ...status.value, user: null }; error.value = ""; }
    catch (cause) { error.value = feedbackError(cause); }
  }
  async function open(target: "authorize" | "issues" | "issue", number?: number) {
    try { await githubFeedback.open(target, number); } catch (cause) { error.value = feedbackError(cause); }
  }
  onMounted(refresh);
  onActivated(() => { active = true; void refresh(); });
  onDeactivated(() => { active = false; void cancel(); });
  onBeforeUnmount(() => { active = false; void cancel(); });
  return { status, flow, error, loading, starting, paused, signedIn: computed(() => Boolean(status.value?.user)), refresh, begin, cancel, retry, disconnect, open };
}
