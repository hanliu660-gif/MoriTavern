<script setup lang="ts">
// 设置区：版本与更新（独立自「关于与教程」，统一卡片宽度与主题按钮质感）
import { computed, onMounted, onUnmounted, ref } from 'vue';
import { health } from '../../api/health';
import {
  applyAppUpdate,
  applyWebPatch,
  getAppUpdateStatus,
  getWebPatchStatus,
  resetAppUpdate,
  rollbackWebPatch,
  startAppUpdateDownload,
  type AppUpdateStatus,
  type WebPatchStatus,
} from '../../api/appUpdate';
import { emitOpenExternal } from '../../composables/useExternalLinks';
import { showToast } from '../../composables/useFeedback';
import { inTauri, isAndroid, restartApp } from '../../platform';
import {
  OTA_PORTAL_URL,
  checkForAppUpdate,
  fetchLiveChangelog,
  formatFileSize,
  formatVersionLabel,
  type LiveChangelogEntry,
  type UpdateCheckResult,
} from '../../utils/updateChecker';

const props = withDefaults(
  defineProps<{
    show?: boolean;
  }>(),
  {
    show: true,
  },
);

const FALLBACK_VERSION = '0.5.1';
const version = ref(FALLBACK_VERSION);
const checkingUpdate = ref(false);
const updateResult = ref<UpdateCheckResult | null>(null);
const updateJob = ref<AppUpdateStatus | null>(null);
const webPatch = ref<WebPatchStatus | null>(null);
const applyingUpdate = ref(false);
const applyingWebPatch = ref(false);
const loadingNotes = ref(false);
const liveNotesSource = ref<'github' | 'ota' | null>(null);
const liveNotes = ref<LiveChangelogEntry[]>([]);
const liveNotesError = ref('');
let pollTimer: ReturnType<typeof setInterval> | null = null;
let autoApplyTriggered = false;

const activeDisplayVersion = computed(() =>
  formatVersionLabel(webPatch.value?.active && webPatch.value.patch_version ? webPatch.value.patch_version : version.value),
);

onMounted(async () => {
  try {
    const info = await health();
    if (info.version) version.value = info.version;
  } catch {
    // 后端不可达:保留兜底版本号
  }
  try {
    const [job, patch] = await Promise.all([
      getAppUpdateStatus().catch(() => null),
      getWebPatchStatus().catch(() => null),
    ]);
    if (job) {
      updateJob.value = job;
      if (job.phase === 'downloading' || job.phase === 'verifying') {
        startPollingJob();
      }
    }
    if (patch) webPatch.value = patch;
  } catch {
    // 忽略旧后端无此端点
  }
});

onUnmounted(() => {
  stopPollingJob();
});

const canInAppUpgrade = computed(() => {
  return inTauri && Boolean(updateJob.value?.can_apply_in_app);
});

const jobActive = computed(() => {
  const p = updateJob.value?.phase;
  return p === 'downloading' || p === 'verifying';
});

function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '';
  return `${formatFileSize(bps)}/s`;
}

function stopPollingJob(): void {
  if (pollTimer !== null) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
}

function startPollingJob(): void {
  stopPollingJob();
  pollTimer = setInterval(() => {
    void pollUpdateJobOnce();
  }, 320);
}

async function pollUpdateJobOnce(): Promise<void> {
  try {
    const st = await getAppUpdateStatus();
    updateJob.value = st;
    if (st.phase === 'ready') {
      stopPollingJob();
      if (!autoApplyTriggered) {
        autoApplyTriggered = true;
        await onApplyInAppUpdate();
      }
    } else if (st.phase === 'error' || st.phase === 'idle' || st.phase === 'restarting') {
      stopPollingJob();
    }
  } catch {
    stopPollingJob();
  }
}

async function onCheckUpdate(): Promise<void> {
  if (checkingUpdate.value) return;
  checkingUpdate.value = true;
  try {
    const patch = await getWebPatchStatus().catch(() => webPatch.value);
    if (patch) webPatch.value = patch;
    const [res, job] = await Promise.all([
      checkForAppUpdate(version.value, {
        activeWebPatchVersion: patch?.active ? patch.patch_version : null,
      }),
      getAppUpdateStatus().catch(() => updateJob.value),
    ]);
    updateResult.value = res;
    if (job) updateJob.value = job;
    const otaFallback = res.status === 'update-available' || res.status === 'up-to-date' ? res.recentOta : undefined;
    void loadLiveNotes(otaFallback);
  } finally {
    checkingUpdate.value = false;
  }
}

