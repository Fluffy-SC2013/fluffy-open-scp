<script setup lang="ts">
/**
 * "Convert legacy mods" tab of the SCMOD card: collect community `.package` /
 * `.egb` files, describe the mod once, and write one SCMOD archive.
 */
import { computed, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FSelect from "@/components/ui/FSelect.vue";
import type { ConvertResult, LegacySource } from "@/api/distribution";
import { useToast } from "@/composables/useToast";
import { formatCodeSize } from "../code-support";
import ModArtworkEditor from "./ModArtworkEditor.vue";
import { useScmodDrop } from "./useScmodDrop";
import { useScmodConvert } from "./useScmodConvert";
const { t } = useI18n();
const toast = useToast();
const {
  sources,
  validSources,
  totalSize,
  checking,
  building,
  message,
  previews,
  artwork,
  meta,
  issues,
  canBuild,
  reason,
  acceptPaths,
  pickFiles,
  pickFolder,
  remove,
  clear,
  upload,
  pickOutput,
  build,
} = useScmodConvert();
const dropArea = useTemplateRef<HTMLElement>("dropArea");
const { dragging, domDrop } = useScmodDrop(dropArea, acceptPaths);
const ids = {
  nameZh: useId(),
  nameEn: useId(),
  id: useId(),
  version: useId(),
  author: useId(),
  descZh: useId(),
  descEn: useId(),
  output: useId(),
};
const KIND_LABELS = {
  building: "distribution.convertKindBuilding",
  road: "distribution.convertKindRoad",
  map: "distribution.convertKindMap",
  runtime: "distribution.convertKindRuntime",
  mixed: "distribution.convertKindMixed",
} as const;
const kindOptions = computed(() =>
  Object.entries(KIND_LABELS).map(([value, key]) => ({ value, label: t(key) })),
);
/** Saves are packaged here but need a save root when the result is installed. */
const carriesSaves = computed(() =>
  validSources.value.some((source) => source.kind === "egb"),
);
/** Empty means "next to the first source"; shown so the default is never a mystery. */
const defaultOutput = computed(
  () => validSources.value[0]?.path.replace(/[\\/][^\\/]+$/, "") ?? "",
);
const formatOf = (kind: LegacySource["kind"] | "") =>
  t(kind === "egb" ? "distribution.egbFormat" : "distribution.packageFormat");
const result = shallowRef<ConvertResult | null>(null);
async function submit() {
  const output = await build();
  if (!output) return;
  result.value = output;
  toast.success(
    t("distribution.convertDone", {
      name: output.path.split(/[\\/]/).pop() ?? output.path,
      count: output.fileCount,
    }),
  );
}
</script>
<template>
  <div class="ui-card-body convert">
    <div
      ref="dropArea"
      class="ui-dropzone"
      :class="{ dragging }"
      :aria-busy="checking || building"
      @dragover.prevent="dragging = true"
      @dragleave="dragging = false"
      @drop.prevent="domDrop"
    >
      <span class="ui-dropzone-mark" aria-hidden="true"
        ><FIcon name="Package" :size="22" aria-label=""
      /></span>
      <div class="ui-dropzone-copy">
        <h4>
          {{
            t(
              dragging
                ? "distribution.convertDropNow"
                : "distribution.convertDropTitle",
            )
          }}
        </h4>
        <p>
          {{
            t(
              checking
                ? "distribution.convertScanning"
                : "distribution.convertDropHint",
            )
          }}
        </p>
      </div>
      <div class="ui-dropzone-actions">
        <button
          type="button"
          class="ui-btn"
          :disabled="checking || building"
          @click="pickFolder"
        >
          <FIcon name="FolderOpen" :size="14" aria-label="" />{{
            t("distribution.chooseScmodFolder")
          }}</button
        ><button
          type="button"
          class="ui-btn primary"
          :disabled="checking || building"
          @click="pickFiles"
        >
          <FIcon name="Plus" :size="14" aria-label="" />{{
            t("distribution.chooseScmodFiles")
          }}
        </button>
      </div>
    </div>
    <p v-if="message" class="ui-notice ui-error" role="alert">{{ message }}</p>

    <section
      class="ui-subsection"
      :aria-label="t('distribution.convertSources')"
    >
      <div class="ui-subsection-head">
        <div>
          <h3>
            {{ t("distribution.convertSources")
            }}<span class="ui-count">{{ sources.length }}</span>
          </h3>
          <p v-if="validSources.length">
            {{
              t("distribution.convertTotal", {
                count: validSources.length,
                size: formatCodeSize(totalSize),
              })
            }}
          </p>
        </div>
        <button
          v-if="sources.length"
          type="button"
          class="ui-btn ghost sm"
          :disabled="building"
          @click="clear"
        >
          {{ t("distribution.convertClear") }}
        </button>
      </div>
      <ul v-if="sources.length" class="ui-file-list">
        <li v-for="source in sources" :key="source.path" class="ui-file">
          <span class="ui-icon" :class="{ error: !!source.error }">
            <FIcon
              :name="
                source.error
                  ? 'CircleAlert'
                  : source.kind === 'egb'
                    ? 'FileBox'
                    : 'Package'
              "
              :size="17"
              aria-label=""
            />
          </span>
          <div class="ui-file-copy">
            <strong>{{ source.name }}</strong>
            <small v-if="source.error" class="ui-error">{{
              reason(source.error)
            }}</small>
            <small v-else-if="source.sha256"
              >{{ formatOf(source.kind) }} ·
              {{ formatCodeSize(source.size) }}</small
            >
            <small v-else>{{ t("distribution.convertScanning") }}</small>
            <code>{{ source.path }}</code>
          </div>
          <button
            type="button"
            class="ui-btn ghost sm"
            :disabled="building"
            :aria-label="
              t('distribution.convertRemoveSource', { name: source.name })
            "
            @click="remove(source.path)"
          >
            <FIcon name="X" :size="14" aria-label="" />{{
              t("distribution.remove")
            }}
          </button>
        </li>
      </ul>
      <p v-else class="ui-hint">{{ t("distribution.dropHintConvertEmpty") }}</p>
      <p v-if="carriesSaves" class="convert-save-note">
        <FIcon name="Info" :size="15" aria-label="" />
        <span>{{ t("distribution.convertSaveNotice") }}</span>
      </p>
    </section>

    <section
      class="ui-subsection"
      :aria-label="t('distribution.convertMetaTitle')"
    >
      <div class="ui-subsection-head">
        <div>
          <h3>{{ t("distribution.convertMetaTitle") }}</h3>
          <p>{{ t("distribution.convertMetaHint") }}</p>
        </div>
      </div>
      <div class="ui-form-grid">
        <label class="ui-field ui-span-6" :for="ids.nameZh">
          <span class="ui-label">{{ t("distribution.convertNameZh") }}</span>
          <input
            :id="ids.nameZh"
            v-model="meta.nameZh"
            class="ui-input"
            type="text"
            autocomplete="off"
            :aria-invalid="!!issues.name"
          />
        </label>
        <label class="ui-field ui-span-6" :for="ids.nameEn">
          <span class="ui-label">{{ t("distribution.convertNameEn") }}</span>
          <input
            :id="ids.nameEn"
            v-model="meta.nameEn"
            class="ui-input"
            type="text"
            autocomplete="off"
            :aria-invalid="!!issues.name"
            :aria-describedby="issues.name ? 'convert-name-issue' : undefined"
          />
        </label>
        <p
          v-if="issues.name"
          id="convert-name-issue"
          class="ui-error"
          role="alert"
        >
          {{ t(issues.name) }}
        </p>

        <div class="ui-field ui-span-6">
          <label class="ui-label" :for="ids.id">{{
            t("distribution.convertId")
          }}</label>
          <input
            :id="ids.id"
            v-model="meta.id"
            class="ui-input"
            type="text"
            autocomplete="off"
            spellcheck="false"
            :aria-invalid="!!issues.id"
            :aria-describedby="
              issues.id ? 'convert-id-issue' : 'convert-id-hint'
            "
            @input="meta.idTouched = true"
          />
          <p
            :id="issues.id ? 'convert-id-issue' : 'convert-id-hint'"
            :class="issues.id ? 'ui-error' : 'ui-hint'"
          >
            {{ t(issues.id || "distribution.convertIdHint") }}
          </p>
        </div>

        <label class="ui-field ui-span-3" :for="ids.version">
          <span class="ui-label">{{ t("distribution.convertVersion") }}</span>
          <input
            :id="ids.version"
            v-model="meta.version"
            class="ui-input"
            type="text"
            autocomplete="off"
            spellcheck="false"
            :aria-invalid="!!issues.version"
          />
          <p v-if="issues.version" class="ui-error" role="alert">
            {{ t(issues.version) }}
          </p>
        </label>

        <label class="ui-field ui-span-3">
          <span class="ui-label">{{ t("distribution.convertKind") }}</span>
          <FSelect v-model="meta.kind" :options="kindOptions" />
        </label>

        <div class="ui-field">
          <label class="ui-label" :for="ids.author">{{
            t("distribution.convertAuthor")
          }}</label>
          <input
            :id="ids.author"
            v-model="meta.author"
            class="ui-input"
            type="text"
            autocomplete="off"
            :aria-describedby="'convert-author-hint'"
          />
          <p id="convert-author-hint" class="ui-hint">
            {{ t("distribution.convertAuthorHint") }}
          </p>
        </div>

        <label class="ui-field ui-span-6" :for="ids.descZh">
          <span class="ui-label">{{ t("distribution.convertDescZh") }}</span>
          <textarea
            :id="ids.descZh"
            v-model="meta.descZh"
            class="ui-textarea"
            rows="4"
          ></textarea>
        </label>
        <label class="ui-field ui-span-6" :for="ids.descEn">
          <span class="ui-label">{{ t("distribution.convertDescEn") }}</span>
          <textarea
            :id="ids.descEn"
            v-model="meta.descEn"
            class="ui-textarea"
            rows="4"
          ></textarea>
        </label>
      </div>
    </section>

    <section class="ui-subsection" :aria-label="t('distribution.artworkTitle')">
      <div class="ui-subsection-head">
        <div>
          <h3>{{ t("distribution.artworkTitle") }}</h3>
          <p>{{ t("distribution.convertArtworkHint") }}</p>
        </div>
      </div>
      <ModArtworkEditor
        v-model="artwork"
        :previews="previews"
        :disabled="building"
        @upload="upload"
      />
    </section>

    <p v-if="result" class="convert-result" role="status">
      <FIcon name="CircleCheck" :size="16" aria-label="" />
      <span>{{
        t("distribution.convertDone", {
          name: result.path.split(/[\\/]/).pop() ?? result.path,
          count: result.fileCount,
        })
      }}</span>
      <code>{{ result.path }}</code>
    </p>

    <div class="convert-foot">
      <div class="ui-field output-field">
        <label class="ui-label" :for="ids.output">{{
          t("distribution.convertOutput")
        }}</label>
        <div class="ui-input-group">
          <input
            :id="ids.output"
            v-model="meta.destination"
            class="ui-input"
            type="text"
            spellcheck="false"
            :placeholder="defaultOutput"
          />
          <button type="button" class="ui-btn" @click="pickOutput">
            <FIcon name="FolderOpen" :size="14" aria-label="" />{{
              t("distribution.convertChooseOutput")
            }}
          </button>
        </div>
        <p class="ui-hint">{{ t("distribution.convertOutputHint") }}</p>
      </div>
      <button
        type="button"
        class="ui-btn primary convert-submit"
        :disabled="!canBuild"
        :aria-busy="building"
        @click="submit"
      >
        <FIcon
          :name="building ? 'Loader2' : 'Package'"
          :size="15"
          aria-label=""
        />
        {{
          t(
            building
              ? "distribution.convertSubmitting"
              : "distribution.convertSubmit",
          )
        }}
      </button>
    </div>
  </div>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.convert-save-note {
  align-items: start;
  background: color-mix(in srgb, var(--info) 9%, transparent);
  border: 1px solid color-mix(in srgb, var(--info) 30%, transparent);
  border-radius: var(--radius-md);
  color: var(--foreground);
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  line-height: 1.5;
  margin: 0;
  padding: var(--space-md) var(--space-lg);
}
.convert-save-note > svg {
  color: var(--info);
  flex-shrink: 0;
  margin-top: 2px;
}
.convert-result {
  align-items: center;
  background: color-mix(in srgb, var(--success) 10%, transparent);
  border: 1px solid color-mix(in srgb, var(--success) 35%, transparent);
  border-radius: var(--radius-md);
  color: var(--success);
  display: flex;
  flex-wrap: wrap;
  font-size: var(--text-caption);
  gap: var(--space-sm) var(--space-md);
  margin: 0;
  padding: var(--space-md) var(--space-lg);
}
.convert-result code {
  color: var(--foreground);
  flex-basis: 100%;
  font-size: var(--text-caption);
  overflow-wrap: anywhere;
  padding-inline-start: var(--space-2xl);
}
.convert-foot {
  align-items: flex-start;
  border-top: 1px solid var(--border);
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-lg) var(--space-xl);
  justify-content: space-between;
  padding-top: var(--space-xl);
}
.output-field {
  flex: 1 1 420px;
}
.convert-submit {
  flex-shrink: 0;
  min-height: 38px;
}
</style>
