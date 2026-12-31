<script setup lang="ts">
// 设置区：多端增量同步（05 数据与记忆 → 多端同步）；状态与同步动作已拆至 sync/useSyncController.ts。
import { useLocalPanel } from '../../composables/useLocalPanel';
import { useTabDirection } from '../../composables/useTabDirection';
import { syncScopes, useSyncController } from './sync/useSyncController';

const props = withDefaults(defineProps<{ show?: boolean }>(), { show: true });

const controls = useSyncController(props);
const {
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
  freshRecoveryKey,
  recoveryConfirmed,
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
  showInviteField,
  hostUrls,
  currentHostDisplay,
  remotePeers,
  copyText,
  onProbeCloudServer,
  onCloudSubmit,
  onCloudLogout,
  onSaveScopeAndAuto,
  scopeLocked,
  scopeFailed,
  reloadRequired,
  syncBlocked,
  mirrorBlocked,
  savingScope,
  reloadSyncConfig,
  onScanLanPeers,
  selectPeer,
  onStartLanHost,
  onStopLanHost,
  onRunLanSync,
} = controls;
const { component: WebdavSettings, failed: webdavFailed, retry: retryWebdav } = useLocalPanel(
  () => props.show && activeTab.value === 'webdav', () => import('./sync/WebdavSettings.vue'),
);
const { component: CloudAccount, failed: accountFailed, retry: retryAccount } = useLocalPanel(
  () => props.show && activeTab.value === 'cloud' && config.value.cloud_logged_in,
  () => import('./sync/CloudAccount.vue'),
);
const syncTabs = [
  ['cloud', '自建云账号（E2EE）'],
  ['lan', '局域网直连'],
  ['webdav', 'WebDAV 网盘'],
] as const;
const authModes = [
  ['login', '登录已有账号'],
  ['register', '注册新账号'],
  ['recover', '忘记密码（恢复密钥）'],
] as const;
const direction = useTabDirection(() => activeTab.value, syncTabs.map(([key]) => key), () => props.show);
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme yellow" /> 多端增量同步</div>
    <div class="sv-stack">
      <p class="sv-note">
        完全可选、绝不强制登录；支持自建零知识端到端加密（E2EE）云同步、局域网直连与 WebDAV 网盘。
        拉取前自动备份本地库，且永久排除本机 API 密钥。
      </p>

      <div v-if="reloadRequired" role="alert">
        <p class="sv-note">{{ feedback || '同步设置需重新读取，请核对后再操作。' }}</p>
        <button type="button" class="sv-btn ghost" :disabled="scopeLocked" @click="reloadSyncConfig">重新读取已保存的设置</button>
      </div>

      <!-- 三模式滑块切换 -->
      <div ref="tabsRef" class="kd-sync-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist">
        <span class="sv-seg-thumb kd-sync-thumb" :style="thumbStyle" aria-hidden="true" />
        <button
          v-for="[tab, label] in syncTabs"
          :key="tab"
          type="button"
          role="tab"
          :aria-selected="activeTab === tab"
          class="kd-sync-tab"
          :class="{ active: activeTab === tab }"
          @click="activeTab = tab"
        >{{ label }}</button>
      </div>

      <!-- 模式 1：自建零知识 E2EE 云账号 -->
      <section v-if="activeTab === 'cloud'" class="kd-sync-card" :class="direction">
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
          <CloudAccount v-if="CloudAccount" :controls="controls" />
          <div v-else-if="accountFailed" role="alert">
            云账号面板加载失败
            <button type="button" class="sv-btn ghost" @click="retryAccount">重试加载</button>
            <button type="button" class="sv-btn ghost" :disabled="scopeLocked" @click="onCloudLogout">退出登录</button>
          </div>
          <p v-else role="status" class="sv-note">正在加载云账号面板…</p>
        </template>

        <!-- 未登录表单（自建优先：地址默认留空，不硬编码私服） -->
        <template v-else>
          <p class="sv-note">
            填入你自建的 <code>mori-sync-server</code> 节点地址即可使用。服务端支持 Docker 部署，森屿自有部分采用 MITNC-1.0。未填写地址前不会发起同步请求。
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
              v-for="[mode, label] in authModes"
              :key="mode"
              type="button"
              class="kd-lan-chip"
              :class="{ active: cloudAuthMode === mode }"
              :aria-pressed="cloudAuthMode === mode"
              @click="cloudAuthMode = mode"
            >{{ label }}</button>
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
              :disabled="syncBlocked"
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
      <div v-else-if="activeTab === 'lan'" class="kd-sync-grid" :class="direction">
        <p class="sv-note" style="grid-column: 1 / -1">局域网单次推送的压缩包上限为 64 MiB，超限时请分批勾选或使用整库备份。旧版主机仅支持普通拉取。</p>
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
              :disabled="syncBlocked"
              @click="onStartLanHost"
            >开启局域网同步主机</button>
            <button
              v-else
              type="button"
              class="sv-btn ghost"
              :disabled="scopeLocked"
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
              :disabled="syncBlocked"
              @click="onRunLanSync('both', 'merge')"
            >{{ busy ? '同步中…' : '一键双向增量同步' }}</button>
            <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onRunLanSync('pull', 'merge')">对方设备 → 本机（拉取）</button>
            <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onRunLanSync('push', 'merge')">本机 → 对方设备（推送）</button>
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
                :disabled="mirrorBlocked"
                @click="onRunLanSync('push', 'mirror')"
              >镜像推送（以本机为准）</button>
              <button
                type="button"
                class="sv-btn danger sv-btn-sm"
                :disabled="mirrorBlocked"
                @click="onRunLanSync('pull', 'mirror')"
              >镜像拉取（以对端为准）</button>
            </div>
          </details>
        </section>
      </div>

      <!-- 模式 3：标准 / 端到端加密 WebDAV -->
      <WebdavSettings v-else-if="WebdavSettings" :controls="controls" :class="direction" />
      <section v-else-if="webdavFailed" class="kd-sync-card" role="alert">
        未能加载 WebDAV 设置。已有输入仍保留。
        <button type="button" class="sv-btn ghost" @click="retryWebdav">重试加载</button>
      </section>
      <section v-else class="kd-sync-card" role="status">正在加载 WebDAV 设置…</section>

      <!-- 共享卡片：自定义同步内容（6 项勾选）+ 自动增量同步 -->
      <section class="kd-sync-card">
        <div class="kd-sync-card-head">
          <strong>自定义同步内容与自动同步</strong>
          <span class="sv-note">按需勾选省空间 · 永久排除 API 密钥</span>
        </div>
        <p v-if="savingScope" role="status" class="sv-note">正在保存同步范围，完成后可继续同步。</p>
        <div v-else-if="scopeFailed && !reloadRequired" role="alert">
          <p class="sv-note">当前选择还未保存，已暂停手动同步。</p>
          <button type="button" class="sv-btn ghost" :disabled="scopeLocked" @click="onSaveScopeAndAuto">重试保存</button>
          <button type="button" class="sv-btn ghost" :disabled="scopeLocked" @click="reloadSyncConfig">重新读取已保存的设置</button>
        </div>
        <p v-else-if="!loading && !reloadRequired && !config.revision" class="sv-note">此版本无法核对镜像范围。请先更新主程序。</p>
        <div class="kd-scope-grid">
          <label v-for="[key, label] in syncScopes" :key="key" class="kd-sync-check">
            <input v-model="config.scope[key]" :disabled="scopeLocked || reloadRequired" type="checkbox" @change="onSaveScopeAndAuto" />
            <span>{{ label }}</span>
          </label>
        </div>

        <p class="sv-note">两端都勾选的资料才会同步。迁移会话时请同时勾选角色卡，迁移单卡预设时请同时勾选预设库。设备连接和脚本授权留在本机。</p>
        <details v-if="inventory.length" class="sync-inventory">
          <summary>查看 {{ inventory.length }} 类资料的同步和整库备份范围</summary>
          <dl>
            <template v-for="item in inventory" :key="item.name">
              <dt>{{ item.name }}</dt>
              <dd>{{ item.scope }} · 整库备份{{ item.archive }}<span v-if="item.note">。{{ item.note }}</span></dd>
            </template>
          </dl>
        </details>
        <label class="kd-sync-check kd-auto-sync-row">
          <input v-model="config.auto_sync_enabled" :disabled="scopeLocked || reloadRequired" type="checkbox" @change="onSaveScopeAndAuto" />
          <span>开启自动增量同步（默认关闭；启动 10 秒后静默拉取，回复结束 45 秒后静默推送，仅对已登录云账号或已配置 WebDAV 生效）</span>
        </label>
      </section>

      <!-- 结果与上次同步状态 -->
      <div v-if="feedback && !reloadRequired" class="sv-feedback" :class="feedbackErr ? 'err' : 'ok'" role="status">
        {{ feedback }}
      </div>
      <div v-if="config.last_sync_at" class="sv-note">
        上次同步：{{ new Date(config.last_sync_at).toLocaleString('zh-CN', { hour12: false }) }}
        <template v-if="config.last_sync_summary"> · {{ config.last_sync_summary }}</template>
      </div>
      <div v-if="lastReport?.remote_copies || lastReport?.forks || lastReport?.conflicts || lastReport?.skipped_sessions" class="sv-note" role="status">
        <p v-if="lastReport.remote_copies">推送前已将 {{ lastReport.remote_copies }} 份不同的远端版本保存在本机 <code>backups/sync-conflicts</code>。</p>
        <p v-if="lastReport.forks">两端续写不同，已保留 {{ lastReport.forks }} 个同步分支。</p>
        <p v-if="lastReport.conflicts">有 {{ lastReport.conflicts }} 项资料发生冲突。已保留本机版本，传入副本保存在接收端的 <code>backups/sync-conflicts</code>。</p>
        <p v-if="lastReport.skipped_sessions">有 {{ lastReport.skipped_sessions }} 个会话缺少所属角色。请在两端勾选角色卡后重试。</p>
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
.kd-sync-card-head,
.kd-webdav :deep(.kd-sync-card-head) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-sync-pill,
.kd-cloud-account :deep(.kd-sync-pill) {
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
.kd-recovery-alert {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: 1.5px solid color-mix(in srgb, var(--sv-orange) 65%, var(--sv-line-strong));
  background: color-mix(in srgb, var(--sv-orange) 9%, var(--sv-surface));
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
  min-height: 44px;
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
.kd-sync-check,
.kd-webdav :deep(.kd-sync-check) {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.kd-sync-check input[type='checkbox'],
.kd-webdav :deep(.kd-sync-check input[type='checkbox']) {
  margin-top: 2px;
  flex-shrink: 0;
}
.kd-mirror-box,
.kd-cloud-account :deep(.kd-mirror-box),
.kd-webdav :deep(.kd-mirror-box) {
  margin-top: var(--space-1);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed color-mix(in srgb, var(--sv-red) 45%, var(--sv-line-strong));
  background: color-mix(in srgb, var(--sv-red) 5%, var(--sv-surface));
}
.kd-mirror-summary,
.kd-cloud-account :deep(.kd-mirror-summary),
.kd-webdav :deep(.kd-mirror-summary) {
  cursor: pointer;
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-red);
  user-select: none;
}
.kd-mirror-desc,
.kd-cloud-account :deep(.kd-mirror-desc),
.kd-webdav :deep(.kd-mirror-desc) {
  margin: var(--space-2) 0;
}
.sync-inventory { color: var(--sv-ink); font-size: 14px; line-height: 1.65; }
.sync-inventory summary { cursor: pointer; padding-block: 10px; color: var(--sv-pink-deep); }
.sync-inventory dt { font-weight: 600; }
.sync-inventory dd { margin: 2px 0 12px; color: var(--sv-ink-soft); overflow-wrap: anywhere; }
</style>

