<script setup lang="ts">
// 右侧 诊断面板(合并壳:状态总览 + 时间线推理链 + 工具调用卡片(浅色主题)
//   + 「调用情况」tab——原独立 CallTracePanel 面板收编为内部 tab 内容组件,酒馆会话共用)
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { useAppStore } from '../store';
import { storeToRefs } from 'pinia';
import {
  listUndoSnapshots,
  resolveToolAuthorization,
  restoreUndoSnapshot,
} from '../api';
import { ApiError } from '../api/client';
import CallTracePanel from './CallTracePanel.vue';
import ToolIoPane from './ToolIoPane.vue';
import { readerPage } from './reader/readerTool';
const Events = readerPage(() => import('./DevToolsModal.vue'), 'sv-btn ghost');
const Macros = readerPage(() => import('./MacrosModal.vue'), 'sv-btn ghost');

const store = useAppStore();
const { agent, generating, agentPanelOpen, callTraceOpen, currentSessionId, agentMode, lastUsage, undoEnabled } = storeToRefs(store);

// 只沿用生成状态与调用记录的偏好。每次重新打开时收起可能含正文的调试页。
const tabs = { agent: '生成状态', trace: '调用记录', events: '事件日志', macros: '宏预览' } as const;
const extra = ref<'events' | 'macros'>();
const activeTab = computed<keyof typeof tabs>(() => extra.value ?? (callTraceOpen.value ? 'trace' : 'agent'));
const body = ref<HTMLElement>();
function choose(tab: keyof typeof tabs) {
  extra.value = tab === 'events' || tab === 'macros' ? tab : undefined;
  if (!extra.value) store.callTraceOpen = tab === 'trace';
  if (body.value) body.value.scrollTop = 0;
}
watch(agentPanelOpen, open => { if (!open) extra.value = undefined; });
const authorizing = ref<string | null>(null);
/** 隐藏草稿折叠区展开态(RPFLOW):默认收起,点击标题才展示草稿正文 */
const draftOpen = ref(false);

/**
 * 错误终态「重试」的锚点(HB-4):最后一条**已落库**用户消息的 id。
 * 错误终态下临时草稿(负 id)已被 reducer 清掉,拿不到 assistant 锚点,
 * 故走 resendMessage(重发锚点)而非 regenerateMessage;负 id 绝不能作锚点
 * (服务端按 id>anchor 截断会把历史一并删掉)。
 */
const retryTarget = computed<number | null>(() => {
  for (let i = store.messages.length - 1; i >= 0; i--) {
    const m = store.messages[i];
    if (m.role === 'user' && m.id > 0) return m.id;
  }
  return null;
});/** 授权操作错误/成功反馈(就近显示在授权卡片下方) */
const authMsg = ref<string>('');
type ToolCall = (typeof agent.value.toolCalls)[number];
const decisions = ref(new Map<string, 'once' | 'deny'>());
const panel = ref<HTMLElement | null>(null);
/** 工具入参/出参折叠卡展开态(记录 key → 是否展开) */
const openIos = ref<Set<string>>(new Set());
function isIoOpen(key: string): boolean {
  return openIos.value.has(key);
}

function toggleIo(key: string): void {
  const next = new Set(openIos.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  openIos.value = next;
}

/**
 * 视觉工具出参里的图像引用(视觉能力包 D4;约定式 `{text, images:[{id,name,mime}]}`)。
 * 只认 id 为字符串的条目(形状不符静默返回空,既有工具输出不受影响);
 * 渲染走 `/api/images/{id}`(免 Bearer,与聊天贴图同一通道)。
 */
function toolImages(v: unknown): Array<{ id: string; name: string }> {
  if (!v || typeof v !== 'object') return [];
  const imgs = (v as Record<string, unknown>).images;
  if (!Array.isArray(imgs)) return [];
  const out: Array<{ id: string; name: string }> = [];
  for (const r of imgs) {
    if (r && typeof r === 'object') {
      const obj = r as Record<string, unknown>;
      if (typeof obj.id === 'string' && obj.id) {
        out.push({ id: obj.id, name: typeof obj.name === 'string' ? obj.name : '' });
      }
    }
  }
  return out;
}

/** 最近一次复制成功的折叠卡 key(短暂显示「已复制」) */
const copiedKey = ref<string | null>(null);
let copiedTimer: ReturnType<typeof setTimeout> | null = null;
async function copyIo(key: string, text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    // 非安全上下文兜底:临时 textarea + execCommand
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
  }
  copiedKey.value = key;
  if (copiedTimer) clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => { copiedKey.value = null; }, 1200);
}

