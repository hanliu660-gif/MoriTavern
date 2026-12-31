<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useAppStore } from '../store';
import { useGenerationParams } from '../composables/useDataManager';

const store = useAppStore();
const { draft, dirty, saveParams, paramsMsg, saveParamsNow } = useGenerationParams({ onlyChanged: true });
defineExpose({ dirty, busy: saveParams });

const modes = { off: '不压缩', manual: '手动压缩', auto: '自动压缩' };
const compression = [
  { key: 'compactionKeepRecent', label: '保留最近消息', min: 2, max: 200, note: '最近多少条消息保留原文，更早的对话才会压缩。' },
  { key: 'compactionSnipBytes', label: '超长消息裁剪', min: 0, max: 1048576, note: '单条消息超过多少字节才裁剪，填 0 不裁剪。' },
] as const;
const memory = [
  { key: 'memoryInjectLimit', label: '每次带入的记忆条数', min: 0, max: 50, note: '填 0 时，回复不参考长期记忆。' },
  { key: 'memoryInjectCharBudget', label: '记忆字符预算', min: 0, max: 20000, note: '每次带入的记忆总字数，填 0 不限制。' },
  { key: 'memoryMaxEntries', label: '记忆容量上限', min: 0, max: 10000, note: '每个角色最多保留多少条记忆。超出后低分条目转入归档，填 0 不限制。' },
] as const;
const fields = [...compression, ...memory];
const groups = [
  { title: '对话压缩', fields: compression },
  { title: '长期记忆', fields: memory },
];

function invalid(field: typeof fields[number]) {
  const n = draft[field.key];
  return !Number.isInteger(n) || n < field.min || n > field.max;
}
function visible(field: typeof fields[number]) {
  return field.key !== 'compactionKeepRecent' || draft.compactionMode !== 'off' || invalid(field);
}

const checkingBooks = ref(false);
const booksFailed = ref(false);
const booksReady = computed(() => !checkingBooks.value && !booksFailed.value && !store.worldBooksError);
async function refreshBooks(): Promise<void> {
  if (checkingBooks.value) return;
  checkingBooks.value = true;
  try {
    await store.loadWorldBooks();
    booksFailed.value = false;
  } catch {
    booksFailed.value = true;
  } finally {
    checkingBooks.value = false;
  }
}
onMounted(refreshBooks);

function bookNames(global: boolean): string {
  if (checkingBooks.value) return '正在读取…';
  if (!booksReady.value) return '读取失败，请先检查世界书';
  if (!global && !store.currentCharacterId) return '选择角色后可查看目标';
  return store.worldBooks.filter(book => book.enabled && (global ? !book.character_id :
    book.character_id === store.currentCharacterId))
    .map(book => book.name).join('、') || '当前没有已启用的独立书';
}
const error = computed(() => {
  const field = fields.find(invalid);
  if (field) return field.label + '请填写 ' + field.min + ' 到 ' + field.max + ' 的整数。';
  if (draft.worldbookSyncGlobalEnabled && !store.worldbookSyncGlobalEnabled && !booksReady.value) {
    return checkingBooks.value ? '正在核对全局世界书…' : '请刷新世界书目标后再开启全局归档。';
  }
  return '';
});
const canSave = computed(() => dirty.value && !error.value && !store.settingsError && !store.generating && !saveParams.value);
const saveFailed = computed(() => dirty.value && paramsMsg.value.startsWith('保存失败'));
const saveHint = computed(() => {
  if (error.value) return error.value;
  if (saveFailed.value) return paramsMsg.value;
  if (store.settingsError) return '设置读取失败，请重新加载';
  if (store.generating) return '回复结束后可保存';
  if (saveParams.value) return '正在保存规则…';
  if (dirty.value) return '修改未保存，保存后对所有角色生效';
  return paramsMsg.value.startsWith('已保存') ? '已保存规则' : '保存后对所有角色生效';
});
function save() {
  if (canSave.value) void saveParamsNow();
}
</script>

