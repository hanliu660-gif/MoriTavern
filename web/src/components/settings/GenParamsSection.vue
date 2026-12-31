<script setup lang="ts">
import { computed, onBeforeUnmount, watch } from 'vue';
import { useAppStore } from '../../store';
import { useGenerationParams } from '../../composables/useDataManager';
import { guardConnectionExit } from '../../composables/useConnectionEdits';

const props = withDefaults(defineProps<{ show?: boolean; managed?: boolean }>(), { show: true });
const emit = defineEmits<{ pending: [groups: string[], busy: boolean] }>();
const store = useAppStore();
const { draft, dirty, saveParams, paramsMsg, saveParamsNow } = useGenerationParams({ onlyChanged: true });
const modelOptions = computed(() => [...new Set([draft.mvuModel, store.model, ...store.models])].filter(Boolean));
const pending = computed(() => dirty.value ? ['回复设置'] : []);
if (props.managed) {
  watch([pending, saveParams], ([groups, busy]) => emit('pending', groups, busy), { flush: 'sync' });
  onBeforeUnmount(() => emit('pending', [], false));
} else {
  guardConnectionExit(pending, saveParams);
}

const lengthChoices = [1, 2, 4, 8, 16, 32, 64, 128];
const contextChoices = [4, 32, 64, 128, 256, 512, 1024, 2048];
function tokenLabel(k: number) {
  return k >= 1024 ? (k / 1024) + 'M' : k + 'K';
}
const inputRoom = computed(() => {
  const capacity = draft.maxContextTokens;
  if (!Number.isInteger(capacity) || !Number.isInteger(draft.maxTokens) || store.agentMode === 'agent') return null;
  return capacity - Math.min(Math.floor(capacity / 64), 256) - draft.maxTokens;
});
const toolFields = [
  { key: 'maxToolRounds', label: '每次回复的工具轮数', min: 1, max: 200, note: '一轮可调用多个工具。达到上限时结束工具循环。' },
  { key: 'sessionTokenBudget', label: '单次回复的工具预算', min: 1024, max: 1000000000, allowZero: true, note: '每轮结束后累计输入和输出的 token。填 0 关闭。' },
  { key: 'toolHistoryKeepRounds', label: '保留完整工具记录', min: 1, max: 32, note: '保留最近多少轮的详情，超限后更早的记录改用摘要。' },
  { key: 'toolHistoryBudgetTokens', label: '工具记录长度上限', min: 1024, max: 1048576, allowZero: true, note: '消息量超过此值后，早期工具结果改用摘要。填 0 关闭。' },
  { key: 'loopGuardSemanticMinCalls', label: '停止重复调用', min: 4, max: 64, allowZero: true, note: '同一工具多次返回相似结果时停止，填 0 关闭相似结果检测。' },
  { key: 'loopGuardSemanticWindow', label: '检查最近多少次调用', min: 4, max: 64, note: '在这些调用里统计同一工具的调用次数。' },
  { key: 'loopGuardSemanticMaxDistinct', label: '最多几种结果算重复', min: 1, max: 8, note: '不同结果不超过这个数量时，视作重复。' },
] as const;
const fields = [
  { key: 'maxTokens', label: '回复上限', min: 1, max: 131072 },
  { key: 'maxContextTokens', label: '最大上下文窗口', min: 4096, max: 2097152 },
  ...toolFields,
] as const;

function visible(field: typeof fields[number]) {
  // 收起条件项时，仍要让用户能修正未完成的输入。
  const n = draft[field.key];
  if (!Number.isInteger(n) || n < field.min || n > field.max) return true;
  if (field.key === 'toolHistoryKeepRounds') return draft.toolHistoryBudgetTokens !== 0;
  if (field.key === 'loopGuardSemanticWindow' || field.key === 'loopGuardSemanticMaxDistinct') return draft.loopGuardSemanticMinCalls !== 0;
  return true;
}

const showTools = computed(() => store.agentMode !== 'fast' ||
  toolFields.some(field => draft[field.key] !== store[field.key]) ||
  draft.sessionBudgetAction !== store.sessionBudgetAction);
