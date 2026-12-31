<script setup lang="ts">
import { useReaderMode } from './reader/readerMode';
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 世界书管理模态框:
//   - 角色卡内嵌世界书(character_book):当前角色内嵌条目展示 + 编辑(位置/关键词/常驻/激活)
//   - 独立世界书:上传/绑定/启用/删除 + 条目编辑(同酒馆 World Info 编辑器)
import { ref, computed, nextTick, onMounted } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useCharacterEditor } from '../stores/characterEditor';
import { isAndroid } from '../platform';
import * as api from '../api';
import SkeletonBlock from './SkeletonBlock.vue';
import WorldBookEntryEditor from './WorldBookEntryEditor.vue';
import { diffEntryIds, isRenderableEntry } from '../utils/worldBookEntryDiff';
import { useDialogFocus } from '../composables/useDialogFocus';
import { askConfirm } from '../composables/useFeedback';

const store = useAppStore();
const { worldBooks, characters } = storeToRefs(store);
const editorTarget = useCharacterEditor().take('worldBooksOpen', store.currentCharacterId);
const currentCharacterId = ref(editorTarget.id);
const currentCharacter = computed(() => characters.value.find(c => c.id === currentCharacterId.value));
const otherCharacter = computed(() => currentCharacterId.value !== store.currentCharacterId);

const fileInput = ref<HTMLInputElement | null>(null);
const uploadError = ref('');
const uploadMsg = ref('');
const busy = ref(false);
/** 上传时是否绑定当前选中角色 */
const bindCurrent = ref(true);

// ===== 角色卡内嵌世界书(当前角色) =====
type WbView = 'overview' | 'char-editor' | 'book-editor';
const activeView = ref<WbView>('overview');
const uploadPanelOpen = ref(false);
const charEntries = ref<api.WorldBookEntry[]>([]);
const charEntriesLoaded = ref(false);
const charLoadFailed = ref(false);
const charSaving = ref(false);
const charDirty = ref(false);
const charQuery = ref('');
const charRenderLimit = ref(30);
const charMsg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
/** 打开时的条目 id 基线:保存时用它算显式 removed/added,不能靠「视图内没有」猜删除 */
const charBaseline = ref<Set<number>>(new Set());

function matchesEntryQuery(e: api.WorldBookEntry, q: string): boolean {
  const kw = q.trim().toLowerCase();
  if (!kw) return true;
  if ((e.comment ?? '').toLowerCase().includes(kw)) return true;
  if ((e.keys ?? []).some((k) => k.toLowerCase().includes(kw))) return true;
  if ((e.keys_secondary ?? []).some((k) => k.toLowerCase().includes(kw))) return true;
  return (e.content ?? '').toLowerCase().includes(kw);
}

const filteredCharEntries = computed(() =>
  charEntries.value
    .map((entry, rawIndex) => ({ entry, rawIndex }))
    .filter(({ entry }) => matchesEntryQuery(entry, charQuery.value)),
);
const visibleCharEntries = computed(() => filteredCharEntries.value.slice(0, charRenderLimit.value));

function idSet(entries: api.WorldBookEntry[]): Set<number> {
  return new Set(entries.map((e) => e.id));
}

/** 用保存响应刷新草稿,但保留本地尚未填内容的空行(否则保存后空行凭空消失)。
 *  仍属于基线的空行继续留在基线里,下次保存按叠加处理,避免被当成 added 反复换 uid。 */
function mergeSavedDraft(
  draft: api.WorldBookEntry[],
  saved: api.WorldBookEntry[],
  baseline: Set<number>,
): { entries: api.WorldBookEntry[]; baseline: Set<number> } {
  const savedIds = new Set(saved.map((e) => e.id));
  const localBlanks = draft.filter((e) => !savedIds.has(e.id) && !isRenderableEntry(e));
  const nextBaseline = new Set(savedIds);
  for (const e of localBlanks) {
    if (baseline.has(e.id)) nextBaseline.add(e.id);
  }
  return { entries: [...saved, ...localBlanks], baseline: nextBaseline };
}

/** 归一注入角色:后端 role=None 序列化时省略(undefined),下拉「自动」选项值是 null,需对齐 */
function normalizeRoles(entries: api.WorldBookEntry[]): void {
  for (const e of entries) e.role = e.role ?? null;
}

/** 提交前把「被清空的可选数值」转成缺省:数字输入框清空时 Vue 交出空串,
 *  而 scan_depth 的后端语义是「不带该键 = 保持原值」("" 会被反序列化判为非法类型)。 */
function omitClearedOptional(entries: api.WorldBookEntry[]): api.WorldBookEntry[] {
  return entries.map((e) => ((e.scan_depth as unknown) === '' ? { ...e, scan_depth: undefined } : e));
}

async function loadCharacterEntries(): Promise<void> {
  const cid = currentCharacterId.value;
  if (!cid) return;
  charEntriesLoaded.value = false;
  charLoadFailed.value = false;
  charMsg.value = null;
  try {
    charEntries.value = await api.getCharacterWorldEntries(cid);
    normalizeRoles(charEntries.value);
    charBaseline.value = idSet(charEntries.value);
    charDirty.value = false;
    charRenderLimit.value = 30;
  } catch (err) {
    charLoadFailed.value = true;
    charMsg.value = { kind: 'err', text: `加载角色卡世界书失败:${(err as Error).message}` };
  } finally {
    charEntriesLoaded.value = true;
  }
}

