<script setup lang="ts">
import { onMounted } from 'vue'
import { RouterView } from 'vue-router'
import { MotionConfig } from 'motion-v'
import { motionSpring } from '@/lib/motion/presets'
import FToastHost from '@/components/ui/FToastHost.vue'
import { useBuildActivityStore } from '@/stores/buildActivity'
import { useRoute } from 'vue-router'
import { isTauri } from '@tauri-apps/api/core'
import WindowTitlebar from '@/components/layout/WindowTitlebar.vue'
const route = useRoute()
const desktop = isTauri()


onMounted(() => {
  void useBuildActivityStore().startListening()
})
</script>

<template>
  <MotionConfig reduced-motion="user" :transition="motionSpring">
    <WindowTitlebar v-if="desktop && route.meta.standalone" class="standalone-window-titlebar" />
    <RouterView />
    <FToastHost />
  </MotionConfig>
</template>
<style scoped>
.standalone-window-titlebar { position: fixed; inset: 0 0 auto; z-index: 100; }
</style>
