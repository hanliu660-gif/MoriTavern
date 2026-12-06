<script setup lang="ts">
// 设置区：多端增量同步（Phase 2.2 · 05 数据与记忆 → 多端同步）。
// 双模式清爽收口：Tab 1 局域网直连（同 Wi-Fi 自动发现附近设备 + 6 位配对码秒同步，免手输协议）；
// Tab 2 标准 WebDAV（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud）。
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import {
  discoverLanSyncPeers,
  getSyncConfig,
  runLanSync,
  runWebdavSync,
  saveSyncConfig,
  startLanSyncHost,
  stopLanSyncHost,
  testWebdavSync,
  type DiscoveredLanPeer,
  type LanHostStatus,
  type SyncConfigView,
  type SyncDirection,
  type SyncMode,
  type SyncReport,
} from '../../api/sync';
import { useSlidingIndicator } from '../../composables/useSlidingIndicator';
import { useUserPersona } from '../../composables/useUserPersona';
import { askConfirm, showToast } from '../../composables/useFeedback';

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
const lan = ref<LanHostStatus>({
  active: false,
  lan_url: '',
  lan_urls: [],
  pair_code: '',
  expires_at: '',
});
const selectedHostIdx = ref(0);
const peerUrl = ref('');
const peerCode = ref('');
const pairCodeInputRef = ref<HTMLInputElement | null>(null);

const discoveredPeers = ref<DiscoveredLanPeer[]>([]);
const scanning = ref(false);
const hasScanned = ref(false);

const loading = ref(false);
const busy = ref(false);
const feedback = ref('');
const feedbackErr = ref(false);
const lastReport = ref<SyncReport | null>(null);

function stripHttpScheme(url: string): string {
  return url.replace(/^http:\/\//i, '');
}

const hostUrls = computed<string[]>(() => {
  const list = lan.value.lan_urls?.filter(Boolean) ?? [];
  if (list.length > 0) return list;
  return lan.value.lan_url ? [lan.value.lan_url] : [];
});

const currentHostDisplay = computed<string>(() => {
  const list = hostUrls.value;
  if (list.length === 0) return '';
  const idx = Math.min(selectedHostIdx.value, list.length - 1);
  return stripHttpScheme(list[idx]);
});

const remotePeers = computed<DiscoveredLanPeer[]>(() =>
  discoveredPeers.value.filter((p) => !p.same_machine),
);

async function refresh(): Promise<void> {
  loading.value = true;
  try {
    const res = await getSyncConfig();
    config.value = res.config;
    lan.value = res.lan;
    selectedHostIdx.value = 0;
  } catch (e) {
    setFeedback(`读取同步配置失败：${(e as Error).message}`, true);
  } finally {
    loading.value = false;
  }
}

async function onScanLanPeers(): Promise<void> {
  if (scanning.value) return;
  scanning.value = true;
  try {
    discoveredPeers.value = await discoverLanSyncPeers();
    hasScanned.value = true;
  } catch (e) {
    setFeedback(`扫描局域网设备失败：${(e as Error).message}`, true);
  } finally {
    scanning.value = false;
  }
}

async function selectPeer(peer: DiscoveredLanPeer): Promise<void> {
  peerUrl.value = `${peer.ip}:${peer.port}`;
  setFeedback(`已选中「${peer.device_name}」（${peer.ip}:${peer.port}），请输入 6 位配对码`);
  await nextTick();
  pairCodeInputRef.value?.focus();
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
    selectedHostIdx.value = 0;
    setFeedback('局域网同步主机已启动（10 分钟后自动关闭，同 Wi-Fi 设备可直接搜到本机）');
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
    if (store.currentCharacterId) {
      await store.selectCharacter(store.currentCharacterId).catch(() => {});
    }
  }
  await refresh();
}

async function confirmMirrorAction(channel: 'lan' | 'webdav', direction: 'push' | 'pull'): Promise<boolean> {
  const isPush = direction === 'push';
  const targetLabel = channel === 'lan' ? (isPush ? '对端主机设备' : '本机') : isPush ? 'WebDAV 云端' : '本机';
  const sourceLabel = channel === 'lan' ? (isPush ? '本机' : '对端主机设备') : isPush ? '本机' : 'WebDAV 云端';
  return askConfirm({
    title: isPush ? `确认镜像推送（覆盖${targetLabel}）` : `确认镜像拉取（覆盖${targetLabel}）`,
    message:
      `镜像模式会以「${sourceLabel}」为唯一基准严格对齐「${targetLabel}」，` +
      `并在「${targetLabel}」删除源端已移除的角色卡、会话历史、世界书、便携配置` +
      `${config.value.sync_media ? '及孤立头像/配图' : ''}。` +
      `本机 API 密钥不受影响，且被覆盖端在执行前会自动落盘 backups/pre-mirror-*.db 快照。确认继续？`,
    confirmText: isPush ? '确认镜像推送' : '确认镜像拉取',
    danger: true,
  });
}

