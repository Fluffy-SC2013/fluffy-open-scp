<script setup lang="ts">
import { withBase } from 'vitepress'
import { useLocale } from '../composables/useLocale'
const { english, link } = useLocale()
</script>
<template>
<section id="ecosystem" class="ecosystem-section wrap section">
  <div class="section-heading"><div><p class="eyebrow">OPENSCP +</p><h2>{{ english ? 'One ecosystem. More possibilities.' : '一整个生态，更多种可能。' }}</h2></div><p class="section-description">{{ english ? 'Tools for creators. Freedom for players. Open foundations for everyone.' : '为创作者提供工具，为玩家打开选择，为社区共建基础。' }}</p></div>
  <div class="platform-grid">
    <article class="platform-project"><div class="project-heading"><img :src="withBase('/images/logo.webp')" alt="" width="48" height="48"><h3>OpenSCP</h3><span class="mono">{{ english ? 'FOR DEVELOPERS' : '面向开发者' }}</span></div><p>{{ english ? 'A professional, full-stack asset development platform. Explore resources, author assets and build for SimCity (2013).' : '专业全栈资产开发平台。从资源解析、模型与材质，到资产创作与构建，探索城市引擎的每一层。' }}</p><a class="text-link" :href="link('about')">{{ english ? 'Explore OpenSCP' : '探索 OpenSCP' }} ↗</a><img class="project-screen" :src="withBase(`/images/openscp/mod-studio/mod-develop-tab/${english ? 'en' : 'zhcn'}.webp`)" :alt="english ? 'OpenSCP building scene and component workspace' : 'OpenSCP 建筑场景与组件工作区'"></article>
    <article class="platform-project"><div class="project-heading"><img :src="withBase('/images/dawn-logo.webp')" alt="" width="48" height="48"><h3>Dawn</h3><span class="mono">{{ english ? 'FOR PLAYERS' : '面向玩家' }}</span></div><p>{{ english ? 'A third-party launcher for personal users. Bring your game, mods and saves into one place, and make room for your next city.' : '面向个人用户的第三方启动器。将游戏、模组与存档连接在一起，让每一次走进城市都更从容。' }}</p><a class="text-link" :href="link('dawn')">{{ english ? 'Explore Dawn' : '探索 Dawn' }} ↗</a><img class="project-screen" :src="withBase(`/images/dawn/dashboard/${english ? 'en' : 'zhcn'}.webp`)" :alt="english ? 'Dawn launcher dashboard' : 'Dawn 启动器总览'"></article>
  </div>
  <div class="foundation-grid"><article><span class="mono">RUST / NODE SDK</span><h3>{{ english ? 'Build on open foundations.' : '在开放基础上继续构建。' }}</h3><p>{{ english ? 'Rust infrastructure for game resources and formats. Planned: an npm SDK sharing our rendering pipeline work.' : '用 Rust 构筑游戏资源与格式的基础设施。规划中的 npm SDK，将开放我们对游戏渲染管线的积累。' }}</p></article><article><span class="mono">SCMOD</span><h3>{{ english ? 'A shared language for mods.' : '让模组拥有共同语言。' }}</h3><p>{{ english ? 'Planned: unified .package and .egb management, dependency detection and compatibility checks.' : '规划中：统一管理 .package 与 .egb，提供依赖检测、兼容性检测，让模组与存档有序协作。' }}</p></article><article><span class="mono">COMMUNITY +</span><h3>{{ english ? 'Created together, in the open.' : '与社区一起，持续生长。' }}</h3><p>{{ english ? 'Simoder, OpenSC5 and community projects extend what is possible. OpenSCP plugin support is planned.' : 'Simoder、OpenSC5 系列与社区项目一起拓展可能。OpenSCP 也计划支持插件扩展，让更多创意接入工具链。' }}</p></article></div>
</section>
</template>
