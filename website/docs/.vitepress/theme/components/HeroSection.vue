<script setup lang="ts">
import { ArrowDown, ArrowUpRight, MessageCircle } from 'lucide-vue-next'
import EcosystemStack from './EcosystemStack.vue'
import { useLocale } from '../composables/useLocale'
const { t, link, english } = useLocale()
</script>

<template>
  <section class="ecosystem-hero wrap">
    <a class="ecosystem-kicker" :href="link('guide/quick-start')">
      <span class="status-dot" />OpenSCP / <strong>{{ t.quickStart }}</strong><ArrowUpRight :size="16"/>
    </a>
    <h1 v-if="english">A SimCity (2013)<br>Tooling Ecosystem</h1>
    <h1 v-else>模拟城市 2013<br>开源创作工具链</h1>
    <p class="ecosystem-intro">{{ english ? 'Create mods, build packages and play your city.' : '从制作模组、打包发布，到在城市里体验你的作品。' }}</p>
    <EcosystemStack />
    <div class="ecosystem-actions">
      <a class="button primary" href="#ecosystem">{{ english ? 'Explore the ecosystem' : '探索项目生态' }}<ArrowDown :size="16"/></a>
      <a class="button secondary" href="https://discord.gg/VuRDH8px2" target="_blank" rel="noopener noreferrer"><MessageCircle :size="16"/>{{ t.discord }}</a>
    </div>
  </section>
</template>