async function saveCharacterEntries(): Promise<void> {
  const cid = currentCharacterId.value;
  if (!cid || charSaving.value || !charEntriesLoaded.value || charLoadFailed.value) return;
  charSaving.value = true;
  charMsg.value = null;
  try {
    const draft = charEntries.value;
    const { removed, added } = diffEntryIds(charBaseline.value, draft.map((e) => e.id));
    const saved = await api.saveCharacterWorldEntries(
      cid,
      omitClearedOptional(draft),
      removed,
      added,
    );
    normalizeRoles(saved);
    const merged = mergeSavedDraft(draft, saved, charBaseline.value);
    charEntries.value = merged.entries;
    charBaseline.value = merged.baseline;
    charDirty.value = false;
    charMsg.value = { kind: 'ok', text: '角色卡世界书已保存(下次发送生效)' };
    setTimeout(() => (charMsg.value = null), 2500);
  } catch (err) {
    charMsg.value = { kind: 'err', text: `保存失败:${(err as Error).message}` };
  } finally {
    charSaving.value = false;
  }
}

// ===== 独立世界书条目编辑 =====
/** 正在编辑条目的世界书 id */
const editingBookId = ref<string | null>(null);
/** 条目编辑草稿:bookId → entries */
const entryDrafts = ref<Record<string, api.WorldBookEntry[]>>({});
/** 打开编辑器时的条目 id 基线:保存时算显式 removed/added */
const entryBaselines = ref<Record<string, Set<number>>>({});
const entrySaving = ref<Record<string, boolean>>({});
// 返回总览时保留每本书的草稿和原始条目基线，重进未保存的书不能用远端数据覆盖。
const dirtyBooks = ref(new Set<string>());
const reading = useReaderMode();
function markBookDirty() {
  if (editingBookId.value) dirtyBooks.value.add(editingBookId.value);
}
const bookQuery = ref('');
const bookRenderLimit = ref(30);
const entryMsg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const editCount = computed(() => (editingBookId.value && entryDrafts.value[editingBookId.value] ? entryDrafts.value[editingBookId.value].length : 0));
/** 当前编辑的独立世界书(找不到 = null;保存按钮据此禁用,替代非空断言) */
const editingBook = computed(() => worldBooks.value.find((b) => b.id === editingBookId.value) ?? null);
/** 当前编辑草稿(非空引用;模板里不再对可能为 null 的 editingBookId 索引) */
const editingEntries = computed(() =>
  editingBookId.value ? entryDrafts.value[editingBookId.value] ?? [] : [],
);
const filteredEditingEntries = computed(() =>
  editingEntries.value
    .map((entry, rawIndex) => ({ entry, rawIndex }))
    .filter(({ entry }) => matchesEntryQuery(entry, bookQuery.value)),
);
const visibleEditingEntries = computed(() => filteredEditingEntries.value.slice(0, bookRenderLimit.value));
/** 当前草稿是否保存中(模板不再直接索引可能为 null 的 id) */
const editingSaving = computed(() =>
  editingBookId.value ? !!entrySaving.value[editingBookId.value] : false,
);

const body = ref<HTMLElement>();
let overviewScroll = 0;
let overviewTrigger = -1;
function rememberOverview() {
  overviewScroll = body.value?.scrollTop ?? 0;
  overviewTrigger = [...(body.value?.querySelectorAll('button') ?? [])].findIndex(el => el === document.activeElement);
}
async function openEntries(b: api.WorldBookRecord): Promise<void> {
  rememberOverview();
  entryMsg.value = null;
  try {
    if (!dirtyBooks.value.has(b.id)) {
      const entries = await api.getWorldBookEntries(b.id);
      normalizeRoles(entries);
      entryDrafts.value[b.id] = entries;
      entryBaselines.value[b.id] = idSet(entries);
    }
    editingBookId.value = b.id;
    activeView.value = 'book-editor';
    if (body.value) body.value.scrollTop = 0;
    bookQuery.value = '';
    bookRenderLimit.value = 30;
  } catch (err) {
    delete entryBaselines.value[b.id];
    listOpError.value = `加载条目失败:${(err as Error).message}`;
  }
}

function openCharEditor(): void {
  rememberOverview();
  if (body.value) body.value.scrollTop = 0;
  activeView.value = 'char-editor';
}

function backToOverview(): void {
  if (charSaving.value || editingSaving.value) return;
  activeView.value = 'overview';
  editingBookId.value = null;
  void nextTick(() => {
    if (body.value) body.value.scrollTop = overviewScroll;
    body.value?.querySelectorAll('button')[overviewTrigger]?.focus({ preventScroll: true });
  });
}

function addEntryRow(): void {
  const id = editingBookId.value;
  const draft = id && entryDrafts.value[id];
  if (!draft) return;
  const maxId = draft.reduce((m, e) => Math.max(m, e.id), 0);
  draft.push({ id: maxId + 1, comment: '新条目', keys: [], regex: null, use_regex: false, constant: false, enabled: true, content: '', position: 1 });
  markBookDirty();
  if (draft.length > bookRenderLimit.value) bookRenderLimit.value = draft.length;
}