const error = computed(() => {
  for (const f of fields) {
    const n = draft[f.key];
    const zero = 'allowZero' in f && f.allowZero;
    if (zero && n === 0) continue;
    if (!Number.isInteger(n) || n < f.min || n > f.max) {
      return f.label + '请填写' + (zero ? ' 0 或' : '') + ' ' + f.min + ' 到 ' + f.max + ' 的整数。';
    }
  }
  if (!Number.isFinite(draft.temperature) || draft.temperature < 0 || draft.temperature > 2) return '温度请填写 0 到 2 的数字。';
  if (!Number.isFinite(draft.topP) || draft.topP < 0 || draft.topP > 1) return 'Top P 请填写 0 到 1 的数字。';
  const temperature = Number(draft.mvuTemperatureInput);
  if (!Number.isFinite(temperature) || temperature < 0 || temperature > 2) return '变量生成温度请填写 0 到 2 的数字，或留空。';
  return '';
});
const canSave = computed(() => dirty.value && !error.value && !store.settingsError && !store.generating && !saveParams.value);
const saveFailed = computed(() => dirty.value && paramsMsg.value.startsWith('保存失败'));
const saveHint = computed(() => {
  if (error.value) return error.value;
  if (saveFailed.value) return paramsMsg.value;
  if (store.settingsError) return '设置读取失败，请重新加载';
  if (store.generating) return '回复结束后可保存';
  if (saveParams.value) return '正在保存回复设置…';
  if (dirty.value) return '修改未保存，保存后对所有角色生效';
  return paramsMsg.value.startsWith('已保存') ? '已保存回复设置' : '保存后对所有角色生效';
});
</script>

<template>
  <div v-show="show" class="sv-field replySettings" aria-label="生成参数">
    <div v-if="store.settingsError" class="sv-feedback err" role="alert">{{ store.settingsError }}</div>
    <div class="replyBasics">
      <section>
        <div class="replyLabel">
          <label for="reply-context">上下文窗口 <small>token</small></label>
          <input
id="reply-context" v-model.number="draft.maxContextTokens" type="number"
            min="4096" max="2097152" step="1" inputmode="numeric" class="sv-input"
            aria-label="最大上下文窗口" aria-describedby="context-help" />
        </div>
        <input
id="reply-context-slider" v-model.number="draft.maxContextTokens"
          type="range" min="4096" max="2097152" step="1024" class="sv-range"
          aria-label="上下文窗口滑块" aria-describedby="context-help" />
        <div class="replyLengths" role="group" aria-label="常用上下文窗口">
          <button
v-for="k in contextChoices" :key="k" type="button" :title="k * 1024 + ' token'"
            :aria-pressed="draft.maxContextTokens === k * 1024"
            @click="draft.maxContextTokens = k * 1024">{{ tokenLabel(k) }}</button>
        </div>
        <p id="context-help">提示词、聊天历史和回复共用这段空间。按模型容量设置，1K 为 1024 token。</p>
      </section>
      <section>
        <div class="replyLabel">
          <label for="reply-limit">回复上限 <small>token</small></label>
          <input
id="reply-limit" v-model.number="draft.maxTokens" type="number" min="1" max="131072"
            step="1" inputmode="numeric" class="sv-input" aria-label="回复上限" aria-describedby="reply-help" />
        </div>
        <input
id="reply-limit-slider" v-model.number="draft.maxTokens"
          type="range" min="1" max="131072" step="1" class="sv-range"
          aria-label="回复上限滑块" aria-describedby="reply-help" />
        <div class="replyLengths" role="group" aria-label="常用回复上限">
          <button
v-for="k in lengthChoices" :key="k" type="button" :title="k * 1024 + ' token'"
            :aria-pressed="draft.maxTokens === k * 1024"
            @click="draft.maxTokens = k * 1024">{{ tokenLabel(k) }}</button>
        </div>
        <p id="reply-help">思考和正文共用额度。回复常被截断时可以调高。</p>
        <p v-if="inputRoom !== null && inputRoom <= 0" class="roomWarning" role="alert">没有留出输入空间，请调低回复上限或扩大上下文。</p>
      </section>
      <section>
        <div class="replyLabel">
          <label for="reply-variation" title="随机性（Temperature）">表达变化 <small>温度</small></label>
          <input
