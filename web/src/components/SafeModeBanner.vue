<script setup lang="ts">
import { ref, watch } from 'vue';
import { exitSafeMode, safeModeActive, safeModeReason } from '../composables/useSafeMode';
import LibraryBackup from './settings/LibraryBackup.vue';

const folded = ref(false);
const backup = ref(false);
const saving = ref(false);
watch(safeModeActive, () => {
  folded.value = backup.value = saving.value = false;
});
function toggle() {
  if (saving.value) return;
  if (backup.value) backup.value = false;
  else folded.value = !folded.value;
}
</script>

<template>
  <aside v-if="safeModeActive" aria-label="安全模式" class="kd-safe-banner">
    <div class="safe-content">
      <div class="safe-head">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 2.5c2.5 1.8 5.2 2.7 8.1 3.3v6c0 4.2-3.6 7.8-8.1 9.7-4.5-1.9-8.1-5.5-8.1-9.7v-6C6.8 5.2 9.5 4.3 12 2.5Z"/>
          <path d="m8.5 11.7 2.3 2.4 4.8-5"/>
        </svg>
        <strong role="status">{{ backup ? '创建加密备份' : '安全模式已启用' }}</strong>
        <button class="safe-toggle" type="button" :aria-expanded="!folded" :disabled="saving" @click="toggle">
          {{ backup ? '关闭备份' : folded ? '展开' : '收起' }}
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="backup ? 'M6 6l12 12M18 6 6 18' : folded ? 'm6 9 6 6 6-6' : 'm6 15 6-6 6 6'"/></svg>
        </button>
      </div>
      <LibraryBackup v-if="backup" rescue @close="backup = false" @saving="saving = $event" />
      <template v-else-if="!folded">
        <p class="kd-safe-text"><template v-if="safeModeReason === 'interrupted'">连续三次启动未完成。</template>已暂停角色卡 HTML 和脚本，也已暂停酒馆插件。原设置已保留。</p>
        <div class="kd-safe-actions">
          <button class="safe-backup" type="button" @click="backup = true">备份资料</button>
          <button class="safe-exit" type="button" @click="exitSafeMode">退出安全模式</button>
        </div>
      </template>
    </div>
  </aside>
</template>

<style scoped>
.kd-safe-banner {
  flex: none;
  min-width: 0;
  padding: var(--safe-top, 0px) max(16px, var(--safe-right, 0px)) 0 max(16px, var(--safe-left, 0px));
  color: var(--sv-ink);
  background: var(--sv-surface-elevated, var(--sv-paper));
  border-bottom: 1px solid var(--sv-line);
}
.safe-content { max-width: 680px; margin: auto; max-height: 58dvh; overflow: auto; overscroll-behavior: contain; }
.safe-head, .safe-toggle, .kd-safe-actions { display: flex; align-items: center; gap: 8px; }
.safe-head { min-height: 48px; }
.safe-head strong { font-weight: 650; font-size: 16px; line-height: 1.35; }
.safe-head svg { color: var(--sv-pink-deep); width: 20px; height: 20px; flex: none; stroke: currentColor; fill: none; stroke-width: 1.8; stroke-linejoin: round; stroke-linecap: round; }
button { color: inherit; background: none; border: none; padding: 0; min-height: 44px; font: inherit; font-size: 14px; font-weight: 600; cursor: pointer; }
button:focus-visible { outline: 2px solid currentColor; outline-offset: -4px; }
button:disabled { opacity: .55; }
.safe-toggle { margin-left: auto; gap: 4px; font-size: 13px; color: var(--sv-ink-soft); white-space: nowrap; }
.safe-toggle svg { width: 16px; height: 16px; color: inherit; }
.kd-safe-text { margin: 0; font-size: 14px; line-height: 1.6; color: var(--sv-ink-soft); text-wrap: pretty; }
.kd-safe-actions { margin: 12px 0 14px; }
.kd-safe-actions button { flex: 1; border-radius: 12px; border: 1px solid var(--sv-line); }
.kd-safe-actions .safe-backup { background: var(--sv-pink-deep); color: var(--sv-accent-fg); border-color: transparent; }
@media (min-width: 740px) {
  .kd-safe-actions { max-width: 330px; }
}
</style>
