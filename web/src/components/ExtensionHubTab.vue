<script setup lang="ts">
// 扩展与皮肤工坊页签：支持本地 .zip/.json 导入、免 Git 的 GitHub/Gitee/HTTPS 链接直装（带来源域名审批）、
// 官方示例包一键体验、单条启停/应用皮肤/打开挂件/更新/删除与全局安全模式开关。
import { onMounted, ref } from 'vue';
import {
  installExtensionBytes,
  installExtensionUrl,
  installStarterExtension,
  listExtensions,
  setExtensionSafeMode,
  toggleExtension,
  uninstallExtension,
  updateExtensionFromSource,
  type InstalledExtensionRecord,
  type StarterMeta,
} from '../api/extensions';
import { applyInstalledThemeRecords } from '../sdk/moriApi';
import { themeRegistry } from '../theme/registry';
import { askConfirm, showToast } from '../composables/useFeedback';
import ExtensionWidgetModal from './ExtensionWidgetModal.vue';

const loading = ref(false);
const busy = ref(false);
const safeMode = ref(false);
const extensions = ref<InstalledExtensionRecord[]>([]);
const starters = ref<StarterMeta[]>([]);
const feedback = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const urlInput = ref('');
const branchInput = ref('');
const fileInput = ref<HTMLInputElement | null>(null);

const widgetModalOpen = ref(false);
const activeWidgetId = ref<string | null>(null);

function flash(kind: 'ok' | 'err', text: string): void {
  feedback.value = { kind, text };
}

async function refresh(): Promise<void> {
  loading.value = true;
  try {
    const res = await listExtensions();
    safeMode.value = Boolean(res.safe_mode);
    extensions.value = res.extensions ?? [];
    starters.value = res.starters ?? [];
    applyInstalledThemeRecords(extensions.value, safeMode.value);
  } catch (e: unknown) {
    flash('err', `加载扩展工坊失败：${e instanceof Error ? e.message : String(e)}`);
  } finally {
    loading.value = false;
  }
}

