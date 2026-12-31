// 多套连接配置(批次 4):列表载入、行内编辑草稿、新增/删除/设为默认/启停与保存。
//
// 连接列表与默认项使用统一保存队列。
import { computed, ref, watch } from 'vue';
import { connectionProbeSummary, manualModelHelp, probeFailure } from '../utils/connectionProbe';
import { useAppStore } from '../store';
import * as api from '../api';
import { askConfirm } from './useFeedback';
import { getCachedModels, removeCachedModels, setCachedModels } from '../utils/modelListCache';
import type {
  ConnectionProfile,
  ConnectionProfilePatch,
  RuntimeSettings,
  RuntimeSettingsPatch,
} from '../api/types';
import type { ConnectionProbeParams } from '../api/settings';

/** 行内编辑草稿;id 为空 = 后端尚未分配(新增行,保存后才拿到 id) */
export interface ConnectionDraft {
  id: string;
  name: string;
  connector_type: string;
  base_url: string;
  model: string;
  /** 接口方言(取值域见 api/types.ts 的 ApiStyle;后端保存时会按 URL 后缀推断默认档) */
  api_style: string;
  /** 只写字段:留空 = 不改动该连接的密钥(与后端「空 Key 忽略」同口径);
   *  要清除已保存密钥,置 clearApiKey(瞬态)后保存 */
  api_key: string;
  /** 瞬态清除标记(不落服务端字段名):置 true 且 api_key 留空时,保存会下发
   *  clear_api_key=true 显式清空该连接已保存密钥(2026-10-03 API 设置补全) */
  clearApiKey: boolean;
  enabled: boolean;
  /** 模型能力位(2026-10-02 视觉能力包;2026-10-03 VISION-L6 收口:前缀续写仍为预留) */
  supports_vision: boolean;
  supports_structured_output: boolean;
  supports_prefix_completion: boolean;
  supports_mid_conversation_system: boolean;
  image_auto_split: boolean;
  /** 服务端密钥掩码(仅展示用) */
  api_key_masked: string;
  has_api_key: boolean;
}

function toDraft(p: ConnectionProfile): ConnectionDraft {
  return {
    id: p.id,
    name: p.name,
    connector_type: p.connector_type,
    base_url: p.base_url,
    model: p.model,
    api_style: p.api_style ?? 'chat-completions',
    api_key: '',
    clearApiKey: false,
    enabled: p.enabled,
    supports_vision: p.supports_vision ?? false,
    supports_structured_output: p.supports_structured_output ?? false,
    supports_prefix_completion: p.supports_prefix_completion ?? false,
    supports_mid_conversation_system: p.supports_mid_conversation_system ?? false,
    image_auto_split: p.image_auto_split ?? false,
    api_key_masked: p.api_key_masked ?? '',
    has_api_key: p.has_api_key ?? false,
  };
}

const fields = (row: ConnectionDraft) => Object.keys(row) as (keyof ConnectionDraft)[];
const sameRow = (a: ConnectionDraft, b: ConnectionDraft) => fields(a).every(k => a[k] === b[k]);

function conflict(label: string): never {
  throw new Error(`${label}与另一窗口的修改冲突。已保留本页输入，请核对后重新加载。`);
}

// 按编号和字段三方合并，不把本窗口未改动的旧值写回另一窗口。
function mergeRows(base: ConnectionDraft[], local: ConnectionDraft[], remote: ConnectionDraft[]) {
  const result: ConnectionDraft[] = [];
  for (const next of remote) {
    const before = base.find(r => r.id === next.id);
    const edited = local.find(r => r.id === next.id);
    if (before && !edited) {
      if (!sameRow(before, next)) conflict('删除连接');
      continue;
    }
    if (before && edited) {
      if ((edited.api_key || edited.clearApiKey) &&
          (next.has_api_key !== before.has_api_key || next.api_key_masked !== before.api_key_masked)) conflict('连接凭据');
      for (const field of fields(edited)) {
        if (edited[field] === before[field]) continue;
        if (next[field] !== before[field] && next[field] !== edited[field]) conflict('连接字段');
        Object.assign(next, { [field]: edited[field] });
      }
    }
    result.push(next);
  }
  for (const row of local) {
    if (!row.id) result.push(row);
    else if (!remote.some(r => r.id === row.id)) {
      const original = base.find(r => r.id === row.id);
      if (!original || !sameRow(original, row)) conflict('已被删除的连接');
    }
  }
  return result;
}

