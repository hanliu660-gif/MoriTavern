<script setup lang="ts">
import { computed, nextTick, onBeforeMount, onBeforeUnmount, ref, watch } from 'vue';
import {
  API_STYLE_LABELS,
  API_STYLE_ORDER,
  CONNECTION_CAPABILITIES,
  CONNECTOR_TYPE_LABELS,
  CONNECTOR_TYPE_ORDER,
} from '../../api/labels';
import { useConnectionProfiles, type ConnectionDraft } from '../../composables/useConnectionProfiles';
import ReaderModel from '../reader/ReaderModel.vue';
import { useAppStore } from '../../store';
import SkeletonBlock from '../SkeletonBlock.vue';
import { askConfirm } from '../../composables/useFeedback';
import { useConnectionEdits, guardConnectionExit } from '../../composables/useConnectionEdits';
import { listPresets, type PresetLibraryMeta } from '../../api/presets';
import { getCachedModels } from '../../utils/modelListCache';

const props = withDefaults(
  defineProps<{
    /** 可选外部注入的 useConnectionProfiles 实例（单测桩用）；未传时由本分区自行创建 */
    state?: ReturnType<typeof useConnectionProfiles>;
    /** 按阅读器当前分区切换显隐 */
    show?: boolean;
    managed?: boolean;
    /** 外部 API 设置保存时递增，触发本页重新载入避免吃旧值 */
    refreshTick?: number;
  }>(),
  {
    state: undefined,
    show: true,
    refreshTick: 0,
  },
);

const emit = defineEmits<{ saved: []; pending: [groups: string[], busy: boolean] }>();
const store = useAppStore();
const revision = ref(0);
const checkingSaved = ref(false);
async function checkSaved() {
  if (checkingSaved.value || locked.value || !ready.value || pendingMain.value) return;
  checkingSaved.value = true;
  try { await store.testConnection(); }
  finally { checkingSaved.value = false; }
}
const switching = ref(false);
const profileState = props.state ?? useConnectionProfiles({ onSaved: () => {
  revision.value++;
  emit('saved');
} });

const {
  drafts,
  activeIndex,
  savedConnection,
  loading,
  ready,
  feedback,
  load,
  addDraft,
  requestRemove,
  setActive,
  rowKey,
  testing,
  loadingModels,
  modelsByConn,
  testFeedback,
  testConnection,
  refreshModelsFor,
} = profileState;

const typeLabel = (t: string): string => CONNECTOR_TYPE_LABELS[t] ?? t;
const apiStyleLabel = (s: string): string => API_STYLE_LABELS[s] ?? s;

const keyPlaceholder = (d: ConnectionDraft): string => {
  if (d.clearApiKey) return '将清除已配置密钥 · 保存后生效';
  return d.has_api_key ? `已配置 ${d.api_key_masked} · 留空保持现有` : '粘贴 API Key';
};

async function requestClearKey(d: ConnectionDraft): Promise<void> {
  if (d.clearApiKey) {
    d.clearApiKey = false;
    return;
  }
  const ok = await askConfirm({
    title: '清除 API 密钥',
    message: `确定清除连接「${d.name}」已保存的 API 密钥？该连接将无法鉴权；若它是默认连接，保存后立即影响聊天。`,
    confirmText: '清除',
    danger: true,
  });
  if (!ok) return;
  d.clearApiKey = true;
}

// 只有一个编辑中的连接。按草稿对象定位，避免删除或移动行后误选另一条。
const editor = ref<HTMLElement>();
const editing = ref<ConnectionDraft>();

function isRowExpanded(i: number): boolean {
  return editing.value === drafts.value[i];
}

function toggleRowExpand(i: number): void {
  editing.value = isRowExpanded(i) ? undefined : drafts.value[i];
  if (editing.value) void nextTick(() => editor.value?.querySelector('.readerRow [aria-expanded=true]')?.scrollIntoView?.({ block: 'nearest' }));
}

