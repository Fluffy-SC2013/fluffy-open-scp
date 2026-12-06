<script setup lang="ts">
import FSpinner from '@/components/ui/FSpinner.vue'

interface Props {
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger'
  size?: 'sm'
  loading?: boolean
  disabled?: boolean
  type?: 'button' | 'submit' | 'reset'
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'primary',
  type: 'button'
})
</script>

<template>
  <button class="f-button" :class="[`f-button-${props.variant}`, { 'f-button-sm': props.size === 'sm' }]" :type="props.type" :disabled="props.disabled || props.loading">
    <FSpinner v-if="props.loading" size="sm" />
    <slot />
  </button>
</template>

<style scoped>
.f-button{align-items:center;border:1px solid transparent;border-radius:var(--radius-md);cursor:pointer;display:inline-flex;font-size: var(--text-body);font-weight: 600;gap: var(--space-md);justify-content:center;min-height:var(--control-height);padding: 0 13px;transition:background-color 140ms ease,border-color 140ms ease,color 140ms ease}.f-button:disabled{cursor:not-allowed;opacity:.55}.f-button-primary{background:var(--primary);color:var(--primary-foreground)}.f-button-primary:hover:not(:disabled){background:var(--primary-hover)}.f-button-secondary{background:var(--surface);border-color:var(--border);color:var(--foreground)}.f-button-secondary:hover:not(:disabled){background:var(--surface-hover)}.f-button-ghost{background:transparent;color:var(--muted-foreground)}.f-button-ghost:hover:not(:disabled){background:var(--surface-hover);color:var(--foreground)}.f-button-danger{background:var(--danger);color:var(--primary-foreground)}
.f-button-sm {
  min-height: 28px;
  padding: var(--space-2xs) var(--space-md);
  gap: 5px;
  border-radius: var(--radius-sm);
  font-size: var(--text-caption);
  font-weight: 600;
  line-height: 1.25;
}
</style>