function addCharEntryRow(): void {
  const maxId = charEntries.value.reduce((m, e) => Math.max(m, e.id), 0);
  charEntries.value.push({ id: maxId + 1, comment: '新条目', keys: [], regex: null, use_regex: false, constant: false, enabled: true, content: '', position: 1 });
  charDirty.value = true;
  if (charEntries.value.length > charRenderLimit.value) charRenderLimit.value = charEntries.value.length;
}

function removeEntryRow(draft: api.WorldBookEntry[], i: number, isChar = false): void {
  draft.splice(i, 1);
  if (isChar) charDirty.value = true;
  else markBookDirty();
}

/** 子组件字段补丁：写回父级草稿对象（两套编辑器共用;不改数组引用,保存逻辑照旧读草稿） */
function applyEntryPatch(entry: api.WorldBookEntry, key: keyof api.WorldBookEntry, value: unknown, isChar = false): void {
  Object.assign(entry, { [key]: value });
  if (isChar) charDirty.value = true;
  else markBookDirty();
}

/** 常驻/触发切换并联动注入位置:常驻 → 位置3(常态),触发 → 位置1(激发),与 6 层规范对齐 */
function toggleConstant(en: api.WorldBookEntry, isChar = false): void {
  en.constant = !en.constant;
  en.position = en.constant ? 3 : 1;
  if (isChar) charDirty.value = true;
  else markBookDirty();
}

/** 组内上移/下移(常态/激发各一组,不跨组);移动后重排 order */
function moveEntryRow(draft: api.WorldBookEntry[], i: number, dir: -1 | 1, isChar = false): void {
  const to = i + dir;
  if (to < 0 || to >= draft.length) return;
  [draft[i], draft[to]] = [draft[to], draft[i]];
  draft.forEach((e, idx) => (e.order = idx));
  if (isChar) charDirty.value = true;
  else markBookDirty();
}

// `_b` 为调用点签名保留(整本记录当前不需要),故以 _ 前缀表达有意未用
async function saveEntries(_b: api.WorldBookRecord): Promise<void> {
  const id = editingBookId.value;
  const draft = id && entryDrafts.value[id];
  if (!id || !draft || entrySaving.value[id]) return;
  entrySaving.value[id] = true;
  entryMsg.value = null;
  try {
    const baseline = entryBaselines.value[id] ?? new Set<number>();
    const { removed, added } = diffEntryIds(baseline, draft.map((e) => e.id));
    const saved = await api.saveWorldBookEntries(
      id,
      omitClearedOptional(draft),
      removed,
      added,
    );
    normalizeRoles(saved);
    const merged = mergeSavedDraft(draft, saved, baseline);
    entryDrafts.value[id] = merged.entries;
    entryBaselines.value[id] = merged.baseline;
    dirtyBooks.value.delete(id);
    entryMsg.value = { kind: 'ok', text: '条目已保存(下次发送生效)' };
    setTimeout(() => (entryMsg.value = null), 2500);
  } catch (err) {
    entryMsg.value = { kind: 'err', text: `保存失败:${(err as Error).message}` };
  } finally {
    delete entrySaving.value[id];
  }
}

const modalMask = ref<HTMLElement | null>(null);
const close = async (): Promise<void> => {
  if (busy.value || charSaving.value || editingSaving.value) return;
  if (charDirty.value || dirtyBooks.value.size) {
    const ok = await askConfirm({
      title: '放弃未保存修改',
      message: '世界书有未保存的修改，确定放弃并关闭？',
      confirmText: '放弃并关闭',
      danger: true,
    });
    if (!ok) return;
  }
  store.worldBooksOpen = false;
  editorTarget.back();
};
function back() {
  if (reading?.value && activeView.value !== 'overview') backToOverview();
  else void close();
}
useDialogFocus(modalMask, back);

function sourceLabel(source: string): string {
  return source === 'character_card' ? '角色卡内嵌' : '独立';
}

async function onFilePicked(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file || busy.value) return;
  busy.value = true;
  uploadError.value = '';
  uploadMsg.value = '';
  try {
    const cid = bindCurrent.value ? currentCharacterId.value ?? undefined : undefined;
    const record = await store.uploadWorldBook(file, cid);
    const conv = record.conversion;
    const convText =
      conv && (conv.converted_count > 0 || conv.constant_auto_count > 0)
        ? `｜自动转换 ${conv.converted_count} 条(常态自动判定 ${conv.constant_auto_count} 条、关键词归一 ${conv.key_normalized_count} 条)`
        : '';
    uploadMsg.value = `已上传「${record.name}」,${record.entry_count} 条条目生效${convText}`;
  } catch (err) {
    uploadError.value = (err as Error).message;
  } finally {
    busy.value = false;
  }
}

// ===== 自动分配属性机制自检 =====
const autoCheck = ref<{ running: boolean; result: api.AutoAssignCheckResult | null; error: string | null }>({
  running: false,
  result: null,
  error: null,
});

async function runAutoAssignCheck(): Promise<void> {
  if (autoCheck.value.running) return;
  autoCheck.value = { running: true, result: null, error: null };
  try {
    autoCheck.value.result = await api.checkWorldBookAutoAssign(currentCharacterId.value ?? undefined);
  } catch (err) {
    autoCheck.value.error = `自检失败:${(err as Error).message}`;
  } finally {
    autoCheck.value.running = false;
  }
}

// ===== 独立世界书列表加载错误 =====
const listLoadError = ref<string>('');
/** 列表区操作错误(打开条目/启停/绑定/删除),就近显示在列表上方 */
const listOpError = ref<string>('');

