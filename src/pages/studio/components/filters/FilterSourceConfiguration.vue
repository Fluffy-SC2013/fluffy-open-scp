<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import { command } from "@/api/tauri";
import FButton from "@/components/ui/FButton.vue";
import FIcon from "@/components/extensions/FIcon.vue";
import type { FilterView } from "./filterColor";
const props = defineProps<{ project: string; initial?: boolean }>();
const emit = defineEmits<{ configured: [view: FilterView] }>();
const { t, te } = useI18n();
const id = useId();
type Paths = {
  appPath: string;
  menuPath: string;
  enPath: string;
  zhPath: string;
};
type Discovery = {
  paths: Paths;
  directory: string;
  ready: boolean;
  documentRevision: string | null;
  hasDocument: boolean;
};
const paths = shallowRef<Paths>({
  appPath: "",
  menuPath: "",
  enPath: "",
  zhPath: "",
});
const directory = shallowRef(""),
  revision = shallowRef<string | null>(null),
  busy = shallowRef(false),
  loading = shallowRef(false),
  error = shallowRef(""),
  saved = shallowRef(false);
let generation = 0;
const fields = ["appPath", "menuPath", "enPath", "zhPath"] as const;
const complete = computed(() =>
  ["appPath", "enPath", "zhPath"].every((key) =>
    paths.value[key as keyof Paths].trim(),
  ),
);
const message = computed(() =>
  error.value
    ? t(
        te(`filterStudio.errors.${error.value}`)
          ? `filterStudio.errors.${error.value}`
          : "filterStudio.errors.filter_operation_failed",
      )
    : "",
);
const action = <T,>(name: string, payload = {}) =>
  command<T>("code_flow", {
    request: { project: props.project, action: name, payload },
  });