function callKey(t: { callId?: string; runId?: string; name: string; id?: number }): string {
  return JSON.stringify([t.runId ?? null, t.callId ?? null, t.name, t.id ?? 0]);
}

// ===== 回退快照(undo,批次 6.1b;批 D-1 起按调用身份精确绑定)=====
/** 会产生回退快照的写工具(与后端快照生成口径一致) */
const UNDO_WRITE_TOOLS = new Set([
  'update_variables',
  'apply_patch',
  'memory_write',
  'worldbook_update',
]);
/** 回退进行中(全局单飞:restore 会串行应用整批逆操作,不允许并发点击) */
const undoBusy = ref(false);
/** 已成功回退的快照 id(按 snapshotId 键:历史重载后仍与工具卡稳定匹配) */
const undoneSnapshots = ref<Set<string>>(new Set());
/** 已失效的快照 id(列表已无 / 恢复时 404)——与「已回退」区分,避免误报成功 */
const invalidSnapshots = ref<Set<string>>(new Set());
/** 回退反馈(就近显示在工具调用清单底部,口径同 authMsg) */
const undoMsg = ref('');
/** 反馈样式:ok=成功、err=失败、info=快照已失效等中性提示 */
const undoMsgKind = ref<'ok' | 'err' | 'info'>('ok');
/** 请求序号:切会话/新请求后旧请求的 finally 不得清掉新请求的 busy */
let undoSeq = 0;

function isUndoableTool(name: string): boolean {
  return UNDO_WRITE_TOOLS.has(name);
}

/**
 * 按钮禁用原因(批 D-1):没有绑定快照标识的工具卡不允许回退——
 * 旧记录(早于本功能)或快照开关当时未开时不伪造对应关系,禁用并解释。
 */
function undoDisabledReason(t: { snapshotId?: string }): string {
  if (!t.snapshotId) {
    return '该工具调用没有绑定回退快照标识(历史记录或快照功能当时未开启),无法精确回退';
  }
  return '';
}

function undoButtonDisabled(t: { snapshotId?: string }): boolean {
  if (generating.value || store.chatUnavailable || !t.snapshotId || undoBusy.value) return true;
  return undoneSnapshots.value.has(t.snapshotId) || invalidSnapshots.value.has(t.snapshotId);
}

function undoButtonLabel(t: { snapshotId?: string }): string {
  const id = t.snapshotId ?? '';
  if (invalidSnapshots.value.has(id)) return '已失效';
  if (undoneSnapshots.value.has(id)) return '已回退';
  return '回退到此处';
}

function undoButtonTitle(t: { snapshotId?: string; name: string }): string {
  if (!t.snapshotId) return undoDisabledReason(t);
  if (invalidSnapshots.value.has(t.snapshotId)) {
    return '该快照已失效(可能已被更早的回退一并处理)';
  }
  if (undoneSnapshots.value.has(t.snapshotId)) return '该快照已回退';
  if (generating.value) return '生成进行中,停止后可回退';
  if (undoBusy.value) return '另一个回退正在进行,请稍候';
  return `回退到「${t.name}」本次执行前的状态(连同其后操作一并回到该时点)`;
}

/**
 * 「回退到此处」:按本次调用绑定的 snapshotId 精确恢复(批 D-1——不再按工具名
 * 与锚点启发式猜测;批 D-2 语义 = 连同其后操作一并回到该次执行前的状态)。
 * 点击时拉列表核对绑定快照仍存在:不存在则标记失效并解释,不回退到其它快照。
 */