export async function withConnectionLock<T>(fn: () => Promise<T>): Promise<T> {
  // 同源标签页串行执行读取、合并与提交。无 Web Locks 时仍做提交前复核。
  return typeof navigator !== 'undefined' && navigator.locks
    ? await navigator.locks.request('mori-connection-settings', fn)
    : fn();
}

export function useConnectionProfiles(opts: { onSaved?: () => void } = {}) {
  const store = useAppStore();

  const drafts = ref<ConnectionDraft[]>([]);
  /** 默认连接的**行下标**(新增行还没有 id,故按行跟踪;保存后回填为服务端 id 对应行) */
  const activeIndex = ref<number | null>(null);
  const baseline = ref<ConnectionDraft[]>([]);
  const savedActive = ref<string | null>(null);
  const ready = ref(false);
  const selected = computed(() => activeIndex.value == null ? null : drafts.value[activeIndex.value] ?? null);
  // 只暴露已保存的显示信息，编辑中的名称、模型和选中项不能冒充正在使用的连接。
  const savedConnection = computed(() => {
    const row = baseline.value.find(d => d.id === savedActive.value);
    return row && { id: row.id, name: row.name, model: row.model };
  });
  const dirty = computed(() => ready.value && (
    (selected.value?.id ?? null) !== savedActive.value ||
    drafts.value.length !== baseline.value.length ||
    drafts.value.some((row, i) => !sameRow(row, baseline.value[i]))
  ));
  const loading = ref(false);
  const saving = ref(false);
  const feedback = ref<{ kind: 'ok' | 'err' | 'info'; text: string } | null>(null);

  /** 用服务端设置体回填草稿与默认连接选择，并瞬时回填已缓存的模型下拉列表 */
  function applyServer(s: RuntimeSettings): void {
    drafts.value = (s.connections ?? []).map(toDraft);
    baseline.value = drafts.value.map(row => ({ ...row }));
    savedActive.value = s.active_connection_id ?? null;
    ready.value = true;
    const i = drafts.value.findIndex((d) => d.id === s.active_connection_id);
    activeIndex.value = i >= 0 ? i : null;
    const hydrated: Record<string, string[]> = { ...modelsByConn.value };
    for (const d of drafts.value) {
      if (!d.id || (hydrated[d.id]?.length ?? 0) > 0) continue;
      const cached = getCachedModels(d.id, d.base_url);
      if (cached.length > 0) hydrated[d.id] = cached;
    }
    modelsByConn.value = hydrated;
  }

  /** 载入(组件挂载时调用) */
  async function load(): Promise<void> {
    loading.value = true;
    feedback.value = null;
    try {
      applyServer(await api.getSettings());
    } catch (e) {
      feedback.value = { kind: 'err', text: `加载连接配置失败:${(e as Error).message}` };
    } finally {
      loading.value = false;
    }
  }

  function addDraft(): void {
    if (saving.value) return;
    drafts.value.push({
      id: '',
      name: `连接 ${drafts.value.length + 1}`,
      connector_type: 'openai-compatible',
      base_url: '',
      model: '',
      api_style: 'chat-completions',
      api_key: '',
      clearApiKey: false,
      enabled: true,
      supports_vision: false,
      supports_structured_output: false,
      supports_prefix_completion: false,
      supports_mid_conversation_system: false,
      image_auto_split: false,
      api_key_masked: '',
      has_api_key: false,
    });
  }

  /** 删除(带二次确认);草稿层移除,保存时才落库 */
  async function requestRemove(index: number): Promise<void> {
    const d = drafts.value[index];
    if (!d) return;
    const ok = await askConfirm({
      title: '删除连接',
      message: `确定删除连接「${d.name}」？其 API 密钥会一并删除，不可恢复。`,
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    removeDraft(index);
  }

  function removeDraft(index: number): void {
    if (saving.value) return;
    clearRowProbeState(index);
    drafts.value.splice(index, 1);
    if (activeIndex.value === index) {
      // 被删的就是默认连接:交给后端回退到第一个启用连接(保存后回填真实选择)
      activeIndex.value = null;
    } else if (activeIndex.value != null && activeIndex.value > index) {
      activeIndex.value -= 1;
    }
  }

  function setActive(index: number): void {
    activeIndex.value = index;
  }

  /** 组装 patch:connections 是全量数组语义;密钥留空则不下发(后端保持原密钥) */
  function buildPatch(rows = drafts.value, active = selected.value): RuntimeSettingsPatch {
    const list: ConnectionProfilePatch[] = rows.map((d) => {
      const row: ConnectionProfilePatch = {
        name: d.name.trim(),
        connector_type: d.connector_type,
        base_url: d.base_url.trim(),
        model: d.model.trim(),
        api_style: d.api_style,
        enabled: d.enabled,
        // 能力位显式全量下发(布尔):取消勾选 = 显式 false 清空;旧客户端的「缺省=沿用」不受影响
        supports_vision: d.supports_vision,
        supports_structured_output: d.supports_structured_output,
        supports_prefix_completion: d.supports_prefix_completion,
        supports_mid_conversation_system: d.supports_mid_conversation_system,
        image_auto_split: d.image_auto_split,
      };
      if (d.id) row.id = d.id;
      if (d.api_key.trim()) {
        row.api_key = d.api_key.trim();
      } else if (d.clearApiKey && d.id) {
        // 显式清空已保存密钥(与 api_key 互斥,新输入优先);新行无密钥可清,不下发
        row.clear_api_key = true;
      }
      return row;
    });
    const patch: RuntimeSettingsPatch = { connections: list };
    if (active?.id) patch.active_connection_id = active.id;
    return patch;
  }

  /** 保存:全量覆盖连接数组 + 默认连接;新行被设为默认时补一次(见下方注释) */
  async function save(): Promise<void> {
    if (saving.value || !ready.value) return;
    saving.value = true;
    feedback.value = null;
    const submitted = drafts.value.map(row => ({ ...row }));
    const chosen = activeIndex.value == null ? null : submitted[activeIndex.value];
    let switchingNewDefault = false;
    try {
      await withConnectionLock(async () => {
        const latest = await api.getSettings();
        const rows = mergeRows(baseline.value, submitted, latest.connections.map(toDraft));
        const activeChanged = (chosen?.id ?? null) !== savedActive.value;
        if (activeChanged && latest.active_connection_id !== savedActive.value &&
            latest.active_connection_id !== chosen?.id) conflict('默认连接');
        const patch = buildPatch(rows, activeChanged ? chosen : null);
        const result = await store.saveSettingsAndRead(patch);
        // 新连接按提交顺序由服务端分配编号，先接收编号，再单独设为默认。
        const returnedId = (row: ConnectionDraft) => row.id || result.connections[rows.indexOf(row)]?.id;
        const chosenId = chosen && returnedId(chosen);
        if (chosen && !chosen.id && !chosenId) {
          throw new Error('服务未返回新连接编号，请重新加载并核实后再试。');
        }
        const currentActive = activeIndex.value;
        const currentRows = drafts.value;
        const currentId = currentActive == null ? null : returnedId(submitted[currentActive]);
        applyServer(result);
        submitted.forEach((row, i) => {
          const target = drafts.value.find(d => d.id === returnedId(row));
          if (!target) return;
          // 响应只确认本次提交的字段，期间输入的内容继续留在界面中。
          for (const field of fields(row)) {
            if (row[field] !== currentRows[i][field]) Object.assign(target, { [field]: currentRows[i][field] });
          }
        });
        if (currentId && (currentId !== chosenId || activeChanged)) {
          const idx = drafts.value.findIndex(d => d.id === currentId);
          if (idx >= 0) activeIndex.value = idx;
        }
        if (chosen && !chosen.id && chosenId && result.active_connection_id !== chosenId) {
          switchingNewDefault = true;
          const next = await store.saveSettingsAndRead({ active_connection_id: chosenId });
          savedActive.value = next.active_connection_id ?? null;
        }
        if (activeChanged && chosenId && savedActive.value !== chosenId) {
          throw new Error('服务未确认新的默认连接，请重试。');
        }
        switchingNewDefault = false;
      });
      feedback.value = { kind: 'ok', text: dirty.value ? '已保存提交的连接，仍有新修改' : '连接配置已保存并生效' };
      opts.onSaved?.();
      store.setModels([]);
      await store.loadModels();
    } catch (e) {
      const action = switchingNewDefault ? '新连接已保存，设置默认连接失败' : '保存失败';
      feedback.value = { kind: 'err', text: `${action}：${(e as Error).message}` };
    } finally {
      saving.value = false;
    }
  }

  // ---------- 逐连接探测(2026-10-03 API 设置补全:测试连接 / 从 API 加载模型列表) ----------

  /** 行键:已保存行用 id(applyServer 回填后仍能对上),新增行用 `new-<行下标>`(临时) */
  function rowKey(index: number): string {
    const d = drafts.value[index];
    return d?.id ? d.id : `new-${index}`;
  }

  /** 逐行探测状态(纯 UI 态,不落库):key 见 rowKey */
  const testing = ref<Record<string, boolean>>({});
  const loadingModels = ref<Record<string, boolean>>({});
  const modelsByConn = ref<Record<string, string[]>>({});
  const testFeedback = ref<Record<string, { kind: 'ok' | 'err' | 'info'; text: string } | null>>(
    {},
  );

  /** 组装该行探测参数:显式草稿字段(未保存新行也可测)+ id(缺省字段与密钥回退已存值)。
   *  base_url/model 按草稿原样下发(显式空 = 按空值探测,与「显式清空地址」保存语义一致);
   *  api_key 仅在输入了新值时下发(留空 = 用已存密钥测)。 */
  function probePayload(index: number): ConnectionProbeParams {
    const d = drafts.value[index];
    if (!d) return {};
    const connection: NonNullable<ConnectionProbeParams['connection']> = {
      connector_type: d.connector_type,
      base_url: d.base_url.trim(),
      api_style: d.api_style,
      model: d.model.trim(),
    };
    const typedKey = d.api_key.trim();
    if (typedKey) connection.api_key = typedKey;
    const payload: ConnectionProbeParams = { connection };
    if (d.id) payload.connection_id = d.id;
    return payload;
  }

  // 新建行可能复用同一下标。返回时同时核对行对象与本次提交的所有输入。
  // 编辑后立即清除不再匹配的结果。更改地址或账户时不能继续选择上一个服务的目录。
  watch(() => drafts.value.map((row, index) => ({
    id: rowKey(index), model: row.model, api: row.api_style, connector: row.connector_type,
    url: row.base_url, credential: row.api_key, clearing: row.clearApiKey,
  })), (rows, previous) => {
    for (const before of previous) {
      const row = rows.find(item => item.id === before.id);
      const changed = !row || row.url !== before.url || row.api !== before.api ||
        row.connector !== before.connector || row.credential !== before.credential || row.clearing !== before.clearing;
      if (changed || row?.model !== before.model) delete testFeedback.value[before.id];
      if (changed) delete modelsByConn.value[before.id];
    }
  }, { flush: 'sync' });

  const probeOwners = new Map<string, symbol>();
  function startProbe(index: number, slot: string) {
    const row = drafts.value[index];
    const inputs = Object.entries(row);
    const owner = Symbol();
    probeOwners.set(slot, owner);
    return {
      current: () => probeOwners.get(slot) === owner && drafts.value[index] === row &&
        inputs.every(([field, before]) => Object.is(Reflect.get(row, field), before)),
      finish() {
        if (probeOwners.get(slot) !== owner) return false;
        probeOwners.delete(slot);
        return true;
      },
    };
  }

  /** 逐连接「测试连接」:打参数化探测端点,不影响已生效连接器与连接配置 */
  async function testConnection(index: number): Promise<void> {
    const key = rowKey(index);
    if (!drafts.value[index] || testing.value[key]) return;
    const probe = startProbe(index, 'test:' + key);
    testing.value = { ...testing.value, [key]: true };
    testFeedback.value = { ...testFeedback.value, [key]: null };
    try {
      const res = await api.testConnect(probePayload(index));
      if (!probe.current()) return;
      testFeedback.value = {
        ...testFeedback.value,
        [key]: connectionProbeSummary(res, drafts.value[index].connector_type === 'mock'),
      };
    } catch (e) {
      if (!probe.current()) return;
      testFeedback.value = {
        ...testFeedback.value,
        [key]: probeFailure(e),
      };
    } finally {
      if (probe.finish()) testing.value = { ...testing.value, [key]: false };
    }
  }

  /** 逐连接「从 API 加载模型列表」:结果写入该行 MODEL 输入的建议下拉 */
  async function refreshModelsFor(index: number): Promise<void> {
    const key = rowKey(index);
    if (!drafts.value[index] || loadingModels.value[key]) return;
    const probe = startProbe(index, 'models:' + key);
    testFeedback.value = { ...testFeedback.value, [key]: null };
    loadingModels.value = { ...loadingModels.value, [key]: true };
    try {
      const res = await api.refreshModels(probePayload(index));
      if (!probe.current()) return;
      const row = drafts.value[index];
      const list = row?.id && res.models.length > 0
        ? setCachedModels(row.id, row.base_url, res.models)
        : res.models;
      modelsByConn.value = { ...modelsByConn.value, [key]: list };
      if (row && list.length > 0 && !row.model.trim()) {
        row.model = list[0];
      }
      if (res.message || !res.models.length) {
        testFeedback.value = { ...testFeedback.value, [key]: { kind: 'info', text: manualModelHelp } };
      } else {
        testFeedback.value = {
          ...testFeedback.value,
          [key]: { kind: 'ok', text: `已拉取 ${res.models.length} 个模型，可在上方下拉框切换` },
        };
      }
    } catch (e) {
      if (!probe.current()) return;
      testFeedback.value = {
        ...testFeedback.value,
        [key]: probeFailure(e),
      };
    } finally {
      if (probe.finish()) loadingModels.value = { ...loadingModels.value, [key]: false };
    }
  }

  /** 行删除时顺手清掉该行的临时探测状态(键可能随行下标漂移,不清理也只是残留) */
  function clearRowProbeState(index: number): void {
    const key = rowKey(index);
    const row = drafts.value[index];
    if (row?.id) removeCachedModels(row.id);
    delete testing.value[key];
    delete loadingModels.value[key];
    delete modelsByConn.value[key];
    delete testFeedback.value[key];
  }

  return {
    drafts, activeIndex, loading, saving, feedback, dirty, ready, savedConnection,
    load, addDraft, requestRemove, removeDraft, setActive, buildPatch, save,
    rowKey, testing, loadingModels, modelsByConn, testFeedback,
    probePayload, testConnection, refreshModelsFor, clearRowProbeState,
  };
}
