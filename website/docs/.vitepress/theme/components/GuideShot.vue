<script setup lang="ts">
import { withBase } from 'vitepress'
import { Maximize2 } from 'lucide-vue-next'
import { useLocale } from '../composables/useLocale'

defineProps<{ src: string; alt: string }>()
const { english } = useLocale()
</script>

<template>
  <figure class="guide-shot">
    <a :href="withBase(src)" target="_blank" rel="noopener">
      <img :src="withBase(src)" :alt="alt" width="1707" height="960" loading="lazy">
      <span><Maximize2 :size="14" aria-hidden="true" />{{ english ? 'Full size' : '查看原图' }}</span>
    </a>
    <figcaption><slot /></figcaption>
  </figure>
</template>

<style scoped>
.guide-shot { margin-block: 24px; }
.guide-shot a { display: block; position: relative; }
.guide-shot span {
  position: absolute;
  bottom: 10px;
  right: 10px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 9px;
  background: var(--color-paper);
  color: var(--color-ink);
  border: 1px solid var(--color-line);
  border-radius: 6px;
  font-size: 12px;
}
.guide-shot a:hover span { color: var(--color-cobalt); }
figcaption {
  margin-top: 12px;
  padding-inline-start: 12px;
  border-inline-start: 2px solid var(--color-cobalt);
  color: var(--color-muted);
  font-size: 13px;
}
</style>
