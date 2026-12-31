<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
import { computed, inject, onMounted, onBeforeUnmount, ref, nextTick, watch } from 'vue';
import Icon from './reader/Icon.vue';
import { READER_REPLIES } from '../composables/readerReplies';
import { useQuickReplyMode } from '../composables/quickReplyMode';
import { checkTransferFile } from '../utils/transferFiles';
import { useAppStore } from '../store';
import { isAndroid } from '../platform';
import * as api from '../api';
import { saveExportFile } from '../exportFile';
import { useDialogFocus } from '../composables/useDialogFocus';
import { askConfirm } from '../composables/useFeedback';
import { reportExportSuccess } from '../composables/useExportFeedback';

const DEFAULT_TEMPLATES: Array<{ name: string; label: string; content: string }> = [
  { name: '继续描写', label: '继续', content: '继续' },
  { name: '推进剧情', label: '推进剧情', content: '（推进下一段剧情，保持角色性格与细节描写）' },
  { name: '细化心理', label: '细化氛围', content: '（放慢节奏，多写环境细节与角色微表情、内心活动）' },
  { name: '换个角度', label: '换个展开', content: '（顺着当前情境换一种更有张力的展开方式）' },
];
const props = defineProps<{ embedded?: boolean }>();
const store = useAppStore();
const replies = inject(READER_REPLIES, null);
const { quickAutoSend, toggleQuickAutoSend } = useQuickReplyMode();
const drafts = ref<api.QuickReplyRecord[]>([]);
const saved = ref<api.QuickReplyRecord[]>([]);
const saving = ref(false);
const loading = ref(true);
const loadError = ref('');
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
const importInput = ref<HTMLInputElement>();
const modalMask = ref<HTMLElement | null>(null);
const search = ref('');
const selected = ref<number>();
function matches(d: api.QuickReplyRecord) {
  const q = search.value.trim().toLowerCase();
  return !q || [d.name, d.label, d.content].some(v => v.toLowerCase().includes(q));
}
// 改正文时暂时保留当前行，避免因内容不再匹配搜索条件而丢失编辑焦点。
const filtered = computed(() => drafts.value.filter(d => d.id === selected.value || matches(d)));
const enabledCount = computed(() => drafts.value.filter(d => d.enabled && d.content.trim()).length);
const dirty = computed(() => JSON.stringify(drafts.value) !== JSON.stringify(saved.value));
const importing = ref(false);
const busy = computed(() => saving.value || importing.value);
const locked = computed(() => busy.value || loading.value || !!loadError.value);
const useBlocked = computed(() => !replies || replies.blocked.value || locked.value || dirty.value);
const usageHint = computed(() => {
  if (dirty.value) return '保存修改后就能使用快速回复。';
  if (replies?.blocked.value) return !store.currentCharacterId ? '选好角色后就能使用快速回复。' : '正在生成或发送，稍后再试。';
  if (quickAutoSend.value) return '直接发送所选回复，可能消耗额度。原草稿和附件会保留。';
  return '追加到聊天草稿，编辑后再发送。';
});
function useReply(row: api.QuickReplyRecord) {
  if (useBlocked.value || !row.enabled || !row.content.trim()) return;
  replies?.use(row);
}
let nextId = -1;
watch(search, () => {
  if (!drafts.value.some(d => d.id === selected.value && matches(d))) selected.value = undefined;
});

let active = true;
let asking = false;
let leaving = false;
async function close() {
  if (!active || asking || busy.value) return;
  if (dirty.value) {
    asking = true;
    try {
      if (!await askConfirm({
        title: '放弃未保存的快速回复？', message: '关闭后会丢失尚未保存的修改。', confirmText: '放弃修改', danger: true,
      }) || !active || busy.value) return;
    } finally {
      asking = false;
    }
  }
  if (props.embedded) {
    leaving = true;
    store.requestSettingsClose();
  } else {
    store.quickRepliesOpen = false;
  }
}

if (props.embedded) {
  // 壳负责返回、遮罩、Esc 与系统返回。同步拦截关闭，直到保存完成或用户确认放弃。
  watch(() => store.settingsOpen, open => {
    if (open || leaving || !(dirty.value || busy.value)) return;
    store.openSettingsAt('quickReplies');
    void close();
  }, { flush: 'sync' });
} else {
  useDialogFocus(modalMask, close);
}
function beforeUnload(event: BeforeUnloadEvent) {
  if (dirty.value || busy.value) {
    event.preventDefault();
    event.returnValue = true;
  }
}
onMounted(() => window.addEventListener('beforeunload', beforeUnload));
onBeforeUnmount(() => {
  active = false;
  window.removeEventListener('beforeunload', beforeUnload);
});

