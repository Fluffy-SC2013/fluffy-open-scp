<script setup lang="ts">
import { computed, ref, toRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FDropdown from "@/components/ui/FDropdown.vue";
import FInput from "@/components/ui/FInput.vue";
import type { AudioPreview as AudioPreviewData } from "@/api/tauri";
import { audioExportTarget, type WwiseLocation } from "@/api/wwise-bank";
import { decodeAudioToTempWav } from "@/api/data-source";
import {
  AUDIO_SOURCE_PAGE_SIZE,
  filterAudioSourceRows,
  formatSourceSize,
  hexId,
  toAudioSourceRows,
  type AudioSourceRow,
} from "./audioSources";
import {
  defaultAudioExportFormat,
  useResourceExport,
  type ResourceExportFormat,
} from "@/composables/useResourceExport";
import { useToast } from "@/composables/useToast";

const props = defineProps<{ preview: AudioPreviewData }>();
const { t } = useI18n();
const toast = useToast();
const audioFormat = ref<ResourceExportFormat>(defaultAudioExportFormat());
const formatMenuOpen = ref(false);
const audioEl = ref<HTMLAudioElement | null>(null);
const playing = ref(false);
const currentTime = ref(0);
const duration = ref(0);
const seeking = ref(false);
function togglePlay() {
  const el = audioEl.value;
  if (!el) return;
  if (el.paused) void el.play();
  else el.pause();
}
function onTimeUpdate() {
  const el = audioEl.value;
  if (!el || seeking.value) return;
  currentTime.value = el.currentTime;
}
function seekTo(event: Event) {
  const el = audioEl.value;
  if (!el) return;
  const value = Number((event.target as HTMLInputElement).value);
  el.currentTime = value;
  currentTime.value = value;
}
function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds)) return "0:00";
  const m = Math.floor(seconds / 60);
  const sec = Math.floor(seconds % 60);
  return `${m}:${sec.toString().padStart(2, "0")}`;
}
const AUDIO_FORMATS: { value: ResourceExportFormat; label: string }[] = [
  { value: "wav", label: "WAV" },
  { value: "mp3", label: "MP3" },
  { value: "ogg", label: "OGG" },
  { value: "flac", label: "FLAC" },
];
const { exporting, exportResource } = useResourceExport(toRef(props, "preview"));

// SoundBank sources. The preview's own `src` is the first playable source; any
// other row is decoded on demand through the same export job.
const rows = computed(() => toAudioSourceRows(props.preview.sources ?? []));
const hasBankReport = computed(() => props.preview.sources !== undefined);
const showFilter = computed(() => rows.value.length > 8);
const sourceQuery = ref("");
const matchedRows = computed(() => filterAudioSourceRows(rows.value, sourceQuery.value));
const pagedRows = computed(() => matchedRows.value.slice(0, AUDIO_SOURCE_PAGE_SIZE));
/** Key of the source whose WAV is loaded; `null` means the preview's own `src`. */
const loadedKey = ref<string | null>(null);
const loadedSrc = ref<string | null>(null);
const pendingKey = ref<string | null>(null);
const currentSrc = computed(() => loadedSrc.value ?? props.preview.src);
const currentKey = computed(
  () => loadedKey.value ?? (rows.value.find((row) => row.playable)?.key ?? null),
);
const currentRow = computed(
  () => rows.value.find((row) => row.key === currentKey.value) ?? null,
);
let sourceRequest = 0;

watch(
  () => props.preview,
  (preview) => {
    sourceRequest += 1;
    sourceQuery.value = "";
    loadedKey.value = null;
    loadedSrc.value = null;
    pendingKey.value = null;
    if (!preview.toolAvailable)
      toast.error(t("package.audioToolMissing"), {
        title: t("package.mediaToolUnavailable"),
      });
  },
  { immediate: true },
);

watch(currentSrc, () => {
  playing.value = false;
  currentTime.value = 0;
  duration.value = 0;
});

async function selectSource(row: AudioSourceRow) {
  const location = row.source.location;
  if (!row.playable || !location || row.key === currentKey.value) return;
  const request = ++sourceRequest;
  pendingKey.value = row.key;
  try {
    const src = await decodeAudioToTempWav(audioExportTarget(location));
    if (request !== sourceRequest) return;
    loadedKey.value = row.key;
    loadedSrc.value = src;
  } catch {
    if (request !== sourceRequest) return;
    toast.error(t("package.audioSourceLoadFailed"), { title: row.id });
  } finally {
    if (request === sourceRequest) pendingKey.value = null;
  }
}