async function undoToHere(t: { snapshotId?: string; name: string }): Promise<void> {
  const sid = currentSessionId.value;
  if (!sid || generating.value || store.chatUnavailable) return;
  const snapId = t.snapshotId;
  if (!snapId) {
    undoMsgKind.value = 'info';
    undoMsg.value = undoDisabledReason(t);
    return;
  }
  if (undoBusy.value || undoneSnapshots.value.has(snapId) || invalidSnapshots.value.has(snapId)) {
    return;
  }
  const seq = ++undoSeq;
  undoBusy.value = true;
  undoMsg.value = '';
  try {
    // 点击时才拉快照列表(不做渲染期预拉/面板级缓存):避免每次渲染打 API,也避免缓存陈旧误导
    const snapshots = await listUndoSnapshots(sid);
    if (seq !== undoSeq || currentSessionId.value !== sid) return;
    if (generating.value || store.chatUnavailable) return;
    const targetIndex = snapshots.findIndex((s) => s.id === snapId);
    if (targetIndex < 0) {
      // 快照已被更早的回退一并清理/已失效:禁用该按钮并解释,不选替代目标
      invalidSnapshots.value = new Set(invalidSnapshots.value).add(snapId);
      undoMsgKind.value = 'info';
      undoMsg.value = '该快照已不存在(可能已被更早的回退一并处理),无法回退';
      return;
    }
    const target = snapshots[targetIndex];
    // 列表新→旧:后端 restore 会把目标及其后的快照整批撤销,前端按同一前缀标记
    const affectedIds = snapshots.slice(0, targetIndex + 1).map((s) => s.id);
    const result = await restoreUndoSnapshot(target.id);
    if (seq !== undoSeq || currentSessionId.value !== sid) return;
    // 回退可能已应用部分逆操作(失败时尤其如此):无论成败都刷新历史对齐展示
    await store.loadHistory(sid);
    if (seq !== undoSeq || currentSessionId.value !== sid) return;
    undoneSnapshots.value = new Set([...undoneSnapshots.value, ...affectedIds]);
    undoMsgKind.value = 'ok';
    undoMsg.value = result.restored_count > 1
      ? `已回退 ${result.restored_count} 条快照(回到「${target.label}」执行前)`
      : `已回退:${target.label}`;
  } catch (err) {
    if (seq !== undoSeq || currentSessionId.value !== sid) return;
    // 后端按「已恢复 X/Y」应用了前若干条;失败态也必须拉一次历史，避免界面停在半恢复前
    await store.loadHistory(sid);
    if (seq !== undoSeq || currentSessionId.value !== sid) return;
    if (err instanceof ApiError && err.status === 404) {
      // 并发回退已把该快照清理:这是可解释的失效，不是本次操作失败
      invalidSnapshots.value = new Set(invalidSnapshots.value).add(snapId);
      undoMsgKind.value = 'info';
      undoMsg.value = '该快照已被更早的回退处理,无需重复回退';
    } else {
      undoMsgKind.value = 'err';
      undoMsg.value = `回退失败:${(err as Error).message}`;
    }
  } finally {
    if (seq === undoSeq) undoBusy.value = false;
  }
}

function mayAnswer(t: ToolCall) {
  return !!(currentSessionId.value && t.runId && t.callId
    && (!t.sessionId || t.sessionId === currentSessionId.value)
    && t.status === 'authorization_required' && !t.answered && !decisions.value.has(callKey(t)));
}
async function grant(t: ToolCall, scope: 'once' | 'deny') {
  const sid = currentSessionId.value;
  if (!sid || !t.runId || !t.callId || authorizing.value || !mayAnswer(t) || !agent.value.toolCalls.includes(t)) return;
  const seq = undoSeq;
  const key = callKey(t);
  const action = key + ':' + scope;
  const owned = () => seq === undoSeq && sid === currentSessionId.value && authorizing.value === action;
  authorizing.value = action;
  authMsg.value = '';
  try {
    await resolveToolAuthorization(t.name, scope, sid, t.runId, t.callId);
    if (!owned() || !agent.value.toolCalls.includes(t)) return;
    decisions.value.set(key, scope);
    t.answered = true;
    const label = scope === 'once' ? '仅本次允许' : '已拒绝';
    if (t.status === 'authorization_required') t.reason = label + '，等待结果';
    authMsg.value = '「' + t.name + '」' + label;
  } catch (err) {
    if (owned()) authMsg.value = '确认未成功，' + (err as Error).message;
  } finally {
    if (owned()) authorizing.value = null;
  }
}

/** 阶段文案 */
const phaseText = computed(() => {
  const t = agent.value.stepText;
  if (t.includes('计划')) return '规划';
  if (t.includes('反思')) return '反思';
  if (t.includes('工具')) return '工具';
  if (t.includes('生成')) return '生成';
  if (t.includes('中断')) return '已中断';
  if (t.includes('完成')) return '完成';
  return t || '就绪';
});

const showPanel = computed(() => agentPanelOpen.value);

/** 工具调用按状态分组 */
const groupedTools = computed(() => {
  const calls = agent.value.toolCalls;
  return {
    running: calls.filter((c) => c.status === 'running'),
    auth: calls.filter((c) => c.status === 'authorization_required' && (!c.sessionId || c.sessionId === currentSessionId.value)),
    done: calls.filter((c) => c.status === 'done'),
    error: calls.filter((c) => c.status === 'error'),
  };
});