function arrayBufferToBase64(buf: ArrayBuffer): string {
  const bytes = new Uint8Array(buf);
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function formatInstallError(err: unknown): string {
  const raw = err instanceof Error ? err.message : String(err);
  if (/missing field `(?:id|kind)`/i.test(raw)) {
    return '该仓库/压缩包不是森屿扩展格式（通常是 SillyTavern 原生网页插件，缺少森屿 manifest 的 id/kind 字段），因界面架构不同无法直接安装。森屿工坊目前仅支持 MoriTavern 声明式皮肤（theme）与沙箱挂件（widget）扩展。';
  }
  return raw;
}

async function onPickFile(ev: Event): Promise<void> {
  const input = ev.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  busy.value = true;
  try {
    const b64 = arrayBufferToBase64(await file.arrayBuffer());
    const res = await installExtensionBytes(b64, file.name);
    flash('ok', `已安装「${res.extension.name}」v${res.extension.version}`);
    showToast(`已安装「${res.extension.name}」`, 'success');
    await refresh();
  } catch (e: unknown) {
    flash('err', `安装失败：${formatInstallError(e)}`);
  } finally {
    busy.value = false;
  }
}

async function onInstallUrl(trustOrigin = false): Promise<void> {
  const url = urlInput.value.trim();
  if (!url) {
    flash('err', '请先粘贴 GitHub / Gitee 仓库或 .zip / .json 直链');
    return;
  }
  busy.value = true;
  try {
    const res = await installExtensionUrl({
      url,
      branch: branchInput.value.trim() || undefined,
      trustOrigin,
    });
    if (res.needs_trust) {
      const ok = await askConfirm({
        title: '第三方来源域名安全审批',
        message: `${res.message || ''}\n\n来源站点：${res.origin || res.host || url}\n确认信任该来源并继续下载安装吗？`,
        confirmText: '信任并安装',
      });
      if (ok) {
        busy.value = false;
        await onInstallUrl(true);
      }
      return;
    }
    if (res.extension) {
      urlInput.value = '';
      branchInput.value = '';
      flash('ok', `已从链接安装「${res.extension.name}」v${res.extension.version}`);
      showToast(`已安装「${res.extension.name}」`, 'success');
      await refresh();
    }
  } catch (e: unknown) {
    flash('err', `链接安装失败：${formatInstallError(e)}`);
  } finally {
    busy.value = false;
  }
}

async function onInstallStarter(id: string): Promise<void> {
  busy.value = true;
  try {
    const res = await installStarterExtension(id);
    flash('ok', `已安装官方示例「${res.extension.name}」`);
    showToast(`已安装「${res.extension.name}」`, 'success');
    await refresh();
  } catch (e: unknown) {
    flash('err', `安装示例失败：${e instanceof Error ? e.message : String(e)}`);
  } finally {
    busy.value = false;
  }
}

async function onToggle(ext: InstalledExtensionRecord): Promise<void> {
  busy.value = true;
  try {
    await toggleExtension(ext.id, !ext.enabled);
    await refresh();
  } catch (e: unknown) {
    flash('err', `切换状态失败：${e instanceof Error ? e.message : String(e)}`);
  } finally {
    busy.value = false;
  }
}

async function onApplyTheme(ext: InstalledExtensionRecord): Promise<void> {
  if (safeMode.value) {
    flash('err', '当前处于安全模式，请先关闭安全模式再启用社区皮肤');
    return;
  }
  const ok = await themeRegistry.apply(ext.id, { persist: true });
  if (ok) {
    showToast(`已切换皮肤「${ext.name}」`, 'success');
    flash('ok', `已应用社区皮肤「${ext.name}」（可随时在外观设置切回内置主题）`);
  } else {
    flash('err', '请先启用该皮肤包后再应用');
  }
}

function onOpenWidget(ext: InstalledExtensionRecord): void {
  if (safeMode.value || !ext.enabled) {
    flash('err', '请先启用该挂件并关闭安全模式');
    return;
  }
  activeWidgetId.value = ext.id;
  widgetModalOpen.value = true;
}

async function onUpdate(ext: InstalledExtensionRecord): Promise<void> {
  busy.value = true;
  try {
    const res = await updateExtensionFromSource(ext.id);
    flash('ok', `已更新「${res.extension.name}」至 v${res.extension.version}`);
    await refresh();
  } catch (e: unknown) {
    flash('err', `更新失败：${e instanceof Error ? e.message : String(e)}`);
  } finally {
    busy.value = false;
  }
}

async function onUninstall(ext: InstalledExtensionRecord): Promise<void> {
  const ok = await askConfirm({
    title: '卸载扩展',
    message: `确定卸载「${ext.name}」吗？相关文件将从本机移除。`,
    confirmText: '卸载',
    danger: true,
  });
  if (!ok) return;
  busy.value = true;
  try {
    await uninstallExtension(ext.id);
    flash('ok', `已卸载「${ext.name}」`);
    await refresh();
  } catch (e: unknown) {
    flash('err', `卸载失败：${e instanceof Error ? e.message : String(e)}`);
  } finally {
    busy.value = false;
  }
}

async function onToggleSafeMode(): Promise<void> {
  busy.value = true;
  try {
    const next = !safeMode.value;
    await setExtensionSafeMode(next);
    flash('ok', next ? '已开启扩展安全模式（已暂停全部第三方皮肤与挂件）' : '已退出扩展安全模式');
    await refresh();
  } catch (e: unknown) {
    flash('err', `切换安全模式失败：${e instanceof Error ? e.message : String(e)}`);
  } finally {
    busy.value = false;
  }
}

onMounted(() => {
  void refresh();
});
</script>

<template>
  <div class="ext-hub">
    <div v-if="feedback" class="sv-feedback" :class="feedback.kind === 'err' ? 'err' : 'ok'">
      {{ feedback.text }}
    </div>

    <!-- 顶部状态与安全模式条 -->
    <div class="ext-banner">
      <div>
        <strong>森屿开放生态工坊</strong>
        <p class="sv-note" style="margin: 2px 0 0">
          支持导入森屿皮肤（<code>theme</code>）与沙箱挂件（<code>widget</code>）扩展的 <code>.zip</code> / <code>.json</code> 或仓库链接（暂不支持直接安装 SillyTavern 原生改 DOM 插件）。
        </p>
      </div>
      <button
        type="button"
        class="sv-btn sv-btn-sm"
        :class="safeMode ? 'danger' : 'ghost'"
        :disabled="busy"
        @click="onToggleSafeMode"
      >
        {{ safeMode ? '安全模式：已开启（点此恢复）' : '安全模式：关' }}
      </button>
    </div>

    <!-- 安装区：URL 直装 + 本地文件上传 -->
    <div class="ext-install-card">
      <div class="ext-install-row">
        <input
          v-model="urlInput"
          type="url"
          class="sv-input ext-url-input"
          placeholder="粘贴 GitHub / Gitee 仓库链接或 .zip / .json 直链…"
          :disabled="busy"
        />
        <input
          v-model="branchInput"
          type="text"
          class="sv-input ext-branch-input"
          placeholder="分支（默认 main）"
          :disabled="busy"
        />
        <button type="button" class="sv-btn primary sv-btn-sm" :disabled="busy" @click="onInstallUrl(false)">
          {{ busy ? '安装中…' : '链接安装' }}
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :disabled="busy"
          @click="fileInput?.click()"
        >
          导入 .zip / .json
        </button>
        <input
          ref="fileInput"
          type="file"
          accept=".zip,.json,application/zip,application/json"
          style="display: none"
          @change="onPickFile"
        />
      </div>
    </div>

    <!-- 已安装列表 -->
    <div class="ext-sec">
      <div class="ext-sec-title">已安装的扩展与皮肤（{{ extensions.length }}）</div>
      <p v-if="loading && extensions.length === 0" class="sv-note">正在读取已安装列表…</p>
      <p v-else-if="extensions.length === 0" class="sv-note">
        尚未安装第三方扩展或皮肤。可以先在下方一键安装官方示例包体验。
      </p>
      <div v-else class="ext-list">
        <article v-for="ext in extensions" :key="ext.id" class="ext-item">
          <div class="ext-item-main">
            <div class="sv-char-name">
              <span>{{ ext.name }}</span>
              <span class="ext-kind-pill">{{ ext.kind === 'theme' ? '皮肤包' : '小挂件' }}</span>
              <span class="ext-ver">v{{ ext.version }}</span>
              <span v-if="!ext.enabled || safeMode" class="sv-badge-off">
                {{ safeMode ? '安全模式暂停' : '已停用' }}
              </span>
            </div>
            <div class="sv-char-desc">
              {{ ext.description || '无描述' }}
              <template v-if="ext.author"> · 作者：{{ ext.author }}</template>
            </div>
          </div>
          <div class="ext-item-actions">
            <button
              v-if="ext.kind === 'theme'"
              type="button"
              class="sv-btn primary sv-btn-sm"
              :disabled="busy || !ext.enabled || safeMode"
              @click="onApplyTheme(ext)"
            >
              应用皮肤
            </button>
            <button
              v-else
              type="button"
              class="sv-btn primary sv-btn-sm"
              :disabled="busy || !ext.enabled || safeMode"
              @click="onOpenWidget(ext)"
            >
              打开挂件
            </button>
            <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="onToggle(ext)">
              {{ ext.enabled ? '停用' : '启用' }}
            </button>
            <button
              v-if="ext.source_url"
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="busy"
              @click="onUpdate(ext)"
            >
              更新
            </button>
            <button type="button" class="sv-btn danger sv-btn-sm" :disabled="busy" @click="onUninstall(ext)">
              卸载
            </button>
          </div>
        </article>
      </div>
    </div>

    <!-- 官方示例模板（离线一键体验） -->
    <div v-if="starters.length > 0" class="ext-sec">
      <div class="ext-sec-title">官方示例模板（离线一键体验 / 创作者脚手架）</div>
      <div class="ext-starter-grid">
        <article v-for="st in starters" :key="st.id" class="ext-starter">
          <div class="sv-char-name">
            {{ st.name }}
            <span class="ext-kind-pill">{{ st.kind === 'theme' ? '皮肤模板' : '挂件模板' }}</span>
          </div>
          <p class="sv-char-desc" style="margin: 4px 0 8px">{{ st.description }}</p>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="busy"
            @click="onInstallStarter(st.id)"
          >
            一键安装体验
          </button>
        </article>
      </div>
    </div>

    <ExtensionWidgetModal
      :open="widgetModalOpen"
      :extension-id="activeWidgetId"
      @close="widgetModalOpen = false"
    />
  </div>
</template>

<style scoped>
.ext-hub {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.ext-banner {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--sv-line);
  background: var(--sv-surface-2, var(--sv-surface));
}
.ext-install-card {
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--sv-line);
  background: var(--sv-surface);
}
.ext-install-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}
.ext-url-input {
  flex: 2 1 240px;
  min-width: 0;
}
.ext-branch-input {
  flex: 1 1 160px;
  min-width: 150px;
}
.ext-sec {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.ext-sec-title {
  font-size: 12.5px;
  font-weight: 800;
  color: var(--sv-ink-muted, var(--sv-muted));
}
.ext-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.ext-item {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--sv-line);
  background: var(--sv-surface);
}
.ext-item-main {
  flex: 1 1 240px;
  min-width: 0;
}
.ext-item-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.ext-kind-pill {
  font-size: 11px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 999px;
  border: 1px solid var(--sv-line);
  margin-left: 6px;
  color: var(--sv-accent);
}
.ext-ver {
  font-size: 11px;
  font-family: var(--sv-font-mono, monospace);
  margin-left: 6px;
  opacity: 0.72;
}
.ext-starter-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
  gap: 10px;
}
.ext-starter {
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px dashed var(--sv-line);
  background: var(--sv-surface);
}
</style>
