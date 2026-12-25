<script setup lang="ts">
import { computed } from "vue";
import { useRoute } from "vue-router";
import { findExternalRoute } from "@/router/registry";
const route = useRoute();
const entry = computed(() => findExternalRoute(String(route.params.key)));
function openExternal() {
  if (entry.value)
    window.open(entry.value.url, "_blank", "noopener,noreferrer");
}
</script>
<template>
  <section class="page">
    <template v-if="entry"
      ><header>
        <div>
          <h1>{{ $t(entry.titleKey) }}</h1>
          <p>{{ $t("external.description") }}</p>
        </div>
        <button type="button" @click="openExternal">
          {{ $t("external.openNewTab") }}
        </button>
      </header>
      <iframe
        class="frame"
        :src="entry.url"
        :title="$t(entry.titleKey)"
        referrerpolicy="no-referrer"
        sandbox="allow-forms allow-popups allow-scripts"
    /></template>
    <article v-else class="empty">
      <h1>{{ $t("external.unavailable") }}</h1>
      <RouterLink to="/">{{ $t("notFound.action") }}</RouterLink>
    </article>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.page {
  display: grid;
  gap: var(--space-xl);
  min-height: calc(100vh - 220px);
}
header {
  align-items: flex-end;
  display: flex;
  gap: var(--space-xl);
  justify-content: space-between;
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
button,
.empty a {
  background: var(--primary);
  border: 0;
  border-radius: var(--radius-md);
  color: var(--primary-foreground);
  cursor: pointer;
  font-size: var(--text-body);
  font-weight: 600;
  padding: var(--space-md) 13px;
  text-decoration: none;
}
.frame {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  height: calc(100vh - 270px);
  min-height: 460px;
  width: 100%;
}
.empty {
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  display: flex;
  flex-direction: column;
  gap: var(--space-xl);
  justify-content: center;
}
@media (max-width: 620px) {
  header {
    align-items: stretch;
    flex-direction: column;
  }
  .frame {
    min-height: 400px;
  }
}
</style>