<template>
  <form class="memory-rules" aria-label="压缩与记忆规则" novalidate @submit.prevent="save">
    <section v-for="group in groups" :key="group.title">
      <h3>{{ group.title }}</h3>
      <template v-if="group.fields === compression">
        <div class="rule-row">
          <label for="compression-mode">
            压缩较早的对话
            <small>把早期对话整理成摘要，节省上下文。原文可恢复。调用模型生成摘要可能收费。</small>
          </label>
          <select id="compression-mode" v-model="draft.compactionMode" class="sv-select">
            <option v-for="(label, value) in modes" :key="value" :value="value">{{ label }}</option>
          </select>
        </div>
        <div v-if="draft.compactionMode === 'auto'" class="threshold">
          <div class="rule-row">
            <label for="compression-threshold">何时自动压缩</label>
            <output for="compression-threshold">{{ Math.round(draft.compactionThreshold * 100) }}%</output>
          </div>
          <input id="compression-threshold" v-model.number="draft.compactionThreshold" type="range" min="0.5" max="0.95" step="0.05" class="sv-range" />
          <small>历史消息占上下文的比例达到这里设定的值时，开始压缩。</small>
        </div>
      </template>
      <template v-for="field in group.fields" :key="field.key">
        <div v-if="visible(field)" class="rule-row">
          <div>
            <label :for="field.key">{{ field.label }}</label>
            <small :id="field.key + '-help'">{{ field.note }}</small>
            <div v-if="field.key === 'compactionKeepRecent'" class="keep-options">
              <button
                v-for="n in [6, 12, 20]" :key="n" type="button" class="sv-btn ghost sv-btn-sm"
                :aria-pressed="draft.compactionKeepRecent === n" @click="draft.compactionKeepRecent = n"
              >{{ n }} 条</button>
            </div>
          </div>
          <input
            :id="field.key" v-model.number="draft[field.key]" type="number" inputmode="numeric"
            :min="field.min" :max="field.max" :aria-invalid="invalid(field)"
            class="sv-input" :aria-describedby="field.key + '-help'" />
        </div>
      </template>
      <label v-if="group.fields === memory" class="rule-check">
        <input v-model="draft.memoryDistillEnabled" type="checkbox" />
        <span>允许提取跨会话记忆<small>开启后，可在「长期记忆」中从当前会话提取记忆，供同一角色以后使用。</small></span>
      </label>
    </section>
    <section>
      <div class="rule-row">
        <h3>归档到世界书</h3>
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="checkingBooks" @click="refreshBooks">刷新目标</button>
      </div>
      <p>润色回复和酒馆工具归档时，可新增或更新按条件触发的词条。按归档当时的角色与启用状态选择目标。</p>
      <label class="rule-check" title="归档写入角色世界书">
        <input v-model="draft.worldbookSyncCharacterEnabled" type="checkbox" />
        <span>归档写入角色世界书<small>会写入绑定书和卡内嵌书，可能改写角色卡，影响其他会话。独立书 · {{ bookNames(false) }}</small></span>
      </label>
      <label class="rule-check" title="归档写入全局世界书">
        <input
          v-model="draft.worldbookSyncGlobalEnabled" type="checkbox"
          :disabled="!draft.worldbookSyncGlobalEnabled && !booksReady" />
        <span>归档写入全局世界书<small>可能影响多个角色。目标 · {{ bookNames(true) }}</small></span>
      </label>
    </section>
    <footer class="rule-row">
      <p role="status" aria-live="polite" :class="{ problem: !!error || saveFailed || !!store.settingsError }">{{ saveHint }}</p>
      <button type="submit" class="sv-btn primary" :disabled="!canSave" @click.prevent="save">{{ saveParams ? '保存中…' : '保存规则' }}</button>
    </footer>
  </form>
</template>

<style scoped>
.memory-rules { color: var(--sv-ink); min-width: 0; font-size: 14px; line-height: 1.55; }
.memory-rules section { display: grid; gap: 16px; padding: 18px 0; border-bottom: 1px solid var(--sv-line); }
.memory-rules h3 { font-size: 16px; font-weight: 700; margin: 0; }
.memory-rules :is(p, small) { color: var(--sv-ink-dim); margin: 0; font-size: 13px; font-weight: 400; line-height: 1.6; overflow-wrap: anywhere; }
.memory-rules :is(button, input, select) { scroll-margin-block: 18px 105px; }
.rule-row { display: flex; gap: 12px; align-items: center; justify-content: space-between; min-width: 0; }
.rule-row > :first-child, .rule-check span { min-width: 0; overflow-wrap: anywhere; }
.rule-row :is(.sv-select,.sv-input) { flex: none; width: min(36%, 132px); min-width: 0; padding-inline: 9px; }
.rule-row .sv-input { font-variant-numeric: tabular-nums; text-align: right; }
.memory-rules small { display: block; margin-top: 3px; }
.keep-options { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 6px; }
.keep-options button { padding-inline: 7px; }
.keep-options [aria-pressed=true] { color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.rule-check { display: flex; align-items: flex-start; gap: 10px; cursor: pointer; }
.rule-check input { width: 18px; height: 18px; flex: none; margin: 2px 0 0; accent-color: var(--sv-pink-deep); }
.threshold input { width: 100%; }
.threshold output { color: var(--sv-pink-deep); font-variant-numeric: tabular-nums; }
.memory-rules footer { position: sticky; bottom: 0; z-index: 2; padding: 12px 0; background: var(--sv-surface); }
.memory-rules footer button { flex: none; }
.memory-rules .problem { color: var(--sv-danger, var(--sv-ink)); }
</style>
