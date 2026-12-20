<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { withBase } from 'vitepress'
import { ArrowUpRight, Box, Building2, Map, Route, SlidersHorizontal, Sunrise } from 'lucide-vue-next'
import { useLocale } from '../composables/useLocale'
import { colors } from '../composables/stack'

const { english, link } = useLocale()
const current = ref(0)
const container = ref<HTMLElement>()
const projects = computed(() => {
  const lang = english.value ? 'en' : 'zhcn'
  return [
    { id: 'openscp', icon: Box, name: 'OpenSCP', path: 'about', image: 'openscp/mod-studio/' + lang,
      title: english.value ? 'One workspace for your mods.' : '在一个工作台里开发模组。',
      text: english.value ? 'Organize your projects, inspect game resources and follow each build from the first edit to the final package.' : '按项目管理素材和配置，查看游戏资源，追踪从第一次编辑到生成安装包的每次构建。' },
    { id: 'building', icon: Building2, name: english.value ? 'Buildings' : '建筑', image: 'openscp/mod-studio/mod-develop-tab/' + lang,
      title: english.value ? 'Give a model a job in the city.' : '让建筑在城市里运转。',
      text: english.value ? 'Lay out the lot, light the facade and set jobs and shifts for the people working inside.' : '为建筑铺设地面、布置灯光与贴花，再配置岗位、班次和服务。' },
    { id: 'filter', icon: SlidersHorizontal, name: english.value ? 'Filters' : '滤镜', image: 'quick-start/filter-' + lang,
      title: english.value ? 'Find the right light.' : '调出城市的色彩。',
      text: english.value ? 'Choose a base filter and compare exposure, contrast and color temperature against the original scene.' : '选取原版滤镜，调整曝光、对比度和色温，拖动分隔线与原图对比。' },
    { id: 'road', icon: Route, name: english.value ? 'Roads' : '道路', image: 'quick-start/road-' + lang,
      title: english.value ? 'Design a street, lane by lane.' : '从一条车道开始设计街道。',
      text: english.value ? 'Arrange lanes, sidewalks and trees in cross section. Preview the result before setting its cost and menu entry.' : '在横断面上排列车道、人行道与行道树，预览路面，再设置建造成本和菜单入口。' },
    { id: 'map', icon: Map, name: english.value ? 'Maps' : '地图', image: 'quick-start/map-' + lang,
      title: english.value ? 'Shape a new region.' : '从地形塑造一片新区域。',
      text: english.value ? 'Import a heightmap, place city boundaries and trace highways across the landscape.' : '导入高度图，划定城市边界，沿地形铺设连接城市的高速公路。' },
    { id: 'dawn', icon: Sunrise, name: 'Dawn', path: 'dawn', image: 'dawn/dashboard/' + lang,
      title: english.value ? 'Return to your city.' : '回到你的城市。',
      text: english.value ? 'Manage game instances, saves and mods. Keep a separate playset for each way you play.' : '管理游戏实例、存档与模组，为不同玩法保存各自的播放集。' }
  ]
})

let cleanup = () => {}
onMounted(() => {
  const rows = Array.from(container.value!.querySelectorAll('article'))
  const observer = new IntersectionObserver(entries => {
    for (const entry of entries) {
      if (entry.isIntersecting) current.value = rows.indexOf(entry.target as HTMLElement)
    }
  }, { rootMargin: '-40% 0px -50% 0px' })
  rows.forEach(row => observer.observe(row))
  cleanup = () => observer.disconnect()
})
onUnmounted(() => cleanup())
</script>

<template>
  <section id="ecosystem" class="showcase">
    <div class="wrap">
      <div class="showcase-heading">
        <p class="eyebrow">OPENSCP +</p>
        <h2>{{ english ? 'The ecosystem' : '项目生态' }}</h2>
        <p>{{ english ? 'Create with OpenSCP. Manage your game and mods with Dawn.' : '用 OpenSCP 创作，用 Dawn 管理游戏和模组。' }}</p>
      </div>
      <div ref="container" class="showcase-grid">
        <nav :aria-label="english ? 'Projects and mod types' : '项目和模组类型'">
          <a v-for="(project, i) in projects" :key="project.id" :href="'#' + project.id"
            :aria-current="current === i ? 'location' : undefined" :style="{ '--tone': colors[i] }">
            <component :is="project.icon" :size="22"/>{{ project.name }}
          </a>
        </nav>
        <div class="showcase-rows">
          <article v-for="(project, i) in projects" :id="project.id" :key="project.id"
            :class="{ viewing: current === i }" :style="{ '--tone': colors[i], '--next': colors[(i + 1) % projects.length] }">
            <div class="showcase-copy">
              <span class="mono">{{ project.name }}</span>
              <h3>{{ project.title }}</h3>
              <p>{{ project.text }}</p>
              <a :href="link(project.path || 'guide/quick-start#' + project.id)">
                {{ english ? 'Explore ' : '探索 ' }}{{ project.name }} <ArrowUpRight :size="16"/>
              </a>
            </div>
            <div class="showcase-art">
              <a :href="withBase('/images/' + project.image + '.webp')" target="_blank" rel="noopener">
                <img :src="withBase('/images/' + project.image + '.webp')" :alt="project.name + (english ? ' · Full size' : ' · 查看原图')" loading="lazy">
              </a>
            </div>
          </article>
        </div>
      </div>
    </div>
  </section>
</template>