function decision(t: ToolCall) {
  return decisions.value.get(callKey(t));
}

// 新的待确认请求只提醒一次，后续文本和状态更新不会抢回焦点。
watch(() => groupedTools.value.auth.filter(mayAnswer).map(callKey).join('|'), async (keys, previous) => {
  if (!keys || keys === previous) return;
  extra.value = undefined;
  store.openToolAuthorization();
  await nextTick();
  const card = panel.value?.querySelector<HTMLElement>('.tool-auth-btns button:not(:disabled)');
  if (store.agentPanelOpen && !store.callTraceOpen) card?.scrollIntoView?.({ block: 'nearest' });
}, { immediate: true });

function resetPending() {
  undoSeq += 1;
  undoBusy.value = false;
  undoneSnapshots.value = new Set();
  invalidSnapshots.value = new Set();
  undoMsg.value = '';
  undoMsgKind.value = 'ok';
  authMsg.value = '';
  authorizing.value = null;
  decisions.value.clear();
  openIos.value = new Set();
  draftOpen.value = false;
  copiedKey.value = null;
}
watch([() => store.chatRevision, currentSessionId], resetPending, { flush: 'sync' });
onBeforeUnmount(() => { resetPending(); if (copiedTimer) clearTimeout(copiedTimer); });

</script>

<template>
  <aside ref="panel" class="sv-agent-panel" :class="{ open: showPanel }">
    <div class="diagnostic-tabs" role="group" aria-label="排查工具">
      <button