function newDraft(): api.QuickReplyRecord {
  return { id: nextId--, name: '', label: '', content: '', enabled: true, position: 0, sort_order: drafts.value.length + 1 };
}
function selectDraft(id: number, focus = false) {
  selected.value = id;
  void nextTick(() => {
    const editor = modalMask.value?.querySelector<HTMLElement>('.qr-editor');
    editor?.scrollIntoView?.({ block: 'nearest' });
    if (focus) editor?.querySelector<HTMLInputElement>('.qr-name')?.focus();
  });
}
function addRow() {
  search.value = '';
  msg.value = null;
  const row = newDraft();
  drafts.value.push(row);
  selectDraft(row.id, true);
}

function addCommonTemplates(): void {
  search.value = '';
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
  if (added) selectDraft(drafts.value[drafts.value.length - added].id);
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
        position: d.position,
      })),
    };
    const res = await saveExportFile('kedai-quick-replies.json', JSON.stringify(payload, null, 2));
    if (res.saved) {
      msg.value = {
        kind: 'ok',
        text: reportExportSuccess(res, `已导出 ${drafts.value.length} 条快速回复`),
      };
    }
  } catch (err) {
    msg.value = { kind: 'err', text: `导出失败：${(err as Error).message}` };
  }
}

async function onImportQrFile(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file || locked.value) return;
  importing.value = true;
  try {
    checkTransferFile(file.name);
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
      if (!content) continue;
      const row = newDraft();
      row.name = name || `快捷词 ${drafts.value.length + 1}`;
      row.label = label || row.name;
      if (typeof obj.position === 'number' && Number.isInteger(obj.position) && obj.position >= 0 && obj.position <= 4) row.position = obj.position;
      row.content = content;
      row.enabled = obj.enabled !== undefined ? Boolean(obj.enabled) : !obj.disabled && !obj.isHidden;
      drafts.value.push(row);
      added += 1;
    }
    if (added) search.value = '';
    if (added) selectDraft(drafts.value[drafts.value.length - added].id);
    msg.value = added > 0
      ? { kind: 'ok', text: `已导入 ${added} 条快速回复，请点击「保存全部」写入` }
      : { kind: 'err', text: '文件中没有可导入的非空条目' };
  } catch (err) {
    msg.value = { kind: 'err', text: `导入失败：${(err as Error).message}` };
  } finally {
    importing.value = false;
  }
}

async function removeRow(d: api.QuickReplyRecord) {
  if ((d.name.trim() || d.content.trim() || d.label.trim()) && !await askConfirm({
    title: '删除快速回复', message: `确定删除「${d.label || d.name || '未命名'}」？保存后生效。`,
    confirmText: '删除', danger: true,
  })) return;
  const i = drafts.value.indexOf(d);
  if (i < 0) return;
  drafts.value.splice(i, 1);
  selected.value = undefined;
  msg.value = null;
}

function move(d: api.QuickReplyRecord, offset: number) {
  const i = drafts.value.indexOf(d);
  if (!drafts.value[i + offset]) return;
  drafts.value.splice(i, 1);
  drafts.value.splice(i + offset, 0, d);
  selectDraft(d.id);
  msg.value = null;
}

function fields(d: api.QuickReplyRecord, order = d.sort_order): api.QuickReplyInput {
  return { name: d.name.trim(), label: d.label.trim(), content: d.content.trim(),
    position: d.position, enabled: d.enabled, sort_order: order };
}
function remember(rows: api.QuickReplyRecord[]) {
  saved.value = rows.map(d => ({ ...d }));
  drafts.value = rows.map(d => ({ ...d }));
}
async function save() {
  if (locked.value || !dirty.value) return;
  const invalid = drafts.value.find(d => !d.name.trim() || (d.id < 0 && !d.content.trim()));
  if (invalid) {
    search.value = '';
    selectDraft(invalid.id, true);
    msg.value = { kind: 'err', text: '请补全回复名称和正文。' };
    return;
  }
  saving.value = true;
  msg.value = null;
  try {
    // 后端按条提交。每次成功即接收正式编号，失败后重试只补剩余变更。
    const known = new Map(saved.value.map(d => [d.id, d]));
    const reordered = drafts.value.some((d, i) => d.id !== saved.value[i]?.id);
    for (const [index, d] of drafts.value.entries()) {
      const input = fields(d, reordered ? index + 1 : d.sort_order);
      const original = known.get(d.id);
      if (original && JSON.stringify(fields(original)) === JSON.stringify(input)) continue;
      const result = original ? await api.updateQuickReply(d.id, input) : await api.createQuickReply(input);
      if (selected.value === d.id) selected.value = result.id;
      if (original) Object.assign(original, result);
      else saved.value.push({ ...result });
      drafts.value[index] = { ...result };
    }
    const keep = new Set(drafts.value.map(d => d.id));
    for (const id of known.keys()) {
      if (keep.has(id)) continue;
      await api.deleteQuickReply(id);
      saved.value = saved.value.filter(d => d.id !== id);
    }
    remember(drafts.value);
    store.applyQuickReplies(saved.value);
    msg.value = { kind: 'ok', text: `已保存，共 ${enabledCount.value} 条可用。` };
  } catch (err) {
    store.applyQuickReplies(saved.value);
    msg.value = { kind: 'err', text: `保存未完成，已保留修改。请重试。${(err as Error).message}` };
  } finally {
    saving.value = false;
  }
}