/** C10: 检测独立世界书与角色卡内嵌世界书（或与其他已启用独立书）同名/疑似重复启用风险 */
interface DuplicateBookConflict {
  book: api.WorldBookRecord;
  reason: string;
}

function normBookName(s: string | null | undefined): string {
  return (s ?? '')
    .trim()
    .toLowerCase()
    .replace(/(?:世界书|lorebook|world\s*info|worldbook|\.json)$/gi, '')
    .trim();
}

const charEmbeddedBookName = computed<string>(() => {
  const raw = currentCharacter.value?.data_raw as Record<string, unknown> | undefined;
  const cb = (raw?.character_book ?? (raw?.data as Record<string, unknown> | undefined)?.character_book) as
    | { name?: unknown }
    | undefined;
  return typeof cb?.name === 'string' && cb.name.trim()
    ? cb.name.trim()
    : currentCharacter.value?.chara_name ?? '';
});

const duplicateBookWarnings = computed<DuplicateBookConflict[]>(() => {
  const out: DuplicateBookConflict[] = [];
  const cid = currentCharacterId.value;
  const hasCharBook = charEntries.value.length > 0;
  const charNorm = normBookName(charEmbeddedBookName.value);
  const activeStandalone = worldBooks.value.filter(
    (b) => b.enabled && (!b.character_id || b.character_id === cid),
  );
  const seenNames = new Map<string, api.WorldBookRecord>();
  for (const b of activeStandalone) {
    const bNorm = normBookName(b.name);
    if (
      hasCharBook &&
      bNorm &&
      charNorm &&
      (bNorm === charNorm ||
        (bNorm.length >= 2 && (bNorm.includes(charNorm) || charNorm.includes(bNorm))) &&
        Math.abs(b.entry_count - charEntries.value.length) <= Math.max(2, Math.round(charEntries.value.length * 0.25)))
    ) {
      out.push({
        book: b,
        reason: `「${b.name}」（${b.entry_count} 条）疑似与当前角色卡内嵌世界书（${charEntries.value.length} 条）重复，同时启用会双份注入并浪费上下文。`,
      });
      continue;
    }
    const prev = bNorm ? seenNames.get(bNorm) : undefined;
    if (prev) {
      out.push({
        book: b,
        reason: `「${b.name}」与已启用的独立世界书「${prev.name}」同名，可能产生重复注入。`,
      });
    } else if (bNorm) {
      seenNames.set(bNorm, b);
    }
  }
  return out;
});

async function disableDuplicateBook(b: api.WorldBookRecord): Promise<void> {
  if (!b.enabled) return;
  await toggleEnabled(b);
}

async function toggleEnabled(b: api.WorldBookRecord): Promise<void> {
  try {
    listOpError.value = '';
    await store.updateWorldBook(b.id, { enabled: !b.enabled });
  } catch (err) {
    listOpError.value = `操作失败:${(err as Error).message}`;
  }
}

async function onBindChange(e: Event, b: api.WorldBookRecord): Promise<void> {
  const val = (e.target as HTMLSelectElement).value;
  if (val === (b.character_id ?? '')) return;
  try {
    listOpError.value = '';
    await store.updateWorldBook(b.id, { character_id: val });
  } catch (err) {
    listOpError.value = `绑定失败:${(err as Error).message}`;
  }
}

