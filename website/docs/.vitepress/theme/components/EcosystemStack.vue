<script setup lang="ts">
import { computed, shallowRef, onMounted, onUnmounted, watch } from 'vue'
import { useLocale } from '../composables/useLocale'
const { english } = useLocale()
const active = shallowRef(0)
const canvas = shallowRef<HTMLCanvasElement | null>(null)
const layers = computed(() => english.value ? [
  { name: 'OpenSCP & Dawn', kind: 'APPLICATIONS', detail: 'Professional asset development for creators. A personal third-party launcher for players.' },
  { name: 'Blender Asset Plugin', kind: 'ASSET DEVELOPMENT', detail: 'The designated modeling and texturing toolkit for OpenSCP asset development.' },
  { name: 'Rust & Node SDK', kind: 'INFRASTRUCTURE', detail: 'Rust powers the foundations. A planned npm SDK will open our game rendering pipeline research to more developers.' },
  { name: 'scmod', kind: 'UNIFIED FORMAT', detail: 'A planned common format for .package mods and .egb saves, with unified management, dependency and compatibility checks.' },
  { name: 'Community +', kind: 'OPEN ECOSYSTEM', detail: 'Simoder, OpenSC5 and the wider open-source community. Future OpenSCP plugin extensions keep the ecosystem growing.' }
] : [
  { name: 'OpenSCP & Dawn', kind: '应用平台', detail: 'OpenSCP 面向开发者，提供专业全栈资产开发工具；Dawn 面向个人用户，提供第三方游戏启动器。' },
  { name: 'Blender 资产开发插件', kind: '模型与贴图开发', detail: 'OpenSCP 指定使用的模型与贴图开发套件，将 Blender 资产制作接入 OpenSCP 开发工作流。' },
  { name: 'Rust & Node SDK', kind: '底层基础设施', detail: 'Rust 承载底层基础设施。Node SDK 规划中：将游戏渲染管线的研究积累开放为可通过 npm 安装的 SDK。' },
  { name: 'scmod', kind: '统一 MOD 格式', detail: '规划统一 .package 模组与 .egb 存档的管理方式，让依赖检测、兼容性检测成为现代模组生态的共同能力。' },
  { name: 'Community +', kind: '社区开源生态', detail: '连接 Simoder、OpenSC5 系列与社区开源项目，以及未来计划支持的 OpenSCP 插件扩展。' }
])
let cleanup = () => {}
onMounted(() => {
  const el = canvas.value!
  const ctx = el.getContext('2d')
  if (!ctx) return
  const motion = matchMedia('(prefers-reduced-motion: reduce)')
  let frame = 0
  let visible = true
  let tick = 0
  const draw = () => {
    const width = el.clientWidth, height = el.clientHeight
    const dpr = Math.min(devicePixelRatio || 1, 2)
    if (el.width !== width*dpr || el.height !== height*dpr) { el.width = width*dpr; el.height = height*dpr }
    ctx.setTransform(dpr,0,0,dpr,0,0); ctx.clearRect(0,0,width,height)
    const styles = getComputedStyle(el)
    const ink = styles.getPropertyValue('--color-line').trim()
    const accent = styles.getPropertyValue('--color-cobalt').trim()
    const paper = styles.getPropertyValue('--color-paper').trim()
    const scale = Math.min(width / 700, height / 470)
    ctx.save(); ctx.translate(width/2, height*.22); ctx.scale(scale,scale)
    for (let i=layers.value.length-1;i>=0;i--) {
      const lift = i === active.value ? -13 : 0
      const y = i*57 + lift + (motion.matches ? 0 : Math.sin(tick/75+i*.5)*4)
      const diamond = (offset: number) => { ctx.beginPath(); ctx.moveTo(0,y-85+offset); ctx.lineTo(157,y+offset); ctx.quadraticCurveTo(165,y+5+offset,157,y+11+offset); ctx.lineTo(10,y+91+offset); ctx.quadraticCurveTo(0,y+97+offset,-10,y+91+offset); ctx.lineTo(-157,y+11+offset); ctx.quadraticCurveTo(-165,y+5+offset,-157,y+offset); ctx.closePath() }
      diamond(22); ctx.fillStyle = i === active.value ? accent : paper; ctx.fill(); ctx.strokeStyle = i === active.value ? accent : ink; ctx.lineWidth=1.3; ctx.stroke()
      diamond(0); ctx.fillStyle = paper; ctx.fill(); ctx.stroke()
      if (i===active.value) {
        ctx.save(); ctx.translate(0,y+4); ctx.scale(1,.55); ctx.rotate(-Math.PI/4)
        ctx.strokeStyle=accent; ctx.lineWidth=7; ctx.beginPath(); ctx.moveTo(-17,0);ctx.lineTo(17,0);ctx.moveTo(0,-17);ctx.lineTo(0,17);ctx.stroke();ctx.restore()
      }
    }
    ctx.restore();tick++
  }
  const loop = () => { draw(); if (!motion.matches && visible && !document.hidden) frame=requestAnimationFrame(loop) }
  const restart = () => { cancelAnimationFrame(frame); loop() }
  const observer = new IntersectionObserver(entries => { visible=entries[0].isIntersecting; restart() })
  observer.observe(el)
  const resize = new ResizeObserver(restart);resize.observe(el)
  document.addEventListener('visibilitychange',restart);motion.addEventListener('change',restart)
  const theme = new MutationObserver(restart);theme.observe(document.documentElement,{attributes:true,attributeFilter:['class']})
  const stop = watch(active,restart)
  restart()
  cleanup=()=>{cancelAnimationFrame(frame);observer.disconnect();resize.disconnect();theme.disconnect();stop();document.removeEventListener('visibilitychange',restart);motion.removeEventListener('change',restart)}
})
onUnmounted(()=>cleanup())
</script>
<template>
  <div class="stack-explorer">
    <div class="stack-scene">
      <canvas ref="canvas" aria-hidden="true" />
      <div class="stack-controls" :aria-label="english ? 'Explore ecosystem layers' : '探索生态层级'">
        <button v-for="(layer, i) in layers" :key="layer.name" :class="['stack-label', `stack-label-${i}`, { selected: active === i }]" :aria-pressed="active === i" @click="active = i"><span>{{ layer.kind }}</span><strong>{{ layer.name }}</strong><span class="stack-wire" aria-hidden="true"/></button>
      </div>
    </div>
    <div class="stack-detail" aria-live="polite"><span class="mono">{{ layers[active].kind }}</span><p>{{ layers[active].detail }}</p></div>
  </div>
</template>
