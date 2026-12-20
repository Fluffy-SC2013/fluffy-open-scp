<script setup lang="ts">
import { ArrowRight, ArrowUpRight, MessageCircle } from 'lucide-vue-next'
import EcosystemStack from './EcosystemStack.vue'
import { useLocale } from '../composables/useLocale'
const { t, link, english } = useLocale()
</script>
<template>
  <section class="ecosystem-hero wrap">
    <p class="ecosystem-kicker"><span class="status-dot"/>{{ english ? 'OPEN SOURCE · BUILT FOR SIMCITY (2013)' : '开源共建 · 为模拟城市 (2013) 而造' }}</p>
    <h1>A SimCity (2013)<br><span>Tooling Projects</span><sup>+</sup></h1>
    <p class="ecosystem-intro">{{ english ? 'From creating assets to playing your city. One open ecosystem, every layer connected.' : '从创造资产，到走进城市。让应用、工具链与社区，连接成一个开放的生态。' }}</p>
    <div class="ecosystem-actions"><a class="button primary" href="#ecosystem">{{ english ? 'Explore the ecosystem' : '探索项目生态' }}<ArrowRight :size="17"/></a><a class="button secondary" :href="link('guide/quick-start')">{{ t.quickStart }}<ArrowUpRight :size="17"/></a></div>
    <EcosystemStack />
    <p class="ecosystem-signature">{{ english ? 'A complete SimCity (2013) development toolchain. Built together, in the open.' : '模拟城市 2013 开发工具链。与社区一起，让创作的可能性不断延伸。' }}</p>
    <a class="text-link ecosystem-discord" href="https://discord.gg/VuRDH8px2" target="_blank" rel="noopener noreferrer"><MessageCircle :size="16"/>{{ t.discord }}<ArrowUpRight :size="15"/></a>
  </section>
</template>
