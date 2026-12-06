<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, useId, watch } from "vue";
import { projectNameError } from "../distribution/settingsValidation";
import { flushProjectWrites } from "@/lib/project-writes";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FDropdown from "@/components/ui/FDropdown.vue";
import FSelect from "@/components/ui/FSelect.vue";
import FilterSourceConfiguration from "../filters/FilterSourceConfiguration.vue";
import ProjectDistributionSettings from "../distribution/ProjectDistributionSettings.vue";
import { useModProjectsStore } from "@/stores/modProjects";
import { useToast } from "@/composables/useToast";
import type { ModProjectGroup, ModProjectView } from "@/api/tauri";

/**
 * Settings tab：项目元数据卡片 + 打包与安装卡片，共用全局 forms.css。
 * 状态使用 FSelect（禁止原生 select / radio group）。
 */
const props = defineProps<{
  project: ModProjectView;
  groups: ModProjectGroup[];
  pictureFilter?: boolean;
}>();

const emit = defineEmits<{
  remove: [project: ModProjectView];
}>();

const { t } = useI18n();
const store = useModProjectsStore();
const toast = useToast();
const name = ref("");
const groupId = ref<number | undefined>();
const description = ref("");
const status = ref("active");
const groupMenuOpen = ref(false);
const busy = ref(false);
const error = ref("");
const nameId = useId();
const nameHintId = useId();
const descriptionId = useId();
const baseline = shallowRef("");
const snapshot = () =>
  JSON.stringify([
    name.value.trim(),
    groupId.value ?? null,
    description.value.trim(),
    status.value,
  ]);
const dirty = computed(() => !!baseline.value && snapshot() !== baseline.value);
const nameError = computed(() => projectNameError(name.value));
const validation = computed(
  () =>
    nameError.value ||
    (groupId.value !== undefined &&
    !props.groups.some((g) => g.id === groupId.value)
      ? "distribution.groupInvalid"
      : "") ||
    (!["active", "released", "archived"].includes(status.value)
      ? "distribution.statusInvalid"
      : ""),
);
watch(dirty, (changed) => {
  if (changed && !busy.value) toast.info(t("distribution.unsavedChanges"));
});
function warnInvalid() {
  if (validation.value) toast.warning(t(validation.value));
}
function beforeUnload(event: BeforeUnloadEvent) {
  if (dirty.value) {
    event.preventDefault();
    event.returnValue = "";
  }
}
window.addEventListener("beforeunload", beforeUnload);
onBeforeUnmount(() => {
  window.removeEventListener("beforeunload", beforeUnload);
  if (dirty.value) toast.warning(t("distribution.unsavedChanges"));
});

const statusOptions = computed(() =>
  (["active", "released", "archived"] as const).map((value) => ({
    value,
    label: t(`studio.dashboard.status.${value}`),
  })),
);

const selectedGroupName = computed(
  () =>
    props.groups.find((group) => group.id === groupId.value)?.name ??
    t("studio.projects.form.groupNone"),
);

function syncFromProject() {
  baseline.value = "";
  name.value = props.project.name;
  groupId.value = props.project.groupId;
  description.value = props.project.description ?? "";
  status.value = props.project.status;
  error.value = "";
  baseline.value = snapshot();
}

watch(
  () => props.project.id,
  () => {
    if (dirty.value) toast.warning(t("distribution.unsavedChanges"));
    syncFromProject();
  },
  { immediate: true },
);

watch(
  () =>
    [
      props.project.name,
      props.project.groupId,
      props.project.description,
      props.project.status,
    ] as const,
  () => {
    if (!dirty.value || busy.value) syncFromProject();
  },
);

function chooseGroup(id: number | undefined) {
  groupId.value = id;
  groupMenuOpen.value = false;
}

async function save() {
  if (busy.value) return;
  if (validation.value) {
    warnInvalid();
    return;
  }
  if (!dirty.value) return;
  busy.value = true;
  error.value = "";
  try {
    await flushProjectWrites(props.project.relPath);
    await store.updateProject(props.project.id, {
      name: name.value.trim(),
      groupId: groupId.value,
      description: description.value.trim() || undefined,
      status: status.value,
    });
    toast.success(t("studio.repo.settingsSaved"));
    baseline.value = snapshot();
  } catch (cause) {
    error.value =
      cause && typeof cause === "object" && "message" in cause
        ? String((cause as { message: unknown }).message)
        : String(cause);
    toast.error(t("distribution.projectSaveFailed", { detail: error.value }), {
      duration: 8000,
    });
  } finally {
    busy.value = false;
  }
}

function confirmDelete() {
  if (!window.confirm(t("studio.projects.deleteConfirm"))) return;
  emit("remove", props.project);
}
</script>

