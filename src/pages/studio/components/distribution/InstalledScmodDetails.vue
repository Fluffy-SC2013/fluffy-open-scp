<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { InstalledScmod } from "@/api/distribution";
import { formatCodeSize } from "../code-support";
import FIcon from "@/components/extensions/FIcon.vue";
const props = defineProps<{ mod: InstalledScmod }>();
const { t, locale } = useI18n();
const name = computed(
  () =>
    props.mod.manifest?.name[locale.value] ??
    props.mod.manifest?.name["en-US"] ??
    Object.values(props.mod.manifest?.name ?? {})[0] ??
    props.mod.id,
);
const installedAt = computed(() => {
  const timestamp = props.mod.installedAt
    ? Date.parse(props.mod.installedAt)
    : NaN;
  return Number.isFinite(timestamp)
    ? new Intl.DateTimeFormat(locale.value, {
        dateStyle: "medium",
        timeStyle: "short",
      }).format(timestamp)
    : t("distribution.unknown");
});
</script>
<template>
  <section class="mod-details" :aria-label="t('distribution.modDetails')">
    <h4>
      {{ name }}
      <span>{{
        mod.manifest?.version
          ? `v${mod.manifest.version}`
          : t("distribution.unknownVersion")
      }}</span>
    </h4>
    <p v-if="!mod.manifest" class="file-heading">
      {{ t("distribution.legacyMetadata") }}
    </p>
    <dl>
      <dt>{{ t("distribution.modId") }}</dt>
      <dd>
        <code>{{ mod.id }}</code>
      </dd>
      <dt>{{ t("distribution.authors") }}</dt>
      <dd>
        {{
          mod.manifest?.authors?.map((author) => author.name).join(", ") ||
          t("distribution.unknown")
        }}
      </dd>
      <dt>{{ t("distribution.installedAt") }}</dt>
      <dd>{{ installedAt }}</dd>
      <dt>{{ t("distribution.directoryLabel") }}</dt>
      <dd>{{ mod.directory }}</dd>
      <template v-if="mod.sourceArchive"
        ><dt>{{ t("distribution.sourceArchive") }}</dt>
        <dd>{{ mod.sourceArchive }}</dd></template
      >
      <dt>{{ t("distribution.archiveHash") }}</dt>
      <dd>
        <code>{{ mod.archiveSha256 || t("distribution.unknown") }}</code>
      </dd>
      <template v-if="mod.manifest"
        ><dt>{{ t("distribution.declaredGameBuilds") }}</dt>
        <dd>{{ mod.manifest.runtime.game.build_ids.join(", ") }}</dd></template
      >
      <template v-if="mod.manifest?.runtime.requires.length"
        ><dt>{{ t("distribution.dependencies") }}</dt>
        <dd>
          <div
            v-for="dependency in mod.manifest.runtime.requires"
            :key="dependency.id"
          >
            <code>{{ dependency.id }} {{ dependency.version }}</code>
          </div>
        </dd></template
      >
    </dl>
    <p class="file-heading">
      {{ t("distribution.installedFiles", { count: mod.files.length }) }}
    </p>
    <ul class="file-list">
      <li v-for="file in mod.files" :key="file.name">
        <div class="file-line">
          <FIcon name="Package" :size="14" aria-label="" /><span>{{
            file.name
          }}</span
          ><small :class="{ missing: !file.present }">{{
            t(
              file.present
                ? "distribution.filePresent"
                : "distribution.fileMissing",
            )
          }}</small>
        </div>
        <small
          >{{ formatCodeSize(file.size) }} ·
          {{ t("distribution.installedFileHash") }}</small
        ><code>{{ file.sha256 }}</code>
      </li>
    </ul>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.mod-details {
  min-width: 0;
  padding: var(--space-xl);
}
h4 {
  margin: 0 0 16px;
  font-size: var(--text-section);
  font-weight: 600;
  overflow-wrap: anywhere;
}
h4 span {
  margin-left: 8px;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-weight: 400;
}
dl {
  display: grid;
  grid-template-columns: 112px minmax(0, 1fr);
  gap: var(--space-md) var(--space-lg);
  font-size: var(--text-caption);
  line-height: 1.5;
}
dt {
  color: var(--muted-foreground);
}
dd {
  margin: 0;
  overflow-wrap: anywhere;
}
code {
  font-size: var(--text-caption);
  overflow-wrap: anywhere;
}
.file-heading {
  margin: 20px 0 10px;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.file-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: var(--space-md);
}
.file-list li {
  padding: var(--space-md);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: color-mix(in srgb, var(--background) 40%, transparent);
  display: grid;
  gap: 5px;
}
.file-line {
  display: flex;
  align-items: start;
  gap: 7px;
  font-size: var(--text-caption);
}
.file-line span {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
small {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.file-line small {
  white-space: nowrap;
  color: var(--success);
}
.file-line .missing {
  color: var(--danger);
}
@media (max-width: 640px) {
  dl {
    grid-template-columns: 1fr;
    gap: var(--space-xs);
  }
  dd {
    margin-bottom: 8px;
  }
}
</style>
