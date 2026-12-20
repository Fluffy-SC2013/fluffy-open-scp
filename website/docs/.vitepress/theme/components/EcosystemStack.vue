<script setup lang="ts">
import { computed, shallowRef, onMounted, onUnmounted, watch } from 'vue'
import { useData } from 'vitepress'
import { Boxes, Building2, Code2, Layers3, Plus, Sunrise } from 'lucide-vue-next'
import { useLocale } from '../composables/useLocale'
import { colors, stackPainter } from '../composables/stack'

const { english } = useLocale()
const { isDark } = useData()
const active = shallowRef(0)
const canvas = shallowRef<HTMLCanvasElement | null>(null)
const icons = [Building2, Sunrise, Boxes, Code2, Layers3, Plus]
const layers = computed(() => english.value ? [
  ['OpenSCP', 'mod studio', 'Build buildings, filters, roads and maps for SimCity (2013).'],
  ['Dawn', 'game launcher', 'Manage game instances, mods, saves and playsets.'],
  ['Blender Asset Plugin', 'asset creation', 'The designated toolkit for modeling and texturing OpenSCP assets.'],
  ['Rust & Node SDK', 'infrastructure', 'Rust powers the resource tools. A Node SDK is planned for developers.'],
  ['scmod', 'distribution', 'Package .package mods and .egb saves for distribution.'],
  ['Community +', 'open source', 'Explore community projects including Simoder and OpenSC5.']
] : [
  ['OpenSCP', '模组开发', '用开发工作台制作建筑、画面滤镜、道路和地图。'],
  ['Dawn', '游戏启动器', '管理游戏实例、模组、存档和播放集。'],
  ['Blender 资产开发插件', '模型与贴图', 'OpenSCP 指定使用的建模与贴图制作工具。'],
  ['Rust & Node SDK', '基础设施', 'Rust 支撑游戏资源工具，面向开发者的 Node SDK 仍在规划中。'],
  ['scmod', '模组分发', '打包分发 .package 模组与 .egb 存档。'],
  ['Community +', '开源社区', '探索 Simoder、OpenSC5 等社区项目。']
])

const focused = shallowRef(false)
const hovered = shallowRef(false)
function select(i: number) {
  active.value = i
}

let cleanup = () => {}
onMounted(() => {
  const el = canvas.value!
  const context = el.getContext('2d')
  if (!context) return
  const paint = stackPainter(context)
  const motion = matchMedia('(prefers-reduced-motion: reduce)')
  const levels = colors.map((_, i) => Number(i === 0))
  let frame = 0
  let visible = false
  let previous = 0
  let elapsed = 0
  function draw(now: number) {
    const dt = Math.min(64, now - previous)
    previous = now
    if (!focused.value && !hovered.value && !motion.matches) {
      elapsed += dt
      if (elapsed > 2550) {
        elapsed = 0
        active.value = (active.value + 1) % levels.length
      }
    }
    levels.forEach((level, i) => {
      const target = Number(active.value === i)
      levels[i] = motion.matches || Math.abs(level - target) < .002
        ? target : level + (target - level) * (1 - Math.exp(-dt / 125))
    })
    paint(active.value, levels, isDark.value, motion.matches ? .65 : (now % 3000) / 3000)
    if (!motion.matches && visible && !document.hidden) frame = requestAnimationFrame(draw)
  }
  function refresh() {
    cancelAnimationFrame(frame)
    const scale = Math.min(devicePixelRatio, 2)
    el.width = Math.round(el.clientWidth * scale)
    el.height = Math.round(el.clientHeight * scale)
    draw(performance.now())
  }
  const observer = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting
    refresh()
  })
  observer.observe(el)
  const resize = new ResizeObserver(refresh)
  resize.observe(el)
  document.addEventListener('visibilitychange', refresh)
  motion.addEventListener('change', refresh)
  watch(isDark, refresh)
  watch(active, () => { if (motion.matches) refresh() })
  cleanup = () => {
    cancelAnimationFrame(frame)
    resize.disconnect()
    observer.disconnect()
    document.removeEventListener('visibilitychange', refresh)
    motion.removeEventListener('change', refresh)
  }
})
onUnmounted(() => cleanup())
</script>

<template>
  <div class="stack-explorer">
    <div class="stack-scene" @mouseleave="hovered = false">
      <canvas ref="canvas" aria-hidden="true" />
      <div class="stack-controls" role="group" :aria-label="english ? 'Explore ecosystem layers' : '探索生态层级'">
        <div v-for="([name, kind], i) in layers" :key="i" class="stack-row"
          :class="{ selected: active === i }" :style="{ '--tone': colors[i], top: (22 + i * 10) + '%' }">
          <button class="stack-label" :aria-pressed="active === i" @mouseenter="hovered = true; select(i)" @focus="focused = true; select(i)"
            @click="select(i)" @blur="focused = false">
            <component :is="icons[i]" :size="16" aria-hidden="true"/>{{ name }}
          </button>
          <span class="stack-wire" aria-hidden="true"><span>{{ kind }}</span></span>
        </div>
      </div>
    </div>
    <p class="stack-detail" :key="active">{{ layers[active][2] }}</p>
  </div>
</template>
