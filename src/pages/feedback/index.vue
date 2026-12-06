<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import FButton from "@/components/ui/FButton.vue";
import FMarkdown from "@/components/markdown/FMarkdown.vue";
import FeedbackForm from "./components/FeedbackForm.vue";
import GithubConnection from "./components/GithubConnection.vue";
import { useGithubFeedback } from "./useGithubFeedback";
import { emptyFeedback, issueBody } from "./feedbackDraft";
import { githubFeedback, feedbackError, type CreatedIssue } from "@/api/github-feedback";
const { t, te } = useI18n();
const auth = useGithubFeedback();
const draft = shallowRef(emptyFeedback());
const submitting = shallowRef(false);
const submitted = shallowRef<CreatedIssue>();
const failure = shallowRef("");
const snapshot = shallowRef<{ title: string; body: string }>();
const body = computed(() => issueBody(draft.value, auth.status.value, t));
const uncertain = computed(() => failure.value === "github_submission_unknown");
const canSubmit = computed(() => auth.signedIn.value && Boolean(draft.value.title.trim()) && Boolean(draft.value.description.trim()) && draft.value.title.trim().length <= 256 && body.value.length <= 65536);
const message = computed(() => {
  const code = failure.value || auth.error.value;
  return code ? t(te(`githubFeedback.errors.${code}`) ? `githubFeedback.errors.${code}` : "githubFeedback.errors.unknown") : "";
});
async function submit() {
  if (!canSubmit.value || submitting.value || submitted.value) return;
  const retryUncertain = uncertain.value;
  snapshot.value = { title: draft.value.title.trim(), body: body.value };
  submitting.value = true; failure.value = "";
  try { submitted.value = await githubFeedback.create({ ...snapshot.value, retryUncertain }); }
  catch (cause) { failure.value = feedbackError(cause); snapshot.value = undefined; if (failure.value === "github_auth_required") await auth.refresh(); }
  finally { submitting.value = false; }
}
function newFeedback() { draft.value = emptyFeedback(); submitted.value = undefined; snapshot.value = undefined; failure.value = ""; }
</script>
<template>
  <section class="feedback-page">
    <header class="page-heading"><h1>{{ t('githubFeedback.title') }}</h1><FButton variant="secondary" @click="auth.open('issues')">{{ t('githubFeedback.viewIssues') }}</FButton></header>
    <div class="destination"><span>{{ t('githubFeedback.repository') }}</span><code>{{ auth.status.value?.repository ?? 'Fluffy-SC2013/fluffy-open-scp' }}</code><span>{{ t('githubFeedback.publicRepository') }}</span></div>
    <GithubConnection :user="auth.status.value?.user" :configured="auth.status.value?.configured ?? false" :loading="auth.loading.value" :starting="auth.starting.value" :paused="auth.paused.value" :flow="auth.flow.value" :busy="submitting" @login="auth.begin" @cancel="auth.cancel" @retry="auth.retry" @disconnect="auth.disconnect" @open="auth.open('authorize')" />
    <p v-if="message" class="feedback-error" role="alert">{{ message }} <button v-if="uncertain" class="text-link" type="button" @click="auth.open('issues')">{{ t('githubFeedback.viewIssues') }}</button><button v-if="!auth.status.value" class="text-link" type="button" @click="auth.refresh">{{ t('common.retry') }}</button></p>
    <section v-if="submitted" class="submitted ui-card" role="status"><strong>{{ t('githubFeedback.success', { number: submitted.number }) }}</strong><div class="ui-actions"><FButton @click="auth.open('issue', submitted.number)">{{ t('githubFeedback.openIssue') }}</FButton><FButton variant="secondary" @click="newFeedback">{{ t('githubFeedback.newFeedback') }}</FButton></div></section>
    <div class="feedback-grid">
      <FeedbackForm v-if="!submitted" v-model="draft" :busy="submitting" :can-submit="canSubmit" :signed-in="auth.signedIn.value" :uncertain="uncertain" @submit="submit" />
      <article class="ui-card preview" :class="{ 'preview-only': submitted }"><header class="ui-card-head"><div class="ui-card-title"><h2>{{ t('githubFeedback.preview') }}</h2></div></header><div class="ui-card-body"><h3>{{ snapshot?.title ?? (draft.title.trim() || t('githubFeedback.previewTitle')) }}</h3><FMarkdown v-if="draft.description.trim() || snapshot" :source="snapshot?.body ?? body" /><p v-else class="ui-hint">{{ t('githubFeedback.previewHint') }}</p></div></article>
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.feedback-page { display: grid; gap: 12px; min-width: 0; }
.page-heading { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
.page-heading h1 { margin: 0; font-size: var(--text-title); font-weight: 600; }
.destination { display: flex; flex-wrap: wrap; gap: 8px; font-size: var(--text-caption); color: var(--muted-foreground); }
.destination code { color: var(--foreground); font-family: var(--font-mono); overflow-wrap: anywhere; }
.feedback-grid { display: grid; grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr); gap: 12px; align-items: start; }
.preview { min-width: 0; }
.preview .ui-card-body { max-height: 660px; overflow: auto; }
.preview h3 { font-size: var(--text-section); font-weight: 600; margin: 0; overflow-wrap: anywhere; }
.preview-only { grid-column: 1 / -1; }
.feedback-error { margin: 0; color: var(--danger); font-size: var(--text-caption); line-height: 1.5; }
.text-link { color: var(--primary); text-decoration: underline; margin-inline-start: 8px; }
.submitted { padding: 12px; display: flex; align-items: center; flex-wrap: wrap; justify-content: space-between; gap: 12px; font-size: var(--text-body); }
@media(max-width: 1100px) { .feedback-grid { grid-template-columns: minmax(0,1fr); } }
</style>