function onAddDraft(): void {
  addDraft();
  const idx = drafts.value.length - 1;
  if (!drafts.value.some((d, i) => i !== idx && d.enabled)) setActive(idx);
  editing.value = drafts.value[idx];
  void nextTick(() => {
    const target = editor.value?.querySelector<HTMLInputElement>(`#conn-name-${idx}`);
    target?.focus({ preventScroll: true });
    target?.select();
    target?.scrollIntoView?.({ block: 'center' });
  });
}

function onSelectDefaultIndex(idx: number): void {
  const target = drafts.value[idx];
  if (!target || !target.enabled) return;
  setActive(idx);
  feedback.value = null;
}

// 模型名始终可以手填，已加载的型号作为输入建议。
const rowModels = (i: number): string[] => modelsByConn.value[rowKey(i)] ?? [];

// ===== 高级区摘要（折叠时一眼看清是否配置了备用地址/特殊协议/能力位） =====
function fallbackCount(d: ConnectionDraft): number {
  if (!d.id) return 0;
  return (fallbackTextByConn.value[d.id] ?? '')
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean).length;
}

// 未接入生成流程的能力不展示，保存连接时仍保留用户已有的值。
const availableCapabilities = CONNECTION_CAPABILITIES.filter(cap => !cap.reserved);
function advancedSummary(d: ConnectionDraft): string {
  const parts: string[] = [typeLabel(d.connector_type), apiStyleLabel(d.api_style)];
  const fb = fallbackCount(d);
  if (fb > 0) parts.push(`备用 ${fb} 条`);
  const caps = availableCapabilities.filter((c) => d[c.key]).map((c) => c.label);
  if (caps.length > 0) parts.push(caps.slice(0, 2).join('/') + (caps.length > 2 ? ` +${caps.length - 2}` : ''));
  return parts.join(' · ');
}


// ===== 全局默认副 API（记忆表 / 会话压缩 / 小手机 / 生图提词统一继承） =====
const {
  auxConfig, savedAux, savedFallbacks, savingAux, savingGroup, fallbackTextByConn, pendingGroups, busy,
  loadAuxConfig, loadFallbacks, onSaveAuxConfig, onSaveConnectionsAndFallbacks,
} = useConnectionEdits(profileState);
const isDirty = computed(() => pendingGroups.value.length > 0);
const locked = computed(() => busy.value || switching.value);
const needsChoice = computed(() => drafts.value.some(d => d.enabled)
  && (activeIndex.value === null || !drafts.value[activeIndex.value]?.enabled));
const pendingMain = computed(() => pendingGroups.value.some(group => group !== '副 API'));
if (props.managed) {
  watch([pendingGroups, locked], ([groups, busy]) => {
    emit('pending', groups.map(group => group === '副 API' ? '辅助模型' : group), busy);
  }, { flush: 'sync' });
  onBeforeUnmount(() => emit('pending', [], false));
} else {
  guardConnectionExit(pendingGroups, locked);
}
watch(isDirty, changed => {
  if (changed) feedback.value = null;
});
async function saveConnections() {
  if (locked.value || needsChoice.value || store.generating) return;
  const id = editing.value?.id;
  await onSaveConnectionsAndFallbacks();
  if (id) editing.value = drafts.value.find(d => d.id === id);
}
const auxPending = computed(() => pendingGroups.value.includes('副 API'));
const presetList = ref<PresetLibraryMeta[]>([]);
const activePresetName = ref('');
const presetDisplayLabel = (p: PresetLibraryMeta): string => {
  const dupCount = presetList.value.filter((x) => x.name === p.name).length;
  if (dupCount <= 1) return p.name;
  const tag = p.is_active ? '当前启用' : `#${p.id.slice(0, 6)}`;
  return `${p.name}（${tag}）`;
};
const auxDangling = computed(
  () =>
    !!auxConfig.value.connection_id
    && !drafts.value.some((d) => d.id === auxConfig.value.connection_id && d.enabled),
);

const auxTargetConnIndex = computed<number>(() => {
  if (auxConfig.value.connection_id) {
    return drafts.value.findIndex((d) => d.id === auxConfig.value.connection_id);
  }
  return activeIndex.value ?? drafts.value.findIndex((d) => d.enabled);
});

