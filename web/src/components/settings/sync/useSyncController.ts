// 设置区：多端增量同步（05 数据与记忆 → 多端同步）。
// 三模式清爽收口：
// Tab 1 自建云账号（零知识端到端加密 E2EE，默认留空自建优先、绝不强制登录、实时空间配额条）；
// Tab 2 局域网直连（同 Wi-Fi 自动发现附近设备 + 6 位配对码秒同步）；
// Tab 3 WebDAV 网盘（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud，支持端到端加密 MORIENC1）。
// 底部共享卡片：自定义同步内容（6 项勾选，画廊默认关省空间）+ 自动增量同步开关（默认关）。
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../../store';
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
} from '../../../api/sync';
import { useSlidingIndicator } from '../../../composables/useSlidingIndicator';
import { useUserPersona } from '../../../composables/useUserPersona';
import { askConfirm, showToast } from '../../../composables/useFeedback';


export function stripHttpScheme(url: string): string {
  return url.replace(/^http:\/\//i, '');
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

export function useSyncController(props: { show: boolean }) {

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

  return {
    activeTab,
    tabsRef,
    hasThumb,
    thumbStyle,
    config,
    cloudAuthMode,
    cloudUrlInput,
    cloudUsernameInput,
    cloudPasswordInput,
    cloudInviteInput,
    cloudRecoveryKeyInput,
    cloudServerInfo,
    probingCloud,
    cloudMeta,
    freshRecoveryKey,
    recoveryConfirmed,
    passwordInput,
    webdavE2eePassInput,
    lan,
    selectedHostIdx,
    peerUrl,
    peerCode,
    pairCodeInputRef,
    discoveredPeers,
    scanning,
    hasScanned,
    loading,
    busy,
    feedback,
    feedbackErr,
    lastReport,
    stripHttpScheme,
    formatBytes,
    quotaPercent,
    quotaTone,
    showInviteField,
    hostUrls,
    currentHostDisplay,
    remotePeers,
    setFeedback,
    copyText,
    refreshCloudMetaSilent,
    refresh,
    onProbeCloudServer,
    onCloudSubmit,
    onCloudLogout,
    onClearCloudMedia,
    onRunCloudSync,
    onSaveScopeAndAuto,
    onScanLanPeers,
    selectPeer,
    onStartLanHost,
    onStopLanHost,
    afterPullRefresh,
    confirmMirrorAction,
    onRunLanSync,
    onSaveWebdav,
    onTestWebdav,
    onRunWebdav,
  };
}
