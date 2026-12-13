<script setup lang="ts">
// 快速回复管理模态框(阶段四 4b):
// 草稿数组 + 行内编辑(name/label/content/enabled/position/sort_order),
// 新增/删除/↑↓ 排序,保存时 diff:新增 POST、行内改 PUT、删除 DELETE。
// 条目可被世界书 EJS 模板经 getqr/getQuickReply 读取并嵌套渲染(计划一已实现)。
import { ref, computed, onMounted } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { isAndroid } from '../platform';
import * as api from '../api';
import { saveExportFile } from '../exportFile';
import { useDialogFocus } from '../composables/useDialogFocus';
import { askConfirm } from '../composables/useFeedback';
import { reportExportSuccess } from '../composables/useExportFeedback';

const AUTO_SEND_KEY = 'kedai.quick-reply-auto-send.v1';
function readAutoSend(): boolean {
  try {
    return localStorage.getItem(AUTO_SEND_KEY) === '1';
  } catch {
    return false;
  }
}

const DEFAULT_TEMPLATES: Array<{ name: string; label: string; content: string }> = [
  { name: '继续描写', label: '继续', content: '继续' },
  { name: '推进剧情', label: '推进剧情', content: '（推进下一段剧情，保持角色性格与细节描写）' },
  { name: '细化心理', label: '细化氛围', content: '（放慢节奏，多写环境细节与角色微表情、内心活动）' },
  { name: '换个角度', label: '换个展开', content: '（顺着当前情境换一种更有张力的展开方式）' },
];

const store = useAppStore();
const { quickReplies } = storeToRefs(store);

/** 行内草稿;负 id 表示「尚未落库的新行」 */
const drafts = ref<api.QuickReplyRecord[]>([]);
/** 已删除的落库行 id(保存时逐个 DELETE) */
const removedIds = ref<Set<number>>(new Set());
const saving = ref(false);
const loadError = ref('');
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
const autoSend = ref(readAutoSend());
const importInput = ref<HTMLInputElement | null>(null);
const expandedIds = ref<Record<number, boolean>>({});

function isRowExpanded(d: api.QuickReplyRecord): boolean {
  if (d.id < 0 && !d.name.trim() && !d.content.trim()) return true;
  return Boolean(expandedIds.value[d.id]);
}

function toggleRowExpand(id: number): void {
  expandedIds.value = { ...expandedIds.value, [id]: !expandedIds.value[id] };
}

function onAutoSendChange(): void {
  try {
    localStorage.setItem(AUTO_SEND_KEY, autoSend.value ? '1' : '0');
  } catch {
    /* 忽略 */
  }
}

const enabledCount = computed(() => drafts.value.filter((d) => d.enabled && d.content.trim()).length);

const modalMask = ref<HTMLElement | null>(null);
const close = (): void => {
  store.quickRepliesOpen = false;
};
useDialogFocus(modalMask, close);

function newDraft(): api.QuickReplyRecord {
  const minId = drafts.value.reduce((m, d) => Math.min(m, d.id), 0);
  return { id: (minId < 0 ? minId : 0) - 1, name: '', label: '', content: '', enabled: true, position: 0, sort_order: drafts.value.length };
}

function addRow(): void {
  const row = newDraft();
  drafts.value.push(row);
  expandedIds.value = { ...expandedIds.value, [row.id]: true };
}

function addCommonTemplates(): void {
  const existing = new Set(drafts.value.map((d) => d.name.trim()));
  let added = 0;
  for (const tpl of DEFAULT_TEMPLATES) {
    if (existing.has(tpl.name)) continue;
    const row = newDraft();
    row.name = tpl.name;
    row.label = tpl.label;
    row.content = tpl.content;
    drafts.value.push(row);
    added += 1;
  }
  msg.value = added > 0
    ? { kind: 'ok', text: `已添加 ${added} 条常用快捷词，点击「保存全部」即可在聊天输入框使用` }
    : { kind: 'ok', text: '常用快捷词已全部存在' };
}

