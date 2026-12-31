<script setup lang="ts">
import type { useSyncController } from './useSyncController';

const props = defineProps<{ controls: ReturnType<typeof useSyncController> }>();
const {
  config, cloudMeta, formatBytes, quotaPercent, quotaTone, busy,
  syncBlocked, scopeLocked, mirrorBlocked,
  onRunCloudSync, refreshCloudMetaSilent, onClearCloudMedia, onCloudLogout,
} = props.controls;
</script>

<template>
  <div class="kd-cloud-account">
    <div class="kd-cloud-banner">
      <div class="kd-cloud-user-row">
        <div>
          <strong class="kd-cloud-username">@{{ config.cloud_username }}</strong>
          <div class="kd-cloud-host">{{ config.cloud_url }}</div>
        </div>
        <span class="kd-sync-pill">版本 r{{ cloudMeta?.rev ?? config.cloud_last_rev }}</span>
      </div>

      <div class="kd-quota-wrap">
        <div class="kd-quota-head">
          <span>云端加密空间占用</span>
          <span class="sv-tnum">
            <template v-if="cloudMeta">
              {{ formatBytes(cloudMeta.used_bytes) }} / {{ formatBytes(cloudMeta.quota_bytes) }}（{{ quotaPercent }}%）
            </template>
            <template v-else>点击“刷新配额”查看实时用量</template>
          </span>
        </div>
        <div class="kd-quota-bar" role="progressbar" aria-label="云端加密空间占用" :aria-valuenow="quotaPercent" aria-valuemin="0" aria-valuemax="100">
          <div
            class="kd-quota-fill"
            :class="quotaTone"
            :style="{ width: `${quotaPercent}%` }"
          />
        </div>
        <div v-if="cloudMeta" class="kd-quota-sub">
          <span>文本快照 {{ formatBytes(cloudMeta.snapshot_bytes) }}</span>
          <span>加密媒体 {{ formatBytes(cloudMeta.media_bytes) }}（{{ cloudMeta.media_count }} 个）</span>
        </div>
      </div>
    </div>

    <div class="sv-btn-row">
      <button
        type="button"
        class="sv-btn primary sv-btn-fill"
        :disabled="syncBlocked"
        @click="onRunCloudSync('both', 'merge')"
      >{{ busy ? '加密同步中…' : '一键双向加密同步' }}</button>
      <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onRunCloudSync('pull', 'merge')">自建云 → 本机（拉取）</button>
      <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onRunCloudSync('push', 'merge')">本机 → 自建云（推送）</button>
    </div>

    <div class="sv-btn-row">
      <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="scopeLocked" @click="refreshCloudMetaSilent">刷新配额</button>
      <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="syncBlocked" @click="onClearCloudMedia">清空云端媒体缓存</button>
      <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="scopeLocked" @click="onCloudLogout">退出登录</button>
    </div>

    <details class="kd-mirror-box">
      <summary class="kd-mirror-summary">高级：单向镜像对齐（同步删减项 · 自动清理云端孤立媒体）</summary>
      <p class="sv-note kd-mirror-desc">
        镜像推送会以本机为准覆盖云端并立即回收云端孤立媒体配额；镜像拉取会以云端为准严格对齐本机（执行前自动备份 <code>backups/pre-mirror-*.db</code>，绝不碰 API 密钥）。
      </p>
      <div class="sv-btn-row">
        <button
          type="button"
          class="sv-btn danger sv-btn-sm"
          :disabled="mirrorBlocked"
          @click="onRunCloudSync('push', 'mirror')"
        >镜像推送（以本机为准）</button>
        <button
          type="button"
          class="sv-btn danger sv-btn-sm"
          :disabled="mirrorBlocked"
          @click="onRunCloudSync('pull', 'mirror')"
        >镜像拉取（以云端为准）</button>
      </div>
    </details>
  </div>
</template>

<style scoped>
.kd-cloud-account {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}
.kd-cloud-banner {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
}
.kd-cloud-user-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-cloud-username {
  font-size: var(--text-base);
  color: var(--sv-ink);
}
.kd-cloud-host {
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  word-break: break-all;
}
.kd-quota-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.kd-quota-head,
.kd-quota-sub {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  flex-wrap: wrap;
}
.kd-quota-sub {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-quota-bar {
  height: 8px;
  border-radius: 999px;
  background: var(--sv-line);
  overflow: hidden;
}
.kd-quota-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--sv-pink-deep);
  transition: width var(--dur-normal) var(--ease-standard);
}
.kd-quota-fill.warn {
  background: var(--sv-orange);
}
.kd-quota-fill.danger {
  background: var(--sv-red);
}
</style>
