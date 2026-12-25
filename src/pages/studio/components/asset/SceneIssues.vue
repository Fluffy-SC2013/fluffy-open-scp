<script setup lang="ts">
import { useI18n } from "vue-i18n";
import type { SceneIssue } from "./sceneChecks";
import { performancePreset } from "./performanceBindings";
defineProps<{ issues: SceneIssue[]; editable?: boolean }>();
defineEmits<{ locate: [issue: SceneIssue]; repair: [issue: SceneIssue] }>();
const { t } = useI18n();
</script>
<template>
  <div v-if="issues.length" class="issues" role="status">
    <div v-for="(issue, i) in issues" :key="i">
      <button type="button" @click="$emit('locate', issue)">
        {{
          t("buildStages." + issue.key, {
            ...issue.values,
            show: issue.preset
              ? t(
                  "spawnerPanel.performanceCategories." +
                    performancePreset(issue.preset)?.category,
                )
              : "",
            name: issue.name || t("buildStages.main"),
          })
        }}
        <span v-if="issue.key === 'edge'">{{
          t("buildStages.size", issue.values)
        }}</span>
        <u>{{ t("buildStages.locate") }}</u>
      </button>
      <button
        v-if="editable && issue.rebind"
        type="button"
        class="repair"
        @click="$emit('repair', issue)"
      >
        {{ t("buildStages.rebindPerformance", issue.values) }}
      </button>
    </div>
  </div>
</template>
<style scoped>
.issues {
  max-height: 9rem;
  overflow: auto;
  flex: none;
}
button {
  display: block;
  text-align: start;
  padding: var(--space-sm);
  color: var(--warning, currentColor);
}
u {
  margin-inline-start: var(--space-md);
}
.repair {
  color: var(--primary);
  font-weight: 600;
}
</style>