const auxModelOptions = computed<string[]>(() => {
  const idx = auxTargetConnIndex.value;
  if (idx < 0) return [];
  const d = drafts.value[idx];
  const fromMem = modelsByConn.value[rowKey(idx)] ?? [];
  const fromCache = d?.id ? getCachedModels(d.id, d.base_url) : [];
  return fromMem.length > 0 ? fromMem : fromCache;
});

async function refreshAuxModels(): Promise<void> {
  const idx = auxTargetConnIndex.value;
  if (idx < 0) return;
  await refreshModelsFor(idx);
}

const auxPresetSelectValue = computed<string>({
  get() {
    if (auxConfig.value.apply_preset_framing === false || auxConfig.value.preset_id === '__none__') {
      return '__none__';
    }
    return auxConfig.value.preset_id ?? '';
  },
  set(v: string) {
    if (v === '__none__') {
      auxConfig.value.apply_preset_framing = false;
      auxConfig.value.preset_id = '__none__';
    } else {
      auxConfig.value.apply_preset_framing = true;
      auxConfig.value.preset_id = v;
    }
  },
});

async function loadPresetChoices(): Promise<void> {
  try {
    const res = await listPresets();
    presetList.value = res.presets ?? [];
    const active = presetList.value.find((p) => p.id === res.active_id || p.is_active);
    activePresetName.value = active?.name ?? '';
  } catch {
    // 独立单测或无预设库时忽略
  }
}

function getFallbackText(connId: string): string {
  return connId ? (fallbackTextByConn.value[connId] ?? '') : '';
}

function setFallbackText(connId: string, val: string): void {
  if (!connId) return;
  fallbackTextByConn.value = { ...fallbackTextByConn.value, [connId]: val };
}

async function loadAll(): Promise<void> {
  await Promise.all([load(), loadFallbacks()]);
}

onBeforeMount(() => {
  void loadAll();
  void loadAuxConfig();
  void loadPresetChoices();
});

watch(
  () => props.refreshTick,
  (tick, prev) => {
    if (tick !== prev && !isDirty.value && !busy.value) void loadAll();
  },
);
</script>

