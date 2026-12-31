<script setup lang="ts">
import { formatBuildInfoText } from './settingsRoutes';
// 设置区：检查更新和恢复内置界面
import { computed, onMounted, onBeforeUnmount, ref, watch } from 'vue';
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

const FALLBACK_VERSION = '0.5.5';
const version = ref(FALLBACK_VERSION);
const buildInfo = ref('');
const checkingUpdate = ref(false);
const updateResult = ref<UpdateCheckResult | null>(null);
const updateJob = ref<AppUpdateStatus | null>(null);
const webPatch = ref<WebPatchStatus | null>(null);
const applyingWebPatch = ref(false);
const loadingNotes = ref(false);
const liveNotesSource = ref<'github' | 'ota' | null>(null);
const liveNotes = ref<LiveChangelogEntry[]>([]);
const liveNotesError = ref('');
const jobBusy = ref(false);
const readFailed = ref(false);
const jobWarning = ref('');
let poll: number | undefined;
let view = 0;
let reading = 0;
const active = (id: number) => id === view && props.show;
const activeDisplayVersion = computed(() =>
  formatVersionLabel(webPatch.value?.active && webPatch.value.patch_version ? webPatch.value.patch_version : version.value),
);

function leave() {
  ++view;
  ++reading;
  window.clearTimeout(poll);
}
function open() {
  leave();
  if (!props.show) return;
  const id = view;
  jobBusy.value = checkingUpdate.value = applyingWebPatch.value = loadingNotes.value = false;
  updateResult.value = updateJob.value = null;
  jobWarning.value = '';
  void readStatus();
  void health().then(info => {
    if (!active(id)) return;
    if (info.version) version.value = info.version;
    buildInfo.value = formatBuildInfoText(info);
  }).catch(() => { /* 保留本机构建信息 */ });
  void getWebPatchStatus().then(patch => {
    if (active(id) && !applyingWebPatch.value) webPatch.value = patch;
  }).catch(() => { /* 主程序版本仍可见 */ });
}
onMounted(open);
watch(() => props.show, open, { flush: 'sync' });
onBeforeUnmount(leave);

const canInAppUpgrade = computed(() => inTauri && updateJob.value?.can_apply_in_app === true &&
  updateJob.value.platform === (isAndroid ? 'android' : 'windows'));
const jobActive = computed(() => ['downloading', 'verifying'].includes(updateJob.value?.phase ?? ''));
const staged = computed(() => ['ready', 'need_permission', 'applying'].includes(updateJob.value?.phase ?? ''));
const verified = computed(() => {
  const job = updateJob.value;
  return !!job?.file_name?.trim() && !!job.expected_sha256 && /^[a-f0-9]{64}$/i.test(job.expected_sha256) &&
    job.expected_sha256.toLowerCase() === job.verified_sha256?.toLowerCase();
});
const manifestChanged = computed(() => {
  const result = updateResult.value;
  return result?.status === 'update-available' && result.updateKind === 'full' &&
    result.file.sha256.toLowerCase() !== updateJob.value?.expected_sha256?.toLowerCase();
});

function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '';
  return `${formatFileSize(bps)}/s`;
}

// 只跟随本机任务，轮询不会触发安装。切换页面使所有在途读取失效。
function displayJob(job: AppUpdateStatus) {
  ++reading;
  window.clearTimeout(poll);
  updateJob.value = job;
  readFailed.value = false;
  if (jobActive.value) poll = window.setTimeout(() => { void readStatus(); }, 320);
}
async function readStatus(): Promise<AppUpdateStatus | undefined> {
  const request = ++reading;
  try {
    const job = await getAppUpdateStatus();
    if (request !== reading) return;
    displayJob(job);
    return job;
  } catch {
    if (request === reading) readFailed.value = true;
  }
}

async function onCheckUpdate(): Promise<void> {
  if (checkingUpdate.value) return;
  const id = view;
  checkingUpdate.value = true;
  try {
    const patch = await getWebPatchStatus().catch(() => webPatch.value);
    if (!active(id)) return;
    if (patch) webPatch.value = patch;
    const res = await checkForAppUpdate(version.value, {
      activeWebPatchVersion: patch?.active ? patch.patch_version : null,
    });
    if (!active(id)) return;
    updateResult.value = res;
    const otaFallback = res.status === 'update-available' || res.status === 'up-to-date' ? res.recentOta : undefined;
    void loadLiveNotes(otaFallback);
  } finally {
    if (active(id)) checkingUpdate.value = false;
  }
}

