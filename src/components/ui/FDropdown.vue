<script setup lang="ts">
import { computed, useTemplateRef } from 'vue'
import { floatingTeleportTarget, useFloatingMenu } from '@/composables/useFloatingMenu'
import { usePanelEnter } from '@/lib/motion/panelEnter'

interface Props { width?: number }
const props = withDefaults(defineProps<Props>(), { width: 190 })
const open = defineModel<boolean>('open', { default: false })
const anchor = useTemplateRef<HTMLElement>('anchor')
const panel = useTemplateRef<HTMLElement>('panel')
const { panelStyle } = useFloatingMenu(open, anchor, panel, props.width)
usePanelEnter(open, panel)
// 在 Reka 模态对话框内时挂到对话框元素上，避免落到遮罩之下或触发外部点击关闭。
const teleportTarget = computed(() => (open.value ? floatingTeleportTarget(anchor.value) : 'body'))
</script>

<template><span ref="anchor" class="f-dropdown-anchor" @click="open = !open"><slot name="trigger" /></span><Teleport :to="teleportTarget"><div v-if="open" ref="panel" class="f-dropdown-panel" :style="[panelStyle, { width: `${props.width}px` }]" role="menu"><slot /></div></Teleport></template>

<style scoped>
.f-dropdown-anchor{display:inline-flex}.f-dropdown-panel{background:var(--surface-elevated);border:1px solid var(--border);border-radius:var(--radius-md);box-shadow:var(--shadow-md);padding: 5px;position:fixed;transform-origin:top left;z-index:90}.f-dropdown-panel :slotted(button){align-items:center;background:transparent;border:0;border-radius:var(--radius-sm);color:var(--foreground);cursor:pointer;display:flex;font-size: var(--text-caption);gap: 9px;padding: var(--space-md) 9px;text-align:start;width:100%}.f-dropdown-panel :slotted(button:hover){background:var(--surface-hover)}.f-dropdown-panel :slotted(button.danger){color:var(--danger)}.f-dropdown-panel :slotted(button.danger:hover){background:color-mix(in srgb,var(--danger) 10%,transparent)}.f-dropdown-panel :slotted(button svg){fill:none;height:15px;stroke:currentColor;stroke-linecap:round;stroke-linejoin:round;stroke-width:1.7;width:15px}
</style>
