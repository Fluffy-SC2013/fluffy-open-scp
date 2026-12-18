<script setup lang="ts">
import { useI18n } from "vue-i18n";
import type { SceneIssue } from "./sceneChecks";
defineProps<{ issues: SceneIssue[] }>();
defineEmits<{ locate: [issue: SceneIssue] }>();
const { t } = useI18n();
</script>
<template>
  <div v-if="issues.length" class="issues" role="status">
    <button v-for="(issue, i) in issues" :key="i" type="button" @click="$emit('locate',issue)">
      {{ t('buildStages.' + issue.key, {...issue.values, name: issue.name || t('buildStages.main')}) }}
      <span v-if="issue.key === 'edge'">{{ t('buildStages.size', issue.values) }}</span>
      <u>{{ t('buildStages.locate') }}</u>
    </button>
  </div>
</template>
<style scoped>
.issues { max-height: 9rem; overflow:auto; flex:none; }
button { display:block; text-align:start; padding:var(--space-sm); color:var(--warning, currentColor); }
u { margin-inline-start:var(--space-md); }
</style>
