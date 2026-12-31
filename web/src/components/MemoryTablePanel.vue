<script setup lang="ts">
// 结构化记忆表格管理与随楼层快照编辑面板（Phase 3.1 深度打磨版）：
// - 支持指定连接池中的独立副 API + 覆盖模型，避免拿昂贵主模型做表格更新
// - 支持「⚡ 抽取本楼（增量）」与「📚 全会话回扫（接管老档）」双模式
// - 支持查看任意历史楼层快照并一键恢复、以及自定义新建/删除表、增删列与自定义抽取规则
import { computed, onMounted, ref, watch } from 'vue';
import {
  extractSessionMemoryTables,
  getMemoryTableConfig,
  getSessionMemoryTables,
  saveMemoryTableConfig,
  saveSessionMemoryTables,
  type MemoryTableConfig,
  type MemoryTableFloorEntry,
  type MemoryTableSchema,
  type MemoryTableSnapshot,
} from '../api/memoryTables';
import { getSettings } from '../api/settings';
import { showToast } from '../composables/useFeedback';

const props = defineProps<{
  sessionId: string | null;
}>();

interface ConnOption {
  id: string;
  name: string;
  model: string;
}

const loading = ref(false);
const savingCfg = ref(false);
const savingSnap = ref(false);
const extracting = ref<'latest' | 'full' | null>(null);
const advancedOpen = ref(false);
const viewMode = ref<'table' | 'cards'>(
  typeof window !== 'undefined' && window.innerWidth <= 680 ? 'cards' : 'table',
);
const config = ref<MemoryTableConfig | null>(null);
const snapshot = ref<MemoryTableSnapshot>({});
const sourceFloor = ref<number | null>(null);
const totalFloors = ref(0);
const snapshotFloors = ref<MemoryTableFloorEntry[]>([]);
const inspectingMessageId = ref<number | ''>('');
const activeTableId = ref('');
const dirtySnap = ref(false);
defineExpose({ dirty: dirtySnap, busy: computed(() => savingSnap.value || savingCfg.value) });
const connections = ref<ConnOption[]>([]);
const columnsDraft = ref('');

const activeTable = computed<MemoryTableSchema | null>(() => {
  const list = config.value?.tables ?? [];
  return list.find((t) => t.id === activeTableId.value) ?? list[0] ?? null;
});

const activeRows = computed<string[][]>(() => {
  const tid = activeTable.value?.id;
  if (!tid) return [];
  return snapshot.value[tid] ?? [];
});

watch(
  activeTable,
  (tbl) => {
    columnsDraft.value = tbl ? tbl.columns.map((c) => c.label).join('，') : '';
  },
  { immediate: true },
);

async function loadConnections(): Promise<void> {
  try {
    const s = await getSettings();
    const list = Array.isArray(s.connections) ? s.connections : [];
    connections.value = list.map((c) => ({
      id: c.id,
      name: c.name || c.id,
      model: c.model || '',
    }));
  } catch {
    /* 静默保留默认连接选项 */
  }
}

async function loadSessionSnapshot(uptoMessageId?: number): Promise<void> {
  if (!props.sessionId) {
    snapshot.value = {};
    sourceFloor.value = null;
    totalFloors.value = 0;
    snapshotFloors.value = [];
    return;
  }
  const st = await getSessionMemoryTables(props.sessionId, uptoMessageId);
  snapshot.value = st.snapshot ?? {};
  sourceFloor.value = st.floor_index;
  totalFloors.value = st.total_floors;
  snapshotFloors.value = st.snapshot_floors ?? [];
  dirtySnap.value = false;
}

