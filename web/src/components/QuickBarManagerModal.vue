<script setup lang="ts">
// 自定义快捷栏管理弹窗（对齐 ST QR 面板体验）：
// 支持总开关（启用/停用）、展示形态切换（常驻横滑 / 折叠按需弹出）、
// 逐项显隐开关、上下排序、删除，以及从「内置功能 / 已装扩展挂件 / 快捷回复 / 自定义指令」自由添加。
import { computed, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { listExtensions, type InstalledExtensionRecord } from '../api/extensions';
import { createQuickReply } from '../api/quickReplies';
import { useDialogFocus } from '../composables/useDialogFocus';
import { showToast } from '../composables/useFeedback';
import {
  BUILTIN_QUICK_BAR_CATALOG,
  useQuickBar,
  type BuiltinQuickBarMeta,
  type QuickBarItem,
} from '../utils/quickBar';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void }>();

const modalMask = ref<HTMLElement | null>(null);
const close = (): void => emit('close');
useDialogFocus(modalMask, close);

const store = useAppStore();
const { quickReplies } = storeToRefs(store);
const qb = useQuickBar();

type AddTab = 'builtin' | 'widget' | 'qr' | 'custom';
const addPanelOpen = ref(false);
const addTab = ref<AddTab>('builtin');

// 扩展挂件候选列表
const loadingWidgets = ref(false);
const widgets = ref<InstalledExtensionRecord[]>([]);

// 新建快速回复表单（直接写入快速回复库并同步钉入快捷栏，不用再绕去设置页）
const qrLabel = ref('');
const qrContent = ref('');
const qrAutoSend = ref(false);
const creatingQr = ref(false);

// 新建自定义指令表单
const customLabel = ref('');
const customIcon = ref('⚡');
const customPayload = ref('');
const customAutoSend = ref(false);

const addedBuiltinSet = computed(() =>
  new Set(qb.config.value.items.filter((x) => x.kind === 'builtin').map((x) => x.builtinAction)),
);
const addedWidgetSet = computed(() =>
  new Set(qb.config.value.items.filter((x) => x.kind === 'widget').map((x) => x.widgetId)),
);
const addedQrIdSet = computed(() =>
  new Set(qb.config.value.items.filter((x) => x.id.startsWith('qr:')).map((x) => x.id)),
);
const enabledQuickReplies = computed(() => quickReplies.value.filter((r) => r.enabled && r.content.trim()));

async function loadWidgets(): Promise<void> {
  loadingWidgets.value = true;
  try {
    const res = await listExtensions();
    widgets.value = (res.extensions ?? []).filter((e) => e.kind === 'widget' && e.enabled);
  } catch {
    widgets.value = [];
  } finally {
    loadingWidgets.value = false;
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) {
      addPanelOpen.value = false;
      return;
    }
    void loadWidgets();
    if (quickReplies.value.length === 0) {
      void store.loadQuickReplies().catch(() => {});
    }
  },
);

onMounted(() => {
  if (props.open) {
    void loadWidgets();
    if (quickReplies.value.length === 0) {
      void store.loadQuickReplies().catch(() => {});
    }
  }
});

function kindLabel(item: QuickBarItem): string {
  if (item.kind === 'builtin') return '内置';
  if (item.kind === 'widget') return '挂件';
  return item.autoSend ? '直发' : '指令';
}

function toggleAddBuiltin(meta: BuiltinQuickBarMeta): void {
  const id = `builtin:${meta.id}`;
  if (addedBuiltinSet.value.has(meta.id)) {
    qb.removeItem(id);
    showToast(`已移出「${meta.label}」`, 'info');
    return;
  }
  qb.addItem({
    id,
    kind: 'builtin',
    builtinAction: meta.id,
    label: meta.label,
    icon: meta.icon,
    visible: true,
  });
  showToast(`已添加「${meta.label}」`, 'success');
}