v-for="(name,tab) in tabs" :key="tab" type="button" :data-check="tab"
        :aria-pressed="activeTab === tab" @click="choose(tab)">{{ name }}</button>
    </div>
    <div ref="body" class="sv-agent-panel-body sectionBody">
      <Events v-if="showPanel && activeTab === 'events'" embedded />
      <Macros v-if="showPanel && activeTab === 'macros'" embedded />
      <div v-show="activeTab === 'agent'" class="sv-agent-tab">
      <template v-if="showPanel">
      <p class="guide">回复卡住或出错时，查看生成停在哪一步。工具需要确认时，也会在这里提示。</p>
      <div class="sv-agent-summary">
        <div class="sv-agent-summary-row">
          <span class="label">阶段</span>
          <span class="value phase">{{ generating ? phaseText : (agent.chain.length || agent.phase === 'error' ? phaseText : '就绪') }}</span>
        </div>
        <div class="sv-agent-summary-row">
          <span class="label">模式</span>
          <span class="value">{{ ({fast: '直接回复', deep: '润色回复', agent: '酒馆工具'})[agentMode] }}</span>
        </div>
        <div v-if="agent.flowProgress" class="sv-agent-summary-row">
          <span class="label">生成进度</span>
            <span class="value sv-tnum">{{ agent.flowProgress.index }}/{{ agent.flowProgress.total }}</span>
        </div>
        <div v-if="lastUsage" class="sv-agent-summary-row">
          <span class="label">本次消耗</span>
            <span class="value sv-tnum">{{ lastUsage.total_tokens }} tokens</span>
        </div>
        <div v-if="agent.detail" class="sv-agent-summary-row">
          <span class="label">详情</span>
          <span class="value detail">{{ agent.detail }}</span>
        </div>
        <!-- 错误终态的操作位(HB-4):可重试错误给「重试」入口,不可重试只提示。
             锚点是最后一条已落库用户消息——错误终态下临时草稿已被清掉,没有
             assistant 锚点,故复用「重发」而非「生成新版本」。 -->
        <div v-if="agent.phase === 'error' && retryTarget !== null" class="sv-agent-summary-row">
          <span class="label">操作</span>
          <span class="value">
            <button
              v-if="agent.retryable"
              type="button"
              class="sv-btn primary sv-btn-sm"
              :disabled="generating || !currentSessionId"
              title="以同一条用户消息重新生成(上游限流/超时/网络类错误适用)"
              @click="store.resendMessage(retryTarget)"
            >重试</button>
            <span v-else class="sv-note-mini">该错误不可重试(检查模型连接与参数后手动重发)</span>
          </span>
        </div>
      </div>

      <!-- 隐藏草稿(deep/agent 流程第 1 步;默认隐藏,点击展开) -->
      <div v-if="agent.draft">
        <div class="sv-agent-section-label">
          <button type="button" class="sv-draft-toggle" :aria-expanded="draftOpen" @click="draftOpen = !draftOpen">
            草稿(默认隐藏) {{ draftOpen ? '▾' : '▸' }}
          </button>
        </div>
        <pre v-if="draftOpen" class="sv-draft-body">{{ agent.draft }}</pre>
      </div>

      <!-- 推理链(时间线) -->
      <div>
        <div class="sv-agent-section-label">生成步骤（{{ agent.chain.length }}）</div>
        <ol v-if="agent.chain.length" class="sv-timeline">
          <li v-for="(c, i) in agent.chain" :key="i" class="sv-timeline-item">
            {{ c.text }}
            <span v-if="c.detail" class="step-detail">{{ c.detail }}</span>
          </li>
        </ol>
        <div v-else class="sv-empty panel">
          <p class="sv-note-mini">发送消息后，可在这里查看回复生成过程</p>
        </div>
      </div>

      <!-- 工具调用 -->
      <div>
        <div class="sv-agent-section-label">工具调用（{{ agent.toolCalls.length }}）</div>

        <template v-if="groupedTools.running.length">
          <div v-for="(t, i) in groupedTools.running" :key="'r'+i" class="sv-tool-panel-card running">
            <div class="tool-name">
              <span class="tool-status running">...</span>
              {{ t.name }}
              <span class="sv-badge run sv-ml-auto">执行中</span>
            </div>
            <ToolIoPane
              label="入参"
              :value="t.input"
              :open="isIoOpen(callKey(t) + ':in')"
              :copied="copiedKey === callKey(t)"
              @toggle="toggleIo(callKey(t) + ':in')"
              @copy="copyIo(callKey(t), $event)"
            />
          </div>
        </template>

        <template v-if="groupedTools.auth.length">
          <div v-for="(t, i) in groupedTools.auth" :key="'a'+i" class="sv-tool-panel-card authorization_required">
            <div class="tool-name">
              <span class="tool-status" :class="decision(t) ? 'done' : 'authorization_required'">{{ decision(t) ? '✓' : '!' }}</span>
              {{ t.name }}
              <span v-if="decision(t)" class="sv-badge done sv-ml-auto">{{ decision(t) === 'once' ? '已允许' : '已拒绝' }}</span>
              <span v-else class="sv-badge pending sv-ml-auto">等待确认</span>
            </div>
            <ToolIoPane
              label="入参"
              :value="t.input"
              :open="isIoOpen(callKey(t) + ':in')"
              :copied="copiedKey === callKey(t)"
              @toggle="toggleIo(callKey(t) + ':in')"
              @copy="copyIo(callKey(t), $event)"
            />
            <p class="sv-note-mini sv-mt6">{{ t.reason }}</p>
            <div v-if="!decision(t)" class="tool-auth-btns">
              <button class="sv-btn primary sv-btn-sm" :disabled="!mayAnswer(t) || authorizing !== null" @click="grant(t, 'once')">仅允许本次</button>
              <button class="sv-btn ghost" :disabled="!mayAnswer(t) || authorizing !== null" @click="grant(t, 'deny')">拒绝</button>
            </div>
            <div v-else class="tool-auth-btns">
              <span class="sv-tag sv-tag-on">{{ decision(t) === 'once' ? '仅本次允许' : '已拒绝' }}</span>
            </div>
          </div>
        </template>
        <div v-if="authMsg" class="sv-feedback sv-mt6" :class="authMsg.startsWith('确认未成功') ? 'err' : 'ok'">{{ authMsg }}</div>

        <template v-if="groupedTools.done.length">
          <div v-for="(t, i) in groupedTools.done" :key="'d'+i" class="sv-tool-panel-card">
            <div class="tool-name">
              <span class="tool-status done">✓</span>
              {{ t.name }}
              <button
                v-if="undoEnabled && currentSessionId && isUndoableTool(t.name)"
                type="button"
                class="sv-btn ghost sv-btn-sm sv-ml-auto"
                :disabled="undoButtonDisabled(t)"
                :title="undoButtonTitle(t)"
                @click="undoToHere(t)"
              >{{ undoButtonLabel(t) }}</button>
            </div>
            <ToolIoPane
              label="入参"
              :value="t.input"
              :open="isIoOpen(callKey(t) + ':in')"
              :copied="copiedKey === callKey(t)"
              @toggle="toggleIo(callKey(t) + ':in')"
              @copy="copyIo(callKey(t), $event)"
            />
            <ToolIoPane
              v-if="t.output !== undefined"
              label="出参"
              :value="t.output"
              :open="isIoOpen(callKey(t) + ':out')"
              :copied="copiedKey === callKey(t)"
              @toggle="toggleIo(callKey(t) + ':out')"
              @copy="copyIo(callKey(t), $event)"
            />
            <!-- 视觉工具图像(视觉能力包 D4):引用式渲染 /api/images,点击新窗口看原图 -->
            <div v-if="toolImages(t.output).length" class="sv-tool-images">
              <a
                v-for="img in toolImages(t.output)"
                :key="img.id"
                :href="`/api/images/${img.id}`"
                target="_blank"
                rel="noopener"
                :title="img.name"
              >
                <img :src="`/api/images/${img.id}`" :alt="img.name" loading="lazy" />
              </a>
            </div>
          </div>
        </template>

        <template v-if="groupedTools.error.length">
          <div v-for="(t, i) in groupedTools.error" :key="'e'+i" class="sv-tool-panel-card failed">
            <div class="tool-name">
              <span class="tool-status error">✗</span>
              {{ t.name }}
            </div>
            <ToolIoPane
              label="入参"
              :value="t.input"
              :open="isIoOpen(callKey(t) + ':in')"
              :copied="copiedKey === callKey(t)"
              @toggle="toggleIo(callKey(t) + ':in')"
              @copy="copyIo(callKey(t), $event)"
            />
            <ToolIoPane
              v-if="t.output !== undefined"
              label="出参"
              :value="t.output"
              :open="isIoOpen(callKey(t) + ':out')"
              :copied="copiedKey === callKey(t)"
              @toggle="toggleIo(callKey(t) + ':out')"
              @copy="copyIo(callKey(t), $event)"
            />
          </div>
        </template>

        <!-- 回退反馈(成功/失败/快照已失效) -->
        <div v-if="undoMsg" class="sv-feedback sv-mt6" :class="undoMsgKind" role="status" aria-live="polite">{{ undoMsg }}</div>

        <div v-if="!agent.toolCalls.length && !agent.pendingTool" class="sv-empty panel">
          <p class="sv-note-mini">暂无工具调用</p>
        </div>
      </div>
      </template>
      </div>

      <!-- 调用情况 tab(原独立 CallTracePanel 面板收编为内容组件,酒馆会话共用) -->
      <p v-if="activeTab === 'trace'" class="guide">查看本次生成调用模型的次数、耗时和用量。</p>
      <CallTracePanel v-if="showPanel" v-show="activeTab === 'trace'" />
    </div>
  </aside>