async function load() {
  loading.value = true;
  loadError.value = '';
  try {
    await store.loadQuickReplies(true);
    remember(store.quickReplies);
    selected.value = undefined;
  } catch {
    loadError.value = '快速回复加载失败，请重试。';
  } finally {
    loading.value = false;
  }
}
onMounted(load);
</script>

<template>
  <div ref="modalMask" :class="embedded ? 'qr-inline' : 'sv-modal-mask'" @click.self="!embedded && close()">
    <div
      class="qr-manager" :class="{ 'sv-modal lg': !embedded }"
      :role="embedded ? undefined : 'dialog'" :aria-label="embedded ? undefined : '管理快速回复'"
    >
      <ToolWindowHead v-if="!embedded" title="快速回复" icon="zap" plain close-label="关闭快速回复" :disabled="busy" @close="close" />
      <div :class="{ 'sv-modal-body': !embedded }" :inert="busy">
        <p v-if="loading" class="sv-note">正在加载快速回复…</p>
        <div v-else-if="loadError" class="sv-feedback err" role="alert">
          {{ loadError }} <button data-retry class="sv-btn ghost" @click="load">重试</button>
        </div>
        <template v-else>
          <div class="qr-top">
            <div class="qr-mode" role="group" aria-label="聊天中使用快速回复的方式">
              <button data-mode="draft" :aria-pressed="!quickAutoSend" @click="quickAutoSend && toggleQuickAutoSend()">填入草稿</button>
              <button data-mode="send" :aria-pressed="quickAutoSend" @click="!quickAutoSend && toggleQuickAutoSend()">立即发送</button>
            </div>
            <span v-if="drafts.length">{{ enabledCount }} 条可用</span>
          </div>
          <p class="qr-tip" role="status">{{ usageHint }}</p>

          <div v-if="drafts.length" class="qr-tools">
            <input v-model="search" class="sv-input" type="search" placeholder="搜索名称、标签或正文" aria-label="查找回复" />
            <button class="sv-btn primary" data-add @click="addRow"><Icon name="plus" :size="16" />新增</button>
          </div>
          <div v-else class="qr-blank">
            <Icon name="message-square-text" :size="30" />
            <h3>还没有快速回复</h3>
            <p>把常用的句子存起来，下次聊天时直接点选。</p>
            <div class="qr-start">
              <button class="sv-btn primary" data-add @click="addRow"><Icon name="plus" :size="16" />新建回复</button>
              <button class="sv-btn ghost" @click="addCommonTemplates">添加 4 条常用模板</button>
            </div>
          </div>
          <div v-if="drafts.length && !filtered.length" class="qr-blank">
            <p>没有匹配的回复。</p>
            <button class="sv-btn ghost" @click="search = ''">清除搜索</button>
          </div>

          <article v-for="d in filtered" :key="d.id" class="qr-entry" :class="{ editing: selected === d.id }">
            <div class="qr-line">
              <button
                class="qr-select" :aria-expanded="selected === d.id"
                :aria-label="(selected === d.id ? '收起' : '编辑') + '「' + (d.label || d.name || '新回复') + '」'"
                @click="selected = selected === d.id ? undefined : d.id"
              >
                <span class="qr-title">
                  <strong>{{ d.label || d.name || '新回复' }}</strong>
                  <small v-if="!d.enabled">已停用</small>
                  <Icon :name="selected === d.id ? 'chevron-down' : 'pencil'" :size="14" />
                </span>
                <span v-if="selected !== d.id" class="qr-preview">{{ d.content || '待填写正文' }}</span>
              </button>
              <button
                v-if="replies && d.enabled && d.content.trim()" class="sv-btn ghost qr-use" data-use
                :disabled="useBlocked" :aria-label="(quickAutoSend ? '发送' : '填入') + '「' + (d.label || d.name) + '」'"
                @click="useReply(d)"
              >
                <Icon :name="quickAutoSend ? 'send' : 'plus'" :size="16" />{{ quickAutoSend ? '发送' : '填入' }}
              </button>
            </div>
            <div v-if="selected === d.id" class="qr-editor" @input="msg = null">
              <div class="qr-fields">
                <label>名称<input v-model="d.name" aria-label="回复名称" class="sv-input qr-name" placeholder="如，推进剧情" /></label>
                <label>显示标签<input v-model="d.label" class="sv-input" placeholder="默认用名称" /></label>
              </div>
              <label>回复正文
                <textarea v-model="d.content" rows="4" class="sv-input" placeholder="填写要插入或发送的内容" />
              </label>
              <div class="qr-actions">
                <label><input v-model="d.enabled" type="checkbox" /> 启用</label>
                <button class="sv-btn ghost" :disabled="!!search.trim() || d === drafts[0]" @click="move(d,-1)">上移</button>
                <button class="sv-btn ghost" :disabled="!!search.trim() || d === drafts.at(-1)" @click="move(d,1)">下移</button>
                <button class="sv-btn ghost qr-delete" @click="removeRow(d)">删除</button>
              </div>
              <span v-if="search.trim()" class="sv-note">清除搜索后可调整顺序。</span>
              <details>
                <summary>世界书调用与排序</summary>
                <p>世界书模板可按名称调用已启用的回复，改名后请检查引用。名称相同时，排序数字小的排在前面。</p>
                <label>同名排序
                  <select v-model.number="d.position" class="sv-select sm">
                    <option v-for="n in 5" :key="n" :value="n - 1">{{ n - 1 }}</option>
                  </select>
                </label>
              </details>
            </div>
          </article>

          <div class="qr-transfer">
            <button v-if="drafts.length" class="sv-btn ghost" @click="addCommonTemplates"><Icon name="list-plus" :size="16" />添加常用模板</button>
            <button class="sv-btn ghost" @click="importInput?.click()"><Icon name="file-up" :size="16" />导入 JSON</button>
            <button v-if="drafts.length" class="sv-btn ghost" @click="exportQrJson"><Icon name="file-down" :size="16" />导出 JSON</button>
            <input ref="importInput" hidden type="file" :accept="isAndroid ? undefined : '.json,application/json'" @change="onImportQrFile" />
          </div>
        </template>
      </div>
      <div v-if="dirty || msg || busy" class="qr-foot" :class="{ 'sv-modal-foot': !embedded }">
        <div class="qr-feedback" role="status" :class="msg?.kind">{{ msg?.text || (importing ? '正在导入…' : '有修改尚未保存') }}</div>
        <button v-if="dirty || saving" class="sv-btn primary" data-save :disabled="locked || !dirty" @click="save">{{ saving ? '保存中…' : '保存全部' }}</button>
      </div>
    </div>
  </div>