async function loadAll(): Promise<void> {
  loading.value = true;
  try {
    const cfg = await getMemoryTableConfig();
    if (typeof cfg.custom_extract_prompt !== 'string') cfg.custom_extract_prompt = '';
    config.value = cfg;
    if (!activeTableId.value && cfg.tables.length > 0) {
      activeTableId.value = cfg.tables[0].id;
    }
    await loadSessionSnapshot();
  } catch (e: unknown) {
    showToast(`加载记忆表格失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function persistConfig(): Promise<void> {
  if (!config.value) return;
  savingCfg.value = true;
  try {
    config.value = await saveMemoryTableConfig(config.value);
    showToast('记忆表格配置已保存', 'success');
  } catch (e: unknown) {
    showToast(`保存配置失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    savingCfg.value = false;
  }
}

function addCustomTable(): void {
  if (!config.value) return;
  const id = `custom_${Date.now().toString(36)}`;
  config.value.tables.push({
    id,
    name: `自定义表 ${config.value.tables.length + 1}`,
    description: '追踪自定义剧情维度',
    enabled: true,
    inject_to_prompt: true,
    inject_to_image: false,
    columns: [
      { key: 'col_1', label: '名称' },
      { key: 'col_2', label: '状态' },
      { key: 'col_3', label: '备注' },
    ],
  });
  activeTableId.value = id;
  void persistConfig();
}

function removeActiveTable(): void {
  if (!config.value || !activeTable.value || config.value.tables.length <= 1) return;
  const id = activeTable.value.id;
  config.value.tables = config.value.tables.filter((t) => t.id !== id);
  activeTableId.value = config.value.tables[0]?.id ?? '';
  void persistConfig();
}

function applyColumnsDraft(): void {
  const tbl = activeTable.value;
  if (!tbl) return;
  const labels = columnsDraft.value
    .split(/[,，、|]+/)
    .map((s) => s.trim())
    .filter(Boolean)
    .slice(0, 10);
  if (labels.length === 0) {
    showToast('至少需要保留一列', 'error');
    return;
  }
  tbl.columns = labels.map((label, idx) => ({
    key: tbl.columns[idx]?.key || `col_${idx + 1}`,
    label,
  }));
  void persistConfig();
}

function addRow(): void {
  const tbl = activeTable.value;
  if (!tbl) return;
  const rows = [...(snapshot.value[tbl.id] ?? [])];
  rows.push(tbl.columns.map(() => ''));
  snapshot.value = { ...snapshot.value, [tbl.id]: rows };
  dirtySnap.value = true;
}

function removeRow(index: number): void {
  const tbl = activeTable.value;
  if (!tbl) return;
  const rows = [...(snapshot.value[tbl.id] ?? [])];
  rows.splice(index, 1);
  snapshot.value = { ...snapshot.value, [tbl.id]: rows };
  dirtySnap.value = true;
}

function updateCell(rowIdx: number, colIdx: number, val: string): void {
  const tbl = activeTable.value;
  if (!tbl) return;
  const rows = (snapshot.value[tbl.id] ?? []).map((r) => [...r]);
  if (!rows[rowIdx]) return;
  rows[rowIdx][colIdx] = val;
  snapshot.value = { ...snapshot.value, [tbl.id]: rows };
  dirtySnap.value = true;
}

async function saveSnapshot(): Promise<void> {
  if (!props.sessionId) {
    showToast('请先进入一个会话后再保存表格快照', 'info');
    return;
  }
  savingSnap.value = true;
  try {
    const res = await saveSessionMemoryTables(props.sessionId, snapshot.value);
    snapshot.value = res.snapshot;
    inspectingMessageId.value = '';
    dirtySnap.value = false;
    await loadSessionSnapshot();
    showToast('已写入当前楼层记忆表快照', 'success');
  } catch (e: unknown) {
    showToast(`保存快照失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    savingSnap.value = false;
  }
}

async function runExtract(mode: 'latest' | 'full'): Promise<void> {
  if (!props.sessionId) {
    showToast('请先进入一个会话', 'info');
    return;
  }
  extracting.value = mode;
  try {
    const res = await extractSessionMemoryTables(props.sessionId, undefined, mode);
    snapshot.value = res.snapshot;
    inspectingMessageId.value = '';
    dirtySnap.value = false;
    await loadSessionSnapshot();
    showToast(
      mode === 'full'
        ? `全会话回扫完成：建立 ${res.applied_ops} 条状态记录`
        : `本楼抽取完成：应用 ${res.applied_ops} 条增量变更`,
      'success',
    );
  } catch (e: unknown) {
    showToast(`抽取失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    extracting.value = null;
  }
}

async function onInspectFloorChange(): Promise<void> {
  const mid = inspectingMessageId.value;
  try {
    await loadSessionSnapshot(typeof mid === 'number' ? mid : undefined);
    if (typeof mid === 'number') dirtySnap.value = true;
  } catch (e: unknown) {
    showToast(`读取历史楼层快照失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

function rowCountOf(tableId: string): number {
  return (snapshot.value[tableId] ?? []).length;
}

watch(() => props.sessionId, () => {
  inspectingMessageId.value = '';
  void loadAll();
});

onMounted(() => {
  void loadConnections();
  void loadAll();
});
</script>

<template>
  <div class="kd-mt-root">
    <div v-if="loading && !config" class="kd-mt-empty">正在加载结构化记忆表…</div>
    <template v-else-if="config">
      <!-- 顶部主控条 -->
      <div class="kd-mt-controls">
        <label class="kd-mt-check">
          <input v-model="config.enabled" type="checkbox" @change="persistConfig" />
          <span>启用注入（非空行注入上下文 &amp; 联动生图）</span>
        </label>
        <label class="kd-mt-check">
          <input
            v-model="config.auto_update"
            type="checkbox"
            :disabled="!config.enabled"
            @change="persistConfig"
          />
          <span>每轮回复后自动增量更新</span>
        </label>
        <div class="kd-mt-actions">
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :class="{ 'sv-btn-on': advancedOpen }"
            @click="advancedOpen = !advancedOpen"
          >{{ advancedOpen ? '收起高级设置' : '副 API 与表结构' }}</button>
          <button
            type="button"
            class="sv-btn sv-btn-sm"
            :disabled="!sessionId || Boolean(extracting)"
            title="基于最新几轮对话做低 token 增量补丁更新"
            @click="runExtract('latest')"
          >{{ extracting === 'latest' ? '抽取中…' : '⚡ 抽取本楼' }}</button>
          <button
            type="button"
            class="sv-btn sv-btn-sm"
            :disabled="!sessionId || Boolean(extracting)"
            title="适合已经聊了几十楼的老存档：一口气回扫前文重建完整状态表"
            @click="runExtract('full')"
          >{{ extracting === 'full' ? '回扫中…' : '全会话回扫' }}</button>
          <button
            type="button"
            class="sv-btn primary sv-btn-sm"
            :disabled="!sessionId || savingSnap || !dirtySnap"
            @click="saveSnapshot"
          >{{ savingSnap ? '保存中…' : (dirtySnap ? '保存快照 ●' : '已同步') }}</button>
        </div>
      </div>

      <!-- 渐进展开：副 API 选择 + 自定义表结构 + 自定义抽取规则 -->
      <div v-if="advancedOpen" class="kd-mt-adv">
        <div class="kd-mt-adv-grid">
          <label class="kd-mt-adv-field">
            <span>抽取用副 API 连接（建议选便宜快速的轻量模型）</span>
            <select v-model="config.connection_id" @change="persistConfig">
              <option value="">跟随当前主聊天连接</option>
              <option v-for="c in connections" :key="c.id" :value="c.id">
                {{ c.name }}{{ c.model ? ` (${c.model})` : '' }}
              </option>
            </select>
          </label>
          <label class="kd-mt-adv-field">
            <span>覆盖模型名（可选，留空沿用所选连接默认模型）</span>
            <input
              v-model="config.model_override"
              type="text"
              placeholder="如 gemini-2.5-flash / deepseek-chat"
              @change="persistConfig"
            />
          </label>
        </div>
        <label class="kd-mt-adv-field">
          <span>补充抽取规则（可选，追加给副 API 的自定义指令）</span>
          <textarea
            v-model="config.custom_extract_prompt"
            rows="2"
            placeholder="例：重点记录角色好感度数值变化、衣服材质与配饰细节，忽略路人甲"
            @change="persistConfig"
          />
        </label>
        <div v-if="activeTable" class="kd-mt-schema-row">
          <label class="kd-mt-adv-field">
            <span>当前表名</span>
            <input v-model="activeTable.name" type="text" @change="persistConfig" />
          </label>
          <label class="kd-mt-adv-field kd-mt-cols-field">
            <span>列名（逗号分隔，保存后生效）</span>
            <div class="kd-mt-inline">
              <input v-model="columnsDraft" type="text" placeholder="人物，当前着装，配饰，状态" />
              <button type="button" class="sv-btn sv-btn-sm" @click="applyColumnsDraft">应用列</button>
            </div>
          </label>
          <div class="kd-mt-schema-ops">
            <button type="button" class="sv-btn sv-btn-sm" @click="addCustomTable">+ 新建自定义表</button>
            <button
              v-if="config.tables.length > 1"
              type="button"
              class="kd-mt-del"
              @click="removeActiveTable"
            >删除当前表</button>
          </div>
        </div>
      </div>

      <div class="kd-mt-meta">
        <span v-if="!sessionId">请先在主界面选择一个角色与会话。</span>
        <div v-else class="kd-mt-anchor">
          <span v-if="sourceFloor">
            快照锚点：第 {{ sourceFloor }} / {{ totalFloors }} 楼（删楼层/重生成/分叉自动回滚）
          </span>
          <span v-else>当前会话尚未记录快照（老存档点「全会话回扫」，新剧情点「⚡ 抽取本楼」或手动新增行）</span>
          <select
            v-if="snapshotFloors.length > 1"
            v-model="inspectingMessageId"
            class="kd-mt-floor-sel"
            aria-label="查看历史楼层快照"
            @change="onInspectFloorChange"
          >
            <option value="">最新楼层快照</option>
            <option v-for="fl in snapshotFloors" :key="fl.message_id" :value="fl.message_id">
              第 {{ fl.floor_index }} 楼 · {{ fl.preview || '快照' }}
            </option>
          </select>
        </div>
        <div class="kd-mt-view-toggle">
          <button
            type="button"
            class="kd-mt-mini-btn"
            :class="{ active: viewMode === 'table' }"
            @click="viewMode = 'table'"
          >表格</button>
          <button
            type="button"
            class="kd-mt-mini-btn"
            :class="{ active: viewMode === 'cards' }"
            @click="viewMode = 'cards'"
          >卡片</button>
        </div>
      </div>

      <!-- 表分类胶囊条 -->
      <div class="kd-mt-tabs" role="tablist">
        <button
          v-for="t in config.tables"
          :key="t.id"
          type="button"
          class="kd-mt-tab"
          :class="{ active: activeTable?.id === t.id, disabled: !t.enabled }"
          @click="activeTableId = t.id"
        >
          <span>{{ t.name }}</span>
          <em class="kd-mt-count">{{ rowCountOf(t.id) }}</em>
        </button>
      </div>

      <!-- 当前表内容与快捷开关 -->
      <div v-if="activeTable" class="kd-mt-sheet">
        <div class="kd-mt-sheet-head">
          <div class="kd-mt-sheet-info">
            <strong>{{ activeTable.name }}</strong>
            <span class="kd-mt-desc">{{ activeTable.description }}</span>
          </div>
          <div class="kd-mt-sheet-flags">
            <label class="kd-mt-flag">
              <input v-model="activeTable.enabled" type="checkbox" :disabled="savingCfg" @change="persistConfig" />
              <span>启用</span>
            </label>
            <label class="kd-mt-flag">
              <input v-model="activeTable.inject_to_image" type="checkbox" :disabled="savingCfg" @change="persistConfig" />
              <span>联动生图</span>
            </label>
            <button type="button" class="sv-btn sv-btn-sm" @click="addRow">+ 新增行</button>
          </div>
        </div>

        <div v-if="activeRows.length === 0" class="kd-mt-empty">
          暂无记录。老存档可点上方「全会话回扫」自动从前文建表，或点「+ 新增行」手动填写。
        </div>

        <!-- 表格视图 -->
        <div v-else-if="viewMode === 'table'" class="kd-mt-table-wrap">
          <table class="kd-mt-table">
            <thead>
              <tr>
                <th v-for="col in activeTable.columns" :key="col.key">{{ col.label }}</th>
                <th class="kd-mt-op-col">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, rIdx) in activeRows" :key="rIdx">
                <td v-for="(col, cIdx) in activeTable.columns" :key="col.key">
                  <input
                    :value="row[cIdx] ?? ''"
                    type="text"
                    class="kd-mt-cell-input"
                    :placeholder="col.label"
                    @input="updateCell(rIdx, cIdx, ($event.target as HTMLInputElement).value)"
                  />
                </td>
                <td class="kd-mt-op-col">
                  <button
                    type="button"
                    class="kd-mt-del"
                    aria-label="删除此行"
                    @click="removeRow(rIdx)"
                  >删除</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <!-- 卡片视图（手机端默认） -->
        <div v-else class="kd-mt-cards">
          <div v-for="(row, rIdx) in activeRows" :key="rIdx" class="kd-mt-card">
            <div class="kd-mt-card-fields">
              <label v-for="(col, cIdx) in activeTable.columns" :key="col.key" class="kd-mt-card-field">
                <span>{{ col.label }}</span>
                <input
                  :value="row[cIdx] ?? ''"
                  type="text"
                  class="kd-mt-cell-input"
                  :placeholder="col.label"
                  @input="updateCell(rIdx, cIdx, ($event.target as HTMLInputElement).value)"
                />
              </label>
            </div>
            <button type="button" class="kd-mt-del" @click="removeRow(rIdx)">删除此条</button>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.kd-mt-root {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-mt-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-mt-check {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-xs);
  color: var(--sv-ink);
  cursor: pointer;
}
.kd-mt-actions {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
  margin-left: auto;
}
.kd-mt-adv {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-mt-adv-grid,
.kd-mt-schema-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2-5);
}
.kd-mt-adv-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
}
.kd-mt-adv-field input,
.kd-mt-adv-field select,
.kd-mt-adv-field textarea,
.kd-mt-floor-sel {
  padding: var(--space-1-5) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-family: inherit;
}
.kd-mt-inline {
  display: flex;
  gap: var(--space-1-5);
}
.kd-mt-inline input {
  flex: 1;
  min-width: 0;
}
.kd-mt-schema-ops {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-mt-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-mt-anchor {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.kd-mt-view-toggle {
  display: inline-flex;
  gap: var(--space-1);
}
.kd-mt-mini-btn {
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-mt-mini-btn.active {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.kd-mt-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.kd-mt-tab {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard);
}
.kd-mt-tab.active {
  background: var(--sv-pink-light);
  border-color: var(--sv-pink-deep);
  color: var(--sv-ink);
  font-weight: 600;
}
.kd-mt-tab.disabled {
  opacity: 0.5;
}
.kd-mt-count {
  font-style: normal;
  font-size: var(--text-2xs);
  padding: 0 var(--space-1-5);
  border-radius: 999px;
  background: var(--sv-surface);
  color: var(--sv-ink-faint);
}
.kd-mt-sheet {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.kd-mt-sheet-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-mt-sheet-info {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.kd-mt-desc {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-mt-sheet-flags {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2-5);
}
.kd-mt-flag {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
}
.kd-mt-empty {
  padding: var(--space-5);
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-mt-table-wrap {
  overflow-x: auto;
}
.kd-mt-table {
  width: 100%;
  border-collapse: collapse;
  font-size: var(--text-xs);
}
.kd-mt-table th,
.kd-mt-table td {
  padding: var(--space-1-5);
  border-bottom: var(--bw-thin) solid var(--sv-line);
  text-align: left;
}
.kd-mt-table th {
  font-weight: 600;
  color: var(--sv-ink-soft);
  white-space: nowrap;
}
.kd-mt-op-col {
  width: 64px;
  text-align: right;
}
.kd-mt-cell-input {
  width: 100%;
  min-width: 84px;
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
}
.kd-mt-cards {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-mt-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-mt-card-fields {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2);
}
.kd-mt-card-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
}
.kd-mt-del {
  align-self: flex-end;
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: transparent;
  color: var(--sv-red);
  font-size: var(--text-2xs);
  cursor: pointer;
}
@media (max-width: 680px) {
  .kd-mt-adv-grid,
  .kd-mt-schema-row {
    grid-template-columns: 1fr;
  }
}
</style>
