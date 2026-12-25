<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import FButton from "@/components/ui/FButton.vue";
import FIcon from "@/components/extensions/FIcon.vue";
import type { DeviceLogin, GithubUser } from "@/api/github-feedback";
const props = defineProps<{ user?: GithubUser | null; configured: boolean; loading: boolean; starting: boolean; paused: boolean; flow?: DeviceLogin; busy: boolean }>();
const emit = defineEmits<{ login: []; cancel: []; retry: []; disconnect: []; open: [] }>();
const { t } = useI18n();
const copied = shallowRef(false);
watch(() => props.flow?.id, () => { copied.value = false; });
const canLogin = computed(() => props.configured && !props.loading && !props.starting && !props.busy);
async function copy() { if (!props.flow) return; try { await navigator.clipboard.writeText(props.flow.userCode); copied.value = true; } catch { copied.value = false; } }
</script>
<template>
  <section class="connection ui-card" :aria-label="t('githubFeedback.githubAccount')">
    <div class="connection-main"><FIcon name="CircleUserRound" :size="18" aria-label="" /><strong>{{ user ? `@${user.login}` : t('githubFeedback.notConnected') }}</strong><span class="connection-hint">{{ user ? t('githubFeedback.sessionHint') : t('githubFeedback.loginHint') }}</span>
      <FButton v-if="user" :disabled="busy" variant="secondary" @click="emit('disconnect')">{{ t('githubFeedback.disconnect') }}</FButton>
      <FButton v-else-if="!flow" :disabled="!canLogin" :loading="starting || loading" @click="emit('login')">{{ t('githubFeedback.signIn') }}</FButton>
    </div>
    <div v-if="flow" class="device-flow" role="status">
      <div class="device-instructions"><strong>{{ t('githubFeedback.enterCode') }}</strong><p>{{ t('githubFeedback.deviceHint') }}</p></div>
      <code class="user-code">{{ flow.userCode }}</code><FButton variant="secondary" @click="copy">{{ t(copied ? 'githubFeedback.copied' : 'githubFeedback.copyCode') }}</FButton>
      <FButton variant="secondary" @click="emit('open')">{{ t('githubFeedback.openAuthorization') }}</FButton>
      <FButton v-if="paused" variant="secondary" @click="emit('retry')">{{ t('common.retry') }}</FButton>
      <FButton variant="ghost" @click="emit('cancel')">{{ t('common.cancel') }}</FButton>
    </div>
    <p v-if="!configured && !loading" class="connection-unavailable">{{ t('githubFeedback.notConfigured') }}</p>
  </section>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.connection { padding: 12px; gap: 12px; }
.connection-main { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.connection-main strong { font-size: var(--text-body); font-weight: 600; }
.connection-hint { flex: 1; color: var(--muted-foreground); font-size: var(--text-caption); }
.device-flow { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; border-top: 1px solid var(--border); padding-top: 12px; }
.device-instructions { flex: 1 1 240px; font-size: var(--text-caption); }
.device-instructions p, .connection-unavailable { margin: 4px 0 0; color: var(--muted-foreground); font-size: var(--text-caption); }
.user-code { font: 600 18px var(--font-mono); letter-spacing: .08em; padding: 4px 8px; background: var(--background); border: 1px solid var(--border); border-radius: var(--radius-sm); user-select: all; }
</style>
