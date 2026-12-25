<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FDropdown from "@/components/ui/FDropdown.vue";
import FSheet from "@/components/ui/FSheet.vue";
import FMarkdown from "@/components/markdown/FMarkdown.vue";
import FEmpty from "@/components/extensions/FEmpty.vue";
import { tauriApi } from "@/api";
import type { EffectAnnotation, ResourceAnnotation, Tgi } from "@/api/tauri";
import { useToast } from "@/composables/useToast";

/**
 * 资源批注面板：源文件右键"创建批注"打开；列出当前 TGI 的全部批注
 * （md 默认预览态，可切编辑），支持新建（topic 标签可复用已有或新建）。
 * 底部单独区域列出「此资源内创建的 effect 语义批注」（只读 + 删除，
 * 创建入口在属性查看器的效果语义标签 section）。
 */

const props = defineProps<{
  open: boolean;
  packagePath: string;
  tgi: Tgi | null;
  resourceLabel: string;
}>();
const emit = defineEmits<{ close: [void] }>();
const { t } = useI18n();
const toast = useToast();

const annotations = ref<ResourceAnnotation[]>([]);
const effectNotes = ref<EffectAnnotation[]>([]);
const loading = ref(false);
const editingId = ref<number | null>(null);
const formTopic = ref("");
const formTitle = ref("");
const formContent = ref("");
const previewMode = ref(true);
const saving = ref(false);
const knownTopics = ref<string[]>([]);
const topicOpen = ref(false);

/** 从已有分类里选一个（也可在上方输入框里直接敲新分类）。 */
function pickTopic(topic: string) {
  formTopic.value = topic;
  topicOpen.value = false;
}

async function load() {
  if (!props.tgi) return;
  loading.value = true;
  try {
    const [list, effectList] = await Promise.all([
      tauriApi.annotations.forTgi(props.tgi),
      tauriApi.effectAnnotations.forSource(props.tgi),
    ]);
    annotations.value = list;
    effectNotes.value = effectList;
    const stats = await tauriApi.annotations.topicStats();
    knownTopics.value = stats.map((entry) => entry.topic);
  } catch {
    annotations.value = [];
    effectNotes.value = [];
  } finally {
    loading.value = false;
  }
}

function hexTgi(value: number) {
  return value.toString(16).padStart(8, "0").toUpperCase();
}

async function removeEffectNote(id: number) {
  try {
    await tauriApi.effectAnnotations.remove(id);
    await load();
  } catch {
    toast.error(t("effectTags.deleteFailed"));
  }
}

watch(
  () => [props.open, props.tgi],
  ([open]) => {
    if (open) {
      editingId.value = null;
      previewMode.value = true;
      void load();
    }
  },
);

function startCreate() {
  editingId.value = 0;
  formTopic.value = annotations.value[0]?.topic ?? "";
  formTitle.value = "";
  formContent.value = "";
  previewMode.value = false;
}

function startEdit(item: ResourceAnnotation) {
  editingId.value = item.id;
  formTopic.value = item.topic;
  formTitle.value = item.title;
  formContent.value = item.content;
  previewMode.value = false;
}

async function save() {
  if (!props.tgi || saving.value) return;
  if (!formTopic.value.trim() || !formTitle.value.trim()) {
    toast.error(t("notes.topicTitleRequired"));
    return;
  }
  saving.value = true;
  try {
    if (editingId.value && editingId.value > 0) {
      await tauriApi.annotations.update(
        editingId.value,
        formTopic.value,
        formTitle.value,
        formContent.value,
      );
    } else {
      await tauriApi.annotations.create({
        packagePath: props.packagePath,
        typeId: props.tgi.typeId,
        groupId: props.tgi.group,
        instance: props.tgi.instance,
        topic: formTopic.value,
        title: formTitle.value,
        content: formContent.value,
      });
    }
    editingId.value = null;
    previewMode.value = true;
    await load();
  } catch (error) {
    toast.error(error instanceof Error ? error.message : t("notes.saveFailed"));
  } finally {
    saving.value = false;
  }
}

async function remove(id: number) {
  try {
    await tauriApi.annotations.remove(id);
    await load();
  } catch {
    toast.error(t("notes.deleteFailed"));
  }
}

const editing = computed(() =>
  editingId.value === null || editingId.value === 0 ? null : editingId.value,
);
</script>