</template>

<style scoped>
.readerSection .sv-agent-panel, .readerSection .sv-agent-panel.open {
  display:flex; position:static; flex:1; min-height:0; flex-direction:column;
  width:100%; height:auto; max-width:none; transform:none; transition:none; border:0; box-shadow:none;
  background:transparent; padding:0; visibility:visible;
}
.diagnostic-tabs { display:flex; gap:4px; padding:12px 14px 0; flex:none }
.diagnostic-tabs button { min-width:0; flex:1; min-height:42px; line-height:1.5; font-size:14px; padding:5px 2px; border:0; background:none; color:var(--sv-ink-dim); cursor:pointer; border-radius:12px }
.diagnostic-tabs button[aria-pressed=true] { background:var(--sv-pink-light); color:var(--sv-pink-deep); font-weight:650 }
.guide { margin:0; font-size:14px; line-height:1.7; color:var(--sv-ink-dim) }
.sv-agent-panel .sv-agent-panel-body { display:block }
.sv-agent-panel-body .sv-agent-summary { border:0; background:var(--sv-bg); border-radius:16px; padding:12px 18px }
.sv-agent-panel-body .sv-agent-summary-row { font-size:14px; padding:5px 0; gap:18px; flex-wrap:wrap }
.sv-agent-panel-body .sv-agent-section-label { font-size:14px; letter-spacing:0; padding-block:6px }
.sv-agent-panel-body .sv-note-mini { font-size:13px }
.sv-agent-panel-body :deep(.diagnostic-detail .sv-field) { padding:0; background:none; border:0; box-shadow:none; margin:0 0 20px }
.sv-agent-panel-body :deep(.diagnostic-detail .sv-note) { font-size:14px; line-height:1.7 }
.sv-agent-panel-body :deep(.diagnostic-detail .sv-input) { min-width:0 }
@container reader-window (max-width:400px) {
  .diagnostic-tabs { padding-inline:8px; gap:2px }
  .diagnostic-tabs button { font-size:13px }
}
</style>
