<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import { Switch } from "@/components/ui/switch";
import type { FeedbackDraft, FeedbackKind } from "../feedbackDraft";
const draft = defineModel<FeedbackDraft>({ required: true });
const props = defineProps<{ busy: boolean; canSubmit: boolean; signedIn: boolean; uncertain: boolean }>();
const emit = defineEmits<{ submit: [] }>();
const { t } = useI18n();
const id = useId();
const kinds = computed(() => (["bug", "feature", "question"] as const).map(value => ({ value, label: t(`githubFeedback.kinds.${value}`) })));
function update<K extends keyof FeedbackDraft>(key: K, value: FeedbackDraft[K]) { draft.value = { ...draft.value, [key]: value }; }
</script>
<template>
  <form class="ui-card feedback-form" @submit.prevent="emit('submit')">
    <header class="ui-card-head"><div class="ui-card-title"><h2>{{ t('githubFeedback.newIssue') }}</h2></div></header>
    <div class="ui-card-body fields">
      <label class="ui-field" :for="`${id}-kind`"><span class="ui-label">{{ t('githubFeedback.kind') }}</span><FSelect :id="`${id}-kind`" :model-value="draft.kind" :options="kinds" :disabled="busy" @update:model-value="update('kind', $event as FeedbackKind)" /></label>
      <label class="ui-field" :for="`${id}-title`"><span class="ui-label">{{ t('githubFeedback.issueTitle') }}<b aria-hidden="true">*</b></span><input :id="`${id}-title`" class="ui-input" :value="draft.title" required maxlength="256" :disabled="busy" :placeholder="t('githubFeedback.titlePlaceholder')" @input="update('title', ($event.target as HTMLInputElement).value)" /></label>
      <label class="ui-field" :for="`${id}-description`"><span class="ui-label">{{ t('githubFeedback.description') }}<b aria-hidden="true">*</b></span><textarea :id="`${id}-description`" class="ui-textarea" :value="draft.description" required maxlength="58000" rows="8" :disabled="busy" :placeholder="t('githubFeedback.descriptionPlaceholder')" @input="update('description', ($event.target as HTMLTextAreaElement).value)" /></label>
      <label v-if="draft.kind === 'bug'" class="ui-field" :for="`${id}-steps`"><span class="ui-label">{{ t('githubFeedback.steps') }}</span><textarea :id="`${id}-steps`" class="ui-textarea steps" :value="draft.steps" maxlength="5000" rows="4" :disabled="busy" :placeholder="t('githubFeedback.stepsPlaceholder')" @input="update('steps', ($event.target as HTMLTextAreaElement).value)" /></label>
      <div class="environment-option"><Switch :id="`${id}-environment`" :model-value="draft.includeEnvironment" :disabled="busy" :aria-label="t('githubFeedback.includeEnvironment')" @update:model-value="update('includeEnvironment', $event)" /><label :for="`${id}-environment`">{{ t('githubFeedback.includeEnvironment') }}</label></div>
    </div>
    <footer class="ui-card-foot"><p class="ui-hint">{{ t(signedIn ? 'githubFeedback.publicNotice' : 'githubFeedback.signInToSubmit') }}</p><button type="submit" class="ui-btn primary" :disabled="!props.canSubmit || busy">{{ t(busy ? 'githubFeedback.submitting' : uncertain ? 'githubFeedback.retryUncertain' : 'githubFeedback.submit') }}</button></footer>
  </form>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.feedback-form { align-content: start; }
.fields .ui-field { grid-template-columns: max-content minmax(0, 1fr); align-items: start; column-gap: 12px; }
.fields .ui-label { min-height: var(--control-height); display: flex; align-items: center; white-space: nowrap; }
.steps { min-height: 80px; }
.environment-option { display: flex; align-items: center; gap: 8px; margin-inline-start: 0; color: var(--muted-foreground); font-size: var(--text-caption); }
.ui-card-foot .ui-hint { flex: 1 1 220px; }
</style>