<template>
  <FSheet
    :open="props.open"
    :label="$t('notes.sheetTitle')"
    @update:open="emit('close')"
  >
    <div class="notes-sheet">
      <header class="notes-header">
        <div class="notes-header-text">
          <strong>{{ props.resourceLabel }}</strong>
          <code v-if="props.tgi" class="notes-tgi">
            0x{{ props.tgi.typeId.toString(16).padStart(8, "0") }}:0x{{
              props.tgi.group.toString(16).padStart(8, "0")
            }}:0x{{ props.tgi.instance.toString(16).padStart(8, "0") }}
          </code>
        </div>
        <button
          v-if="editingId === null"
          class="notes-create"
          type="button"
          @click="startCreate"
        >
          <FIcon name="Plus" :size="13" aria-label="" />
          {{ $t("notes.create") }}
        </button>
      </header>

      <p v-if="loading" class="notes-hint">{{ $t("common.loading") }}</p>
      <FEmpty
        v-else-if="!annotations.length && editingId === null"
        icon-name="StickyNote"
        variant="compact"
        :title="$t('notes.emptyTitle')"
        :desc="$t('notes.empty')"
      />

      <div
        v-if="editingId !== null"
        class="notes-form"
        :aria-label="$t('notes.formLabel')"
      >
        <div class="notes-field">
          <span>{{ $t("notes.topic") }}</span>
          <FDropdown v-model:open="topicOpen" :width="240">
            <template #trigger>
              <button
                type="button"
                class="topic-trigger"
                :class="{ placeholder: !formTopic }"
              >
                <span class="topic-trigger-text">{{
                  formTopic || $t("notes.topicPlaceholder")
                }}</span>
                <FIcon name="ChevronDown" :size="14" aria-label="" />
              </button>
            </template>
            <input
              v-model="formTopic"
              class="topic-input"
              :placeholder="$t('notes.topicInput')"
              @keydown.enter="topicOpen = false"
            />
            <p v-if="!knownTopics.length" class="topic-empty">
              {{ $t("notes.topicEmpty") }}
            </p>
            <button
              v-for="topic in knownTopics"
              :key="topic"
              type="button"
              :class="{ selected: topic === formTopic }"
              @click="pickTopic(topic)"
            >
              <FIcon
                :name="topic === formTopic ? 'Check' : 'CircleDot'"
                :size="14"
                aria-label=""
              />
              {{ topic }}
            </button>
          </FDropdown>
        </div>
        <label class="notes-field">
          <span>{{ $t("notes.title") }}</span>
          <input v-model="formTitle" :placeholder="$t('notes.titlePlaceholder')" />
        </label>
        <div class="notes-field">
          <div class="notes-content-head">
            <span>{{ $t("notes.content") }}</span>
            <button
              class="notes-toggle"
              type="button"
              @click="previewMode = !previewMode"
            >
              <FIcon :name="previewMode ? 'SquarePen' : 'Eye'" :size="13" aria-label="" />
              {{ previewMode ? $t("notes.edit") : $t("notes.preview") }}
            </button>
          </div>
          <FMarkdown
            v-if="previewMode && formContent"
            :source="formContent"
            class="notes-md"
          />
          <textarea
            v-else
            v-model="formContent"
            rows="10"
            :placeholder="$t('notes.contentPlaceholder')"
          />
        </div>
        <div class="notes-actions">
          <button class="notes-primary" type="button" :disabled="saving" @click="save">
            {{ saving ? $t("package.exporting") : $t("notes.save") }}
          </button>
          <button
            type="button"
            @click="editingId = null; previewMode = true"
          >
            {{ $t("notes.cancel") }}
          </button>
        </div>
      </div>

      <article
        v-for="item in annotations"
        v-show="editingId === null || editing === item.id"
        :key="item.id"
        class="notes-item"
      >
        <header class="notes-item-head">
          <span class="notes-topic-chip">{{ item.topic }}</span>
          <strong class="notes-item-title">{{ item.title }}</strong>
        </header>
        <FMarkdown :source="item.content || '*—*'" class="notes-md" />
        <!-- 页脚：时间与操作放在卡片底部，不再挤在标题行里 -->
        <footer class="notes-item-foot">
          <span class="notes-meta">{{ new Date(item.updatedAt).toLocaleString() }}</span>
          <span class="notes-actions-inline">
            <button type="button" :aria-label="$t('notes.edit')" @click="startEdit(item)">
              <FIcon name="SquarePen" :size="13" aria-label="" />
            </button>
            <button
              type="button"
              class="danger"
              :aria-label="$t('common.delete')"
              @click="remove(item.id)"
            >
              <FIcon name="Trash2" :size="13" aria-label="" />
            </button>
          </span>
        </footer>
      </article>

      <section
        v-if="effectNotes.length && editingId === null"
        class="effect-notes-region"
        :aria-label="$t('effectTags.sheetRegionTitle')"
      >
        <h4 class="effect-notes-title">{{ $t("effectTags.sheetRegionTitle") }}</h4>
        <article v-for="item in effectNotes" :key="item.id" class="notes-item">
          <header class="notes-item-head">
            <span class="notes-topic-chip">{{ item.tag }}</span>
            <code
              class="notes-effect-tgi"
              :title="`T ${hexTgi(item.typeId)} · G ${hexTgi(item.groupId)} · I ${hexTgi(item.instance)}`"
            >
              {{ hexTgi(item.instance) }}
            </code>
          </header>
          <FMarkdown :source="item.note || '*—*'" class="notes-md" />
          <footer class="notes-item-foot">
            <span class="notes-meta">{{ new Date(item.updatedAt).toLocaleString() }}</span>
            <span class="notes-actions-inline">
              <button
                type="button"
                class="danger"
                :aria-label="$t('common.delete')"
                @click="removeEffectNote(item.id)"
              >
                <FIcon name="Trash2" :size="13" aria-label="" />
              </button>
            </span>
          </footer>
        </article>
      </section>
    </div>
  </FSheet>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.notes-sheet {
  display: grid;
  gap: var(--space-lg);
  padding: var(--space-xl) var(--space-xl) var(--space-2xl);
}
.notes-header {
  align-items: center;
  border-bottom: 1px solid var(--border);
  display: flex;
  gap: var(--space-md);
  justify-content: space-between;
  padding-bottom: var(--space-md);
}
.notes-header-text {
  display: grid;
  gap: var(--space-xs);
  min-width: 0;
}
.notes-tgi {
  color: var(--muted-foreground);
  font: 11px ui-monospace, Consolas, monospace;
}
/* 资源名单行截断：超长名（下划线长串）不得把「创建批注」按钮挤出抽屉 */
.notes-header-text strong {
  font-size: var(--text-body);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.notes-create,
.notes-primary,
.notes-actions button,
.notes-actions-inline button {
  align-items: center;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  flex: none;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 28px;
  padding: 0 var(--space-md);
  white-space: nowrap;
}
.notes-create:hover,
.notes-primary:hover,
.notes-actions button:hover,
.notes-actions-inline button:hover {
  background: var(--accent);
}
.notes-primary {
  background: var(--primary);
  border-color: var(--primary);
  color: var(--primary-foreground, white);
  font-weight: 600;
}
.notes-primary:disabled {
  cursor: wait;
  opacity: 0.6;
}
.notes-hint {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 0;
}
.notes-form {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-lg);
  padding: var(--space-lg);
}
.notes-field {
  display: grid;
  gap: 5px;
  font-size: var(--text-caption);
}
.notes-field > span {
  color: var(--muted-foreground);
}
.notes-field input,
.notes-field textarea {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  padding: 7px 9px;
}
/* 分类标签：用 FDropdown 组合框（原生 datalist 弹层在夜间模式下是白底） */
.topic-trigger {
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-md);
  justify-content: space-between;
  padding: 7px 9px;
  text-align: start;
  width: 100%;
}
.topic-trigger.placeholder .topic-trigger-text {
  color: var(--muted-foreground);
}
.topic-trigger-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.topic-input {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  margin-bottom: 4px;
  padding: 7px 9px;
  width: 100%;
}
.topic-empty {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 4px 0;
  padding: 0 9px;
}
.notes-field textarea {
  font-family: ui-monospace, Consolas, monospace;
  resize: vertical;
}
.notes-content-head {
  align-items: center;
  display: flex;
  justify-content: space-between;
}
.notes-toggle {
  align-items: center;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: 5px;
  min-height: 24px;
  padding: 0 var(--space-md);
}
.notes-toggle:hover {
  background: var(--accent);
}
.notes-actions {
  display: flex;
  gap: var(--space-md);
}
.notes-item {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-md);
  padding: var(--space-lg);
}
.notes-item-head {
  align-items: flex-start;
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
}
.notes-item-title {
  min-width: 0;
}
.notes-item-foot {
  align-items: center;
  border-top: 1px solid var(--border);
  display: flex;
  gap: var(--space-md);
  justify-content: space-between;
  padding-top: var(--space-md);
}
.notes-topic-chip {
  background: var(--accent);
  border-radius: 999px;
  color: var(--foreground);
  font-size: var(--text-caption);
  padding: var(--space-2xs) 9px;
}
.notes-meta {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
}
.notes-actions-inline {
  display: inline-flex;
  gap: var(--space-xs);
}
.notes-actions-inline button {
  min-height: 24px;
  padding: 0 var(--space-sm);
}
.notes-actions-inline button.danger:hover {
  color: var(--danger, #d9534f);
}
.notes-md {
  font-size: var(--text-caption);
}
.notes-md :deep(pre) {
  overflow-x: auto;
}
/* effect 语义批注区域：与资源批注分区显示 */
.effect-notes-region {
  border-top: 1px solid var(--border);
  display: grid;
  gap: var(--space-md);
  padding-top: var(--space-xs);
}
.effect-notes-title {
  color: var(--muted-foreground);
  font-size: var(--text-micro);
  letter-spacing: 0.06em;
  margin: 0;
  text-transform: uppercase;
}
.notes-effect-tgi {
  color: var(--muted-foreground);
  font: 11px ui-monospace, Consolas, monospace;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
