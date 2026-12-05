<script setup lang="ts">
// 设置区：多端增量同步（Phase 2.2 · 05 数据与记忆 → 多端同步）。
// 双模式清爽收口：Tab 1 局域网直连（同 Wi-Fi 电脑↔手机 6 位配对码秒同步）；
// Tab 2 标准 WebDAV（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud）。
import { onMounted, ref } from 'vue';
import { useAppStore } from '../../store';
import {
  getSyncConfig,
  runLanSync,
  runWebdavSync,
  saveSyncConfig,
  startLanSyncHost,
  stopLanSyncHost,
  testWebdavSync,
  type LanHostStatus,
  type SyncConfigView,
  type SyncDirection,
  type SyncReport,
} from '../../api/sync';
import { useSlidingIndicator } from '../../composables/useSlidingIndicator';
import { useUserPersona } from '../../composables/useUserPersona';
import { showToast } from '../../composables/useFeedback';

const props = withDefaults(defineProps<{ show?: boolean }>(), { show: true });

const store = useAppStore();
const userPersona = useUserPersona();

const activeTab = ref<'lan' | 'webdav'>('lan');
const tabsRef = ref<HTMLElement | null>(null);
const { hasThumb, thumbStyle } = useSlidingIndicator(
  tabsRef,
  () => `${activeTab.value}:${props.show ? 1 : 0}`,
);

const config = ref<SyncConfigView>({
  webdav_url: '',
  webdav_username: '',
  has_password: false,
  sync_media: true,
  device_name: '',
  last_sync_at: null,
  last_sync_summary: '',
});
const passwordInput = ref('');
const lan = ref<LanHostStatus>({ active: false, lan_url: '', pair_code: '', expires_at: '' });
const peerUrl = ref('');
const peerCode = ref('');

const loading = ref(false);
const busy = ref(false);
const feedback = ref('');
const feedbackErr = ref(false);
const lastReport = ref<SyncReport | null>(null);

async function refresh(): Promise<void> {
  loading.value = true;
  try {
    const res = await getSyncConfig();
    config.value = res.config;
    lan.value = res.lan;
  } catch (e) {
    setFeedback(`读取同步配置失败：${(e as Error).message}`, true);
  } finally {
    loading.value = false;
  }
}

function setFeedback(msg: string, isErr = false): void {
  feedback.value = msg;
  feedbackErr.value = isErr;
}

async function copyText(text: string, label: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    showToast(`已复制${label}`, 'success');
  } catch {
    showToast('复制失败，请手动选中复制', 'error');
  }
}

