<script setup lang="ts">
import { cva, type VariantProps } from 'class-variance-authority'
import { computed } from 'vue'
import { cn } from '@/lib/utils'

const buttonVariants = cva('inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-md text-sm font-medium transition-colors disabled:pointer-events-none disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', {
  variants: {
    variant: { default: 'bg-primary text-primary-foreground hover:opacity-90', secondary: 'bg-secondary text-secondary-foreground hover:bg-muted', outline: 'border border-border bg-background hover:bg-muted', ghost: 'hover:bg-muted', destructive: 'bg-destructive text-white hover:opacity-90' },
    size: { default: 'h-7 px-3 py-1', sm: 'h-6 rounded-md px-2 text-xs', lg: 'h-8 rounded-md px-4', icon: 'size-7' }
  },
  defaultVariants: { variant: 'default', size: 'default' }
})

interface Props {
  class?: string
  size?: VariantProps<typeof buttonVariants>['size']
  type?: 'button' | 'submit' | 'reset'
  variant?: VariantProps<typeof buttonVariants>['variant']
}
const props = withDefaults(defineProps<Props>(), { type: 'button' })
const classes = computed(() => cn(buttonVariants({ variant: props.variant, size: props.size }), props.class))
</script>

<template><button :type="props.type" :class="classes"><slot /></button></template>