function rowIcon(row: AudioSourceRow): string {
  if (!row.playable) return "VolumeX";
  return row.kind === "music" ? "Music" : "FileAudio";
}
function rowTitle(row: AudioSourceRow): string {
  const notes: string[] = [];
  if (row.state !== "ready")
    notes.push(t(`package.audioSourceState.${row.state}`));
  if (row.references > 1)
    notes.push(t("package.audioSourceReferences", { count: row.references }));
  if (row.candidates > 1)
    notes.push(t("package.audioSourceCopies", { count: row.candidates }));
  return notes.join("\n");
}
function rowWhere(row: AudioSourceRow): string {
  return [row.bank, row.package].filter(Boolean).join(" · ");
}
function exportCurrent(format: ResourceExportFormat) {
  const location: WwiseLocation | null = currentRow.value?.playable
    ? currentRow.value.source.location
    : null;
  if (!location) {
    void exportResource(format);
    return;
  }
  const bank = hexId(props.preview.tgi?.instance ?? 0).slice(2);
  const source = hexId(currentRow.value?.source.sourceId ?? 0).slice(2);
  void exportResource(format, {
    ...audioExportTarget(location),
    fileName: `openscp-${bank}-${source}.${format}`,
  });
}

async function copyInstallCommand() {
  try {
    await navigator.clipboard.writeText(props.preview.installCommand);
    toast.success(t("package.commandCopied"));
  } catch {
    toast.error(t("package.commandCopyFailed"));
  }
}
</script>