function fail(cause: unknown) {
  const text =
    cause && typeof cause === "object" && "message" in cause
      ? String(cause.message)
      : String(cause);
  error.value = text.match(/filter_[a-z_]+/)?.[0] ?? "filter_operation_failed";
}
async function discover(explicit?: string) {
  const current = ++generation;
  loading.value = true;
  error.value = "";
  saved.value = false;
  try {
    const value = await action<Discovery>(
      "filter-project-discover",
      explicit ? { directory: explicit } : {},
    );
    if (current !== generation) return;
    paths.value = value.paths;
    directory.value = value.directory;
    revision.value = value.documentRevision;
  } catch (cause) {
    if (current === generation) fail(cause);
  } finally {
    if (current === generation) loading.value = false;
  }
}
async function browseDirectory() {
  try {
    const value = await open({
      directory: true,
      multiple: false,
      title: t("filterStudio.setup.directory"),
    });
    if (typeof value === "string") {
      directory.value = value;
      await discover(value);
    }
  } catch (cause) {
    fail(cause);
  }
}
async function browse(key: keyof Paths) {
  try {
    const value = await open({
      directory: false,
      multiple: false,
      title: t(`filterStudio.${key}`),
      filters: [{ name: "package", extensions: ["package"] }],
    });
    if (typeof value === "string") {
      paths.value = { ...paths.value, [key]: value };
      saved.value = false;
    }
  } catch (cause) {
    fail(cause);
  }
}
async function configure() {
  if (busy.value || loading.value || !complete.value) return;
  const current = generation;
  busy.value = true;
  error.value = "";
  saved.value = false;
  try {
    const value = await action<FilterView>("filter-project-configure", {
      ...paths.value,
      documentRevision: revision.value,
    });
    if (current !== generation) return;
    revision.value = value.documentRevision;
    saved.value = true;
    emit("configured", value);
  } catch (cause) {
    if (current === generation) fail(cause);
  } finally {
    if (current === generation) busy.value = false;
  }
}
watch(
  () => props.project,
  () => {
    void discover();
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  generation++;
});
</script>
<template>
  <form
    class="filter-source-card ui-card"
    :class="{ 'initial-configuration': initial }"
    :aria-label="t('filterStudio.setup.title')"
    @submit.prevent="configure"
  >
    <header class="ui-card-head">
      <div class="ui-card-title">
        <FIcon name="FolderOpen" :size="18" aria-label="" />
        <div>
          <h2>{{ t("filterStudio.setup.title") }}</h2>
          <p>
            {{
              t(
                initial
                  ? "filterStudio.setup.initialHint"
                  : "filterStudio.setup.settingsHint",
              )
            }}
          </p>
        </div>
      </div>
    </header>
    <div class="ui-card-body config-fields">
      <label class="config-field" :for="`${id}-directory`"
        ><span>{{ t("filterStudio.setup.directory") }}</span
        ><input
          :id="`${id}-directory`"
          v-model="directory"
          class="ui-input"
          :disabled="busy || loading"
          :placeholder="t('filterStudio.setup.directoryPlaceholder')"
        /><FButton
          variant="secondary"
          :disabled="busy || loading"
          @click="browseDirectory"
          >{{ t("filterStudio.browse") }}</FButton
        ></label
      >
      <div class="discovery-status">
        <span class="ui-hint" role="status">{{
          t(
            loading
              ? "filterStudio.setup.detecting"
              : complete
                ? "filterStudio.setup.detected"
                : "filterStudio.setup.missing",
          )
        }}</span
        ><FButton
          variant="ghost"
          :disabled="busy || loading || !directory.trim()"
          @click="discover(directory)"
          >{{ t("filterStudio.setup.detect") }}</FButton
        >
      </div>
      <label
        v-for="key in fields"
        :key="key"
        class="config-field"
        :for="`${id}-${key}`"
        ><span>{{ t(`filterStudio.${key}`) }}</span
        ><input
          :id="`${id}-${key}`"
          class="ui-input"
          :value="paths[key]"
          :title="paths[key]"
          :disabled="busy || loading"
          @input="
            paths = {
              ...paths,
              [key]: ($event.target as HTMLInputElement).value,
            };
            saved = false;
          "
        /><FButton
          variant="secondary"
          :disabled="busy || loading"
          @click="browse(key)"
          >{{ t("filterStudio.browse") }}</FButton
        ></label
      >
      <p v-if="message" class="ui-error" role="alert">{{ message }}</p>
      <p v-if="saved" class="ui-hint" role="status">
        {{ t("filterStudio.setup.saved") }}
      </p>
    </div>
    <footer class="ui-card-foot">
      <span class="ui-hint">{{ t("filterStudio.setup.snapshotHint") }}</span
      ><FButton
        type="submit"
        :disabled="busy || loading || !complete"
        :loading="busy"
        >{{
          t(initial ? "filterStudio.setup.start" : "filterStudio.setup.save")
        }}</FButton
      >
    </footer>
  </form>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.filter-source-card {
  width: 100%;
  min-width: 0;
  margin: 0;
}
.filter-source-card.initial-configuration {
  max-width: 760px;
}
.ui-card-head {
  gap: 10px;
}
.ui-card-title > :first-child {
  flex-shrink: 0;
  color: var(--primary);
}
.config-fields {
  display: grid;
  gap: 12px;
}
.config-field {
  display: grid;
  grid-template-columns: 160px minmax(0, 1fr) max-content;
  gap: 8px;
  align-items: center;
  min-width: 0;
  font-size: var(--text-body);
}
.config-field > span {
  white-space: nowrap;
}
.config-field input {
  min-width: 0;
}
.discovery-status {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-block-end: 8px;
  border-block-end: 1px solid var(--border);
}
.ui-card-foot {
  gap: 12px;
}
.ui-card-foot > span {
  flex: 1;
}
@media (max-width: 600px) {
  .config-field {
    grid-template-columns: max-content minmax(0, 1fr) max-content;
    column-gap: 6px;
    font-size: var(--text-caption);
  }
  .ui-card-foot {
    align-items: start;
    flex-direction: column;
  }
}
</style>
