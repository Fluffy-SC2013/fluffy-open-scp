<script setup lang="ts">
import { onMounted, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import { isTauri } from "@/api";
import { directoryError } from "@/lib/directoryError";
import { useGameDirectory } from "./useGameDirectory";

const emit = defineEmits<{ ready: [ready: boolean]; busy: [busy: boolean]; saved: [] }>();
const { t } = useI18n();
const { context, candidates, busy, error, scanFailed, saved, refresh, select, choose } = useGameDirectory();
const manualPath = shallowRef("");
watch(() => context.value.ready, value => emit("ready", value), { immediate: true });
watch(busy, value => emit("busy", value), { immediate: true });
watch(saved, value => { if (value) emit("saved"); });
watch(() => context.value.path, value => { manualPath.value = value; });
onMounted(refresh);
</script>

<template>
  <section class="data-setup" :aria-label="t('studioSetup.data.title')" :aria-busy="busy">
    <header>
      <h2>{{ t('studioSetup.data.title') }}</h2>
      <p>{{ t('studioSetup.data.description') }}</p>
      <p class="hint">{{ t('studioSetup.data.example') }}</p>
    </header>
    <div class="current" role="status">
      <strong>{{ t(context.ready ? 'studioSetup.data.ready' : 'studioSetup.data.missing') }}</strong>
      <code v-if="context.path" class="path">{{ context.path }}</code>
      <span v-if="context.path && !context.ready">{{ t('studioSetup.data.invalidCurrent') }}</span>
    </div>
    <p v-if="saved" class="success" role="status">{{ t('studioSetup.data.saved') }}</p>
    <details v-if="context.ready" class="alternatives">
      <summary>{{ t('studioSetup.data.change') }}</summary>
      <p class="hint">{{ t('studioSetup.data.instanceHint') }}</p>
      <div class="buttons">
        <button type="button" :disabled="busy || !isTauri()" @click="choose(t('onboarding.pickTitle'))">
          {{ t('onboarding.pick') }}
        </button>
        <button type="button" :disabled="busy || !isTauri()" @click="refresh">{{ t('studioSetup.data.scan') }}</button>
      </div>
      <ul class="candidates">
        <li v-for="candidate in candidates" :key="candidate.path">
          <code>{{ candidate.path }}</code>
          <button type="button" :disabled="busy" @click="select(candidate.path)">{{ t('studioSetup.data.use') }}</button>
        </li>
      </ul>
    </details>
    <template v-else>
      <p>{{ t('studioSetup.data.discovery') }}</p>
      <ul class="candidates">
        <li v-for="candidate in candidates" :key="candidate.path">
          <code>{{ candidate.path }}</code>
          <button type="button" :disabled="busy" @click="select(candidate.path)">{{ t('studioSetup.data.use') }}</button>
        </li>
      </ul>
      <p v-if="!busy && !candidates.length" class="hint">{{ t('studioSetup.data.noCandidates') }}</p>
      <div class="buttons">
        <button class="pick" type="button" :disabled="busy || !isTauri()" @click="choose(t('onboarding.pickTitle'))">
          <FIcon name="FolderOpen" :size="16" aria-label="" />{{ t('onboarding.pick') }}
        </button>
        <button type="button" :disabled="busy || !isTauri()" @click="refresh">{{ t('studioSetup.data.scan') }}</button>
      </div>
    </template>
    <p v-if="busy" role="status">{{ t('common.loading') }}</p>
    <p v-if="scanFailed" class="hint" role="status">{{ t('studioSetup.data.scanFailed') }}</p>
    <p v-if="error" class="error" role="alert">{{ directoryError(error) }}</p>
    <details class="manual">
      <summary>{{ t('studioSetup.data.manual') }}</summary>
      <form @submit.prevent="select(manualPath)">
        <label>{{ t('settings.gameDirectoryLabel') }}
          <input v-model="manualPath" :placeholder="t('settings.gameDirectoryPlaceholder')" autocomplete="off" :disabled="busy" />
        </label>
        <button type="submit" :disabled="busy || !manualPath.trim() || !isTauri()">{{ t('studioSetup.data.validate') }}</button>
      </form>
    </details>
    <p class="hint">{{ t('studioSetup.data.saveHint') }}</p>
  </section>
</template>

<style scoped>
.data-setup, .data-setup header, .current, .candidates, .manual form, .manual label { display: grid; gap: var(--space-sm); min-inline-size: 0; }
.data-setup { gap: var(--space-md); }
.data-setup h2 { margin: 0; font-size: var(--text-section); }
.data-setup p { margin: 0; font-size: var(--text-body); }
.data-setup .hint { color: var(--muted-foreground); font-size: var(--text-caption); }
.current { padding: var(--space-md); background: var(--surface-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); }
.data-setup code { overflow-wrap: anywhere; white-space: normal; font-size: var(--text-caption); }
.buttons, .candidates li { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); }
.candidates { list-style: none; padding: 0; margin: 0; }
.candidates li { justify-content: space-between; padding-block: var(--space-sm); }
.candidates code { flex: 1 1 220px; }
.data-setup button { display: inline-flex; align-items: center; justify-content: center; gap: var(--space-sm); min-block-size: 36px; padding: var(--space-sm) var(--space-md); border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-elevated); color: var(--foreground); font: inherit; cursor: pointer; }
.data-setup button:disabled { opacity: .55; cursor: default; }
.data-setup summary { cursor: pointer; padding-block: var(--space-sm); }
.data-setup input { inline-size: 100%; min-inline-size: 0; background: var(--surface-elevated); color: var(--foreground); border: 1px solid var(--border); border-radius: var(--radius-sm); min-block-size: 36px; padding: var(--space-sm); font: inherit; }
.error { color: var(--danger); overflow-wrap: anywhere; }
.success { color: var(--success); }
</style>