async function loadLiveNotes(fallbackOta?: LiveChangelogEntry[]): Promise<void> {
  if (loadingNotes.value) return;
  const id = view;
  loadingNotes.value = true;
  liveNotesError.value = '';
  try {
    const out = await fetchLiveChangelog({ fallbackOta });
    if (!active(id)) return;
    liveNotesSource.value = out.source;
    liveNotes.value = out.items;
    if (out.items.length === 0) {
      liveNotesError.value = '暂未获取到近期更新记录，可点右侧直接打开源码仓库查看。';
    }
  } catch {
    if (!active(id)) return;
    liveNotesError.value = '获取实时更新记录失败，请检查网络或直接查看源码仓库。';
  } finally {
    if (active(id)) loadingNotes.value = false;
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
  const id = view;
  applyingWebPatch.value = true;
  try {
    const { file, remoteVersion } = updateResult.value;
    const result = await applyWebPatch({
      url: file.url,
      expected_sha256: file.sha256,
      patch_version: remoteVersion,
    });
    if (!active(id)) return;
    if (!result?.active) throw new Error('未确认补丁状态，请先核对版本。');
    webPatch.value = result;
    showToast(`轻量化热补丁 ${remoteVersion} 校验通过，正在刷新界面…`, 'success');
    setTimeout(() => {
      if (active(id)) hardReloadAfterPatch();
    }, 550);
  } catch (e) {
    if (active(id)) showToast(e instanceof Error ? e.message : '安装轻量化热补丁失败', 'error');
  } finally {
    if (active(id)) applyingWebPatch.value = false;
  }
}

async function onRollbackWebPatch(): Promise<void> {
  if (applyingWebPatch.value) return;
  const id = view;
  applyingWebPatch.value = true;
  try {
    const result = await rollbackWebPatch();
    if (!active(id)) return;
    if (result?.active !== false) throw new Error('未确认回滚结果，请先核对版本。');
    webPatch.value = result;
    showToast('已回滚至应用内置界面，正在刷新…', 'success');
    setTimeout(() => {
      if (active(id)) hardReloadAfterPatch();
    }, 450);
  } catch (e) {
    if (active(id)) showToast(e instanceof Error ? e.message : '回滚失败', 'error');
  } finally {
    if (active(id)) applyingWebPatch.value = false;
  }
}

async function onStartInAppUpgrade(): Promise<void> {
  const result = updateResult.value;
  if (!result || result.status !== 'update-available' || result.updateKind !== 'full' ||
      !canInAppUpgrade.value || jobBusy.value || readFailed.value || jobActive.value) return;
  const id = view;
  jobBusy.value = true;
  jobWarning.value = '';
  const { file, remoteVersion } = result;
  try {
    const job = await startAppUpdateDownload({
      url: file.url, expected_sha256: file.sha256, version: remoteVersion, file_name: file.name,
    });
    if (active(id)) displayJob(job);
  } catch {
    if (active(id)) {
      jobWarning.value = '未确认下载结果，请核对本机更新状态。';
      await readStatus();
    }
  } finally {
    if (active(id)) jobBusy.value = false;
  }
}

async function restart(id: number) {
  const started = await restartApp().catch(() => false);
  if (active(id) && !started) jobWarning.value = '未能自动重启，请手动退出后重新打开酒馆。';
}

// “应用”和“清理”都作用于服务端当前唯一的暂存包。先重新读取并核对展示给用户的目标。
async function actOnJob(action: 'apply' | 'clear' | 'restart') {
  const before = updateJob.value;
  if (!before || jobBusy.value || readFailed.value || !canInAppUpgrade.value) return;
  const id = view;
  jobBusy.value = true;
  jobWarning.value = '';
  try {
    const now = await readStatus();
    if (!now || !active(id)) return;
    if (!canInAppUpgrade.value || before.phase !== now.phase || before.platform !== now.platform ||
        before.file_name !== now.file_name || before.version !== now.version ||
        before.expected_sha256 !== now.expected_sha256 || before.verified_sha256 !== now.verified_sha256) {
      jobWarning.value = '本机更新任务已变化，请重新核对版本和文件后再操作。';
      return;
    }
    if (action === 'clear') {
      const cleared = await resetAppUpdate();
      if (active(id)) displayJob(cleared);
      return;
    }
    if (!verified.value) return;
    if (action === 'restart') {
      if (!isAndroid && now.phase === 'restarting') await restart(id);
      return;
    }
    if (!staged.value || manifestChanged.value) return;
    const res = await applyAppUpdate();
    if (!active(id)) return;
    if (res?.ok !== true) throw new Error();
    if (isAndroid && res.action === 'need_permission') {
      showToast('请在系统设置中允许安装未知应用，再返回检查权限。', 'info');
    } else if (isAndroid && res.action === 'install_started') {
      showToast('已请求系统打开安装确认，请在系统界面完成更新。', 'info');
    } else if (!isAndroid && res.action === 'restart') {
      showToast('新版程序已就位，即将重启。', 'success');
      window.setTimeout(() => { if (active(id)) void restart(id); }, 450);
    } else throw new Error();
    await readStatus();
  } catch {
    if (!active(id)) return;
    jobWarning.value = '未确认操作结果，请核对本机任务和系统提示后再操作。';
    showToast(jobWarning.value, 'error');
    await readStatus();
  } finally {
    if (active(id)) jobBusy.value = false;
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
        <span v-if="buildInfo" class="upd-build">{{ buildInfo }}</span>
      </div>
      <div v-if="webPatch?.active" class="upd-head-actions">
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="applyingWebPatch" @click="onRollbackWebPatch">
          恢复内置界面
        </button>
      </div>
    </div>

    <div class="sv-field-label sub">检查更新与下载</div>

    <div class="sv-data-row upd-ota-panel">
      <div class="upd-ota-top">
        <div class="info">
          <b>在线检查更新</b>
          <span>检查更新会联网读取官方清单。应用内下载完成后会校验 SHA-256，整包安装需另行确认。</span>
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

      <p v-if="jobWarning" class="upd-job-err" role="alert">{{ jobWarning }}</p>
      <div v-if="readFailed" role="alert" class="upd-status-card">
        未能读取本机更新状态。请重新读取，避免重复下载或安装。
        <button type="button" class="sv-btn ghost" :disabled="jobBusy" @click="readStatus">重新读取状态</button>
      </div>
      <section v-else-if="updateJob && updateJob.phase !== 'idle'" class="upd-status-card" aria-label="本机更新任务">
        <b class="upd-meta">本机更新任务 {{ updateJob.version }} · {{ updateJob.file_name }}</b>
        <div v-if="jobActive" class="upd-job-box" role="status">
          <div class="upd-job-head">
            <span>{{ updateJob.phase === 'verifying' ? '正在校验安装包' : '正在下载' }}</span>
            <span class="upd-job-stats">{{ updateJob.percent.toFixed(1) }}% · {{ formatFileSize(updateJob.downloaded_bytes) }} {{ formatSpeed(updateJob.speed_bps) }}</span>
          </div>
          <div class="upd-job-bar"><div class="upd-job-fill" :style="{ width: updateJob.percent + '%' }" /></div>
          离开后下载可以继续，完成后请返回这里确认安装。
        </div>
        <span v-else-if="updateJob.phase === 'error'" class="upd-job-err" role="alert">{{ updateJob.error || '更新失败，请重新下载。' }}</span>
        <span v-else-if="!verified" class="upd-job-err" role="alert">文件名或校验信息不完整，请清理后重新下载。</span>
        <template v-else>
          <span class="upd-sha">已校验 SHA-256 · {{ updateJob.verified_sha256 }}</span>
          <span v-if="updateJob.phase === 'restarting'">新版程序已就位，请重启以完成更新。</span>
          <span v-else-if="manifestChanged" class="upd-job-err">本机安装包与当前清单不一致，请清理后重新下载。</span>
          <span v-else-if="updateJob.phase === 'need_permission'">请在系统设置中选择“允许安装未知应用”，返回后重新检查权限。</span>
          <span v-else-if="isAndroid && updateJob.phase === 'applying'">已请求系统打开安装确认，安装结果以系统提示为准。如已取消，可再次打开。</span>
          <span v-else>请核对版本和文件名，并保存当前工作。{{ isAndroid ? '安装还需在系统中确认。' : '确认后会替换程序并重启。' }}</span>
          <span class="upd-note">离开此页不会撤销已提交的安装或替换请求。</span>
        </template>
        <div v-if="canInAppUpgrade" class="upd-actions">
          <button v-if="staged && verified && !manifestChanged" type="button" class="sv-btn primary" :disabled="jobBusy" @click="actOnJob('apply')">
            {{ !isAndroid ? '确认覆盖并重启' : updateJob.phase === 'need_permission' ? '重新检查安装权限' : '打开系统安装确认' }}
          </button>
          <button v-if="!isAndroid && updateJob.phase === 'restarting' && verified" type="button" class="sv-btn primary" :disabled="jobBusy" @click="actOnJob('restart')">重启以完成更新</button>
          <button v-if="staged || updateJob.phase === 'error'" type="button" class="sv-btn ghost" :disabled="jobBusy" @click="actOnJob('clear')">清理重来</button>
        </div>
      </section>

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
              只更新界面和脚本。恢复内置界面只会移除当前界面补丁，不会降级应用或恢复旧聊天。
            </span>
          </template>

          <!-- 整包覆盖升级分支 -->
          <template v-else>
            <div class="upd-actions">
              <button
                v-if="canInAppUpgrade && !readFailed && (updateJob?.phase === 'idle' || updateJob?.phase === 'error')"
                type="button" class="sv-btn primary sv-btn-sm" :disabled="jobBusy || checkingUpdate"
                @click="onStartInAppUpgrade"
              >{{ jobBusy ? '正在请求下载…' : '下载并校验安装包' }}</button>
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