</template>
<style scoped>
.qr-manager {
  container: replies / inline-size;
  color: var(--sv-ink);
  font-size: var(--text-sm);
  line-height: 1.55;
  min-width: 0;
}
.qr-manager .icon {
  fill: none;
  stroke: currentColor;
  stroke-width: var(--scene-pen, 1.75);
  stroke-linecap: round;
  stroke-linejoin: round;
  flex: none;
}
.qr-manager :is(button, input, textarea, summary, select):focus-visible {
  outline: 2px solid var(--sv-pink-deep);
  outline-offset: 2px;
}
.qr-top, .qr-tools, .qr-line, .qr-actions, .qr-title, .qr-foot, .qr-start, .qr-transfer {
  display: flex;
  align-items: center;
  gap: 10px;
}
.qr-manager .sv-btn { display: inline-flex; align-items: center; justify-content: center; min-height: 40px; flex: none; gap: 6px; }
.qr-top { justify-content: space-between; flex-wrap: wrap; }
.qr-top > span, .qr-tip, .qr-feedback, .qr-blank p, .qr-editor details { color: var(--sv-ink-dim); font-size: 13px; }
.qr-mode {
  display: flex;
  gap: 3px;
  border-radius: 13px;
  background: color-mix(in srgb, var(--sv-ink) 7%, transparent);
  padding: 3px;
}
.qr-mode button, .qr-select {
  background: none;
  border: none;
  color: inherit;
  font: inherit;
  cursor: pointer;
}
.qr-mode button { padding: 6px 14px; border-radius: 10px; min-height: 38px; }
.qr-mode [aria-pressed=true] { background: var(--sv-surface-elevated); color: var(--sv-pink-deep); font-weight: 650; }
.qr-tip { margin: 8px 0 16px; }
.qr-tools { margin-bottom: 6px; }
.qr-tools input { min-width: 0; flex: 1; min-height: 40px; }
.qr-blank { text-align: center; padding: clamp(22px, 7cqi, 48px) 0; }
.qr-blank .icon { display:block; margin-inline:auto; color: var(--sv-pink-deep); }
.qr-blank h3 { font: 650 18px/1.45 var(--scene-book, serif); margin: 10px 0 5px; }
.qr-blank p { margin: 0 auto 18px; text-wrap: balance; }
.qr-start, .qr-transfer { justify-content: center; flex-wrap: wrap; }
.qr-entry { border-bottom: 1px solid var(--sv-line); }
.qr-select { flex: 1; min-width: 0; text-align: left; padding: 14px 0; }
.qr-title { gap: 8px; }
.qr-title strong { font-size: 15px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.qr-title .icon, .qr-title small { color: var(--sv-ink-dim); flex: none; }
.qr-select:hover .qr-title, .editing .qr-title, .qr-line .qr-use { color: var(--sv-pink-deep); }
.qr-preview {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  overflow-wrap: anywhere;
  white-space: pre-line;
  color: var(--sv-ink-dim);
  margin-top: 4px;
}
.qr-line .qr-use { background: var(--sv-pink-light); padding-inline: 14px; }
.qr-line .qr-use:enabled:hover { background: var(--sv-pink); }
.qr-editor, .qr-fields { display: grid; gap: 12px; min-width: 0; }
.qr-editor { padding-block: 4px 14px; scroll-margin-block: 68px; }
.qr-fields { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.qr-editor label { min-width: 0; }
.qr-editor .sv-input { display: block; width: 100%; min-width: 0; margin-top: 5px; }
.qr-editor textarea { resize: vertical; line-height: 1.65; min-height: 7em; max-height: 45dvh; }
.qr-actions { gap: 6px; flex-wrap: wrap; }
.qr-actions label, .qr-editor details label { display: inline-flex; gap: 7px; align-items: center; cursor: pointer; }
.qr-actions label { margin-right: auto; min-height: 40px; }
.qr-actions input { width: 17px; height: 17px; accent-color: var(--sv-pink-deep); }
.qr-actions .qr-delete { color: var(--sv-red); }
.qr-editor details summary { width: fit-content; cursor: pointer; padding-block: 7px; }
.qr-editor details p { margin: 0 0 8px; }
.qr-transfer { margin-top: 14px; gap: 4px; }
.qr-transfer .sv-btn { color: var(--sv-ink-dim); font-size: 13px; padding-inline: 10px; }
.qr-inline .qr-foot {
  position: sticky;
  bottom: 0;
  z-index: 1;
  padding-block: 12px max(12px, var(--safe-bottom, 0px));
  border-top: 1px solid var(--sv-line);
  background: var(--sv-surface);
}
.qr-feedback { min-width: 0; flex: 1; overflow-wrap: anywhere; }
.qr-feedback.err { color: var(--sv-red); }

@container replies (max-width: 450px) {
  .qr-mode button { padding-inline: 10px; }
  .qr-actions .sv-btn, .qr-line .qr-use { padding-inline: 10px; }
  .qr-tools, .qr-start, .qr-fields { gap: 8px; }
  .qr-blank { padding-inline: 8px; }
  .qr-start { flex-direction: column; }
  .qr-transfer .sv-btn { padding-inline: 6px; }
  .qr-editor .sv-input { font-size: 16px; }
  .qr-feedback.err { flex-basis: 100%; }
  .qr-foot { flex-wrap: wrap; }
}
@container replies (max-width: 340px) {
  .qr-top > span, .qr-transfer .icon { display: none; }
  .qr-mode { width: 100%; }
  .qr-mode button { flex: 1; }
  .qr-fields { grid-template-columns: minmax(0, 1fr); }
  .qr-transfer .sv-btn { gap: 0; padding-inline: 5px; }
}
</style>