<template>
  <div v-show="props.show" ref="editor" class="sv-field sv-conn-section readerConnections">
    <div class="sv-stack">
      <SkeletonBlock v-if="loading" :lines="2" />
      <div v-else-if="!ready && feedback?.kind === 'err'" class="sv-feedback err" role="alert">
        <span>{{ feedback.text }}</span>
        <button class="sv-btn ghost" type="button" aria-label="重新加载连接" @click="load">重试</button>
      </div>
      <div v-else-if="!drafts.length" class="sv-count">暂无连接，点下方「新增连接」添加一条。</div>

      <ReaderModel
        v-model:switching="switching" :connection="savedConnection"
        :cached="savedConnection && !pendingMain ? modelsByConn[savedConnection.id] ?? [] : []"
        :saving="busy || loading || !ready" :pending="pendingMain" :revision="revision" />
      <div v-if="ready || drafts.length" class="readerListHead">
        <div class="connectionHeading">
          <strong>聊天连接</strong>
          <div v-if="ready && savedConnection && !pendingMain && (!editing || !drafts.includes(editing))" class="connectionCheck">
            <span role="status">{{ checkingSaved ? '' : store.connStatus === 'ok' ? '已连接' : store.connStatus === 'fail' ? '未连接' : '' }}</span>
            <button type="button" class="sv-btn ghost" :disabled="checkingSaved || locked" @click="checkSaved">
              {{ checkingSaved ? '检测中…' : '检测当前连接' }}
            </button>
          </div>
        </div>
        <p v-if="drafts.length" class="sv-note">选择默认连接并保存，所有聊天都会使用这条连接。</p>
        <details class="firstConnection">
          <summary>第一次连接，怎么开始？</summary>
          <ol>
            <li>点「新增连接」或「编辑」，填写接口地址和密钥。在「高级设置」里选择服务商要求的接口格式。</li>
            <li>输入模型名，或点「从 API 加载」。服务没有提供模型列表时，可以按服务商提供的名称手填。</li>
            <li>点「测试连接」检查模型列表。打开「启用」，点连接名称旁的圆点选择默认连接，再点「保存并应用」。</li>
            <li>回到酒馆，选一个角色试发消息。真实对话可能收费。没有回复时，请核对模型名、接口权限和账户额度。</li>
          </ol>
        </details>
      </div>

      <!-- 连接卡片列表：默认折叠成单行，展开显示核心 4 项 + 折叠高级区 -->
      <div
        v-for="(d, i) in drafts"
        :key="d.id || 'new-' + i"
        class="sv-conn-card"
        :class="{ 'is-default': activeIndex === i && d.enabled, 'is-disabled': !d.enabled }"
      >
        <div class="readerRow">
          <label>
            <input
              :id="`conn-default-${i}`" type="radio" name="kedai-conn-default"
              :aria-label="'选择聊天连接，' + (d.name.trim() || '未命名连接')"
              :checked="activeIndex === i && d.enabled" :disabled="!d.enabled || locked" @change="onSelectDefaultIndex(i)" />
            <span>
              <b>{{ d.name.trim() || '未命名连接' }}</b>
              <small v-if="!d.enabled">已停用</small>
              <small v-else-if="activeIndex === i && (!d.id || d.id !== savedConnection?.id)">待应用</small>
              <small v-else-if="activeIndex === i">默认</small>
              <span>{{ d.model || '未设模型' }}</span>
            </span>
          </label>
          <button
            type="button" class="sv-btn ghost sv-btn-sm" :aria-expanded="isRowExpanded(i)"
            :aria-controls="`conn-draft-${i}`" @click="toggleRowExpand(i)">
            {{ isRowExpanded(i) ? '收起' : '编辑' }}
          </button>
        </div>

        <!-- 展开主体：用 v-show 保留 DOM（兼容 SSR 单测），视觉上折叠卡仅占一行 -->
        <div v-show="isRowExpanded(i)" :id="`conn-draft-${i}`" class="kd-conn-body">
          <div class="sv-inp-row">
            <label class="sv-inp-tag" :for="`conn-name-${i}`">名称</label>
            <input
              :id="`conn-name-${i}`" v-model="d.name"
              type="text"
              class="sv-input"
              placeholder="连接名称"
              spellcheck="false"
            />
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag" :for="`conn-url-${i}`">接口地址</label>
            <input
              :id="`conn-url-${i}`" v-model="d.base_url"
              type="text"
              class="sv-input"
              placeholder="https://api.openai.com/v1"
              spellcheck="false"
            />
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag" :for="`conn-key-${i}`">API 密钥</label>
            <input
              :id="`conn-key-${i}`" v-model="d.api_key"
              type="password"
              class="sv-input"
              :placeholder="keyPlaceholder(d)"
              autocomplete="off"
              spellcheck="false"
              @input="d.clearApiKey = false"
            />
            <button
              v-if="d.has_api_key && d.id"
              type="button"
              class="sv-btn danger sv-btn-sm"
              :title="d.clearApiKey ? '撤销清除(尚未保存生效)' : '清除已保存的密钥,保存后生效'"
              @click="requestClearKey(d)"
            >{{ d.clearApiKey ? '撤销清除' : '清除' }}</button>
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag" :for="`conn-model-${i}`">聊天模型</label>
            <input
              :id="`conn-model-${i}`" v-model="d.model" :list="`conn-models-${i}`"
              type="text" class="sv-input" autocomplete="off" spellcheck="false"
              :placeholder="rowModels(i).length ? '选择或输入模型名' : '输入模型名称'"
            />
            <datalist :id="`conn-models-${i}`">
              <option v-for="name in rowModels(i)" :key="name" :value="name" />
            </datalist>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm shrink-0"
              :disabled="d.connector_type === 'mock' || locked || loadingModels[rowKey(i)]"
              title="向该连接的 API 拉取可用模型列表并自动缓存（下次打开无需重拉）"
              @click="refreshModelsFor(i)"
            >{{ loadingModels[rowKey(i)] ? '加载中…' : rowModels(i).length > 0 ? '刷新列表' : '从 API 加载' }}</button>
          </div>

          <!-- 低频项统一收纳：协议类型 / 接口格式 / 备用镜像地址 / 模型能力位 -->
          <details class="kd-conn-adv">
            <summary class="kd-conn-adv-summary">
              <span>高级设置</span>
              <span class="kd-conn-adv-meta">{{ advancedSummary(d) }}</span>
            </summary>
            <div class="kd-conn-adv-body">
              <div class="kd-conn-pair">
                <div class="sv-inp-row">
                  <label class="sv-inp-tag" :for="`conn-type-${i}`">连接类型</label>
                  <select :id="`conn-type-${i}`" v-model="d.connector_type" class="sv-select">
                    <option v-for="t in CONNECTOR_TYPE_ORDER" :key="t" :value="t">
                      {{ typeLabel(t) }}
                    </option>
                  </select>
                </div>
                <div class="sv-inp-row">
                  <label class="sv-inp-tag" :for="`conn-format-${i}`">接口格式</label>
                  <select :id="`conn-format-${i}`" v-model="d.api_style" class="sv-select">
                    <option v-for="s in API_STYLE_ORDER" :key="s" :value="s">
                      {{ apiStyleLabel(s) }}
                    </option>
                  </select>
                </div>
              </div>

              <div v-if="d.id" class="sv-inp-row sv-conn-fb-row">
                <label class="sv-inp-tag" :for="`conn-fallback-${i}`">备用地址</label>
                <textarea
                  :id="`conn-fallback-${i}`"
                  :disabled="!savedFallbacks"
                  :value="getFallbackText(d.id)"
                  rows="2"
                  class="sv-input sv-conn-fb-input"
                  placeholder="仅填写可信的备用地址，每行一个"
                  spellcheck="false"
                  @input="setFallbackText(d.id, ($event.target as HTMLTextAreaElement).value)"
                />
              </div>

              <div class="sv-inp-row sv-conn-caps">
                <span class="sv-inp-tag">模型能力</span>
                <div class="sv-conn-cap-list">
                  <label
                    v-for="cap in availableCapabilities"
                    :key="cap.key"
                    class="sv-conn-cap"
                    :title="cap.tip"
                  >
                    <input v-model="d[cap.key]" type="checkbox" />
                    <span>{{ cap.label }}</span>
                  </label>
                </div>
              </div>
            </div>
          </details>

          <!-- 卡片底栏：左侧测速，右侧设为默认与删除（远离顶部启用开关防误触） -->
          <div class="kd-conn-card-foot">
            <div class="kd-conn-card-foot-left">
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm"
                :disabled="testing[rowKey(i)] || locked"
                title="使用上面填写的内容测试，不会保存或切换连接"
                @click="testConnection(i)"
              >
                {{ testing[rowKey(i)] ? '测试中...' : '测试连接' }}
              </button>
              <span
                v-if="testFeedback[rowKey(i)]"
                role="status" aria-live="polite"
                class="sv-conn-test-result"
                :class="testFeedback[rowKey(i)]?.kind"
              >{{ testFeedback[rowKey(i)]?.text }}</span>
            </div>
            <div class="kd-conn-card-foot-right">
              <label class="kd-conn-enable-toggle">
                <input v-model="d.enabled" type="checkbox" :disabled="locked" />启用
              </label>
              <button
                type="button"
                class="sv-btn danger sv-btn-sm"
                :disabled="locked"
                @click="requestRemove(i)"
              >删除</button>
            </div>
          </div>
        </div>
      </div>


      <!-- 全局默认副 API：配一次即可被记忆表 / 会话压缩 / 小手机 / 生图提词自动继承 -->
      <details v-if="savedAux" class="sv-separator auxOptions">
        <summary>辅助模型 <span>{{ auxPending ? '待保存' : '记忆、摘要和提词' }}</span></summary>
        <p class="sv-note">记忆表、会话压缩、剧情小手机和生图提词没有单独指定模型时，会使用这里的设置。不会改变正文回复的模型。</p>
        <div class="sv-inp-row">
          <label class="sv-inp-tag" for="aux-connection">使用连接</label>
          <select id="aux-connection" v-model="auxConfig.connection_id" class="sv-select">
            <option value="">跟随默认聊天连接</option>
            <option
              v-for="d in drafts"
              :key="`aux-${d.id || d.name}`"
              :value="d.id"
              :disabled="!d.id || !d.enabled"
            >
              {{ d.name || '(未命名)' }}{{ d.model ? `｜${d.model}` : '' }}{{ d.enabled ? '' : '(已停用)' }}
            </option>
          </select>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag" for="aux-model">辅助模型名</label>
          <input
            id="aux-model" v-model="auxConfig.model_override" list="aux-models"
            type="text" class="sv-input" autocomplete="off" spellcheck="false"
            placeholder="留空沿用连接中保存的模型"
          />
          <datalist id="aux-models">
            <option v-for="name in auxModelOptions" :key="name" :value="name" />
          </datalist>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm shrink-0"
            :disabled="auxTargetConnIndex < 0 || locked || loadingModels[rowKey(auxTargetConnIndex)]"
            title="从所选连接读取可用的模型列表"
            @click="refreshAuxModels"
          >{{ auxTargetConnIndex >= 0 && loadingModels[rowKey(auxTargetConnIndex)] ? '加载中…' : '加载列表' }}</button>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag" for="aux-preset">辅助预设</label>
          <select id="aux-preset" v-model="auxPresetSelectValue" class="sv-select" :disabled="savingAux">
            <option value="">
              跟随当前预设{{ activePresetName ? `（${activePresetName}）` : '' }}
            </option>
            <option value="__none__">不套用预设</option>
            <option v-for="p in presetList" :key="`aux-p-${p.id}`" :value="p.id">
              指定预设：{{ presetDisplayLabel(p) }}
            </option>
          </select>
          <button
            type="button"
            class="sv-btn primary sv-btn-sm shrink-0"
            :disabled="locked || !auxPending"
            @click="onSaveAuxConfig"
          >
            {{ savingAux ? '保存中…' : '保存辅助模型' }}
          </button>
        </div>
        <p v-if="auxDangling" class="sv-note flow-tool-warn">
          所选连接已停用或不存在，将使用默认聊天连接。请重新选择并保存。
        </p>
      </details>

      <!-- 吸底操作条：滚到任何位置都能随时新增或保存，带未保存变更提示 -->
      <div class="readerSave">
        <div role="status" aria-live="polite">
          <span v-if="needsChoice">请选择一条已启用的聊天连接</span>
          <span v-else-if="pendingMain">{{ store.generating ? '回复结束后可保存' : '连接修改尚未保存' }}</span>
          <span v-else-if="auxPending">请在「辅助模型」中保存修改</span>
          <span v-if="ready && feedback" class="sv-conn-test-result" :class="feedback.kind">{{ feedback.text }}</span>
        </div>
        <div class="readerActions">
          <button type="button" class="sv-btn ghost" :disabled="loading || locked || !ready" @click="onAddDraft">＋ 新增连接</button>
          <button type="button" class="sv-btn primary" :disabled="locked || !ready || !pendingMain || needsChoice || store.generating" @click="saveConnections">
            {{ savingGroup ? '保存中…' : '保存并应用' }}
          </button>
        </div>
      </div>
    </div>

  </div>
