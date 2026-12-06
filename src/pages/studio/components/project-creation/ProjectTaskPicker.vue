<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import { isProjectTask, projectTasks } from "./projectTasks";
const selected = defineModel<string>({ required: true });
defineProps<{ disabled?: boolean }>();
const { t } = useI18n();
const id = useId();
const options = computed(() => [
  { value: "", label: t("studioSetup.creation.choose") },
  ...projectTasks.map(value => ({ value, label: t(`studioSetup.creation.tasks.${value}.title`) })),
]);
const known = computed(() => isProjectTask(selected.value));
</script>

<template>
  <div class="task-picker">
    <label :for="id">{{ t('studioSetup.creation.task') }}</label>
    <FSelect :id="id" v-model="selected" :options="options" :disabled="disabled" :aria-describedby="`${id}-help`" />
    <div :id="`${id}-help`" class="task-help" aria-live="polite">
      <template v-if="known">
        <p>{{ t(`studioSetup.creation.tasks.${selected}.description`) }}</p>
        <p class="next">{{ t(`studioSetup.creation.tasks.${selected}.next`) }}</p>
      </template>
      <p v-else>{{ t('studioSetup.creation.hint') }}</p>
    </div>
  </div>
</template>

<style scoped>
.task-picker { display: grid; gap: var(--space-sm); min-inline-size: 0; }
.task-help { border-inline-start: 2px solid var(--primary); padding-inline-start: var(--space-md); }
.task-help p { margin: 0; font-size: var(--text-body); }
.task-help .next { margin-block-start: var(--space-sm); font-size: var(--text-caption); color: var(--muted-foreground); }
</style>
