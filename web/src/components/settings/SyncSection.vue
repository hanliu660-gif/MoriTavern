<script setup lang="ts">
// 设置区：多端增量同步（05 数据与记忆 → 多端同步）。
// 三模式清爽收口：
// Tab 1 自建云账号（零知识端到端加密 E2EE，默认留空自建优先、绝不强制登录、实时空间配额条）；
// Tab 2 局域网直连（同 Wi-Fi 自动发现附近设备 + 6 位配对码秒同步）；
// Tab 3 WebDAV 网盘（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud，支持端到端加密 MORIENC1）。
// 底部共享卡片：自定义同步内容（6 项勾选，画廊默认关省空间）+ 自动增量同步开关（默认关）。
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import {
  clearCloudMedia,
  DEFAULT_SYNC_SCOPE,
  discoverLanSyncPeers,
  getCloudInfo,
  getCloudMeta,
  getSyncConfig,
  loginCloudAccount,
  logoutCloudAccount,
  recoverCloudAccount,
  registerCloudAccount,
  runCloudSync,
  runLanSync,
  runWebdavSync,
  saveSyncConfig,
  startLanSyncHost,
  stopLanSyncHost,
  testWebdavSync,
  type CloudServerInfo,
  type CloudVaultMeta,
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

const activeTab = ref<'cloud' | 'lan' | 'webdav'>('cloud');
const tabsRef = ref<HTMLElement | null>(null);
const { hasThumb, thumbStyle } = useSlidingIndicator(
  tabsRef,
  () => `${activeTab.value}:${props.show ? 1 : 0}`,
);

const config = ref<SyncConfigView>({
  webdav_url: '',
  webdav_username: '',
  has_password: false,
  webdav_e2ee_enabled: false,
  has_webdav_e2ee_passphrase: false,
  sync_media: true,
  device_name: '',
  cloud_url: '',
  cloud_username: '',
  cloud_logged_in: false,
  cloud_last_rev: 0,
  auto_sync_enabled: false,
  scope: { ...DEFAULT_SYNC_SCOPE },
  last_sync_at: null,
  last_sync_summary: '',
});

// 云账号（E2EE）表单状态
const cloudAuthMode = ref<'login' | 'register' | 'recover'>('login');
const cloudUrlInput = ref('');
const cloudUsernameInput = ref('');
const cloudPasswordInput = ref('');
const cloudInviteInput = ref('');
const cloudRecoveryKeyInput = ref('');
const cloudServerInfo = ref<CloudServerInfo | null>(null);
const probingCloud = ref(false);
const cloudMeta = ref<CloudVaultMeta | null>(null);
const freshRecoveryKey = ref('');
const recoveryConfirmed = ref(false);

// WebDAV 表单状态
const passwordInput = ref('');
const webdavE2eePassInput = ref('');

// 局域网直连状态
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

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

const quotaPercent = computed<number>(() => {
  const m = cloudMeta.value;
  if (!m || !m.quota_bytes) return 0;
  return Math.min(100, Math.round((m.used_bytes / m.quota_bytes) * 100));
});

const quotaTone = computed<'ok' | 'warn' | 'danger'>(() => {
  if (quotaPercent.value >= 90) return 'danger';
  if (quotaPercent.value >= 75) return 'warn';
  return 'ok';
});

const showInviteField = computed<boolean>(() => {
  if (cloudAuthMode.value !== 'register') return false;
  if (!cloudServerInfo.value) return true;
  return cloudServerInfo.value.register_mode === 'invite_only';
});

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

async function refreshCloudMetaSilent(): Promise<void> {
  if (!config.value.cloud_logged_in) {
    cloudMeta.value = null;
    return;
  }
  try {
    cloudMeta.value = await getCloudMeta();
  } catch {
    // 离线时不打扰用户
  }
}

async function refresh(): Promise<void> {
  loading.value = true;
  try {
    const res = await getSyncConfig();
    config.value = res.config;
    lan.value = res.lan;
    selectedHostIdx.value = 0;
    if (!cloudUrlInput.value && res.config.cloud_url) {
      cloudUrlInput.value = res.config.cloud_url;
    }
    if (res.config.cloud_logged_in) {
      void refreshCloudMetaSilent();
    } else {
      cloudMeta.value = null;
    }
  } catch (e) {
    setFeedback(`读取同步配置失败：${(e as Error).message}`, true);
  } finally {
    loading.value = false;
  }
}

async function onProbeCloudServer(): Promise<void> {
  const url = cloudUrlInput.value.trim();
  if (!url) {
    setFeedback('请先填写自建同步服务器地址（例如 https://your-sync.example/sync）', true);
    return;
  }
  probingCloud.value = true;
  setFeedback('');
  try {
    const info = await getCloudInfo(url);
    cloudServerInfo.value = info;
    const modeLabel =
      info.register_mode === 'invite_only'
        ? '邀请码注册'
        : info.register_mode === 'closed'
          ? '暂停新注册'
          : '开放注册';
    setFeedback(
      `节点连接成功（v${info.version} · ${modeLabel} · 默认配额 ${formatBytes(info.default_quota_bytes)} · 单媒体上限 ${formatBytes(info.max_media_bytes)}）`,
    );
  } catch (e) {
    cloudServerInfo.value = null;
    setFeedback(`探测节点失败：${(e as Error).message}`, true);
  } finally {
    probingCloud.value = false;
  }
}

async function onCloudSubmit(): Promise<void> {
  const url = cloudUrlInput.value.trim();
  const uname = cloudUsernameInput.value.trim();
  const pw = cloudPasswordInput.value;
  if (!url) {
    setFeedback('请先填写自建同步服务器地址', true);
    return;
  }
  if (!uname) {
    setFeedback('请填写用户名（任意代号，请勿填邮箱/手机号）', true);
    return;
  }
  if (pw.length < 6) {
    setFeedback('主密码至少需要 6 位字符', true);
    return;
  }
  busy.value = true;
  setFeedback('');
  try {
    if (cloudAuthMode.value === 'register') {
      const res = await registerCloudAccount({
        cloud_url: url,
        username: uname,
        password: pw,
        invite_code: cloudInviteInput.value.trim() || undefined,
      });
      config.value = res.config;
      cloudPasswordInput.value = '';
      cloudInviteInput.value = '';
      freshRecoveryKey.value = res.recovery_key || '';
      recoveryConfirmed.value = false;
      setFeedback('零知识云账号注册成功！请务必立刻复制保存下方恢复密钥（忘记主密码的唯一救回凭证）。');
      await refreshCloudMetaSilent();
    } else if (cloudAuthMode.value === 'login') {
      const res = await loginCloudAccount({
        cloud_url: url,
        username: uname,
        password: pw,
      });
      config.value = res.config;
      cloudPasswordInput.value = '';
      setFeedback(`已登录 @${res.config.cloud_username}（本地已解包端到端加密密钥）`);
      await refreshCloudMetaSilent();
    } else {
      if (!cloudRecoveryKeyInput.value.trim()) {
        setFeedback('请粘贴注册时保存的恢复密钥（MORI-...）', true);
        return;
      }
      const res = await recoverCloudAccount({
        cloud_url: url,
        username: uname,
        recovery_key: cloudRecoveryKeyInput.value.trim(),
        new_password: pw,
      });
      config.value = res.config;
      cloudPasswordInput.value = '';
      cloudRecoveryKeyInput.value = '';
      cloudAuthMode.value = 'login';
      setFeedback('主密码已凭恢复密钥重置并自动登录，云端加密数据完好保留！');
      await refreshCloudMetaSilent();
    }
  } catch (e) {
    setFeedback(`${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onCloudLogout(): Promise<void> {
  const ok = await askConfirm({
    title: '退出云同步账号',
    message: '退出仅清除本机保存的同步令牌与本地密钥缓存，不会删除本机任何角色卡或聊天记录，也不会删除云端数据。确认退出？',
    confirmText: '确认退出',
  });
  if (!ok) return;
  busy.value = true;
  try {
    config.value = await logoutCloudAccount();
    cloudMeta.value = null;
    freshRecoveryKey.value = '';
    setFeedback('已退出云同步账号（本地数据完全保留）');
  } catch (e) {
    setFeedback(`退出失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onClearCloudMedia(): Promise<void> {
  const ok = await askConfirm({
    title: '清空云端媒体缓存释放配额',
    message: '仅删除云端保存的加密头像与画廊图片以释放服务器配额，不会删除云端的角色卡/聊天记录/世界书快照，也不会删除你本机的任何图片。确认清理？',
    confirmText: '确认释放配额',
    danger: true,
  });
  if (!ok) return;
  busy.value = true;
  setFeedback('');
  try {
    const res = await clearCloudMedia();
    setFeedback(`已清理云端 ${res.deleted_count} 个加密媒体，释放 ${formatBytes(res.freed_bytes)} 空间`);
    await refreshCloudMetaSilent();
  } catch (e) {
    setFeedback(`清理失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onRunCloudSync(direction: SyncDirection, mode: SyncMode = 'merge'): Promise<void> {
  if (mode === 'mirror' && (direction === 'push' || direction === 'pull')) {
    const ok = await confirmMirrorAction('cloud', direction);
    if (!ok) return;
  }
  busy.value = true;
  setFeedback('');
  try {
    const { report, meta } = await runCloudSync(direction, mode);
    lastReport.value = report;
    cloudMeta.value = meta;
    setFeedback(report.summary);
    await afterPullRefresh(direction);
  } catch (e) {
    setFeedback(`加密云同步失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onSaveScopeAndAuto(): Promise<void> {
  try {
    const saved = await saveSyncConfig({
      scope: { ...config.value.scope },
      auto_sync_enabled: config.value.auto_sync_enabled,
      sync_media: config.value.scope.avatars || config.value.scope.gallery_images,
    });
    config.value = saved;
    showToast('同步范围与自动同步偏好已保存', 'success');
  } catch (e) {
    setFeedback(`保存同步偏好失败：${(e as Error).message}`, true);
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

async function confirmMirrorAction(
  channel: 'cloud' | 'lan' | 'webdav',
  direction: 'push' | 'pull',
): Promise<boolean> {
  const isPush = direction === 'push';
  const remoteName = channel === 'cloud' ? '加密云端' : channel === 'lan' ? '对端主机设备' : 'WebDAV 云端';
  const targetLabel = isPush ? remoteName : '本机';
  const sourceLabel = isPush ? '本机' : remoteName;
  return askConfirm({
    title: isPush ? `确认镜像推送（覆盖${targetLabel}）` : `确认镜像拉取（覆盖${targetLabel}）`,
    message:
      `镜像模式会以「${sourceLabel}」为唯一基准严格对齐「${targetLabel}」，` +
      `并在「${targetLabel}」删除源端已移除的角色卡、会话历史、世界书、便携配置` +
      `${config.value.scope.avatars || config.value.scope.gallery_images ? '及孤立头像/配图' : ''}。` +
      `本机 API 密钥不受影响，且本机被覆盖前会自动落盘 backups/pre-mirror-*.db 快照。确认继续？`,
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
      sync_media: config.value.scope.avatars || config.value.scope.gallery_images,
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

async function onSaveWebdav(clearPassword = false, clearE2eePass = false): Promise<boolean> {
  busy.value = true;
  setFeedback('');
  try {
    const saved = await saveSyncConfig({
      webdav_url: config.value.webdav_url,
      webdav_username: config.value.webdav_username,
      webdav_password: passwordInput.value || undefined,
      clear_password: clearPassword,
      webdav_e2ee_enabled: config.value.webdav_e2ee_enabled,
      webdav_e2ee_passphrase: webdavE2eePassInput.value || undefined,
      clear_webdav_e2ee_passphrase: clearE2eePass,
      sync_media: config.value.scope.avatars || config.value.scope.gallery_images,
      device_name: config.value.device_name,
      scope: { ...config.value.scope },
      auto_sync_enabled: config.value.auto_sync_enabled,
    });
    config.value = saved;
    passwordInput.value = '';
    webdavE2eePassInput.value = '';
    setFeedback(
      clearPassword
        ? '已清除 WebDAV 密码'
        : clearE2eePass
          ? '已清除 WebDAV 加密口令'
          : 'WebDAV 与端到端加密配置已保存（敏感凭证均走本机加密存储）',
    );
    return true;
  } catch (e) {
    setFeedback(`保存失败：${(e as Error).message}`, true);
    return false;
  } finally {
    busy.value = false;
  }
}

async function onTestWebdav(): Promise<void> {
  if (passwordInput.value || webdavE2eePassInput.value) {
    const ok = await onSaveWebdav(false, false);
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
  if (passwordInput.value || webdavE2eePassInput.value) {
    const ok = await onSaveWebdav(false, false);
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
});

watch(
  () => [props.show, activeTab.value] as const,
  ([visible, tab]) => {
    if (visible && tab === 'lan' && !hasScanned.value) {
      void onScanLanPeers();
    }
    if (visible && tab === 'cloud' && config.value.cloud_logged_in) {
      void refreshCloudMetaSilent();
    }
  },
);
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme yellow" /> 多端增量同步</div>
    <div class="sv-stack">
      <p class="sv-note">
        完全可选、绝不强制登录；支持自建零知识端到端加密（E2EE）云同步、局域网直连与 WebDAV 网盘。
        拉取前自动备份本地库，且永久排除本机 API 密钥。
      </p>

      <!-- 三模式滑块切换 -->
      <div ref="tabsRef" class="kd-sync-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist">
        <span class="sv-seg-thumb kd-sync-thumb" :style="thumbStyle" aria-hidden="true" />
        <button
          type="button"
          role="tab"
          class="kd-sync-tab"
          :class="{ active: activeTab === 'cloud' }"
          @click="activeTab = 'cloud'"
        >自建云账号（E2EE）</button>
        <button
          type="button"
          role="tab"
          class="kd-sync-tab"
          :class="{ active: activeTab === 'lan' }"
          @click="activeTab = 'lan'"
        >局域网直连</button>
        <button
          type="button"
          role="tab"
          class="kd-sync-tab"
          :class="{ active: activeTab === 'webdav' }"
          @click="activeTab = 'webdav'"
        >WebDAV 网盘</button>
      </div>

      <!-- 模式 1：自建零知识 E2EE 云账号 -->
      <section v-if="activeTab === 'cloud'" class="kd-sync-card">
        <div class="kd-sync-card-head">
          <strong>零知识端到端加密云同步</strong>
          <span v-if="config.cloud_logged_in" class="kd-sync-pill on">E2EE 已登录</span>
          <span v-else class="kd-sync-pill">自建优先 · 默认离线</span>
        </div>

        <!-- 注册成功后一次性恢复密钥备份强提示 -->
        <div v-if="freshRecoveryKey" class="kd-recovery-alert">
          <div class="kd-recovery-title">⚠️ 请立即保存您的恢复密钥（仅展示这一次）</div>
          <p class="sv-note">
            因采用真·零知识端到端加密，服务端无法重置主密码。若日后忘记主密码，凭此恢复密钥是救回全部云端数据的唯一途径：
          </p>
          <div class="kd-recovery-code-row">
            <code class="kd-recovery-code">{{ freshRecoveryKey }}</code>
            <button
              type="button"
              class="sv-btn primary sv-btn-sm"
              @click="copyText(freshRecoveryKey, '恢复密钥')"
            >一键复制</button>
          </div>
          <label class="kd-sync-check">
            <input v-model="recoveryConfirmed" type="checkbox" />
            <span>我已妥善抄录或保存该恢复密钥</span>
          </label>
          <div class="sv-btn-row">
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="!recoveryConfirmed"
              @click="freshRecoveryKey = ''"
            >关闭此提示</button>
          </div>
        </div>

        <!-- 已登录工作台 -->
        <template v-if="config.cloud_logged_in">
          <div class="kd-cloud-banner">
            <div class="kd-cloud-user-row">
              <div>
                <strong class="kd-cloud-username">@{{ config.cloud_username }}</strong>
                <div class="kd-cloud-host">{{ config.cloud_url }}</div>
              </div>
              <span class="kd-sync-pill">版本 r{{ cloudMeta?.rev ?? config.cloud_last_rev }}</span>
            </div>

            <!-- 实时空间配额进度条 -->
            <div class="kd-quota-wrap">
              <div class="kd-quota-head">
                <span>云端加密空间占用</span>
                <span class="sv-tnum">
                  <template v-if="cloudMeta">
                    {{ formatBytes(cloudMeta.used_bytes) }} / {{ formatBytes(cloudMeta.quota_bytes) }}（{{ quotaPercent }}%）
                  </template>
                  <template v-else>点击右侧刷新查看实时配额</template>
                </span>
              </div>
              <div class="kd-quota-bar" role="progressbar" :aria-valuenow="quotaPercent" aria-valuemin="0" aria-valuemax="100">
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
              :disabled="busy"
              @click="onRunCloudSync('both', 'merge')"
            >{{ busy ? '加密同步中…' : '一键双向加密同步' }}</button>
            <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunCloudSync('pull', 'merge')">仅拉取</button>
            <button type="button" class="sv-btn ghost" :disabled="busy" @click="onRunCloudSync('push', 'merge')">仅推送</button>
          </div>

          <div class="sv-btn-row">
            <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="refreshCloudMetaSilent">刷新配额</button>
            <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="onClearCloudMedia">清空云端媒体缓存</button>
            <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="onCloudLogout">退出登录</button>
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
                :disabled="busy"
                @click="onRunCloudSync('push', 'mirror')"
              >镜像推送（以本机为准）</button>
              <button
                type="button"
                class="sv-btn danger sv-btn-sm"
                :disabled="busy"
                @click="onRunCloudSync('pull', 'mirror')"
              >镜像拉取（以云端为准）</button>
            </div>
          </details>
        </template>

        <!-- 未登录表单（自建优先：地址默认留空，不硬编码私服） -->
        <template v-else>
          <p class="sv-note">
            填入你自建的开源 <code>mori-sync-server</code> 节点地址即可使用（纯 MIT 开源，Docker 一键部署，未填写前绝不发起任何网络请求）。
            所有数据均在本机通过 <code>AES-256-GCM</code> 端到端加密后上传，服务端无法解密任何内容。
          </p>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">同步节点</label>
            <input
              v-model="cloudUrlInput"
              type="text"
              class="sv-input"
              placeholder="填写自建节点地址，如 https://your-sync.example/sync"
              spellcheck="false"
            />
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="probingCloud || busy"
              @click="onProbeCloudServer"
            >{{ probingCloud ? '探测中…' : '探测节点' }}</button>
          </div>

          <div class="kd-auth-mode-row">
            <button
              type="button"
              class="kd-lan-chip"
              :class="{ active: cloudAuthMode === 'login' }"
              @click="cloudAuthMode = 'login'"
            >登录已有账号</button>
            <button
              type="button"
              class="kd-lan-chip"
              :class="{ active: cloudAuthMode === 'register' }"
              @click="cloudAuthMode = 'register'"
            >注册新账号</button>
            <button
              type="button"
              class="kd-lan-chip"
              :class="{ active: cloudAuthMode === 'recover' }"
              @click="cloudAuthMode = 'recover'"
            >忘记密码（恢复密钥）</button>
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">用户名</label>
            <input
              v-model="cloudUsernameInput"
              type="text"
              class="sv-input"
              placeholder="3–32 位字母/数字/下划线（请勿填写邮箱或手机号）"
              spellcheck="false"
            />
          </div>

          <div v-if="cloudAuthMode === 'recover'" class="sv-inp-row">
            <label class="sv-inp-tag">恢复密钥</label>
            <input
              v-model="cloudRecoveryKeyInput"
              type="text"
              class="sv-input"
              placeholder="粘贴注册时保存的 MORI-XXXX-XXXX-... 恢复密钥"
              spellcheck="false"
            />
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">{{ cloudAuthMode === 'recover' ? '新主密码' : '主密码' }}</label>
            <input
              v-model="cloudPasswordInput"
              type="password"
              autocomplete="off"
              class="sv-input"
              placeholder="至少 6 位（仅在本地派生加密密钥，永不明文发送）"
            />
          </div>

          <div v-if="showInviteField" class="sv-inp-row">
            <label class="sv-inp-tag">邀请码</label>
            <input
              v-model="cloudInviteInput"
              type="text"
              class="sv-input"
              :placeholder="cloudServerInfo?.register_mode === 'invite_only' ? '该自建节点开启了邀请码防蹭盘，请填写邀请码' : '可选：若自建节点启用邀请码请填写，开放节点留空'"
              spellcheck="false"
            />
          </div>

          <div class="sv-btn-row">
            <button
              type="button"
              class="sv-btn primary sv-btn-fill"
              :disabled="busy"
              @click="onCloudSubmit"
            >
              {{
                busy
                  ? '本地密钥派生与连接中…'
                  : cloudAuthMode === 'register'
                    ? '生成本地密钥并注册'
                    : cloudAuthMode === 'recover'
                      ? '验证恢复密钥并重设密码'
                      : '零知识加密登录'
              }}
            </button>
          </div>
        </template>
      </section>

      <!-- 模式 2：局域网直连 -->
      <div v-else-if="activeTab === 'lan'" class="kd-sync-grid">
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

      <!-- 模式 3：标准 / 端到端加密 WebDAV -->
      <section v-else class="kd-sync-card">
        <div class="kd-sync-card-head">
          <strong>标准 / 加密 WebDAV 同步</strong>
          <span class="sv-note">兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud</span>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">WebDAV 地址</label>
          <input
            v-model="config.webdav_url"
            type="text"
            class="sv-input"
            placeholder="例如：192.168.1.10:5005/mori 或 https://dav.jianguoyun.com/dav/mori"
            spellcheck="false"
          />
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">账号</label>
          <input
            v-model="config.webdav_username"
            type="text"
            class="sv-input"
            placeholder="WebDAV 用户名"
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
            @click="onSaveWebdav(true, false)"
          >清除</button>
        </div>

        <label class="kd-sync-check">
          <input v-model="config.webdav_e2ee_enabled" type="checkbox" />
          <span>启用 WebDAV 端到端加密（上传前本地 AES-256-GCM 封装，网盘服务商无法查看内容）</span>
        </label>

        <div v-if="config.webdav_e2ee_enabled" class="sv-inp-row">
          <label class="sv-inp-tag">加密口令</label>
          <input
            v-model="webdavE2eePassInput"
            type="password"
            autocomplete="off"
            class="sv-input"
            :placeholder="config.has_webdav_e2ee_passphrase ? '已加密保存（多端须填写相同口令）' : '至少 4 位，所有设备须一致'"
          />
          <button
            v-if="config.has_webdav_e2ee_passphrase"
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="busy"
            @click="onSaveWebdav(false, true)"
          >清除</button>
        </div>

        <div class="sv-btn-row">
          <button type="button" class="sv-btn ghost" :disabled="busy" @click="onSaveWebdav(false, false)">保存配置</button>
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
            镜像上传会同步清理云端孤立媒体；镜像拉取会以云端快照严格对齐本机（执行前自动备份 <code>backups/pre-mirror-*.db</code>，绝不覆盖本机 API 密钥）。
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

      <!-- 共享卡片：自定义同步内容（6 项勾选）+ 自动增量同步 -->
      <section class="kd-sync-card">
        <div class="kd-sync-card-head">
          <strong>自定义同步内容与自动同步</strong>
          <span class="sv-note">按需勾选省空间 · 永久排除 API 密钥</span>
        </div>
        <div class="kd-scope-grid">
          <label class="kd-sync-check">
            <input v-model="config.scope.characters_worldbooks" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>角色卡与世界书</span>
          </label>
          <label class="kd-sync-check">
            <input v-model="config.scope.chats_and_usage" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>聊天记录与累计 Token</span>
          </label>
          <label class="kd-sync-check">
            <input v-model="config.scope.memory" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>长期记忆与会话压缩</span>
          </label>
          <label class="kd-sync-check">
            <input v-model="config.scope.configs" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>面具 / 正则 / 脚本 / 群聊配置</span>
          </label>
          <label class="kd-sync-check">
            <input v-model="config.scope.avatars" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>角色头像（小图，推荐开启）</span>
          </label>
          <label class="kd-sync-check">
            <input v-model="config.scope.gallery_images" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>聊天配图与生图画廊（占空间较大）</span>
          </label>
        </div>

        <label class="kd-sync-check kd-auto-sync-row">
          <input v-model="config.auto_sync_enabled" type="checkbox" @change="onSaveScopeAndAuto" />
          <span>开启自动增量同步（默认关闭；启动 10 秒后静默拉取，回复结束 45 秒后静默推送，仅对已登录云账号或已配置 WebDAV 生效）</span>
        </label>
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
  padding: var(--space-1-5) var(--space-2);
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
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  border: var(--bw-thin) solid var(--sv-line);
}
.kd-sync-pill.on {
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  border-color: transparent;
}
.kd-auth-mode-row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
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
  background: #d9822b;
}
.kd-quota-fill.danger {
  background: var(--sv-red);
}
.kd-recovery-alert {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: 1.5px solid color-mix(in srgb, #d9822b 65%, var(--sv-line-strong));
  background: color-mix(in srgb, #d9822b 9%, var(--sv-surface));
}
.kd-recovery-title {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink);
}
.kd-recovery-code-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-wrap: wrap;
}
.kd-recovery-code {
  flex: 1;
  min-width: 0;
  padding: var(--space-2);
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-bg);
  border: var(--bw-thin) solid var(--sv-line-strong);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--sv-ink);
  word-break: break-all;
  user-select: all;
}
.kd-scope-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
  gap: var(--space-2);
}
.kd-auto-sync-row {
  padding-top: var(--space-2);
  border-top: var(--bw-thin) dashed var(--sv-line);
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
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.kd-sync-check input[type='checkbox'] {
  margin-top: 2px;
  flex-shrink: 0;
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