</template>

<style scoped>
.connectionHeading, .connectionCheck {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.connectionHeading { justify-content: space-between; }
.connectionCheck { font-size: 13px; color: var(--sv-ink-dim); }
.firstConnection { min-width: 0; font-size: var(--text-sm); line-height: 1.65; color: var(--sv-ink); }
.firstConnection summary { display: list-item; padding-block: var(--space-2); color: var(--sv-pink-dark); font-weight: 600; cursor: pointer; }
.firstConnection ol { margin: var(--space-1) 0 var(--space-3); padding-left: var(--space-5); }
.firstConnection li + li { margin-top: var(--space-2); }
.firstConnection li::marker { font-weight: 700; color: var(--sv-pink-deep); }
.kd-conn-card-foot, .kd-conn-adv-summary { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); }
.kd-conn-card-foot-left, .kd-conn-card-foot-right { display: inline-flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); }

.sv-conn-card { display: flex; flex-direction: column; border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-white); transition: border-color var(--dur-fast) var(--ease-standard), box-shadow var(--dur-fast) var(--ease-standard); }
.sv-conn-card.is-default { border-color: var(--sv-pink-deep); box-shadow: inset 3px 0 0 var(--sv-pink-deep); }
.sv-conn-card.is-disabled { opacity: 0.72; }
.kd-conn-enable-toggle { display: inline-flex; align-items: center; gap: var(--space-1); flex: none; font-size: var(--text-xs); color: var(--sv-ink-dim); cursor: pointer; }
.kd-conn-body { display: flex; flex-direction: column; gap: var(--space-2-5); padding: var(--space-3); border-top: var(--bw-thin) solid var(--sv-line); }
.kd-conn-adv { border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface); }
.kd-conn-adv-summary { padding: var(--space-2) var(--space-2-5); font-size: var(--text-xs); font-weight: 700; color: var(--sv-ink-soft); cursor: pointer; }
.kd-conn-adv-meta { font-weight: 400; color: var(--sv-ink-faint); font-size: var(--text-2xs); }
.kd-conn-adv-body { display: flex; flex-direction: column; gap: var(--space-2-5); padding: 0 var(--space-2-5) var(--space-2-5); }
.kd-conn-pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2-5); }
.sv-conn-caps, .sv-conn-fb-row { align-items: flex-start; }
.sv-conn-cap-list { display: flex; flex-wrap: wrap; gap: var(--space-1-5) var(--space-4); padding-top: var(--space-1); }
.sv-conn-cap { display: inline-flex; align-items: center; gap: var(--space-1-5); font-size: var(--text-xs); cursor: help; }
.sv-conn-fb-input { flex: 1; min-width: 0; font-size: var(--text-xs); line-height: 1.45; resize: vertical; }
.kd-conn-card-foot { padding-top: var(--space-2); border-top: var(--bw-thin) solid var(--sv-line); }
.sv-conn-test-result { font-size: var(--text-xs); line-height: 1.5; overflow-wrap: anywhere; }
.sv-conn-test-result.ok { color: var(--sv-green-deep); }
.sv-conn-test-result.err { color: var(--sv-red); }
.sv-conn-test-result.info { color: var(--sv-blue); }

