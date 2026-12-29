<script setup lang="ts">
import ProjectTaskPicker from "./project-creation/ProjectTaskPicker.vue";
import { isProjectTask, type ProjectFormFields } from "./project-creation/projectTasks";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FDropdown from "@/components/ui/FDropdown.vue";
import FSheet from "@/components/ui/FSheet.vue";
import type { ModProjectGroup, ModProjectView } from "@/api/tauri";

/**
 * 新建/编辑项目表单（FSheet）。create 模式无 project prop；
 * edit 模式回填并可改分组与状态。
 */
const props = defineProps<{
  groups: ModProjectGroup[];
  /** "create" | 要编辑的项目 */
  project?: ModProjectView | null;
  /** Production callers return the actual save promise; events remain for legacy consumers. */
  submitProject?: (fields: ProjectFormFields) => Promise<void>;
}>();
const open = defineModel<boolean>("open", { default: false });
const emit = defineEmits<{
  create: [
    name: string,
    groupId?: number,
    description?: string,
    author?: string,
    modType?: string,
  ];
  update: [
    id: number,
    fields: {
      name: string;
      groupId?: number;
      description?: string;
      status: string;
    },
  ];
}>();

const { t } = useI18n();

const isEdit = computed(() => Boolean(props.project));
const name = ref("");
const groupId = ref<number | undefined>(undefined);
const groupMenuOpen = ref(false);
const description = ref("");
const author = ref("");
const modType = ref("");
const authorRequired = computed(() => !isEdit.value && ["map", "assets"].includes(modType.value));
const descriptionRequired = computed(() => !isEdit.value && modType.value === "assets");
const canSubmit = computed(() => !busy.value && !!name.value.trim()
  && (isEdit.value || isProjectTask(modType.value))
  && (!authorRequired.value || !!author.value.trim())
  && (!descriptionRequired.value || !!description.value.trim()));
const status = ref("active");
const error = ref("");
const busy = ref(false);

const selectedGroupName = computed(
  () =>
    props.groups.find((group) => group.id === groupId.value)?.name ??
    t("studio.projects.form.groupNone"),
);

function chooseGroup(id: number | undefined) {
  groupId.value = id;
  groupMenuOpen.value = false;
}

watch(open, (value) => {
  if (!value) return;
  error.value = "";
  name.value = props.project?.name ?? "";
  groupId.value = props.project?.groupId ?? undefined;
  description.value = props.project?.description ?? "";
  author.value = "";
  modType.value = "";
  status.value = props.project?.status ?? "active";
}, { immediate: true });

const statuses = ["active", "released", "archived"] as const;