async function loadLiveNotes(fallbackOta?: LiveChangelogEntry[]): Promise<void> {
  if (loadingNotes.value) return;
  loadingNotes.value = true;
  liveNotesError.value = '';
  try {
    const out = await fetchLiveChangelog({ fallbackOta });
    liveNotesSource.value = out.source;
    liveNotes.value = out.items;
    if (out.items.length === 0) {
      liveNotesError.value = '暂未获取到近期更新记录，可点右侧直接打开开源仓库查看。';
    }
  } catch {
    liveNotesError.value = '获取实时更新记录失败，请检查网络或直接查看开源仓库。';
  } finally {
    loadingNotes.value = false;
  }
}

function hardReloadAfterPatch(): void {
  try {
    const u = new URL(window.location.href);
    u.searchParams.set('_wp', String(Date.now()));
    window.location.replace(u.toString());
  } catch {
    window.location.reload();
  }
}

async function onApplyWebPatch(): Promise<void> {
  if (
    applyingWebPatch.value ||
    !updateResult.value ||
    updateResult.value.status !== 'update-available' ||
    updateResult.value.updateKind !== 'web-patch'
  ) {
    return;
  }
  applyingWebPatch.value = true;
  try {
    const { file, remoteVersion } = updateResult.value;
    webPatch.value = await applyWebPatch({
      url: file.url,
      expected_sha256: file.sha256,
      patch_version: remoteVersion,
    });
    showToast(`轻量化热补丁 ${remoteVersion} 校验通过，正在刷新界面…`, 'success');
    setTimeout(() => {
      hardReloadAfterPatch();
    }, 550);
  } catch (e) {
    showToast(e instanceof Error ? e.message : '安装轻量化热补丁失败', 'error');
  } finally {
    applyingWebPatch.value = false;
  }
}

async function onRollbackWebPatch(): Promise<void> {
  if (applyingWebPatch.value) return;
  applyingWebPatch.value = true;
  try {
    webPatch.value = await rollbackWebPatch();
    showToast('已回滚至应用内置界面，正在刷新…', 'success');
    setTimeout(() => {
      hardReloadAfterPatch();
    }, 450);
  } catch (e) {
    showToast(e instanceof Error ? e.message : '回滚失败', 'error');
  } finally {
    applyingWebPatch.value = false;
  }
}

async function onStartInAppUpgrade(): Promise<void> {
  if (!updateResult.value || updateResult.value.status !== 'update-available') return;
  const { file, remoteVersion } = updateResult.value;
  autoApplyTriggered = false;
  try {
    updateJob.value = await startAppUpdateDownload({
      url: file.url,
      expected_sha256: file.sha256,
      version: remoteVersion,
      file_name: file.name,
    });
    startPollingJob();
  } catch (e) {
    showToast(e instanceof Error ? e.message : '启动更新下载失败', 'error');
  }
}

async function onApplyInAppUpdate(): Promise<void> {
  if (applyingUpdate.value) return;
  applyingUpdate.value = true;
  try {
    const res = await applyAppUpdate();
    updateJob.value = await getAppUpdateStatus().catch(() => updateJob.value);
    if (res.action === 'restart') {
      showToast('SHA-256 校验通过，正在自动重启并切换到新版本…', 'success');
      setTimeout(() => {
        void restartApp();
      }, 450);
    } else if (res.action === 'need_permission') {
      showToast(res.message, 'info');
    } else {
      showToast(res.message || '已拉起系统覆盖安装', 'success');
    }
  } catch (e) {
    showToast(e instanceof Error ? e.message : '应用更新失败', 'error');
    updateJob.value = await getAppUpdateStatus().catch(() => updateJob.value);
  } finally {
    applyingUpdate.value = false;
  }
}

async function onResetInAppUpdate(): Promise<void> {
  stopPollingJob();
  autoApplyTriggered = false;
  try {
    updateJob.value = await resetAppUpdate();
  } catch {
    // ignore
  }
}

function openDownload(url: string): void {
  void emitOpenExternal(url);
}

