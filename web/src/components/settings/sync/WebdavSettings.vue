<script setup lang="ts">
import type { useSyncController } from './useSyncController';

const props = defineProps<{ controls: ReturnType<typeof useSyncController> }>();
const {
  config,
  passwordInput,
  webdavE2eePassInput,
  busy,
  syncBlocked,
  mirrorBlocked,
  onSaveWebdav,
  onTestWebdav,
  onRunWebdav,
} = props.controls;
</script>

<template>
  <section class="kd-sync-card kd-webdav">
    <div class="kd-sync-card-head">
      <strong>标准 / 加密 WebDAV 同步</strong>
      <span class="sv-note">兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud</span>
    </div>
    <p class="sv-note">请先把各设备升级到同一版本。旧客户端无法读取新版快照。服务器不提供强 ETag 时，请避免多台设备同时推送。</p>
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
        :disabled="syncBlocked"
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
        :disabled="syncBlocked"
        @click="onSaveWebdav(false, true)"
      >清除</button>
    </div>

    <div class="sv-btn-row">
      <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onSaveWebdav(false, false)">保存配置</button>
      <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onTestWebdav">测试连接</button>
      <button
        type="button"
        class="sv-btn primary sv-btn-fill"
        :disabled="syncBlocked"
        @click="onRunWebdav('both', 'merge')"
      >{{ busy ? '同步中…' : '一键双向增量同步' }}</button>
      <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onRunWebdav('pull', 'merge')">WebDAV → 本机（拉取）</button>
      <button type="button" class="sv-btn ghost" :disabled="syncBlocked" @click="onRunWebdav('push', 'merge')">本机 → WebDAV（上传）</button>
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
          :disabled="mirrorBlocked"
          @click="onRunWebdav('push', 'mirror')"
        >镜像上传（以本机为准）</button>
        <button
          type="button"
          class="sv-btn danger sv-btn-sm"
          :disabled="mirrorBlocked"
          @click="onRunWebdav('pull', 'mirror')"
        >镜像拉取（以云端为准）</button>
      </div>
    </details>
  </section>
</template>