async function exportQrJson(): Promise<void> {
  try {
    const payload = {
      version: 2,
      name: 'MoriTavern Quick Replies',
      qrList: drafts.value.map((d, idx) => ({
        id: idx + 1,
        label: d.label || d.name,
        title: d.name,
        message: d.content,
        disabled: !d.enabled,
      })),
    };
    const res = await saveExportFile('kedai-quick-replies.json', JSON.stringify(payload, null, 2));
    if (res.saved) {
      msg.value = {
        kind: 'ok',
        text: reportExportSuccess(res, `已导出 ${drafts.value.length} 条快速回复`),
      };
      setTimeout(() => (msg.value = null), 6000);
    }
  } catch (err) {
    msg.value = { kind: 'err', text: `导出失败：${(err as Error).message}` };
  }
}

async function onImportQrFile(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  try {
    const raw: unknown = JSON.parse(await file.text());
    const list: unknown[] = Array.isArray(raw)
      ? raw
      : Array.isArray((raw as { qrList?: unknown[] })?.qrList)
        ? (raw as { qrList: unknown[] }).qrList
        : [];
    if (!list.length) {
      msg.value = { kind: 'err', text: '未在 JSON 中找到有效的快速回复条目（支持酒馆 QR 集 qrList 或条目数组）' };
      return;
    }
    let added = 0;
    for (const item of list) {
      if (!item || typeof item !== 'object') continue;
      const obj = item as Record<string, unknown>;
      const content = String(obj.content ?? obj.message ?? '').trim();
      const label = String(obj.label ?? '').trim();
      const name = String(obj.name ?? obj.title ?? label ?? '').trim();
      if (!name && !content) continue;
      const row = newDraft();
      row.name = name || `快捷词 ${drafts.value.length + 1}`;
      row.label = label || row.name;
      row.content = content;
      row.enabled = obj.enabled !== undefined ? Boolean(obj.enabled) : !obj.disabled;
      drafts.value.push(row);
      added += 1;
    }
    msg.value = added > 0
      ? { kind: 'ok', text: `已导入 ${added} 条快速回复，请点击「保存全部」写入` }
      : { kind: 'err', text: '文件中没有可导入的非空条目' };
  } catch (err) {
    msg.value = { kind: 'err', text: `导入失败：${(err as Error).message}` };
  }
}

