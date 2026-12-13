<script setup lang="ts">
import { onMounted, ref, useId } from "vue";
import { useI18n } from "vue-i18n";
import { canonicalTgi } from "./numericProject";
defineProps<{ busy: boolean }>();
const emit = defineEmits<{ close: []; create: [tgi: string, name: string] }>();
const { t } = useI18n();
const id = useId();
const dialog = ref<HTMLDialogElement>();
const input = ref<HTMLInputElement>();
const tgi = ref("");
const name = ref("");
onMounted(() => { dialog.value?.showModal(); input.value?.focus(); });
</script>

<template>
  <dialog ref="dialog" class="numeric-dialog" :aria-labelledby="`${id}-title`" @cancel.prevent="!busy && emit('close')">
    <form @submit.prevent="canonicalTgi(tgi) && emit('create', tgi, name)">
      <header><h2 :id="`${id}-title`">{{ t('numericStudio.add') }}</h2></header>
      <p :id="`${id}-help`">{{ t('numericStudio.tgiHelp') }}</p>
      <label :for="`${id}-tgi`">{{ t('numericStudio.tgi') }}</label>
      <input :id="`${id}-tgi`" ref="input" v-model="tgi" class="mono" :disabled="busy" :aria-describedby="`${id}-help`" :aria-invalid="Boolean(tgi && !canonicalTgi(tgi))" placeholder="00B1B104:41E1C000:72B5FD9C" required autocomplete="off" spellcheck="false" />
      <p v-if="tgi && !canonicalTgi(tgi)" class="numeric-error" role="status">{{ t('numericStudio.errors.tgi') }}</p>
      <label :for="`${id}-name`">{{ t('numericStudio.optionalName') }}</label>
      <input :id="`${id}-name`" v-model="name" :disabled="busy" maxlength="120" />
      <p class="numeric-muted">{{ t('numericStudio.availableMethod') }}</p>
      <slot />
      <footer><button type="button" :disabled="busy" @click="emit('close')">{{ t('numericStudio.cancel') }}</button><button type="submit" class="primary" :disabled="busy || !canonicalTgi(tgi)">{{ t(busy ? 'numericStudio.resolving' : 'numericStudio.resolve') }}</button></footer>
    </form>
  </dialog>
</template>

<style scoped>
/* Hallmark · pre-emit critique: P4 H4 E4 S5 R5 V4 · design.md */
.numeric-dialog { position: fixed; inset: 0; margin: auto; block-size: fit-content; inline-size: min(480px, calc(100vw - 24px)); max-block-size: calc(100dvh - 24px); overflow: auto; padding: var(--space-lg); color: var(--foreground); background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-md); }
.numeric-dialog::backdrop { background: var(--overlay, color-mix(in srgb, var(--background) 70%, transparent)); }
form { display: grid; gap: var(--space-md); }
h2 { margin: 0; font-size: var(--text-body); }
p { margin: 0; overflow-wrap: anywhere; }
label { font-weight: 500; }
footer { display: flex; justify-content: flex-end; gap: var(--space-sm); margin-block-start: var(--space-md); }
</style>