async function submit() {
  if (!canSubmit.value) return;
  busy.value = true;
  error.value = "";
  try {
    if (props.submitProject) {
      await props.submitProject({
        name: name.value, groupId: groupId.value,
        description: description.value.trim() || undefined,
        author: author.value.trim(), modType: isEdit.value ? undefined : modType.value,
        status: status.value,
      });
    } else if (isEdit.value && props.project) {
      await emit("update", props.project.id, {
        name: name.value,
        groupId: groupId.value,
        description: description.value.trim() || undefined,
        status: status.value,
      });
    } else {
      await emit(
        "create",
        name.value,
        groupId.value,
        description.value.trim() || undefined,
        author.value.trim(),
        modType.value,
      );
    }
    open.value = false;
  } catch (cause) {
    error.value =
      cause && typeof cause === "object" && "message" in cause
        ? String(cause.message)
        : String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <FSheet v-model:open="open" :label="$t('studio.projects.form.title')">
    <form class="project-form" @submit.prevent="submit">
      <header class="form-header">
        <strong>{{
          isEdit
            ? $t("studio.projects.form.editTitle")
            : $t("studio.projects.form.createTitle")
        }}</strong>
        <button
          class="close"
          type="button"
          :disabled="busy"
          :aria-label="$t('common.close')"
          @click="open = false"
        >
          <FIcon name="X" :size="14" aria-label="" />
        </button>
      </header>

      <ProjectTaskPicker v-if="!isEdit" v-model="modType" :disabled="busy" />

      <label class="field">
        <span>{{ $t("studio.projects.form.nameLabel") }} {{ $t("studioSetup.creation.required") }}</span>
        <input
          v-model="name"
          type="text"
          required
          :disabled="busy"
          :placeholder="$t('studio.projects.form.namePlaceholder')"
        />
        <small>{{ $t("studio.projects.form.nameHint") }}</small>
      </label>

      <label v-if="!isEdit" class="field">
        <span>{{ $t('studioSetup.creation.author') }} {{ $t(authorRequired ? 'studioSetup.creation.required' : 'studioSetup.creation.optional') }}</span>
        <input v-model="author" :required="authorRequired" :disabled="busy" />
      </label>
      <label class="field">
        <span>{{ $t("studio.projects.form.descLabel") }} {{ $t(descriptionRequired ? "studioSetup.creation.required" : "studioSetup.creation.optional") }}</span>
        <textarea
          v-model="description"
          :required="descriptionRequired"
          rows="2"
          :disabled="busy"
          :placeholder="$t('studioSetup.creation.description')"
        ></textarea>
      </label>
      <p v-if="!isEdit && ['code', 'gameplay'].includes(modType)" class="task-required">{{ t('studioSetup.creation.workflowHint') }}</p>
      <div class="field">
        <span>{{ $t("studio.projects.form.groupLabel") }}</span>
        <FDropdown v-model:open="groupMenuOpen" :width="220">
          <template #trigger>
            <button type="button" class="group-trigger" :disabled="busy">
              <span>{{ selectedGroupName }}</span>
              <FIcon name="ChevronDown" :size="12" aria-label="" />
            </button>
          </template>
          <button type="button" @click="chooseGroup(undefined)">
            <FIcon
              :name="groupId === undefined ? 'Check' : 'Minus'"
              :size="14"
              aria-label=""
            />
            {{ $t("studio.projects.form.groupNone") }}
          </button>
          <button
            v-for="group in groups"
            :key="group.id"
            type="button"
            @click="chooseGroup(group.id)"
          >
            <FIcon
              :name="groupId === group.id ? 'Check' : 'Tag'"
              :size="14"
              aria-label=""
            />
            {{ group.name }}
          </button>
        </FDropdown>
      </div>

      <label v-if="isEdit" class="field">
        <span>{{ $t("studio.projects.form.statusLabel") }}</span>
        <div class="status-row" role="radiogroup">
          <button
            v-for="entry in statuses"
            :key="entry"
            type="button"
            :disabled="busy"
            class="status-option"
            :class="{ active: status === entry }"
            @click="status = entry"
          >
            {{ $t(`studio.dashboard.status.${entry}`) }}
          </button>
        </div>
      </label>




      <p v-if="error" class="error" role="alert">{{ t(isEdit ? 'studioSetup.creation.saveFailed' : 'studioSetup.creation.createFailed', { detail: error }) }}</p>
      <p v-if="!isEdit && !modType" class="task-required">{{ t('studioSetup.creation.requiredTask') }}</p>

      <div class="actions">
        <button class="ghost" type="button" :disabled="busy" @click="open = false">
          {{ $t("studio.projects.form.cancel") }}
        </button>
        <button class="primary" type="submit" :disabled="!canSubmit">
          <FIcon :name="busy ? 'Loader2' : 'Check'" :size="14" aria-label="" />
          {{ busy ? $t('common.loading') : isEdit ? $t("studio.projects.form.save") : $t('studioSetup.creation.create') }}
        </button>
      </div>
    </form>
  </FSheet>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.project-form {
  display: grid;
  gap: var(--space-xl);
  padding: var(--space-xl) var(--space-xl);
}
.task-required { margin: 0; color: var(--muted-foreground); font-size: var(--text-caption); }
.form-header {
  align-items: center;
  display: flex;
  justify-content: space-between;
}
.form-header strong {
  font-size: var(--text-body);
}
.close {
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  min-height: 26px;
  min-width: 26px;
  align-items: center;
  justify-content: center;
}
.field {
  display: grid;
  gap: var(--space-sm);
}
.field > span {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  letter-spacing: 0.06em;
  text-transform: uppercase;
}
.group-trigger {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  justify-content: space-between;
  min-height: 32px;
  padding: var(--space-sm) var(--space-md);
  width: 100%;
}
.field input,
.field textarea {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  min-height: var(--control-height);
  padding: var(--space-sm) var(--space-md);
  width: 100%;
}
.field small {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
}
.status-row {
  display: flex;
  gap: var(--space-sm);
}
.status-option {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  flex: 1;
  font: inherit;
  font-size: var(--text-caption);
  min-height: 30px;
}
.status-option.active {
  border-color: color-mix(in srgb, var(--primary) 60%, var(--border));
  color: var(--foreground);
}
.error {
  color: var(--danger);
  font-size: var(--text-caption);
  margin: 0;
  overflow-wrap: anywhere;
}
.actions {
  display: flex;
  gap: var(--space-md);
  justify-content: flex-end;
}
.ghost,
.primary {
  align-items: center;
  border-radius: var(--radius-sm);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 30px;
  padding: 0 var(--space-lg);
}
.ghost {
  background: transparent;
  border: 1px solid var(--border);
  color: var(--muted-foreground);
}
.primary {
  background: var(--primary);
  border: 1px solid var(--primary);
  color: #fff;
}
.primary:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}
</style>