async function removeRow(i: number): Promise<void> {
  const d = drafts.value[i];
  if (!d) return;
  if (d.name.trim() || d.content.trim()) {
    const ok = await askConfirm({
      title: '删除快速回复',
      message: `确定删除快速回复「${d.label || d.name || '未命名'}」？保存后生效。`,
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
  }
  if (d.id >= 0) removedIds.value.add(d.id);
  drafts.value.splice(i, 1);
}

/** 组内上移/下移;移动后重排 sort_order(升序),drafts 顺序即显示顺序 */
function moveRow(i: number, dir: -1 | 1): void {
  const to = i + dir;
  if (to < 0 || to >= drafts.value.length) return;
  [drafts.value[i], drafts.value[to]] = [drafts.value[to], drafts.value[i]];
  drafts.value.forEach((d, idx) => (d.sort_order = idx));
}

async function save(): Promise<void> {
  if (saving.value) return;
  const invalid = drafts.value.find((d) => !d.name.trim());
  if (invalid) {
    msg.value = { kind: 'err', text: '存在名称为空的快速回复,请填写或删除后保存' };
    return;
  }
  saving.value = true;
  msg.value = null;
  try {
    // 1) 删除:先处理已移除的落库行
    for (const id of removedIds.value) {
      await api.deleteQuickReply(id);
    }
    removedIds.value = new Set();
    // 2) 新增/更新:负 id 为新建(POST),其余行内改(PUT)
    for (const d of drafts.value) {
      const { id: _id, created_at: _c, updated_at: _u, ...input } = d;
      if (d.id < 0) {
        await api.createQuickReply(input);
      } else {
        await api.updateQuickReply(d.id, input);
      }
    }
    await store.loadQuickReplies();
    drafts.value = quickReplies.value.map((r) => ({ ...r }));
    msg.value = { kind: 'ok', text: '快速回复已保存(世界书模板 getqr 下次渲染生效)' };
    setTimeout(() => (msg.value = null), 2500);
  } catch (err) {
    msg.value = { kind: 'err', text: `保存失败:${(err as Error).message}` };
  } finally {
    saving.value = false;
  }
}

onMounted(() => {
  void load();
});

async function load(): Promise<void> {
  loadError.value = '';
  try {
    await store.loadQuickReplies();
    drafts.value = quickReplies.value.map((r) => ({ ...r }));
    removedIds.value = new Set();
  } catch (err) {
    loadError.value = `加载快速回复失败:${(err as Error).message}`;
  }
}
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal wb-modal">
      <!-- 头部 -->
      <div class="sv-modal-head">
        <h2 class="flex items-center gap-2">
          <span class="sv-supreme pink" /> 快速回复
        </h2>
        <button class="sv-btn ghost sv-btn-square" @click="close">✕</button>
      </div>

      <div class="sv-modal-body">
        <!-- 简洁说明 + 点击行为 -->
        <div class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme blue" /> 快捷回复设置</div>
          <p class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.7">
            把常用消息（如“继续”“推进剧情”）存成快捷按钮，在聊天输入框右下角点「回复」即可一键调用。
          </p>
          <div class="flex flex-wrap items-center gap-3">
            <label class="sv-note" style="display: flex; align-items: center; gap: var(--space-1-5); cursor: pointer">
              <input v-model="autoSend" type="checkbox" @change="onAutoSendChange" />
              <span>点击快捷回复时直接发送（关闭则仅填入输入框）</span>
            </label>
            <button class="sv-btn ghost sv-btn-sm" type="button" @click="addCommonTemplates">一键添加常用快捷词</button>
            <button class="sv-btn primary sv-btn-sm" type="button" @click="importInput?.click()">导入 ST QR JSON</button>
            <button class="sv-btn ghost sv-btn-sm" type="button" :disabled="drafts.length === 0" @click="exportQrJson">导出为 JSON</button>
            <input ref="importInput" type="file" :accept="isAndroid ? undefined : '.json,application/json'" class="hidden" @change="onImportQrFile" />
          </div>
          <details class="sv-note" style="margin-top: var(--space-2)">
            <summary style="cursor: pointer">高级：酒馆 EJS 模板兼容说明</summary>
            <p style="margin: var(--space-1) 0 0; line-height: 1.7">
              启用的条目同时可供世界书 EJS 模板经 <code>getqr / getQuickReply(name[, label])</code> 读取渲染；内容为空的条目不会出现在输入框快捷列表中。
            </p>
          </details>
        </div>

        <!-- 列表 -->
        <div class="sv-field">
          <div class="sv-field-label">
            <span class="sv-supreme yellow" /> 快速回复列表
            <span class="sv-wb-count">{{ drafts.length }} 条(启用 {{ enabledCount }} 条)</span>
          </div>
          <div v-if="loadError" class="sv-feedback err" style="margin: var(--space-2) 0">{{ loadError }}</div>
          <div v-else-if="drafts.length === 0" class="sv-empty" style="padding: var(--space-6) var(--space-3)">
            <p style="font-size: 13px; margin: 0 0 var(--space-1)">还没有保存的快速回复</p>
            <p class="sv-note" style="margin: 0">可以点上方「一键添加常用快捷词」或导入 ST QR JSON 快速体验，也可点下方「＋ 新增」手动创建。</p>
          </div>
          <div v-else class="kd-qr-list">
            <div
              v-for="(d, i) in drafts"
              :key="`qr-${d.id}-${i}`"
              class="kd-qr-card"
              :class="{ 'is-disabled': !d.enabled }"
            >
              <div class="kd-qr-head">
                <button
                  type="button"
                  class="sv-btn ghost sv-btn-sm"
                  :class="{ 'sv-btn-on': d.enabled }"
                  title="启用:参与输入框快捷列表与 getqr 渲染"
                  @click="d.enabled = !d.enabled"
                >
                  {{ d.enabled ? '启用' : '停用' }}
                </button>
                <button
                  type="button"
                  class="kd-qr-summary"
                  :aria-expanded="isRowExpanded(d)"
                  @click="toggleRowExpand(d.id)"
                >
                  <strong class="kd-qr-title">{{ d.label || d.name || '(未命名快捷回复)' }}</strong>
                  <span class="kd-qr-preview">{{ d.content.trim() || '点击展开填写回复内容…' }}</span>
                </button>
                <div class="kd-qr-ops">
                  <button type="button" class="sv-btn ghost sv-btn-sm" title="上移(排序)" :disabled="i === 0" @click="moveRow(i, -1)">↑</button>
                  <button type="button" class="sv-btn ghost sv-btn-sm" title="下移(排序)" :disabled="i === drafts.length - 1" @click="moveRow(i, 1)">↓</button>
                  <button type="button" class="sv-btn ghost sv-btn-sm" @click="toggleRowExpand(d.id)">
                    {{ isRowExpanded(d) ? '收起 ▴' : '编辑 ▾' }}
                  </button>
                </div>
              </div>

              <div v-show="isRowExpanded(d)" class="kd-qr-body">
                <div class="kd-qr-name-pair">
                  <input v-model="d.name" type="text" class="sv-input" placeholder="名称(name)" spellcheck="false" />
                  <input v-model="d.label" type="text" class="sv-input" placeholder="显示标签(可选)" spellcheck="false" />
                </div>
                <textarea v-model="d.content" rows="3" class="sv-input" placeholder="回复内容" spellcheck="false" />
                <div class="kd-qr-body-foot">
                  <select v-model.number="d.position" class="sv-wb-select" title="注入位置权重(酒馆 injection position;当前仅用于排序)">
                    <option :value="0">位置 0</option>
                    <option :value="1">位置 1</option>
                    <option :value="2">位置 2</option>
                    <option :value="3">位置 3</option>
                    <option :value="4">位置 4</option>
                  </select>
                  <button type="button" class="sv-btn danger sv-btn-sm" title="删除" @click="removeRow(i)">删除</button>
                </div>
              </div>
            </div>
          </div>

          <div class="kd-qr-sticky-bar">
            <div v-if="msg" class="sv-feedback sv-feedback-flex" :class="msg.kind">{{ msg.text }}</div>
            <div class="kd-qr-sticky-actions">
              <button type="button" class="sv-btn ghost" @click="addRow">＋ 新增</button>
              <button type="button" class="sv-btn primary" :disabled="saving" @click="save">
                {{ saving ? '保存中…' : '保存全部' }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="sv-modal-foot">
        <button class="sv-btn primary" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-qr-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-qr-card {
  display: flex;
  flex-direction: column;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
}
.kd-qr-card.is-disabled {
  opacity: 0.7;
}
.kd-qr-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-2-5);
}
.kd-qr-summary {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  border: 0;
  padding: 0;
  background: transparent;
  text-align: left;
  cursor: pointer;
  color: var(--sv-ink);
}
.kd-qr-title {
  font-size: var(--text-xs);
  white-space: nowrap;
  flex: none;
}
.kd-qr-preview {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
.kd-qr-ops {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  flex: none;
}
.kd-qr-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2-5);
  border-top: var(--bw-thin) solid var(--sv-line);
}
.kd-qr-name-pair {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2);
}
.kd-qr-body-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-qr-sticky-bar {
  position: sticky;
  bottom: 0;
  z-index: 5;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  margin-top: var(--space-2-5);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-modal);
}
.kd-qr-sticky-actions {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  margin-left: auto;
}
@media (max-width: 767px) {
  .kd-qr-sticky-bar {
    position: static;
    bottom: auto;
    box-shadow: none;
  }
}
@media (max-width: 640px) {
  .kd-qr-name-pair {
    grid-template-columns: 1fr;
  }
}
</style>