async function removeBook(b: api.WorldBookRecord): Promise<void> {
  const ok = await askConfirm({
    title: '删除世界书',
    message: `确定删除世界书「${b.name}」？删除后不再注入。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  try {
    listOpError.value = '';
    await store.deleteWorldBook(b.id);
    if (editingBookId.value === b.id) editingBookId.value = null;
    dirtyBooks.value.delete(b.id);
    delete entryDrafts.value[b.id];
    delete entryBaselines.value[b.id];
  } catch (err) {
    listOpError.value = `删除失败:${(err as Error).message}`;
  }
}

onMounted(() => {
  void loadWorldBooksChecked();
  void loadCharacterEntries();
});

/** 加载独立世界书列表并捕获失败(避免误显示「暂无独立世界书」) */
const charExpandSignal = ref<{ expanded: boolean; tick: number }>({ expanded: false, tick: 0 });
const bookExpandSignal = ref<{ expanded: boolean; tick: number }>({ expanded: false, tick: 0 });
function toggleAllEntries(isChar: boolean): void {
  const sig = isChar ? charExpandSignal : bookExpandSignal;
  sig.value = { expanded: !sig.value.expanded, tick: sig.value.tick + 1 };
}
function summarizeEntries(list: api.WorldBookEntry[]) {
  let enabled = 0;
  let constant = 0;
  let triggered = 0;
  let frontTriggered = 0;
  let constTokens = 0;
  for (const e of list) {
    if (!e.enabled) continue;
    enabled++;
    if (e.constant) {
      constant++;
      const s = e.content ?? '';
      constTokens += Math.max(1, Math.round(s.length * 0.7));
    } else {
      triggered++;
      if (e.position === 0 || e.position === 1) frontTriggered++;
    }
  }
  return { total: list.length, enabled, constant, triggered, frontTriggered, constTokens };
}
const charStats = computed(() => summarizeEntries(charEntries.value));
const bookStats = computed(() => summarizeEntries(editingEntries.value));

/** 当前对话生效中的独立世界书（绑定当前角色优先，其次全局） */
const activeStandaloneBooks = computed<api.WorldBookRecord[]>(() => {
  const cid = currentCharacterId.value;
  const bound = cid ? worldBooks.value.filter((b) => b.enabled && b.character_id === cid) : [];
  const global = worldBooks.value.filter((b) => b.enabled && !b.character_id);
  return [...bound, ...global];
});

/** 未启用或绑定于其他角色的独立世界书 */
const inactiveStandaloneBooks = computed<api.WorldBookRecord[]>(() => {
  const cid = currentCharacterId.value;
  return worldBooks.value.filter((b) => !b.enabled || (Boolean(b.character_id) && b.character_id !== cid));
});

/** 当前对话实际生效的世界书总数（含角色卡内嵌） */
const activeBookCount = computed<number>(
  () => (currentCharacterId.value && charEntries.value.length > 0 ? 1 : 0) + activeStandaloneBooks.value.length,
);

async function loadWorldBooksChecked(): Promise<void> {
  listLoadError.value = '';
  await store.loadWorldBooks();
  if (store.worldBooksError) {
    listLoadError.value = `加载独立世界书失败:${store.worldBooksError}`;
  }
}
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal wb-modal" role="dialog" aria-modal="true" aria-label="世界书">
      <!-- 头部 -->
      <ToolWindowHead title="世界书" icon="book-open" :back="back" :disabled="busy || charSaving || editingSaving" @close="close">
        <template #detail>
          <span v-if="activeView === 'overview'" class="sv-tag sv-tag-on">当前生效 {{ activeBookCount }} 本</span>
        </template>
      </ToolWindowHead>

      <div ref="body" class="sv-modal-body">
        <!-- ==================== 第一层：当前生效总览与开关 ==================== -->
        <template v-if="activeView === 'overview'">
          <div v-if="listLoadError" class="sv-feedback err" style="margin-bottom: var(--space-2)">{{ listLoadError }}</div>
          <div v-else-if="listOpError" class="sv-feedback err" style="margin-bottom: var(--space-2)">{{ listOpError }}</div>

          <!-- 重复启用风险提醒 -->
          <div v-if="duplicateBookWarnings.length > 0" class="sv-stack" style="margin-bottom: var(--space-2-5)">
            <div v-for="w in duplicateBookWarnings" :key="w.book.id" class="sv-feedback err" style="display: flex; align-items: center; justify-content: space-between; gap: var(--space-2)">
              <span>⚠ {{ w.reason }}</span>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="disableDuplicateBook(w.book)">停用此独立书</button>
            </div>
          </div>

          <!-- 可折叠上传面板 -->
          <div v-if="uploadPanelOpen" class="sv-field wb-upload-box">
            <div class="sv-field-label"><span class="sv-supreme" /> 上传独立世界书</div>
            <div class="sv-stack">
              <label class="sv-wb-bind">
                <input v-model="bindCurrent" type="checkbox" />
                绑定到{{ otherCharacter ? '档案角色' : '当前角色' }}「{{ currentCharacter?.chara_name ?? '未选择角色' }}」
                <span class="sv-wb-bind-note">（不勾选则为全局世界书）</span>
              </label>
              <button class="sv-btn primary sv-btn-fill" :disabled="busy" @click="fileInput?.click()">
                {{ busy ? '上传中…' : '选择 JSON 文件上传' }}
              </button>
              <p class="sv-note" style="margin-top: var(--space-1)">支持 SillyTavern 世界书导出格式（顶层 <code>entries</code> 对象/数组）与角色卡 <code>character_book</code> 结构。</p>
            </div>
            <div v-if="uploadError" class="sv-feedback err">{{ uploadError }}</div>
            <div v-if="uploadMsg" class="sv-feedback ok">{{ uploadMsg }}</div>
          </div>
          <input ref="fileInput" type="file" :accept="isAndroid ? undefined : '.json,application/json'" class="hidden" @change="onFilePicked" />

          <!-- 分区 1：当前对话已激活 -->
          <div class="sv-field">
            <div class="wb-sec-head">
              <div class="sv-field-label" style="margin-bottom: 0">
                <span class="sv-supreme green" /> {{ otherCharacter ? '「' + currentCharacter?.chara_name + '」已激活' : '当前对话已激活' }}
                <span class="sv-wb-count">{{ activeBookCount }} 本生效中</span>
              </div>
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm"
                :disabled="busy"
                @click="uploadPanelOpen = !uploadPanelOpen"
              >
                {{ uploadPanelOpen ? '收起导入' : '＋ 导入 JSON' }}
              </button>
            </div>

            <!-- 角色卡内嵌世界书摘要卡 -->
            <div class="wb-embedded-card">
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <b>{{ currentCharacterId ? (charEmbeddedBookName || currentCharacter?.chara_name || '角色卡内嵌世界书') : '未选择角色' }}</b>
                  <span class="sv-tag">角色卡自带</span>
                  <span v-if="currentCharacterId && charEntries.length > 0" class="sv-tag sv-tag-on">自动激活</span>
                </div>
                <div v-if="currentCharacterId && !charEntriesLoaded" class="wb-embedded-meta">加载角色卡词条中…</div>
                <div v-else-if="currentCharacterId && charMsg?.kind === 'err'" class="sv-note-mini err">{{ charMsg.text }}</div>
                <div v-else-if="currentCharacterId && charEntries.length > 0" class="wb-embedded-meta">
                  已启 {{ charStats.enabled }}/{{ charStats.total }} 条 · 蓝灯常驻 {{ charStats.constant }} · 绿灯触发 {{ charStats.triggered }} · 常驻≈{{ charStats.constTokens }}t
                </div>
                <div v-else-if="currentCharacterId" class="wb-embedded-meta">该角色卡未内嵌世界书条目（可点右侧新增）</div>
                <div v-else class="wb-embedded-meta">请先选择角色以查看其内嵌世界书</div>
              </div>
              <button
                v-if="currentCharacterId"
                type="button"
                class="sv-btn ghost sv-btn-sm shrink-0"
                @click="openCharEditor"
              >
                编辑词条 →
              </button>
            </div>

            <!-- 当前生效的独立世界书（绑当前角色 + 全局） -->
            <div v-if="activeStandaloneBooks.length > 0" class="sv-datalist" style="margin-top: var(--space-2)">
              <div v-for="b in activeStandaloneBooks" :key="b.id" class="sv-data-row sv-wb-row is-active">
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <b>{{ b.name }}</b>
                    <span v-if="dirtyBooks.has(b.id)" class="sv-tag">未保存</span>
                    <span class="sv-tag">{{ b.character_id ? (otherCharacter ? '绑档案角色' : '绑当前角色') : '全局' }}</span>
                    <span class="sv-tag sv-tag-muted">{{ b.entry_count }} 条</span>
                    <span class="sv-tag sv-tag-on">启用</span>
                  </div>
                  <div class="sv-wb-sub">
                    <span class="sv-wb-sub-item">{{ sourceLabel(b.source) }}</span>
                    <span v-if="b.created_at" class="sv-wb-sub-item">{{ new Date(b.created_at).toLocaleString('zh-CN', { hour12: false }) }}</span>
                  </div>
                </div>
                <div class="sv-wb-ops">
                  <select
                    class="sv-wb-select"
                    :value="b.character_id ?? ''"
                    title="绑定角色(空=全局)"
                    @change="onBindChange($event, b)"
                  >
                    <option value="">全局</option>
                    <option v-for="c in characters" :key="c.id" :value="c.id">{{ c.chara_name }}</option>
                  </select>
                  <button type="button" class="sv-btn ghost sv-btn-sm" @click="openEntries(b)">条目</button>
                  <button
                    type="button"
                    class="wb-switch is-on"
                    :aria-pressed="true"
                    title="点击停用"
                    @click="toggleEnabled(b)"
                  >
                    <span class="wb-switch-thumb" />
                  </button>
                  <button type="button" class="sv-btn danger sv-btn-sm" @click="removeBook(b)">删除</button>
                </div>
              </div>
            </div>
          </div>

          <!-- 分区 2：未启用与其他独立世界书 -->
          <div class="sv-field">
            <div class="sv-field-label">
              <span class="sv-supreme yellow" /> 未启用与其他世界书
              <span class="sv-wb-count">独立库共 {{ worldBooks.length }} 本</span>
            </div>
            <div v-if="!listLoadError && !listOpError && worldBooks.length === 0" class="sv-empty" style="padding: 24px var(--space-3)">
              <p style="font-size: 12px; margin: 0">暂无独立世界书</p>
              <p style="font-size: 11px; margin: var(--space-1) 0 var(--space-2)">点上方「＋ 导入 JSON」上传 SillyTavern 世界书即可在此开关</p>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="uploadPanelOpen = true">上传世界书 JSON</button>
            </div>
            <div v-else-if="inactiveStandaloneBooks.length === 0 && worldBooks.length > 0" class="sv-note" style="margin: 0">
              全部独立世界书均已在{{ otherCharacter ? '该角色' : '当前对话' }}中启用。
            </div>
            <div v-else-if="inactiveStandaloneBooks.length > 0" class="sv-datalist">
              <div v-for="b in inactiveStandaloneBooks" :key="b.id" class="sv-data-row sv-wb-row">
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <b :class="{ 'wb-name-off': !b.enabled }">{{ b.name }}</b>
                    <span v-if="dirtyBooks.has(b.id)" class="sv-tag">未保存</span>
                    <span class="sv-tag">{{ b.character_id ? `绑：${b.character_name ?? '其他角色'}` : '全局' }}</span>
                    <span class="sv-tag sv-tag-muted">{{ b.entry_count }} 条</span>
                    <span class="sv-tag">{{ b.enabled ? '其他角色生效' : '未启用' }}</span>
                  </div>
                  <div class="sv-wb-sub">
                    <span class="sv-wb-sub-item">{{ sourceLabel(b.source) }}</span>
                    <span v-if="b.created_at" class="sv-wb-sub-item">{{ new Date(b.created_at).toLocaleString('zh-CN', { hour12: false }) }}</span>
                  </div>
                </div>
                <div class="sv-wb-ops">
                  <select
                    class="sv-wb-select"
                    :value="b.character_id ?? ''"
                    title="绑定角色(空=全局)"
                    @change="onBindChange($event, b)"
                  >
                    <option value="">全局</option>
                    <option v-for="c in characters" :key="c.id" :value="c.id">{{ c.chara_name }}</option>
                  </select>
                  <button type="button" class="sv-btn ghost sv-btn-sm" @click="openEntries(b)">条目</button>
                  <button
                    type="button"
                    class="wb-switch"
                    :class="{ 'is-on': b.enabled }"
                    :aria-pressed="b.enabled"
                    :title="b.enabled ? '点击停用' : '点击启用'"
                    @click="toggleEnabled(b)"
                  >
                    <span class="wb-switch-thumb" />
                  </button>
                  <button type="button" class="sv-btn danger sv-btn-sm" @click="removeBook(b)">删除</button>
                </div>
              </div>
            </div>
          </div>

          <!-- 折叠说明与自动分配自检 -->
          <details class="sv-field">
            <summary class="sv-field-label" style="cursor: pointer">
              <span class="sv-supreme blue" /> 世界书使用说明与自动分配自检 ▾
            </summary>
            <p class="sv-note" style="margin: var(--space-2) 0; line-height: 1.8">
              <b>蓝灯（常驻）</b>：每轮始终注入，无需关键词；<b>绿灯（触发）</b>：命中关键词或正则才注入；<b>激活</b>：单条总开关。
              支持 SillyTavern 全套位置（角色前/后、AN前/后、@D 深度、示例前/后、Outlet）以及副关键词、正则、扫描窗口、概率、粘性/冷却。
            </p>
            <div class="sv-stack">
              <button class="sv-btn ghost sv-btn-sm" :disabled="autoCheck.running" @click="runAutoAssignCheck">
                {{ autoCheck.running ? '检查中…' : '检查自动分配机制' }}
              </button>
              <div v-if="autoCheck.error" class="sv-feedback err" style="margin-top: var(--space-1-5)">{{ autoCheck.error }}</div>
              <div v-else-if="autoCheck.result" class="sv-wb-check">
                <div class="sv-feedback" :class="autoCheck.result.ok ? 'ok' : 'err'" style="margin: var(--space-1-5) 0">{{ autoCheck.result.summary }}</div>
                <div v-for="c in autoCheck.result.checks" :key="c.name" class="sv-wb-check-item">
                  <span class="sv-tag" :class="c.status === 'ok' ? 'sv-tag-on' : ''">{{ c.status === 'ok' ? '正常' : '异常' }}</span>
                  <span class="sv-wb-check-name">{{ c.label }}</span>
                  <span class="sv-wb-check-detail">{{ c.detail }}</span>
                </div>
              </div>
            </div>
          </details>
        </template>

        <!-- ==================== 第二层 A：角色卡内嵌世界书词条编辑 ==================== -->
        <template v-else-if="activeView === 'char-editor'">
          <div class="wb-editor-topbar">
            <button v-if="!reading" type="button" class="sv-btn ghost sv-btn-sm" @click="backToOverview">← 返回世界书总览</button>
            <span class="wb-editor-title">{{ charEmbeddedBookName || currentCharacter?.chara_name || '角色卡内嵌世界书' }}</span>
          </div>
          <div class="sv-field">
            <SkeletonBlock v-if="currentCharacterId && !charEntriesLoaded" :lines="3" />
            <div v-else-if="currentCharacterId && charLoadFailed" class="sv-empty" style="padding: var(--space-4) var(--space-3)">
              <p class="sv-note-mini err">{{ charMsg?.text }}</p>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="loadCharacterEntries">重试读取词条</button>
            </div>
            <template v-else>
              <div class="sv-wb-edit">
                <div class="sv-inp-row" style="margin-bottom: var(--space-2); align-items: center">
                  <input
                    v-model="charQuery"
                    type="search"
                    class="sv-input"
                    placeholder="搜索条目名称、关键词或正文…"
                    spellcheck="false"
                  />
                  <span class="sv-note" style="white-space: nowrap">
                    已启 {{ charStats.enabled }}/{{ charStats.total }} · 蓝灯常驻 {{ charStats.constant }} · 绿灯触发 {{ charStats.triggered }} · 常驻≈{{ charStats.constTokens }}t
                  </span>
                  <button type="button" class="sv-btn ghost sv-btn-sm shrink-0" @click="toggleAllEntries(true)">
                    {{ charExpandSignal.expanded ? '全部折叠' : '全部展开' }}
                  </button>
                </div>
                <p v-if="charStats.frontTriggered > 0" class="sv-note" style="margin: 0 0 var(--space-2)">
                  缓存提示：含 {{ charStats.frontTriggered }} 条位于「角色前/角色后」的动态触发条目；开启缓存护盾时会自动尾置以保护聊天历史前缀缓存。
                </p>
                <div v-if="charEntries.length === 0" class="sv-empty" style="padding: var(--space-4) var(--space-3)">
                  <p style="font-size: 12px">该角色卡暂无内嵌世界书条目，点下方「＋ 新增条目」即可创建。</p>
                </div>
                <WorldBookEntryEditor
                  v-for="item in visibleCharEntries"
                  :key="`c-${item.entry.id}-${item.rawIndex}`"
                  :entry="item.entry"
                  :index="item.rawIndex"
                  :total="charEntries.length"
                  :initial-expanded="false"
                  :expand-all-signal="charExpandSignal"
                  keys-placeholder="逗号分隔，命中最近对话中的任意词即注入"
                  regex-placeholder="可选，填写并勾选正则后优先于关键词匹配"
                  @patch="(k, v) => applyEntryPatch(item.entry, k, v, true)"
                  @toggle-constant="toggleConstant(item.entry, true)"
                  @move="(d) => moveEntryRow(charEntries, item.rawIndex, d, true)"
                  @remove="removeEntryRow(charEntries, item.rawIndex, true)"
                />
                <div v-if="visibleCharEntries.length < filteredCharEntries.length" class="sv-wb-edit-foot">
                  <button class="sv-btn ghost sv-btn-sm" @click="charRenderLimit += 40">
                    展开更多（剩余 {{ filteredCharEntries.length - visibleCharEntries.length }} 条）
                  </button>
                </div>
                <div class="sv-wb-edit-foot">
                  <button class="sv-btn ghost sv-btn-sm" @click="addCharEntryRow">＋ 新增条目</button>
                  <button class="sv-btn primary sv-btn-sm" :disabled="charSaving" @click="saveCharacterEntries">
                    {{ charSaving ? '保存中…' : '保存角色卡世界书' }}
                  </button>
                </div>
              </div>
              <div v-if="charMsg" class="sv-feedback" :class="charMsg.kind">{{ charMsg.text }}</div>
            </template>
          </div>
        </template>

        <!-- ==================== 第二层 B：独立世界书词条编辑 ==================== -->
        <template v-else-if="activeView === 'book-editor' && editingBookId && entryDrafts[editingBookId]">
          <div class="wb-editor-topbar">
            <button v-if="!reading" type="button" class="sv-btn ghost sv-btn-sm" @click="backToOverview">← 返回世界书总览</button>
            <span class="wb-editor-title">{{ editingBook?.name ?? editingBookId }} · {{ editCount }} 条</span>
          </div>
          <div class="sv-field">
            <div class="sv-wb-edit">
              <div class="sv-inp-row" style="margin-bottom: var(--space-2); align-items: center">
                <input
                  v-model="bookQuery"
                  type="search"
                  class="sv-input"
                  placeholder="搜索条目名称、关键词或正文…"
                  spellcheck="false"
                />
                <span class="sv-note" style="white-space: nowrap">
                  已启 {{ bookStats.enabled }}/{{ bookStats.total }} · 蓝灯常驻 {{ bookStats.constant }} · 绿灯触发 {{ bookStats.triggered }}
                </span>
                <button type="button" class="sv-btn ghost sv-btn-sm shrink-0" @click="toggleAllEntries(false)">
                  {{ bookExpandSignal.expanded ? '全部折叠' : '全部展开' }}
                </button>
              </div>
              <WorldBookEntryEditor
                v-for="item in visibleEditingEntries"
                :key="`e-${editingBookId}-${item.entry.id}-${item.rawIndex}`"
                :entry="item.entry"
                :index="item.rawIndex"
                :total="editingEntries.length"
                :initial-expanded="false"
                :expand-all-signal="bookExpandSignal"
                keys-placeholder="逗号分隔，留空且非常驻则需正则命中"
                regex-placeholder="可选，填写并开启后优先于关键词"
                @patch="(k, v) => applyEntryPatch(item.entry, k, v, false)"
                @toggle-constant="toggleConstant(item.entry, false)"
                @move="(d) => moveEntryRow(editingEntries, item.rawIndex, d, false)"
                @remove="removeEntryRow(editingEntries, item.rawIndex, false)"
              />
              <div v-if="visibleEditingEntries.length < filteredEditingEntries.length" class="sv-wb-edit-foot">
                <button class="sv-btn ghost sv-btn-sm" @click="bookRenderLimit += 40">
                  展开更多（剩余 {{ filteredEditingEntries.length - visibleEditingEntries.length }} 条）
                </button>
              </div>
              <div class="sv-wb-edit-foot">
                <button class="sv-btn ghost sv-btn-sm" @click="addEntryRow">＋ 新增条目</button>
                <button
                  class="sv-btn primary sv-btn-sm"
                  :disabled="editingSaving || !editingBook"
                  @click="editingBook && saveEntries(editingBook)"
                >
                  {{ editingSaving ? '保存中…' : '保存条目' }}
                </button>
              </div>
            </div>
            <div v-if="entryMsg" class="sv-feedback" :class="entryMsg.kind">{{ entryMsg.text }}</div>
          </div>
        </template>
      </div>

      <div class="sv-modal-foot">
        <button class="sv-btn primary" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.wb-sec-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  margin-bottom: var(--space-2);
}
.wb-embedded-card {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-pink-deep);
  background: var(--sv-surface);
}
.wb-embedded-meta {
  margin-top: var(--space-1);
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
.wb-upload-box {
  background: var(--sv-surface);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
}
.wb-editor-topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2-5);
  padding-bottom: var(--space-2-5);
  margin-bottom: var(--space-2-5);
  border-bottom: var(--bw-thin) solid var(--sv-line);
}
.wb-editor-title {
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--sv-ink);
}
.wb-name-off {
  text-decoration: line-through;
  opacity: 0.56;
}
.wb-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 36px;
  height: 20px;
  padding: calc(var(--space-1) / 2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  cursor: pointer;
  flex-shrink: 0;
  transition: background var(--dur-fast) var(--ease-out), border-color var(--dur-fast) var(--ease-out);
}
.wb-switch.is-on {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
}
.wb-switch-thumb {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--sv-white);
  transform: translateX(0);
  transition: transform var(--dur-fast) var(--ease-out);
}
.wb-switch.is-on .wb-switch-thumb {
  transform: translateX(16px);
}
</style>
