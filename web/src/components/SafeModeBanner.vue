<script setup lang="ts">
// 安全模式顶栏警示条：仅在安全模式激活时显示，提供一键整库抢救备份与退出安全模式入口。
import { exitSafeMode, exportRescueBackup, rescueBusy, safeModeActive } from '../composables/useSafeMode';
</script>

<template>
  <div v-if="safeModeActive" class="kd-safe-banner" role="alert">
    <span class="kd-safe-text">
      安全模式已启用：已临时关闭全部角色卡 HTML 与脚本渲染，防止异常卡片卡死（原偏好未改动）。
    </span>
    <div class="kd-safe-actions">
      <button type="button" class="sv-btn primary sv-btn-sm" :disabled="rescueBusy" @click="exportRescueBackup">
        {{ rescueBusy ? '正在导出…' : '一键整库抢救备份' }}
      </button>
      <button type="button" class="sv-btn ghost sv-btn-sm" @click="exitSafeMode">
        退出安全模式
      </button>
    </div>
  </div>
</template>

<style scoped>
.kd-safe-banner {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  z-index: 950;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  background: var(--sv-surface-elevated);
  border-bottom: var(--bw) solid var(--sv-red);
  font-size: var(--text-xs);
  color: var(--sv-ink);
}
.kd-safe-text {
  font-weight: 600;
  min-width: 0;
  flex: 1;
}
.kd-safe-actions {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-shrink: 0;
}
</style>