<template>
  <div class="settings-page">
    <ProjectDistributionSettings :project="project.relPath" />
    <article class="ui-card">
      <header class="ui-card-head">
        <div class="ui-card-title">
          <div>
            <h2>{{ $t("studio.repo.settingsTitle") }}</h2>
            <p>{{ $t("studio.repo.settingsHint") }}</p>
          </div>
        </div>
      </header>

      <div class="ui-card-body ui-form-grid metadata-fields">
        <label class="ui-field ui-span-6" :for="nameId">
          <span class="ui-label"
            >{{ $t("studio.projects.form.nameLabel")
            }}<b aria-hidden="true">*</b></span
          >
          <input
            :id="nameId"
            v-model="name"
            class="ui-input"
            type="text"
            autocomplete="off"
            required
            :disabled="busy"
            :aria-invalid="!!nameError"
            :aria-describedby="nameHintId"
            @blur="warnInvalid"
          />
          <p
            :id="nameHintId"
            :class="nameError ? 'ui-error' : 'ui-hint'"
            :role="nameError ? 'alert' : undefined"
          >
            {{
              nameError ? $t(nameError) : $t("studio.projects.form.nameHint")
            }}
          </p>
        </label>

        <div class="ui-field ui-span-3">
          <span class="ui-label">{{
            $t("studio.projects.form.groupLabel")
          }}</span>
          <FDropdown v-model:open="groupMenuOpen" :width="260">
            <template #trigger>
              <button class="ui-select" type="button" :disabled="busy">
                <span>{{ selectedGroupName }}</span>
                <FIcon name="ChevronDown" :size="13" aria-label="" />
              </button>
            </template>
            <button
              type="button"
              class="menu-item"
              @click="chooseGroup(undefined)"
            >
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
              class="menu-item"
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

        <label class="ui-field ui-span-3">
          <span class="ui-label">{{
            $t("studio.projects.form.statusLabel")
          }}</span>
          <FSelect
            v-model="status"
            :options="statusOptions"
            :disabled="busy"
            :invalid="!!validation && !nameError"
          />
        </label>

        <label class="ui-field" :for="descriptionId">
          <span class="ui-label">{{
            $t("studio.projects.form.descLabel")
          }}</span>
          <textarea
            :id="descriptionId"
            v-model="description"
            class="ui-textarea"
            :disabled="busy"
            rows="4"
            :placeholder="$t('studio.projects.form.descPlaceholder')"
          ></textarea>
        </label>

        <p v-if="error" class="ui-error" role="alert">{{ error }}</p>
        <p v-if="validation && !nameError" class="ui-error" role="alert">
          {{ $t(validation) }}
        </p>
      </div>

      <footer class="ui-card-foot">
        <div class="ui-foot-status">
          <p class="ui-hint" role="status">
            {{
              $t(
                busy
                  ? "distribution.autosaveSaving"
                  : dirty
                    ? "distribution.unsavedChanges"
                    : "distribution.projectUpToDate",
              )
            }}
          </p>
        </div>
        <div class="ui-actions">
          <button
            v-if="dirty"
            type="button"
            class="ui-btn"
            :disabled="busy"
            @click="syncFromProject"
          >
            {{ $t("distribution.discardChanges") }}
          </button>
          <button
            type="button"
            class="ui-btn danger"
            :disabled="busy"
            @click="confirmDelete"
          >
            <FIcon name="Trash2" :size="13" aria-label="" />
            {{ $t("studio.projects.delete") }}
          </button>
          <button
            type="button"
            class="ui-btn primary"
            :disabled="busy || !dirty || !!validation"
            @click="save"
          >
            {{
              $t(
                busy
                  ? "distribution.autosaveSaving"
                  : "distribution.saveProjectSettings",
              )
            }}
          </button>
        </div>
      </footer>
    </article>

    <FilterSourceConfiguration v-if="pictureFilter" :project="project.relPath" />
  </div>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.settings-page {
  display: grid;
  gap: var(--space-xl);
  min-width: 0;
}
/* Keep every field label beside its control, including on narrow cards. */
.metadata-fields {
  align-items: start;
}
.metadata-fields > .ui-field {
  align-content: start;
  align-items: center;
  column-gap: var(--space-md, 8px);
  grid-template-columns: max-content minmax(0, 1fr);
}
.metadata-fields .ui-label {
  align-items: center;
  align-self: start;
  display: flex;
  min-height: var(--control-height, 28px);
  white-space: nowrap;
}
.metadata-fields .ui-field > .ui-hint,
.metadata-fields .ui-field > .ui-error {
  grid-column: 2;
}
/* Dropdown menu items are teleported to <body>; FDropdown styles their chrome. */
.menu-item {
  align-items: center;
  background: transparent;
  border: 0;
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-md);
  text-align: start;
  width: 100%;
}
.menu-item:hover {
  background: var(--surface-hover);
}
</style>