function toggleAddWidget(ext: InstalledExtensionRecord): void {
  const id = `widget:${ext.id}`;
  if (addedWidgetSet.value.has(ext.id)) {
    qb.removeItem(id);
    showToast(`已移出挂件「${ext.name}」`, 'info');
    return;
  }
  qb.addItem({
    id,
    kind: 'widget',
    widgetId: ext.id,
    label: ext.name,
    icon: '🧩',
    visible: true,
  });
  showToast(`已添加挂件「${ext.name}」`, 'success');
}

function toggleAddQuickReply(qr: { id: string | number; name: string; label?: string; content: string }): void {
  const title = (qr.label || qr.name || '快捷语').trim();
  const id = `qr:${String(qr.id)}`;
  if (addedQrIdSet.value.has(id)) {
    qb.removeItem(id);
    showToast(`已移出快捷语「${title}」`, 'info');
    return;
  }
  const ok = qb.addItem({
    id,
    kind: 'prompt',
    label: title,
    icon: '💬',
    payload: qr.content.trim(),
    autoSend: false,
    visible: true,
  });
  if (ok) showToast(`已添加快捷语「${title}」`, 'success');
}

async function onCreateQuickReply(): Promise<void> {
  const title = qrLabel.value.trim();
  const content = qrContent.value.trim();
  if (!title || !content) {
    showToast('请填写快速回复名称和内容', 'error');
    return;
  }
  creatingQr.value = true;
  try {
    const created = await createQuickReply({
      name: title,
      label: title,
      content,
      enabled: true,
      position: 0,
      sort_order: quickReplies.value.length,
    });
    await store.loadQuickReplies().catch(() => {});
    qb.addItem({
      id: `qr:${String(created.id)}`,
      kind: 'prompt',
      label: title,
      icon: '💬',
      payload: content,
      autoSend: qrAutoSend.value,
      visible: true,
    });
    qrLabel.value = '';
    qrContent.value = '';
    qrAutoSend.value = false;
    showToast(`已新建快速回复「${title}」并加入快捷栏`, 'success');
  } catch (e) {
    showToast(`新建快速回复失败：${(e as Error).message}`, 'error');
  } finally {
    creatingQr.value = false;
  }
}

function openQuickRepliesFullManager(): void {
  close();
  window.dispatchEvent(new CustomEvent('kedai:open-modal', { detail: 'quickRepliesOpen' }));
}

function onCreateCustom(): void {
  const label = customLabel.value.trim();
  const payload = customPayload.value.trim();
  if (!label || !payload) {
    showToast('请填写按钮名称和要填入/发送的内容', 'error');
    return;
  }
  const ok = qb.addItem({
    id: `custom:${Date.now().toString(36)}`,
    kind: 'prompt',
    label,
    icon: customIcon.value.trim() || undefined,
    payload,
    autoSend: customAutoSend.value,
    visible: true,
  });
  if (ok) {
    customLabel.value = '';
    customPayload.value = '';
    customAutoSend.value = false;
    showToast(`已添加自定义按钮「${label}」`, 'success');
  }
}

function openExtensionWorkshop(): void {
  close();
  window.dispatchEvent(new CustomEvent('kedai:open-modal', { detail: 'assetsOpen' }));
}
</script>

