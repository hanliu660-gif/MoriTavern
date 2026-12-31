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
import { receiveSyncResult } from '../../../composables/refreshSyncedData';
import { announceLanState } from '../../../composables/useLanReceipts';
import type { SyncConfirmation, SyncInventoryItem, SyncScope } from '../../../api/sync';
import { askConfirm, showToast } from '../../../composables/useFeedback';


// 复用同一顺序和键，确保镜像确认框与开关的同步范围一致。
export const syncScopes = [
  ['characters_worldbooks', '角色卡、角色文件与世界书', '角色卡、角色文件与世界书'],
  ['chats_and_usage', '会话、小手机日记与动态、剧情状态及用量', '会话、小手机与用量'],
  ['memory', '长期记忆与会话压缩', '记忆与压缩'],
  ['configs', '预设库、单卡绑定、面具、正则、脚本与群聊配置', '预设与便携配置'],
  ['avatars', '角色头像（小图，推荐开启）', '头像'],
  ['gallery_images', '聊天配图与生图画廊（占空间较大）', '画廊'],
] as const satisfies ReadonlyArray<readonly [keyof SyncScope, string, string]>;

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
  const inventory = ref<SyncInventoryItem[]>([]);

  type SyncTab = 'cloud' | 'lan' | 'webdav';
  const preference = 'mori:sync-tab';
  function preferredTab(): SyncTab {
    try {
      const saved = localStorage.getItem(preference);
      if (saved === 'lan' || saved === 'webdav') return saved;
    } catch { /* 无本地存储时使用默认页 */ }
    return 'cloud';
  }
  const selectedTab = ref<SyncTab>(preferredTab());
  const activeTab = computed({
    get: () => selectedTab.value,
    set: (tab: SyncTab) => {
      selectedTab.value = tab;
      try { localStorage.setItem(preference, tab); } catch { /* 不影响当前选择 */ }
    },
  });
  watch(() => [store.syncLanding, props.show] as const, ([target, show]) => {
    if (show && target) {
      selectedTab.value = target;
      store.syncLanding = null;
    }
  }, { immediate: true });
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
  const savingScope = ref(false);
  const scopeFailed = ref(false);
  const webdavTarget = (cfg: SyncConfigView) =>
    JSON.stringify([cfg.webdav_url.trim(), cfg.webdav_username.trim(), cfg.webdav_e2ee_enabled]);
  let savedWebdavTarget = '';
  const reloadRequired = ref(false);
  const scopeLocked = computed(() => busy.value || loading.value || savingScope.value);
  const syncBlocked = computed(() => scopeLocked.value || scopeFailed.value || reloadRequired.value);
  const mirrorBlocked = computed(() => syncBlocked.value || !config.value.revision);

  function requireReloadIfConflict(e: unknown): void {
    const problem = e as { status?: number; requiresSyncReload?: boolean } | null;
    if (problem?.status === 409 || problem?.requiresSyncReload) reloadRequired.value = true;
  }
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

  function confirmPreferences(saved: SyncConfigView): void {
    window.dispatchEvent(new CustomEvent('mori:sync-preferences-confirmed', { detail: saved }));
  }

  async function refresh(): Promise<void> {
    if (loading.value || savingScope.value) return;
    loading.value = true;
    try {
      const res = await getSyncConfig();
      savedWebdavTarget = webdavTarget(res.config);
      inventory.value = res.inventory ?? [];
      config.value = { ...res.config, scope: { ...res.config.scope } };
      confirmPreferences(res.config);
      scopeFailed.value = false;
      reloadRequired.value = false;
      lan.value = res.lan;
      announceLanState(lan.value);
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
      reloadRequired.value = true;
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
    if (syncBlocked.value) return;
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
    if (syncBlocked.value) return;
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
    if (syncBlocked.value) return;
    busy.value = true;
    setFeedback('');
    try {
      const confirmation = await confirmMirrorAction('cloud', direction, mode);
      if (confirmation === null) return;
      const { report, meta } = await receiveSyncResult(store, direction, () => runCloudSync(direction, mode, confirmation));
      lastReport.value = report;
      cloudMeta.value = meta;
      setFeedback(report.summary);
      await refresh();
    } catch (e) {
      requireReloadIfConflict(e);
      setFeedback(`加密云同步失败：${(e as Error).message}`, true);
    } finally {
      busy.value = false;
    }
  }

  async function onSaveScopeAndAuto(): Promise<void> {
    if (scopeLocked.value || reloadRequired.value) return;
    savingScope.value = true;
    // 防止保存期间（或失败后）继续按旧选项静默推送。仅保存成功或重新读取后解除。
    window.dispatchEvent(new Event('mori:sync-preferences-pending'));
    setFeedback('');
    try {
      const saved = await saveSyncConfig({
        expected_revision: config.value.revision,
        scope: { ...config.value.scope },
        auto_sync_enabled: config.value.auto_sync_enabled,
        sync_media: config.value.scope.avatars || config.value.scope.gallery_images,
      });
      config.value = { ...config.value, scope: { ...saved.scope }, revision: saved.revision,
        sync_media: saved.sync_media, auto_sync_enabled: saved.auto_sync_enabled };
      scopeFailed.value = false;
      confirmPreferences(saved);
      showToast('同步范围与自动同步偏好已保存', 'success');
    } catch (e) {
      scopeFailed.value = true;
      requireReloadIfConflict(e);
      setFeedback(`自动同步已暂停，保存同步偏好失败：${(e as Error).message}`, true);
    } finally {
      savingScope.value = false;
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
    if (syncBlocked.value) return;
    busy.value = true;
    setFeedback('');
    try {
      lan.value = await startLanSyncHost();
      announceLanState(lan.value);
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
      announceLanState(lan.value);
      setFeedback('局域网同步主机已关闭');
    } catch (e) {
      setFeedback(`关闭主机失败：${(e as Error).message}`, true);
    } finally {
      busy.value = false;
    }
  }

  async function confirmMirrorAction(
    channel: 'cloud' | 'lan' | 'webdav',
    direction: SyncDirection,
    mode: SyncMode,
  ): Promise<SyncConfirmation | undefined | null> {
    if (mode !== 'mirror') return undefined;
    const { revision, sync_media } = config.value;
    if (!revision || direction === 'both') {
      setFeedback('请更新主程序并重新读取同步设置，再选择单向镜像。', true);
      return null;
    }
    const isPush = direction === 'push';
    const remoteName = channel === 'cloud' ? '加密云端' : channel === 'lan' ? '对端主机设备' : 'WebDAV 云端';
    const targetLabel = isPush ? remoteName : '本机';
    const sourceLabel = isPush ? '本机' : remoteName;
    // 固定确认框展示的完整范围，异步返回后不再读取表单。
    const scope = { ...config.value.scope };
    if (!sync_media) scope.avatars = scope.gallery_images = false;
    const selected = syncScopes.filter(([key]) => scope[key]).map(([, , summary]) => summary);
    if (!selected.length) {
      setFeedback('请先勾选要同步的资料。', true);
      return null;
    }
    const accepted = await askConfirm({
      title: isPush ? `确认镜像推送（覆盖${targetLabel}）` : `确认镜像拉取（覆盖${targetLabel}）`,
      message:
        `将从「${sourceLabel}」同步${selected.join('、')}。
` +
        `「${targetLabel}」中仅在目标端存在的已选资料可能被删除，未选范围保留。` +
        (isPush ? '推送前请确认目标端已有备份。' : '覆盖前会自动备份本机数据库。') + '确认继续？',
      confirmText: isPush ? '确认镜像推送' : '确认镜像拉取',
      danger: true,
    });
    return accepted ? { revision, scope } : null;
  }

  async function onRunLanSync(direction: SyncDirection, mode: SyncMode = 'merge'): Promise<void> {
    if (!peerUrl.value.trim() || peerCode.value.trim().length !== 6) {
      setFeedback('请先点选附近设备（或填写主机地址）并输入 6 位配对码', true);
      return;
    }
    if (syncBlocked.value) return;
    busy.value = true;
    setFeedback('');
    try {
      const url = peerUrl.value.trim();
      const code = peerCode.value.trim();
      const confirmation = await confirmMirrorAction('lan', direction, mode);
      if (confirmation === null) return;
      const report = await receiveSyncResult(store, direction, () => runLanSync({
        lan_url: url,
        pair_code: code,
        direction,
        mode,
        confirmation,
        sync_media: confirmation ? confirmation.scope.avatars || confirmation.scope.gallery_images
          : config.value.scope.avatars || config.value.scope.gallery_images,
      }));
      lastReport.value = report;
      setFeedback(report.summary);
      await refresh();
    } catch (e) {
      requireReloadIfConflict(e);
      setFeedback(`局域网同步失败：${(e as Error).message}`, true);
    } finally {
      busy.value = false;
    }
  }

  async function onSaveWebdav(clearPassword = false, clearE2eePass = false): Promise<boolean> {
    if (syncBlocked.value) return false;
    busy.value = true;
    setFeedback('');
    try {
      const saved = await saveSyncConfig({
        expected_revision: config.value.revision,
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
      savedWebdavTarget = webdavTarget(saved);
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
      requireReloadIfConflict(e);
      setFeedback(`保存失败：${(e as Error).message}`, true);
      return false;
    } finally {
      busy.value = false;
    }
  }

  function webdavReady(): boolean {
    if (syncBlocked.value) return false;
    if (webdavTarget(config.value) !== savedWebdavTarget || passwordInput.value || webdavE2eePassInput.value) {
      setFeedback('请先保存 WebDAV 配置，再核对目标并测试或同步。', true);
      return false;
    }
    return true;
  }

  async function onTestWebdav(): Promise<void> {
    if (!webdavReady()) return;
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
    if (!webdavReady()) return;
    busy.value = true;
    setFeedback('');
    try {
      const confirmation = await confirmMirrorAction('webdav', direction, mode);
      if (confirmation === null) return;
      const report = await receiveSyncResult(store, direction, () => runWebdavSync(direction, mode, confirmation));
      lastReport.value = report;
      setFeedback(report.summary);
      await refresh();
    } catch (e) {
      requireReloadIfConflict(e);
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
    inventory,
    stripHttpScheme,
    formatBytes,
    quotaPercent,
    quotaTone,
    showInviteField,
    hostUrls,
    currentHostDisplay,
    remotePeers,
    copyText,
    refreshCloudMetaSilent,
    onProbeCloudServer,
    onCloudSubmit,
    onCloudLogout,
    onClearCloudMedia,
    onRunCloudSync,
    onSaveScopeAndAuto,
    scopeLocked,
    scopeFailed,
    reloadRequired,
    syncBlocked,
    mirrorBlocked,
    savingScope,
    reloadSyncConfig: async () => {
      setFeedback('');
      await refresh();
    },
    onScanLanPeers,
    selectPeer,
    onStartLanHost,
    onStopLanHost,
    onRunLanSync,
    onSaveWebdav,
    onTestWebdav,
    onRunWebdav,
  };
}