async function copySha256(sha: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(sha);
    showToast('已复制 SHA256 校验值', 'success');
  } catch {
    showToast('复制失败，请手动选中复制', 'error');
  }
}
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme blue" /> 版本信息</div>

    <div class="sv-data-row upd-block">
      <div class="info">
        <b class="upd-ver-title">
          <span>MoriTavern（森屿酒馆）{{ activeDisplayVersion }}</span>
          <span v-if="webPatch?.active" class="upd-patch-pill">热补丁</span>
        </b>
        <span v-if="webPatch?.active" class="upd-patch-row">
          主程序基线：{{ formatVersionLabel(version) }} · 已加载轻量化界面热补丁（{{ webPatch.file_count }} 个文件）
        </span>
        <span>作者：千飞夏 · 基于 Sata1949/kedai（MIT 协议，鸣谢原作者十七凌云）深度二次开发</span>
        <span>本地优先、免费开源，绝不上传聊天记录与 API 密钥。</span>
      </div>
      <div class="upd-head-actions">
        <button
          v-if="webPatch?.active"
          type="button"
          class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
          :disabled="applyingWebPatch"
          @click="onRollbackWebPatch"
        >
          回滚内置界面
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
          @click="openDownload('https://github.com/hanliu660-gif/MoriTavern')"
        >
          开源仓库 →
        </button>
      </div>
    </div>

    <div class="sv-field-label sub">检查更新与下载</div>

    <div class="sv-data-row upd-ota-panel">
      <div class="upd-ota-top">
        <div class="info">
          <b>在线检查更新</b>
          <span>仅在你手动点击时获取官方版本清单并校验 SHA-256，绝不静默联网或后台自动更新。</span>
        </div>
        <div class="upd-ota-btns">
          <button
            type="button"
            class="sv-btn primary sv-btn-sm shrink-0 whitespace-nowrap"
            :disabled="checkingUpdate"
            @click="onCheckUpdate"
          >
            {{ checkingUpdate ? '检查中…' : '检查更新' }}
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
            @click="openDownload(OTA_PORTAL_URL)"
          >
            打开下载站
          </button>
        </div>
      </div>

      <div v-if="updateResult" class="upd-status-card">
        <template v-if="updateResult.status === 'update-available'">
          <span class="upd-tag is-new">
            {{
              updateResult.updateKind === 'web-patch'
                ? `发现轻量化界面热补丁 ${updateResult.remoteVersion}（免重装 · 省流量）`
                : `发现新版本 ${updateResult.remoteVersion}`
            }}
          </span>
          <span class="upd-meta">
            {{ updateResult.file.name }} · {{ formatFileSize(updateResult.file.size) }} · {{ updateResult.file.updated_at }}
          </span>
          <span class="upd-sha">SHA256：{{ updateResult.file.sha256 }}</span>

          <!-- 轻量化热补丁分支 -->
          <template v-if="updateResult.updateKind === 'web-patch'">
            <div class="upd-actions">
              <button
                type="button"
                class="sv-btn primary sv-btn-sm"
                :disabled="applyingWebPatch"
                @click="onApplyWebPatch"
              >
                {{ applyingWebPatch ? '正在下载并校验 SHA-256…' : '一键应用轻量化热补丁（秒级生效）' }}
              </button>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="copySha256(updateResult.file.sha256)">
                复制 SHA256
              </button>
            </div>
            <span class="upd-note">
              仅更新前端界面与脚本垫片，无需重装整包；若遇异常可随时点上方「回滚内置界面」。
            </span>
          </template>

          <!-- 整包覆盖升级分支 -->
          <template v-else>
            <div v-if="updateJob && updateJob.phase !== 'idle'" class="upd-job-box">
              <div class="upd-job-head">
                <span class="upd-job-msg">{{ updateJob.message || '准备中…' }}</span>
                <span v-if="jobActive" class="upd-job-stats">
                  {{ updateJob.percent.toFixed(1) }}%
                  <template v-if="updateJob.total_bytes">
                    · {{ formatFileSize(updateJob.downloaded_bytes) }} / {{ formatFileSize(updateJob.total_bytes) }}
                  </template>
                  <template v-if="updateJob.speed_bps > 0">
                    · {{ formatSpeed(updateJob.speed_bps) }}
                  </template>
                </span>
              </div>
              <div v-if="jobActive || updateJob.phase === 'ready'" class="upd-job-bar">
                <div
                  class="upd-job-fill"
                  :class="{ 'is-done': updateJob.phase === 'ready' }"
                  :style="{ width: `${Math.max(4, Math.min(100, updateJob.percent))}%` }"
                />
              </div>
              <span v-if="updateJob.verified_sha256" class="upd-job-ok">
                ✔ SHA-256 完整性已校验通过（与官方清单完全一致）
              </span>
              <span v-if="updateJob.phase === 'error' && updateJob.error" class="upd-job-err">
                {{ updateJob.error }}
              </span>
            </div>

            <div class="upd-actions">
              <button
                v-if="canInAppUpgrade && (!updateJob || updateJob.phase === 'idle' || updateJob.phase === 'error')"
                type="button"
                class="sv-btn primary sv-btn-sm"
                @click="onStartInAppUpgrade"
              >
                {{ isAndroid ? '应用内下载并覆盖安装' : '一键下载并覆盖重启' }}
              </button>
              <button
                v-else-if="canInAppUpgrade && (updateJob?.phase === 'ready' || updateJob?.phase === 'need_permission' || updateJob?.phase === 'applying')"
                type="button"
                class="sv-btn primary sv-btn-sm"
                :disabled="applyingUpdate"
                @click="onApplyInAppUpdate"
              >
                {{
                  applyingUpdate
                    ? '正在拉起升级…'
                    : updateJob?.phase === 'need_permission'
                      ? '已开启权限，立即安装更新'
                      : isAndroid
                        ? '立即拉起覆盖安装'
                        : '立即覆盖并重启'
                }}
              </button>
              <button
                v-if="updateJob && (updateJob.phase === 'error' || updateJob.phase === 'ready' || updateJob.phase === 'need_permission')"
                type="button"
                class="sv-btn ghost sv-btn-sm"
                @click="onResetInAppUpdate"
              >
                清理重来
              </button>
              <button
                type="button"
                class="sv-btn sv-btn-sm"
                :class="canInAppUpgrade ? 'ghost' : 'primary'"
                @click="openDownload(updateResult.file.url)"
              >
                浏览器直链下载
              </button>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="copySha256(updateResult.file.sha256)">
                复制 SHA256
              </button>
            </div>
            <span v-if="!canInAppUpgrade && updateJob?.capability_note" class="upd-note">
              {{ updateJob.capability_note }}
            </span>
          </template>
        </template>

        <template v-else-if="updateResult.status === 'up-to-date'">
          <div class="upd-ok-row">
            <div class="upd-ok-text">
              <span class="upd-tag is-ok">当前已是最新版本（{{ activeDisplayVersion }}）</span>
              <span class="upd-meta">
                <template v-if="webPatch?.active">
                  当前已加载热补丁 {{ activeDisplayVersion }} · 线上基础发行包：{{ updateResult.file.name }}（{{ formatFileSize(updateResult.file.size) }}）
                </template>
                <template v-else>
                  线上发行包：{{ updateResult.file.name }} · {{ formatFileSize(updateResult.file.size) }} · {{ updateResult.file.updated_at }}
                </template>
              </span>
            </div>
            <button type="button" class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap" @click="copySha256(updateResult.file.sha256)">
              复制线上 SHA256
            </button>
          </div>
        </template>

        <template v-else-if="updateResult.status === 'empty' || updateResult.status === 'error'">
          <span class="upd-meta">{{ updateResult.message }}</span>
        </template>
      </div>
    </div>

    <div class="sv-field-label sub">近期更新记录（实时）</div>
    <div class="sv-data-row upd-ota-panel">
      <div class="upd-ota-top">
        <div class="info">
          <b>
            {{
              liveNotesSource === 'github'
                ? '实时提交记录（GitHub）'
                : liveNotesSource === 'ota'
                  ? '近期发版时间线（OTA 镜像）'
                  : '实时更新动态'
            }}
          </b>
          <span v-if="liveNotes.length === 0 && !loadingNotes && !liveNotesError">
            点击上方「检查更新」或右侧按钮按需拉取最新更新记录（绝不静默联网）。
          </span>
          <span v-else-if="liveNotesError">{{ liveNotesError }}</span>
        </div>
        <div class="upd-ota-btns">
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
            :disabled="loadingNotes"
            @click="loadLiveNotes()"
          >
            {{ loadingNotes ? '拉取中…' : liveNotes.length ? '刷新记录' : '拉取实时记录' }}
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
            @click="openDownload('https://github.com/hanliu660-gif/MoriTavern/commits/main')"
          >
            完整记录 →
          </button>
        </div>
      </div>

      <div v-if="liveNotes.length > 0" class="upd-live-list">
        <div v-for="item in liveNotes" :key="item.id" class="upd-live-row">
          <span class="upd-live-tag">{{ item.tag }}</span>
          <span class="upd-live-title">{{ item.title }}</span>
          <span v-if="item.date" class="upd-live-date">{{ item.date }}</span>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.upd-block {
  align-items: flex-start;
  gap: var(--space-3);
}
.upd-block .info,
.upd-ota-top .info {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  line-height: 1.55;
  min-width: 0;
  flex: 1;
}
.upd-ver-title {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.upd-head-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
  flex: none;
}
.upd-patch-pill {
  display: inline-block;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 10px;
  font-weight: 800;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.upd-patch-row {
  color: var(--sv-ink-dim);
}
.upd-ota-panel {
  flex-direction: column;
  align-items: stretch;
  gap: var(--space-2-5);
}
.upd-ota-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2-5);
}
.upd-ota-btns {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
  flex: none;
}
.upd-status-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-2-5) var(--space-3);
  border: var(--bw-thin) solid var(--sv-line);
  border-radius: var(--radius);
  background: var(--sv-surface);
  font-size: var(--text-xs);
}
.upd-ok-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.upd-ok-text {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
  flex: 1;
}
.upd-tag {
  font-weight: 800;
}
.upd-tag.is-new {
  color: var(--sv-pink-deep);
}
.upd-tag.is-ok {
  color: var(--sv-green);
}
.upd-meta {
  color: var(--sv-ink-soft);
  word-break: break-all;
}
.upd-sha {
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  color: var(--sv-ink-dim);
  word-break: break-all;
}
.upd-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
  margin-top: var(--space-1);
}
.upd-job-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  margin-top: var(--space-1);
  padding: var(--space-2);
  border-radius: var(--radius);
  background: var(--sv-surface-well, var(--sv-paper));
  border: var(--bw-thin) solid var(--sv-line);
}
.upd-job-head {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: var(--space-1);
  font-size: var(--text-xs);
}
.upd-job-msg {
  font-weight: 700;
  color: var(--sv-ink);
}
.upd-job-stats {
  font-family: var(--font-mono);
  color: var(--sv-ink-soft);
}
.upd-job-bar {
  width: 100%;
  height: 7px;
  border-radius: 999px;
  overflow: hidden;
  background: var(--sv-line);
}
.upd-job-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--sv-accent, var(--sv-blue));
  transition: width var(--dur-fast) var(--ease-standard);
}
.upd-job-fill.is-done {
  background: var(--sv-green);
}
.upd-job-ok {
  color: var(--sv-green);
  font-weight: 700;
}
.upd-job-err {
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.upd-note {
  color: var(--sv-ink-dim);
  font-size: var(--text-2xs);
}
.upd-line {
  display: flex;
  gap: var(--space-1-5);
}
.upd-num {
  flex: none;
  font-variant-numeric: tabular-nums;
  opacity: 0.85;
}
.upd-live-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: var(--space-2);
  border-top: var(--bw-thin) solid var(--sv-line);
}
.upd-live-row {
  display: flex;
  align-items: baseline;
  gap: 8px;
  font-size: var(--text-xs);
  line-height: 1.5;
}
.upd-live-tag {
  flex: none;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 700;
  white-space: nowrap;
}
.upd-live-title {
  flex: 1;
  min-width: 0;
  color: var(--sv-ink);
  word-break: break-word;
}
.upd-live-date {
  flex: none;
  color: var(--sv-ink-faint);
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: nowrap;
}
@media (max-width: 767px) {
  .upd-live-row {
    flex-wrap: wrap;
    gap: 4px 6px;
  }
  .upd-live-date {
    width: 100%;
    padding-left: 2px;
  }
}
</style>