<template>
  <div v-if="props.open" ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal md sv-qbm-modal" role="dialog" aria-modal="true" aria-label="自定义快捷栏">
      <div class="sv-modal-head">
        <div class="sv-qbm-title-wrap">
          <span class="sv-qbm-title">自定义快捷栏</span>
          <span class="sv-qbm-count sv-tnum">
            {{ qb.visibleItems.value.length }}/{{ qb.config.value.items.length }} 显示
          </span>
        </div>
        <div class="sv-qbm-head-ops">
          <button
            type="button"
            class="sv-btn sv-btn-sm"
            :class="qb.config.value.enabled ? 'primary' : 'ghost'"
            :aria-pressed="qb.config.value.enabled"
            @click="qb.setEnabled(!qb.config.value.enabled)"
          >
            {{ qb.config.value.enabled ? '已启用' : '未启用' }}
          </button>
          <button type="button" class="sv-icon-btn sv-qbm-close" aria-label="关闭自定义快捷栏" @click="close">✕</button>
        </div>
      </div>

      <div class="sv-modal-body sv-qbm-body">
        <!-- 展示设置区 -->
        <div class="sv-qbm-settings">
          <div class="sv-qbm-setting-row">
            <span class="sv-qbm-setting-label">展示形态</span>
            <div class="sv-qbm-seg" role="radiogroup" aria-label="快捷栏展示形态">
              <button
                type="button"
                class="sv-qbm-seg-btn"
                :class="{ active: qb.config.value.displayMode === 'collapsible' }"
                role="radio"
                :aria-checked="qb.config.value.displayMode === 'collapsible'"
                @click="qb.setDisplayMode('collapsible')"
              >
                折叠按需弹出
              </button>
              <button
                type="button"
                class="sv-qbm-seg-btn"
                :class="{ active: qb.config.value.displayMode === 'always' }"
                role="radio"
                :aria-checked="qb.config.value.displayMode === 'always'"
                @click="qb.setDisplayMode('always')"
              >
                常驻单行横滑
              </button>
            </div>
          </div>
          <label class="sv-qbm-check">
            <input
              type="checkbox"
              :checked="qb.config.value.includeCardScripts"
              @change="qb.setIncludeCardScripts(!qb.config.value.includeCardScripts)"
            />
            <span>自动并入当前角色卡的脚本按钮（TavernHelper）</span>
          </label>
        </div>

        <!-- 已钉按钮列表头部 -->
        <div class="sv-qbm-section-head">
          <span class="sv-qbm-section-title">快捷按钮清单（{{ qb.config.value.items.length }}）</span>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :class="{ 'sv-btn-on': addPanelOpen }"
            @click="addPanelOpen = !addPanelOpen"
          >
            {{ addPanelOpen ? '收起添加' : '＋ 添加按钮' }}
          </button>
        </div>

        <!-- 添加按钮面板 -->
        <div v-if="addPanelOpen" class="sv-qbm-add-box">
          <div class="sv-qbm-tabs" role="tablist">
            <button type="button" role="tab" :class="{ active: addTab === 'builtin' }" @click="addTab = 'builtin'">内置功能</button>
            <button type="button" role="tab" :class="{ active: addTab === 'widget' }" @click="addTab = 'widget'">扩展挂件</button>
            <button type="button" role="tab" :class="{ active: addTab === 'qr' }" @click="addTab = 'qr'">快捷回复</button>
            <button type="button" role="tab" :class="{ active: addTab === 'custom' }" @click="addTab = 'custom'">自定义指令</button>
          </div>

          <div v-if="addTab === 'builtin'" class="sv-qbm-catalog">
            <button
              v-for="meta in BUILTIN_QUICK_BAR_CATALOG"
              :key="meta.id"
              type="button"
              class="sv-qbm-cat-item"
              :class="{ added: addedBuiltinSet.has(meta.id) }"
              @click="toggleAddBuiltin(meta)"
            >
              <span class="sv-qbm-cat-head">
                <b>{{ meta.icon }} {{ meta.label }}</b>
                <span class="sv-qbm-cat-state">{{ addedBuiltinSet.has(meta.id) ? '✓ 已添加' : '＋' }}</span>
              </span>
              <span class="sv-qbm-cat-desc">{{ meta.description }}</span>
            </button>
          </div>

          <div v-else-if="addTab === 'widget'" class="sv-qbm-sub">
            <div v-if="loadingWidgets" class="sv-qbm-empty-sm">正在读取已安装的扩展挂件…</div>
            <div v-else-if="widgets.length === 0" class="sv-qbm-empty-sm">
              暂未启用前端挂件扩展。你可以在扩展工坊安装皮肤或小挂件后再钉到快捷栏。
              <div style="margin-top: 8px">
                <button type="button" class="sv-btn ghost sv-btn-sm" @click="openExtensionWorkshop">打开扩展与挂件工坊</button>
              </div>
            </div>
            <div v-else class="sv-qbm-catalog">
              <button
                v-for="ext in widgets"
                :key="ext.id"
                type="button"
                class="sv-qbm-cat-item"
                :class="{ added: addedWidgetSet.has(ext.id) }"
                @click="toggleAddWidget(ext)"
              >
                <span class="sv-qbm-cat-head">
                  <b>🧩 {{ ext.name }}</b>
                  <span class="sv-qbm-cat-state">{{ addedWidgetSet.has(ext.id) ? '✓ 已添加' : '＋' }}</span>
                </span>
                <span class="sv-qbm-cat-desc">{{ ext.description || ext.id }}</span>
              </button>
            </div>
          </div>

          <div v-else-if="addTab === 'qr'" class="sv-qbm-sub sv-qbm-qr-tab">
            <div v-if="enabledQuickReplies.length > 0" class="sv-qbm-qr-pick">
              <button
                v-for="qr in enabledQuickReplies"
                :key="qr.id"
                type="button"
                class="sv-qbm-qr-btn"
                :class="{ added: addedQrIdSet.has(`qr:${String(qr.id)}`) }"
                @click="toggleAddQuickReply(qr)"
              >
                <span class="sv-qbm-cat-head">
                  <b>💬 {{ qr.label || qr.name }}</b>
                  <span class="sv-qbm-cat-state">{{ addedQrIdSet.has(`qr:${String(qr.id)}`) ? '✓ 已添加' : '＋' }}</span>
                </span>
                <span class="sv-qbm-qr-preview">{{ qr.content }}</span>
              </button>
            </div>
            <div class="sv-qbm-custom-form sv-qbm-qr-create">
              <div class="sv-qbm-qr-create-head">
                <span>直接新建快速回复（同步写入全局快速回复库，世界书 <code>getqr</code> 也可读取）</span>
                <button type="button" class="sv-btn ghost sv-btn-sm shrink-0" @click="openQuickRepliesFullManager">
                  导入 / 完整管理…
                </button>
              </div>
              <input
                v-model="qrLabel"
                type="text"
                class="sv-input"
                placeholder="快速回复名称（如：继续推进 / 切换视角 / 补全细节）"
                aria-label="快速回复名称"
              />
              <textarea
                v-model="qrContent"
                rows="2"
                class="sv-input"
                placeholder="回复内容（支持 /slash 命令与 {{user}} / {{char}} 宏）…"
                aria-label="快速回复内容"
              />
              <div class="sv-qbm-form-foot">
                <label class="sv-qbm-check">
                  <input v-model="qrAutoSend" type="checkbox" />
                  <span>点击后直接发送（不勾选则填入输入框）</span>
                </label>
                <button
                  type="button"
                  class="sv-btn primary sv-btn-sm"
                  :disabled="creatingQr"
                  @click="onCreateQuickReply"
                >
                  {{ creatingQr ? '保存中…' : '新建并加入快捷栏' }}
                </button>
              </div>
            </div>
          </div>

          <div v-else class="sv-qbm-custom-form">
            <div class="sv-qbm-form-row">
              <input v-model="customIcon" type="text" class="sv-input sv-qbm-ico-inp" maxlength="4" placeholder="图标" aria-label="按钮图标" />
              <input v-model="customLabel" type="text" class="sv-input" placeholder="按钮名称（如：继续剧情 / 生成插图）" aria-label="按钮名称" />
            </div>
            <textarea
              v-model="customPayload"
              rows="2"
              class="sv-input"
              placeholder="点击后填入或发送的文案，支持 /img 等斜杠命令…"
              aria-label="指令内容"
            />
            <div class="sv-qbm-form-foot">
              <label class="sv-qbm-check">
                <input v-model="customAutoSend" type="checkbox" />
                <span>点击后直接发送（不勾选则填入输入框）</span>
              </label>
              <button type="button" class="sv-btn primary sv-btn-sm" @click="onCreateCustom">添加到快捷栏</button>
            </div>
          </div>
        </div>

        <!-- 当前快捷项列表 -->
        <div v-if="qb.config.value.items.length === 0" class="sv-qbm-empty">
          快捷栏为空，点击上方「＋ 添加按钮」挑几个你最常用的功能或快捷指令吧～
        </div>
        <div v-else class="sv-qbm-list">
          <div
            v-for="(item, idx) in qb.config.value.items"
            :key="item.id"
            class="sv-qbm-row"
            :class="{ hidden: !item.visible }"
          >
            <div class="sv-qbm-row-main">
              <span v-if="item.icon" class="sv-qbm-row-ico" aria-hidden="true">{{ item.icon }}</span>
              <span class="sv-qbm-row-name">{{ item.label }}</span>
              <span class="sv-qbm-row-tag">{{ kindLabel(item) }}</span>
            </div>
            <div class="sv-qbm-row-ops">
              <button
                type="button"
                class="sv-qbm-mini-btn"
                :disabled="idx === 0"
                title="上移"
                aria-label="上移"
                @click="qb.moveItem(item.id, -1)"
              >↑</button>
              <button
                type="button"
                class="sv-qbm-mini-btn"
                :disabled="idx === qb.config.value.items.length - 1"
                title="下移"
                aria-label="下移"
                @click="qb.moveItem(item.id, 1)"
              >↓</button>
              <button
                type="button"
                class="sv-qbm-vis-btn"
                :class="{ on: item.visible }"
                :aria-pressed="item.visible"
                @click="qb.toggleItemVisible(item.id)"
              >
                {{ item.visible ? '显示' : '隐藏' }}
              </button>
              <button
                type="button"
                class="sv-qbm-mini-btn danger"
                title="移除此项"
                aria-label="移除此项"
                @click="qb.removeItem(item.id)"
              >✕</button>
            </div>
          </div>
        </div>
      </div>

      <div class="sv-modal-foot sv-qbm-foot">
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="qb.resetDefaults(); showToast('已恢复默认推荐按钮', 'info')">
          恢复默认
        </button>
        <button type="button" class="sv-btn primary sv-btn-sm" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sv-qbm-modal {
  display: flex;
  flex-direction: column;
  max-height: 86dvh;
}
.sv-qbm-title-wrap {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  min-width: 0;
}
.sv-qbm-title {
  font-size: var(--text-md);
  font-weight: 800;
  color: var(--sv-ink);
}
.sv-qbm-count {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.sv-qbm-head-ops {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.sv-qbm-close {
  width: 34px;
  height: 34px;
  min-width: 34px;
  min-height: 34px;
  padding: 0;
}
.sv-qbm-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  overflow-y: auto;
}
.sv-qbm-settings {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border: 1px solid var(--sv-line);
  border-radius: var(--radius);
  background: var(--sv-surface);
}
.sv-qbm-setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  flex-wrap: wrap;
}
.sv-qbm-setting-label {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink-soft);
}
.sv-qbm-seg {
  display: inline-grid;
  grid-template-columns: 1fr 1fr;
  gap: 4px;
  padding: 3px;
  border: 1px solid var(--sv-line-strong);
  border-radius: 10px;
  background: var(--sv-white);
}
.sv-qbm-seg-btn {
  min-height: 28px;
  padding: 0 10px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  font-weight: 700;
  cursor: pointer;
  white-space: nowrap;
}
.sv-qbm-seg-btn.active {
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.sv-qbm-check {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
  cursor: pointer;
}
.sv-qbm-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.sv-qbm-section-title {
  font-size: var(--text-xs);
  font-weight: 800;
  color: var(--sv-ink-soft);
}
.sv-qbm-add-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-2-5);
  border: 1px solid var(--sv-pink-deep);
  border-radius: var(--radius);
  background: var(--sv-surface);
}
.sv-qbm-tabs {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 4px;
}
.sv-qbm-tabs button {
  min-height: 30px;
  padding: 0 4px;
  border: 1px solid var(--sv-line);
  border-radius: 8px;
  background: var(--sv-white);
  color: var(--sv-ink-soft);
  font-size: 11px;
  font-weight: 700;
  cursor: pointer;
}
.sv-qbm-tabs button.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.sv-qbm-catalog {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  max-height: 220px;
  overflow-y: auto;
}
.sv-qbm-cat-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px 10px;
  border: 1px solid var(--sv-line);
  border-radius: 10px;
  background: var(--sv-white);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.sv-qbm-cat-item.added {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.sv-qbm-cat-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  font-size: var(--text-xs);
}
.sv-qbm-cat-state {
  font-size: 11px;
  font-weight: 700;
  color: var(--sv-pink-deep);
  flex: none;
}
.sv-qbm-cat-desc {
  font-size: 11px;
  color: var(--sv-ink-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-qbm-qr-tab {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.sv-qbm-qr-pick {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 160px;
  overflow-y: auto;
}
.sv-qbm-qr-btn {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 3px;
  padding: 8px 10px;
  border: 1px solid var(--sv-line);
  border-radius: 10px;
  background: var(--sv-white);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.sv-qbm-qr-btn.added {
  border-color: var(--sv-pink-medium);
  background: var(--sv-pink-light);
}
.sv-qbm-qr-btn b { font-size: var(--text-xs); }
.sv-qbm-qr-preview {
  font-size: 11px;
  color: var(--sv-ink-faint);
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-qbm-qr-create {
  padding-top: 8px;
  border-top: 1px dashed var(--sv-line);
}
.sv-qbm-qr-tab > .sv-qbm-qr-create:first-child {
  padding-top: 0;
  border-top: 0;
}
.sv-qbm-qr-create-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11.5px;
  color: var(--sv-ink-faint);
}
.sv-qbm-custom-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.sv-qbm-form-row {
  display: flex;
  gap: 6px;
}
.sv-qbm-ico-inp {
  width: 60px;
  flex: none;
  text-align: center;
}
.sv-qbm-form-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.sv-qbm-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.sv-qbm-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--sv-line);
  border-radius: 10px;
  background: var(--sv-white);
}
.sv-qbm-row.hidden {
  opacity: 0.58;
}
.sv-qbm-row-main {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
}
.sv-qbm-row-ico {
  font-size: 15px;
  flex: none;
}
.sv-qbm-row-name {
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-qbm-row-tag {
  flex: none;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--sv-surface);
  color: var(--sv-ink-faint);
  font-size: 10px;
  font-weight: 700;
}
.sv-qbm-row-ops {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: none;
}
.sv-qbm-mini-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border: 1px solid var(--sv-line);
  border-radius: 8px;
  background: var(--sv-surface);
  color: var(--sv-ink-soft);
  font-size: 12px;
  cursor: pointer;
}
.sv-qbm-mini-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}
.sv-qbm-mini-btn.danger:hover {
  border-color: var(--sv-red);
  color: var(--sv-red);
}
.sv-qbm-vis-btn {
  min-width: 48px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid var(--sv-line-strong);
  border-radius: 8px;
  background: var(--sv-surface);
  color: var(--sv-ink-dim);
  font-size: 11px;
  font-weight: 700;
  cursor: pointer;
}
.sv-qbm-vis-btn.on {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.sv-qbm-empty,
.sv-qbm-empty-sm {
  padding: 14px 10px;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.sv-qbm-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
@media (max-width: 600px) {
  .sv-qbm-catalog {
    grid-template-columns: 1fr;
  }
}
</style>