@media (max-width: 767px) {
  .kd-conn-pair { grid-template-columns: 1fr; }
}

@container (min-width: 570px) {
  .readerConnections :is(.kd-conn-body, .auxOptions) > .sv-inp-row > .sv-inp-tag { flex-basis: 84px; }
}
.readerConnections .kd-conn-adv { border: 0; border-top: 1px solid var(--sv-line); border-radius: 0; background: transparent; }
.readerConnections .kd-conn-adv-summary { gap: 8px; padding: 10px 0; }
.readerConnections .kd-conn-adv-summary::after {
  content: '';
  width: 7px;
  height: 7px;
  margin-inline: auto 5px;
  border-right: 1.5px solid var(--sv-ink-dim);
  border-bottom: 1.5px solid var(--sv-ink-dim);
  transform: rotate(45deg);
}
.readerConnections .kd-conn-adv[open] .kd-conn-adv-summary::after { transform: rotate(225deg); }
.readerConnections .kd-conn-adv-meta { flex: 1; min-width: 0; font-size: 13px; color: var(--sv-ink-dim); }
.readerConnections .kd-conn-adv-body { padding-inline: 0; }
.readerConnections .sv-conn-cap { min-height: 36px; font-size: 13px; cursor: pointer; }
.readerConnections .sv-conn-card:not(.is-default) { border-color: var(--sv-line); box-shadow: none; }
.readerConnections .sv-conn-card.is-default { border-color: var(--sv-line); box-shadow: inset 3px 0 0 var(--sv-pink-deep); }
</style>