v-model.number="draft.temperature" type="number" min="0" max="2" step="0.01"
            inputmode="decimal" class="sv-input" aria-label="温度数值" aria-describedby="temperature-help" />
        </div>
        <input
id="reply-variation" v-model.number="draft.temperature" type="range" min="0" max="2" step="0.01"
          class="sv-range" aria-label="温度" aria-describedby="temperature-help" />
        <p id="temperature-help">越低越稳定，越高措辞越多变。回复容易跑题时可稍微调低。</p>
      </section>
      <section>
        <div class="replyLabel">
          <label for="reply-top-p">选词范围 <small>Top P</small></label>
          <input
v-model.number="draft.topP" type="number" min="0" max="1" step="0.01"
            inputmode="decimal" class="sv-input" aria-label="Top P 数值" aria-describedby="top-p-help" />
        </div>
        <input
id="reply-top-p" v-model.number="draft.topP" type="range" min="0" max="1" step="0.01"
          class="sv-range" aria-label="Top P" aria-describedby="top-p-help" />
        <p id="top-p-help">越低越偏向常见词，越高可选的词越多。调过温度可先保持此项。</p>
      </section>
    </div>

    <details v-if="showTools">
      <summary>工具调用限制 <small>{{ store.agentMode === 'deep' ? '世界书归档' : '高级' }}</small></summary>
      <div class="replyOptions">
        <template v-for="field in toolFields" :key="field.key">
          <h4 v-if="field.key === 'maxToolRounds'">轮数与用量</h4>
          <h4 v-if="field.key === 'toolHistoryKeepRounds'">工具记录</h4>
          <h4 v-if="field.key === 'loopGuardSemanticMinCalls'">重复调用保护</h4>
          <div v-if="visible(field)" class="replyField">
            <label v-if="field.key === 'loopGuardSemanticWindow'" :for="field.key" title="空转熔断窗口 / 输出去重上限">{{ field.label }}</label>
            <label v-else :for="field.key">{{ field.label }}</label>
            <input
              :id="field.key" v-model.number="draft[field.key]" type="number" :min="'allowZero' in field ? 0 : field.min"
              :max="field.max" class="sv-input" :aria-describedby="field.key + '-help'" />
            <p :id="field.key + '-help'">{{ field.note }}</p>
          </div>
          <div v-if="field.key === 'sessionTokenBudget' && draft.sessionTokenBudget > 0" class="replyField">
            <label for="over-budget">达到预算后</label>
            <select id="over-budget" v-model="draft.sessionBudgetAction" class="sv-select">
              <option value="warn">提醒一次，继续调用</option>
              <option value="stop">停止本轮工具调用</option>
            </select>
          </div>
        </template>
      </div>
    </details>

    <details>
      <summary>剧情变量</summary>
      <div class="replyOptions">
        <p>仅在角色卡单独生成变量时使用。模型留空沿用正文模型，温度留空使用默认值 0.3。</p>
        <div class="replyField">
          <label for="mvu-position" title="变量状态注入位置">变量状态位置</label>
          <select id="mvu-position" v-model="draft.mvuVarsPosition" class="sv-select">
            <option value="user_tail">最新用户消息末尾</option>
            <option value="system">系统消息（兼容旧卡）</option>
          </select>
        </div>
        <div class="replyField">
          <label for="mvu-model">变量生成模型</label>
          <select id="mvu-model" v-model="draft.mvuModel" class="sv-select">
            <option value="">跟随正文模型</option>
            <option v-for="name in modelOptions" :key="name" :value="name">{{ name }}</option>
          </select>
        </div>
        <div class="replyField">
          <label for="mvu-temperature">变量生成温度</label>
          <input
            id="mvu-temperature" :value="draft.mvuTemperatureInput" type="number" min="0" max="2"
            step="0.01" class="sv-input" placeholder="默认 0.3"
            @input="draft.mvuTemperatureInput = ($event.target as HTMLInputElement).value" />
          <p>数值越低，变量值越稳定。</p>
        </div>
      </div>
    </details>
    <div class="replySave">
      <p role="status" aria-live="polite" :class="{ problem: !!error || saveFailed }">
        {{ saveHint }}
      </p>
      <button class="sv-btn primary" type="button" :disabled="!canSave" @click="saveParamsNow">
        {{ saveParams ? '保存中…' : '保存回复设置' }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.replySettings {
  container-type: inline-size;
  color: var(--sv-ink);
  font-size: 14px;
  line-height: 1.55;
  min-width: 0;
  gap: 0;
  overflow: visible;
}
.replySettings :is(button, input, select, summary) { scroll-margin-block: 12px 112px; }
.replySettings :is(section, details, p, small, label) { min-width: 0; overflow-wrap: anywhere; }
.replySettings :is(p,small) {
  color: var(--sv-ink-dim);
  font-size: 13px;
  line-height: 1.6;
  font-weight: 400;
  margin: 0;
}
.replyBasics, .replyOptions { display: grid; gap: 18px; padding: 16px 0 20px; }
.replyBasics { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 22px 28px; padding-top: 0; }
@container (max-width: 610px) { .replyBasics { grid-template-columns: minmax(0, 1fr); } }
.replyLabel { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; justify-content: space-between; min-height: 40px; font-size: 15px; font-weight: 600; }
.replyLabel output { color: var(--sv-pink-deep); font-variant-numeric: tabular-nums; }
.replySettings input[type=number] {
  width: 112px;
  flex: 0 1 112px;
  min-width: 0;
  padding: 6px 8px;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.replySettings :is(input[type=number],select) { font-size: 14px; min-height: 40px; }
.replySettings .sv-range { width: 100%; margin-block: 24px; }
.replyLengths {
  display: grid;
  min-width: 0;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 5px;
  margin-block: 0 10px;
}
.replyBasics .sv-range { display: block; margin-block: 17px 20px; }
.replyBasics .roomWarning { color: var(--sv-red); }
.replyOptions h4 { margin: 0; color: var(--sv-pink-deep); font-size: 14px; }
.replyOptions h4:not(:first-child) { border-top: 1px solid var(--sv-line); padding-top: 14px; }
.replyLengths button {
  flex: 1;
  min-height: 40px;
  border-radius: 10px;
  font: inherit;
  color: var(--sv-ink);
  cursor: pointer;
  border: 1px solid var(--sv-line);
  background: transparent;
  padding: 4px;
}
.replyLengths button:is([aria-pressed=true], :hover) { color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.replyLengths button[aria-pressed=true] { border-color: transparent; font-weight: 650; }
.replySettings details { border-top: 1px solid var(--sv-line); }
.replySettings summary {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 54px;
  padding: 8px 0;
  font-weight: 600;
  font-size: 15px;
  list-style: none;
  cursor: pointer;
}
.replySettings summary::-webkit-details-marker { display: none; }
.replySettings summary::after {
  content: '';
  width: 7px;
  height: 7px;
  flex: none;
  margin-inline: auto 5px;
  border-right: 1.5px solid var(--sv-ink-dim);
  border-bottom: 1.5px solid var(--sv-ink-dim);
  transform: rotate(45deg);
}
.replySettings details[open] summary::after { transform: rotate(225deg); }
.replySettings details[open] summary { color: var(--sv-pink-deep); }
.replyOptions { padding-top: 4px; }
.replyOptions section > .replyLabel + p { margin-top: 6px; }
.replyField {
  display: grid;
  gap: 3px 16px;
  grid-template-columns: minmax(0, 1fr) minmax(0, auto);
  align-items: center;
  min-width: 0;
}
.replyField :is(input,select) { grid-column: 2; grid-row: 1 / span 2; }
.replyField > p { grid-column: 1; }
.replyField select { width: min(240px,40cqi); max-width: 100%; min-width: 0; }
.replySave {
  position: sticky;
  bottom: 0;
  z-index: 5;
  border-top: 1px solid var(--sv-line);
  padding: 12px 0 max(12px, var(--safe-bottom, 0px));
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  background: var(--sv-surface);
}
.replySave p { flex: 1 1 136px; }
.replySave p.problem { color: var(--sv-red); }
.replySave button { min-height: 42px; padding-inline: 16px; font-size: 14px; margin-left: auto; }
@container (max-width: 460px) {
  .replyField > p { grid-column: 1 / -1; }
  .replyField:has(select) { grid-template-columns: 1fr; gap: 6px; }
  .replyField select { width: 100%; grid-column: 1; grid-row: auto; }
  .replyField input { grid-row: 1; }
}
</style>