async function onRunLanSync(direction: SyncDirection, mode: SyncMode = 'merge'): Promise<void> {
  if (!peerUrl.value.trim() || peerCode.value.trim().length !== 6) {
    setFeedback('请先点选附近设备（或填写主机地址）并输入 6 位配对码', true);
    return;
  }
  if (mode === 'mirror' && (direction === 'push' || direction === 'pull')) {
    const ok = await confirmMirrorAction('lan', direction);
    if (!ok) return;
  }
  busy.value = true;
  setFeedback('');
  try {
    const report = await runLanSync({
      lan_url: peerUrl.value.trim(),
      pair_code: peerCode.value.trim(),
      direction,
      mode,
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

async function onRunWebdav(direction: SyncDirection, mode: SyncMode = 'merge'): Promise<void> {
  if (mode === 'mirror' && (direction === 'push' || direction === 'pull')) {
    const ok = await confirmMirrorAction('webdav', direction);
    if (!ok) return;
  }
  if (passwordInput.value) {
    const ok = await onSaveWebdav(false);
    if (!ok) return;
  }
  busy.value = true;
  setFeedback('');
  try {
    const report = await runWebdavSync(direction, mode);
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
  if (props.show && activeTab.value === 'lan') {
    void onScanLanPeers();
  }
});

watch(
  () => props.show,
  (visible) => {
    if (visible && activeTab.value === 'lan' && !hasScanned.value) {
      void onScanLanPeers();
    }
  },
);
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
            <span v-if="lan.active" class="kd-sync-pill on">等待连接 · 已广播</span>
          </div>
          <p class="sv-note">
            无需云账号；开启后已自动跳过代理虚拟网卡，手机端可直接自动搜索到本机，仅需核对 6 位配对码。
          </p>
          <div v-if="lan.active" class="kd-lan-box">
            <div class="kd-lan-row">
              <span class="kd-lan-k">局域网地址</span>
              <code class="kd-lan-v">{{ currentHostDisplay }}</code>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="copyText(currentHostDisplay, '地址')">复制</button>
            </div>
            <div v-if="hostUrls.length > 1" class="kd-lan-alts">
              <span class="kd-lan-k">多网卡切换</span>
              <div class="kd-lan-chips">
                <button
                  v-for="(u, idx) in hostUrls"
                  :key="u"
                  type="button"
                  class="kd-lan-chip"
                  :class="{ active: selectedHostIdx === idx }"
                  @click="selectedHostIdx = idx"
                >{{ stripHttpScheme(u) }}</button>
              </div>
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
            <strong>2. 连接到主机设备（通常在手机端操作）</strong>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="scanning || busy"
              @click="onScanLanPeers"
            >{{ scanning ? '扫描中…' : '扫描附近设备' }}</button>
          </div>

          <!-- 自动发现设备列表 -->
          <div class="kd-peer-box">
            <div v-if="scanning && discoveredPeers.length === 0" class="sv-note">
              正在搜索同 Wi-Fi 下开启了同步主机的 MoriTavern 设备…
            </div>
            <div v-else-if="remotePeers.length > 0" class="kd-peer-list">
              <button
                v-for="p in remotePeers"
                :key="p.host_id || p.url"
                type="button"
                class="kd-peer-item"
                :class="{ selected: peerUrl === `${p.ip}:${p.port}` || peerUrl === p.url }"
                @click="selectPeer(p)"
              >
                <span class="kd-peer-main">
                  <strong>{{ p.device_name }}</strong>
                  <code>{{ p.ip }}:{{ p.port }}</code>
                </span>
                <span class="kd-peer-action">
                  {{ peerUrl === `${p.ip}:${p.port}` || peerUrl === p.url ? '已选中' : '点击选用' }}
                </span>
              </button>
            </div>
            <div v-else-if="hasScanned" class="sv-note">
              暂未搜到其他设备（请确认对方已点击「开启局域网同步主机」且在同一 Wi-Fi；如路由器开启 AP 隔离，可在下方手填 IP:端口）。
            </div>
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">主机地址</label>
            <input
              v-model="peerUrl"
              type="text"
              class="sv-input"
              placeholder="点选上方设备自动填入，或直填 192.168.1.5:57081（免填 http://）"
              spellcheck="false"
            />
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">6 位配对码</label>
            <input
              ref="pairCodeInputRef"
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
              @click="onRunLanSync('both', 'merge')"
            >{{ busy ? '同步中…' : '一键双向增量同步' }}</button>
            <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunLanSync('pull', 'merge')">仅拉取</button>
            <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunLanSync('push', 'merge')">仅推送</button>
          </div>
          <details class="kd-mirror-box">
            <summary class="kd-mirror-summary">高级：单向镜像对齐（同步删减项 · 覆盖前自动快照）</summary>
            <p class="sv-note kd-mirror-desc">
              当你在主设备删减整理完角色卡或会话，希望另一端同步清理不再重复手动删除时使用；绝不覆盖本机 API 密钥，执行前自动备份 <code>backups/pre-mirror-*.db</code>。
            </p>
            <div class="sv-btn-row">
              <button
                type="button"
                class="sv-btn danger sv-btn-sm"
                :disabled="busy"
                @click="onRunLanSync('push', 'mirror')"
              >镜像推送（以本机为准）</button>
              <button
                type="button"
                class="sv-btn danger sv-btn-sm"
                :disabled="busy"
                @click="onRunLanSync('pull', 'mirror')"
              >镜像拉取（以对端为准）</button>
            </div>
          </details>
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
            placeholder="例如：192.168.1.10:5005/kedai 或 https://dav.jianguoyun.com/dav/kedai"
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
            @click="onRunWebdav('both', 'merge')"
          >{{ busy ? '同步中…' : '一键双向增量同步' }}</button>
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunWebdav('pull', 'merge')">仅拉取</button>
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunWebdav('push', 'merge')">仅上传</button>
        </div>
        <details class="kd-mirror-box">
          <summary class="kd-mirror-summary">高级：单向镜像对齐（同步删减项 · 覆盖前自动快照）</summary>
          <p class="sv-note kd-mirror-desc">
            镜像上传会同步清理云端孤立媒体；镜像拉取会以云端快照严格对齐本机（清理本机多余角色/会话/世界书/媒体），执行前自动备份 <code>backups/pre-mirror-*.db</code>，绝不覆盖本机 API 密钥。
          </p>
          <div class="sv-btn-row">
            <button
              type="button"
              class="sv-btn danger sv-btn-sm"
              :disabled="busy"
              @click="onRunWebdav('push', 'mirror')"
            >镜像上传（以本机为准）</button>
            <button
              type="button"
              class="sv-btn danger sv-btn-sm"
              :disabled="busy"
              @click="onRunWebdav('pull', 'mirror')"
            >镜像拉取（以云端为准）</button>
          </div>
        </details>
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
        安全保障：本次同步前已自动备份原库至 <code>{{ lastReport.backup_path || 'backups/pre-sync-latest.db' }}</code>。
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
.kd-lan-row,
.kd-lan-alts {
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
.kd-lan-chips {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
  flex: 1;
}
.kd-lan-chip {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  color: var(--sv-ink-soft);
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-lan-chip.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-lan-code {
  flex: 1;
  font-family: var(--font-mono);
  font-size: var(--text-lg);
  letter-spacing: 0.2em;
  color: var(--sv-pink-deep);
}
.kd-peer-box {
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
}
.kd-peer-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-peer-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  width: 100%;
  padding: var(--space-2) var(--space-2-5);
  border-radius: calc(var(--radius) * 0.8);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-peer-item:hover,
.kd-peer-item.selected {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-peer-main {
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
  min-width: 0;
}
.kd-peer-main strong {
  font-size: var(--text-xs);
}
.kd-peer-main code {
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
}
.kd-peer-action {
  font-size: var(--text-2xs);
  font-weight: 700;
  color: var(--sv-pink-deep);
  flex-shrink: 0;
}
.kd-sync-check {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.kd-mirror-box {
  margin-top: var(--space-1);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed color-mix(in srgb, var(--sv-red) 45%, var(--sv-line-strong));
  background: color-mix(in srgb, var(--sv-red) 5%, var(--sv-surface));
}
.kd-mirror-summary {
  cursor: pointer;
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-red);
  user-select: none;
}
.kd-mirror-desc {
  margin: var(--space-2) 0;
}
</style>