async function onStartLanHost(): Promise<void> {
  busy.value = true;
  setFeedback('');
  try {
    lan.value = await startLanSyncHost();
    setFeedback('局域网同步主机已启动（10 分钟后自动关闭）');
  } catch (e) {
    setFeedback(`启动主机失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onStopLanHost(): Promise<void> {
  busy.value = true;
  try {
    lan.value = await stopLanSyncHost();
    setFeedback('局域网同步主机已关闭');
  } catch (e) {
    setFeedback(`关闭主机失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function afterPullRefresh(direction: SyncDirection): Promise<void> {
  if (direction === 'pull' || direction === 'both') {
    await Promise.allSettled([store.loadCharacters(), userPersona.load()]);
  }
  await refresh();
}

async function onRunLanSync(direction: SyncDirection): Promise<void> {
  if (!peerUrl.value.trim() || peerCode.value.trim().length !== 6) {
    setFeedback('请先填写对方局域网地址和 6 位配对码', true);
    return;
  }
  busy.value = true;
  setFeedback('');
  try {
    const report = await runLanSync({
      lan_url: peerUrl.value.trim(),
      pair_code: peerCode.value.trim(),
      direction,
      sync_media: config.value.sync_media,
    });
    lastReport.value = report;
    setFeedback(report.summary);
    await afterPullRefresh(direction);
  } catch (e) {
    setFeedback(`局域网同步失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onSaveWebdav(clearPassword = false): Promise<boolean> {
  busy.value = true;
  setFeedback('');
  try {
    const saved = await saveSyncConfig({
      webdav_url: config.value.webdav_url,
      webdav_username: config.value.webdav_username,
      webdav_password: passwordInput.value || undefined,
      clear_password: clearPassword,
      sync_media: config.value.sync_media,
      device_name: config.value.device_name,
    });
    config.value = saved;
    passwordInput.value = '';
    setFeedback(clearPassword ? '已清除保存的密码' : '同步配置已保存（密码已本机加密）');
    return true;
  } catch (e) {
    setFeedback(`保存失败：${(e as Error).message}`, true);
    return false;
  } finally {
    busy.value = false;
  }
}

async function onTestWebdav(): Promise<void> {
  if (passwordInput.value) {
    const ok = await onSaveWebdav(false);
    if (!ok) return;
  }
  busy.value = true;
  setFeedback('');
  try {
    const msg = await testWebdavSync();
    setFeedback(msg);
  } catch (e) {
    setFeedback(`连通测试失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onRunWebdav(direction: SyncDirection): Promise<void> {
  if (passwordInput.value) {
    const ok = await onSaveWebdav(false);
    if (!ok) return;
  }
  busy.value = true;
  setFeedback('');
  try {
    const report = await runWebdavSync(direction);
    lastReport.value = report;
    setFeedback(report.summary);
    await afterPullRefresh(direction);
  } catch (e) {
    setFeedback(`WebDAV 同步失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

onMounted(() => {
  void refresh();
});
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme yellow" /> 多端增量同步</div>
    <div class="sv-stack">
      <p class="sv-note">
        在电脑与手机间增量同步角色卡、会话历史、世界书、多面具库、正则与头像配图；
        拉取前自动备份本地库，且绝不覆盖本机 API 密钥。
      </p>

      <!-- 双模式滑块切换 -->
      <div ref="tabsRef" class="kd-sync-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist">
        <span class="sv-seg-thumb kd-sync-thumb" :style="thumbStyle" aria-hidden="true" />
        <button
          type="button"
          role="tab"
          class="kd-sync-tab"
          :class="{ active: activeTab === 'lan' }"
          @click="activeTab = 'lan'"
        >局域网直连（同 Wi-Fi）</button>
        <button
          type="button"
          role="tab"
          class="kd-sync-tab"
          :class="{ active: activeTab === 'webdav' }"
          @click="activeTab = 'webdav'"
        >WebDAV 云同步（飞牛 / 坚果云）</button>
      </div>

      <!-- 模式 A：局域网直连 -->
      <div v-if="activeTab === 'lan'" class="kd-sync-grid">
        <section class="kd-sync-card">
          <div class="kd-sync-card-head">
            <strong>1. 作为同步主机（通常在电脑端开启）</strong>
            <span v-if="lan.active" class="kd-sync-pill on">等待连接</span>
          </div>
          <p class="sv-note">无需云账号；开启后把下方地址和 6 位配对码填到另一台设备即可同步。</p>
          <div v-if="lan.active" class="kd-lan-box">
            <div class="kd-lan-row">
              <span class="kd-lan-k">局域网地址</span>
              <code class="kd-lan-v">{{ lan.lan_url }}</code>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="copyText(lan.lan_url, '地址')">复制</button>
            </div>
            <div class="kd-lan-row">
              <span class="kd-lan-k">一次性配对码</span>
              <strong class="kd-lan-code sv-tnum">{{ lan.pair_code }}</strong>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="copyText(lan.pair_code, '配对码')">复制</button>
            </div>
          </div>
          <div class="sv-btn-row">
            <button
              v-if="!lan.active"
              type="button"
              class="sv-btn primary"
              :disabled="busy || loading"
              @click="onStartLanHost"
            >开启局域网同步主机</button>
            <button
              v-else
              type="button"
              class="sv-btn ghost"
              :disabled="busy"
              @click="onStopLanHost"
            >关闭同步主机</button>
          </div>
        </section>

        <section class="kd-sync-card">
          <div class="kd-sync-card-head">
            <strong>2. 连接到主机设备（通常在手机端填写）</strong>
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">主机地址</label>
            <input
              v-model="peerUrl"
              type="text"
              class="sv-input"
              placeholder="例如：http://192.168.1.5:54321"
              spellcheck="false"
            />
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">6 位配对码</label>
            <input
              v-model="peerCode"
              type="text"
              inputmode="numeric"
              maxlength="6"
              class="sv-input"
              placeholder="输入对方显示的 6 位数字"
              spellcheck="false"
            />
          </div>
          <label class="kd-sync-check">
            <input v-model="config.sync_media" type="checkbox" />
            <span>增量同步角色头像与剧情配图（按内容哈希去重，不重复传旧图）</span>
          </label>
          <div class="sv-btn-row">
            <button
              type="button"
              class="sv-btn primary sv-btn-fill"
              :disabled="busy"
              @click="onRunLanSync('both')"
            >{{ busy ? '同步中…' : '一键双向增量同步' }}</button>
            <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunLanSync('pull')">仅拉取</button>
            <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunLanSync('push')">仅推送</button>
          </div>
        </section>
      </div>

      <!-- 模式 B：标准 WebDAV -->
      <section v-else class="kd-sync-card">
        <div class="kd-sync-card-head">
          <strong>标准 WebDAV 同步</strong>
          <span class="sv-note">兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud</span>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">WebDAV 地址</label>
          <input
            v-model="config.webdav_url"
            type="text"
            class="sv-input"
            placeholder="例如：http://192.168.1.10:5005/kedai 或 https://dav.jianguoyun.com/dav/kedai"
            spellcheck="false"
          />
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">账号</label>
          <input
            v-model="config.webdav_username"
            type="text"
            class="sv-input"
            placeholder="WebDAV 用户名或邮箱"
            spellcheck="false"
          />
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">密码 / 令牌</label>
          <input
            v-model="passwordInput"
            type="password"
            autocomplete="off"
            class="sv-input"
            :placeholder="config.has_password ? '已加密保存（留空则沿用，输入新值可覆盖）' : '输入密码或应用专用密码'"
          />
          <button
            v-if="config.has_password"
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="busy"
            @click="onSaveWebdav(true)"
          >清除</button>
        </div>
        <label class="kd-sync-check">
          <input v-model="config.sync_media" type="checkbox" />
          <span>增量同步角色头像与剧情配图（首次会上传已有图片，后续只传新增）</span>
        </label>
        <div class="sv-btn-row">
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onSaveWebdav(false)">保存配置</button>
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onTestWebdav">测试连接</button>
          <button
            type="button"
            class="sv-btn primary sv-btn-fill"
            :disabled="busy"
            @click="onRunWebdav('both')"
          >{{ busy ? '同步中…' : '一键双向增量同步' }}</button>
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunWebdav('pull')">仅拉取</button>
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunWebdav('push')">仅上传</button>
        </div>
      </section>

      <!-- 结果与上次同步状态 -->
      <div v-if="feedback" class="sv-feedback" :class="feedbackErr ? 'err' : 'ok'" role="status">
        {{ feedback }}
      </div>
      <div v-if="config.last_sync_at" class="sv-note">
        上次同步：{{ new Date(config.last_sync_at).toLocaleString('zh-CN', { hour12: false }) }}
        <template v-if="config.last_sync_summary"> · {{ config.last_sync_summary }}</template>
      </div>
      <div v-if="lastReport?.backup_created" class="sv-note">
        安全保障：本次合并前已自动备份原库至本地 <code>backups/pre-sync-latest.db</code>。
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-sync-tabs {
  position: relative;
  display: flex;
  padding: calc(var(--space-1) / 2);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-surface-elevated);
}
.kd-sync-thumb {
  border-radius: calc(var(--radius) * 0.7);
}
.kd-sync-tab {
  position: relative;
  z-index: 1;
  flex: 1;
  min-height: 34px;
  padding: var(--space-1-5) var(--space-2-5);
  border: 0;
  border-radius: calc(var(--radius) * 0.7);
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  font-weight: 700;
  cursor: pointer;
  transition: color var(--dur-fast) var(--ease-standard);
}
.kd-sync-tab.active {
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.kd-sync-tabs.has-thumb .kd-sync-tab.active {
  background: transparent;
}
.kd-sync-grid {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-sync-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3-5);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-surface-elevated);
  animation: sv-list-in var(--dur-fast) var(--ease-out);
}
.kd-sync-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-sync-pill {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  font-size: var(--text-2xs);
  font-weight: 700;
}
.kd-sync-pill.on {
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.kd-lan-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: 1px dashed var(--sv-pink-medium);
  background: var(--sv-bg);
}
.kd-lan-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-wrap: wrap;
}
.kd-lan-k {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
  min-width: 84px;
}
.kd-lan-v {
  flex: 1;
  min-width: 0;
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--sv-ink);
  word-break: break-all;
}
.kd-lan-code {
  flex: 1;
  font-family: var(--font-mono);
  font-size: var(--text-lg);
  letter-spacing: 0.2em;
  color: var(--sv-pink-deep);
}
.kd-sync-check {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
</style>
