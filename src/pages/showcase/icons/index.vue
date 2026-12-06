<script setup lang="ts">
import FIcon from "@/components/extensions/FIcon.vue";
import { builtinIconNames } from "@/lib/icons";
const registeredIcons = ["calendar-days"];
const registerSample = `import { CalendarDays } from 'lucide-vue-next'
import { registerIcons } from '@/lib/icons'

registerIcons({ CalendarDays })`;
</script>
<template>
  <section class="page">
    <header>
      <p class="eyebrow">{{ $t("showcase.eyebrow") }}</p>
      <h1>{{ $t("showcase.iconsTitle") }}</h1>
      <p>{{ $t("showcase.iconsDescription") }}</p>
    </header>
    <div class="icon-grid">
      <article v-for="icon in builtinIconNames" :key="icon" class="icon-card">
        <FIcon :name="icon" color="var(--primary)" :size="22" /><span>{{
          icon
        }}</span>
      </article>
    </div>
    <article class="panel">
      <h2>{{ $t("showcase.registeredIconsTitle") }}</h2>
      <p>{{ $t("showcase.registeredIconsDescription") }}</p>
      <div class="icon-grid registered">
        <article v-for="icon in registeredIcons" :key="icon" class="icon-card">
          <FIcon :name="icon" color="var(--primary)" :size="22" /><span>{{
            icon
          }}</span>
        </article>
      </div>
      <pre class="code-hint">{{ registerSample }}</pre>
    </article>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.page {
  display: grid;
  gap: var(--space-2xl);
}
.eyebrow {
  color: var(--primary);
  font-size: var(--text-caption);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0 0 10px;
  text-transform: uppercase;
}
h1 {
  font-size: var(--text-title);
  letter-spacing: -0.045em;
  margin: 0;
}
header p:not(.eyebrow) {
  color: var(--muted-foreground);
  font-size: var(--text-body);
  margin: 10px 0 0;
}
.icon-grid {
  display: grid;
  gap: var(--space-md);
  grid-template-columns: repeat(auto-fill, minmax(88px, 1fr));
}
.icon-card {
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  color: var(--muted-foreground);
  display: grid;
  gap: var(--space-md);
  justify-items: center;
  padding: var(--space-lg);
}
.icon-card span {
  font-family: ui-monospace, monospace;
  font-size: var(--text-caption);
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.panel {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
  display: grid;
  gap: var(--space-lg);
  padding: var(--space-xl);
}
.panel h2 {
  font-size: var(--text-body);
  margin: 0;
}
.panel p {
  color: var(--muted-foreground);
  font-size: var(--text-body);
  margin: 0;
}
.registered {
  max-width: 440px;
}
.code-hint {
  background: var(--surface-hover);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  font-family: ui-monospace, monospace;
  font-size: var(--text-caption);
  line-height: 1.6;
  margin: 0;
  overflow: auto;
  padding: var(--space-lg);
}
@media (max-width: 600px) {
  .icon-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
</style>