<template>
  <div class="media-preview audio-preview">
    <div class="media-toolbar" role="toolbar" :aria-label="$t('package.audioToolbar')">
      <FIcon name="Volume2" :size="15" aria-label="" />
      <span>{{ $t("package.audioPreview") }}</span>
      <span class="toolbar-spacer" />
      <span class="tool-status" :class="{ available: preview.toolAvailable }">
        {{ preview.toolAvailable ? preview.toolName : $t("package.toolMissing") }}
      </span>
      <FDropdown v-model:open="formatMenuOpen" :width="120">
        <template #trigger>
          <button
            class="format-button"
            type="button"
            :disabled="exporting"
            :aria-label="$t('package.exportFormat')"
          >
            <span class="format-label">{{ audioFormat.toUpperCase() }}</span>
            <FIcon name="ChevronDown" :size="11" aria-label="" />
          </button>
        </template>
        <button
          v-for="format in AUDIO_FORMATS"
          :key="format.value"
          type="button"
          :class="{ active: format.value === audioFormat }"
          @click="audioFormat = format.value; formatMenuOpen = false"
        >
          <FIcon
            :name="format.value === audioFormat ? 'Check' : 'FileMusic'"
            :size="13"
            aria-label=""
          />
          {{ format.label }}
        </button>
      </FDropdown>
      <button
        type="button"
        class="export-button"
        :disabled="exporting"
        :aria-busy="exporting"
        :aria-label="$t('package.exportResource')"
        @click="exportCurrent(audioFormat)"
      >
        {{ exporting ? $t("package.exporting") : $t("package.export") }}
      </button>
    </div>
    <section
      v-if="hasBankReport"
      class="source-panel"
      :aria-label="$t('package.audioSources')"
    >
      <div class="source-head">
        <span class="source-count">{{
          $t("package.audioSourcesCount", { count: rows.length })
        }}</span>
        <FInput
          v-if="showFilter"
          v-model="sourceQuery"
          class="source-filter"
          :placeholder="$t('package.audioSourcesFilter')"
          :aria-label="$t('package.audioSourcesFilter')"
        />
      </div>
      <ul v-if="pagedRows.length" class="source-list">
        <li v-for="row in pagedRows" :key="row.key">
          <button
            type="button"
            class="source-row"
            :class="{ active: row.key === currentKey, pending: row.key === pendingKey }"
            :disabled="!row.playable"
            :aria-pressed="row.key === currentKey"
            :title="rowTitle(row)"
            @click="selectSource(row)"
          >
            <span class="source-icon">
              <FIcon :name="rowIcon(row)" :size="14" />
            </span>
            <span class="source-id">{{ row.id }}</span>
            <span class="source-tags">
              <span class="source-tag">{{ $t(`package.audioSourceKind.${row.kind}`) }}</span>
              <span class="source-tag" :class="row.storage">{{
                $t(`package.audioSourceStorage.${row.storage}`)
              }}</span>
            </span>
            <span class="source-size" :class="{ unresolved: !row.playable }">
              {{
                row.size === null
                  ? $t(`package.audioSourceState.${row.state}`)
                  : formatSourceSize(row.size)
              }}
            </span>
            <span class="source-where">{{ rowWhere(row) }}</span>
          </button>
        </li>
      </ul>
      <p v-else class="source-note">{{ $t("package.audioSourcesFilteredNone") }}</p>
      <p v-if="matchedRows.length > pagedRows.length" class="source-note">
        {{
          $t("package.audioSourcesTruncated", {
            shown: pagedRows.length,
            total: matchedRows.length,
          })
        }}
      </p>
    </section>
    <div v-if="currentSrc" class="media-viewport">
      <div class="audio-player" role="group" :aria-label="$t('package.audioPreview')">
        <audio
          ref="audioEl"
          :src="currentSrc"
          preload="metadata"
          @play="playing = true"
          @pause="playing = false"
          @ended="playing = false"
          @timeupdate="onTimeUpdate"
          @loadedmetadata="duration = audioEl?.duration ?? 0"
        />
        <button
          class="audio-play"
          type="button"
          :aria-label="playing ? $t('package.audioPause') : $t('package.audioPlay')"
          @click="togglePlay"
        >
          <FIcon :name="playing ? 'Pause' : 'Play'" :size="15" aria-label="" />
        </button>
        <span class="audio-time">{{ formatTime(currentTime) }}</span>
        <input
          class="audio-seek"
          type="range"
          min="0"
          :max="duration || 0"
          step="0.1"
          :value="currentTime"
          :aria-label="$t('package.audioSeek')"
          @input="seekTo"
        />
        <span class="audio-time">{{ formatTime(duration) }}</span>
      </div>
    </div>
    <div
      v-else-if="hasBankReport"
      class="media-viewport media-unavailable"
      role="status"
    >
      <FIcon name="VolumeX" :size="28" aria-label="" />
      <strong>{{
        rows.length ? $t("package.audioSourcesNonePlayable") : $t("package.audioSourcesEmpty")
      }}</strong>
      <details v-if="preview.diagnostics?.length" class="source-diagnostics">
        <summary>{{ $t("package.audioSourcesDiagnostics") }}</summary>
        <pre>{{ preview.diagnostics.join("\n") }}</pre>
      </details>
    </div>
    <div v-else class="media-viewport media-unavailable" role="alert">
      <FIcon name="VolumeX" :size="28" aria-label="" />
      <strong>{{ $t("package.audioToolMissing") }}</strong>
      <p>{{ $t("package.audioToolHint") }}</p>
      <code>{{ preview.installCommand }}</code>
      <button type="button" class="install-copy" @click="copyInstallCommand">
        <FIcon name="Copy" :size="13" aria-label="" />
        {{ $t("package.copyInstallCommand") }}
      </button>
    </div>
    <div class="media-meta">
      <span>{{ preview.mime }}</span>
      <span>{{ preview.totalLength.toLocaleString() }} B</span>
      <span v-if="preview.outputBytes">· {{ preview.outputBytes.toLocaleString() }} B</span>
    </div>
  </div>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.media-preview {
  display: grid;
  gap: var(--space-md);
  min-width: 0;
}
.media-toolbar {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  display: flex;
  font-size: var(--text-caption);
  gap: 7px;
  min-height: var(--control-height);
  padding: 5px 9px;
}
.toolbar-spacer {
  flex: 1;
}
.tool-status {
  color: var(--warning);
  font-size: var(--text-caption);
}
.tool-status.available {
  color: var(--success);
}
.media-toolbar select,
.export-button {
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  min-height: 28px;
  padding: 0 var(--space-md);
}
.export-button {
  cursor: pointer;
  font-weight: 600;
}
.export-button:hover,
.export-button:focus-visible,
.media-toolbar select:focus-visible {
  background: var(--accent);
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
.export-button:disabled,
.media-toolbar select:disabled {
  cursor: wait;
  opacity: 0.55;
}
.source-panel {
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  display: grid;
  gap: var(--space-sm);
  min-width: 0;
  padding: var(--space-md);
}
.source-head {
  align-items: center;
  display: flex;
  gap: var(--space-md);
}
.source-count {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  white-space: nowrap;
}
.source-filter {
  flex: 1;
  min-height: 30px;
  min-width: 0;
}
.source-list {
  display: grid;
  gap: var(--space-2xs);
  list-style: none;
  margin: 0;
  max-height: 264px;
  overflow-y: auto;
  padding: 0;
}
.source-row {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--foreground);
  column-gap: var(--space-md);
  cursor: pointer;
  display: grid;
  font: inherit;
  font-size: var(--text-caption);
  grid-template-areas:
    "icon id tags size"
    ". where where where";
  padding: var(--space-sm) var(--space-md);
  row-gap: var(--space-2xs);
  text-align: left;
  width: 100%;
}
.source-row:hover:not(:disabled),
.source-row:focus-visible {
  background: var(--accent);
}
.source-row:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
.source-row.active {
  background: var(--accent);
  box-shadow: inset 2px 0 0 var(--primary);
}
.source-row.pending {
  cursor: progress;
  opacity: 0.6;
}
.source-row:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}
.source-icon {
  color: var(--muted-foreground);
  display: inline-flex;
  grid-area: icon;
}
.source-row.active .source-icon {
  color: var(--primary);
}
.source-id {
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  grid-area: id;
}
.source-tags {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xs);
  grid-area: tags;
  min-width: 0;
}
.source-tag {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: 999px;
  color: var(--muted-foreground);
  font-size: var(--text-micro);
  line-height: 16px;
  padding: 0 var(--space-sm);
  white-space: nowrap;
}
.source-tag.streamed {
  color: var(--success);
}
.source-size {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  grid-area: size;
  white-space: nowrap;
}
.source-size.unresolved {
  color: var(--warning);
}
.source-where {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  grid-area: where;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.source-note {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 0;
}
.source-diagnostics {
  font-size: var(--text-caption);
  max-width: 100%;
  text-align: left;
  width: 100%;
}
.source-diagnostics pre {
  margin: 6px 0 0;
  overflow: auto;
  user-select: text;
  white-space: pre-wrap;
}

.media-viewport {
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  display: flex;
  justify-content: center;
  min-height: 220px;
  overflow: hidden;
  padding: 30px;
}
.format-button {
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
  min-height: 28px;
  padding: 0 var(--space-md);
}
.format-button:hover,
.format-button:focus-visible {
  background: var(--accent);
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
.format-button:disabled {
  cursor: wait;
  opacity: 0.55;
}
.audio-player {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  display: flex;
  gap: var(--space-lg);
  padding: var(--space-md) var(--space-lg);
  width: min(560px, 100%);
}
.audio-player audio {
  display: none;
}
.audio-play {
  align-items: center;
  background: var(--accent);
  border: 1px solid var(--border);
  border-radius: 999px;
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  height: 34px;
  justify-content: center;
  width: 34px;
  flex: none;
}
.audio-play:hover,
.audio-play:focus-visible {
  background: var(--primary);
  color: var(--primary-foreground, white);
  outline: none;
}
.audio-time {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  flex: none;
}
.audio-seek {
  accent-color: var(--primary);
  flex: 1;
  min-width: 80px;
}
.media-unavailable {
  color: var(--muted-foreground);
  flex-direction: column;
  gap: var(--space-md);
  padding: 34px var(--space-2xl);
  text-align: center;
}
.media-unavailable strong {
  color: var(--foreground);
  font-size: var(--text-body);
}
.media-unavailable p {
  font-size: var(--text-caption);
  line-height: 1.5;
  margin: 0;
  max-width: 420px;
}
.media-unavailable code {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: 11px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  max-width: 100%;
  overflow: auto;
  padding: 9px var(--space-md);
  user-select: all;
}
.install-copy {
  align-items: center;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 30px;
  padding: 0 var(--space-md);
}
.install-copy:hover,
.install-copy:focus-visible {
  background: var(--accent);
}
.media-meta {
  color: var(--muted-foreground);
  display: flex;
  flex-wrap: wrap;
  font-size: var(--text-caption);
  gap: var(--space-md);
}
</style>
