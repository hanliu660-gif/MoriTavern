<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { useDialogFocus } from '../composables/useDialogFocus';
import { showToast } from '../composables/useFeedback';
import type { MvuDialog, MvuPreview } from '../composables/useMvuDialog';

const props = defineProps<{ dialog: MvuDialog & { close: () => void } }>();
const { action, floors } = props.dialog;
const title = { pin: '快照楼层', replay: '重演楼层', retry: '重试额外模型解析', compact: '清除旧楼层变量' }[action];
const submit = { pin: '保护快照', replay: '预览变化', retry: '请求解析', compact: '估算空间' }[action];
const root = ref<HTMLElement | null>(null);
const targets = action === 'pin' ? floors.filter(f => f.saved) : floors;
const end = ref(targets.at(-1)?.index ?? -1);
const sources = computed(() => floors.filter(f => f.saved && f.index < end.value));
const start = ref(sources.value.at(-1)?.index ?? -1);
const keep = ref(10);
const pinned = computed(() => targets.find(f => f.index === end.value)?.pinned);
const preview = shallowRef<MvuPreview>();
const problem = ref('');
const working = ref<'preview' | 'saving' | null>(null);
const controller = new AbortController();
const ready = computed(() => !working.value && (preview.value ? !!preview.value.save :
  action === 'compact' ? Number.isInteger(keep.value) && keep.value > 0 :
    end.value >= 0 && !(action === 'pin' && pinned.value)));

watch(end, () => { start.value = sources.value.at(-1)?.index ?? -1; });
watch([start, end, keep], () => { preview.value = undefined; problem.value = ''; });
watch(props.dialog.valid, ok => {
  if (!ok && working.value !== 'saving') cancel();
});
function cancel() {
  if (working.value === 'saving') return;
  controller.abort();
  props.dialog.close();
}
useDialogFocus(root, cancel);
onBeforeUnmount(() => controller.abort());

async function run() {
  if (!ready.value || !props.dialog.valid()) return;
  problem.value = '';
  const { signal } = controller;
  try {
    if (!preview.value) {
      working.value = 'preview';
      const result = await props.dialog.preview({ start: start.value, end: end.value, keep: keep.value }, signal);
      if (signal.aborted || !props.dialog.valid()) return;
      preview.value = result;
      if (action !== 'pin') return;
    }
    if (!preview.value?.save) return;
    working.value = 'saving';
    const message = await preview.value.save();
    props.dialog.close();
    showToast(message, 'success');
  } catch (e) {
    if (signal.aborted) return;
    if (!props.dialog.valid()) { props.dialog.close(); return; }
    const fallback = working.value === 'saving' ? '未能确认保存结果，请重新打开对话核对。' : '操作没有完成，原有变量未修改。';
    problem.value = e instanceof Error && /[\u4e00-\u9fa5]/.test(e.message) ? e.message.slice(0, 150) : fallback;
  } finally {
    working.value = null;
  }
}
</script>

<template>
  <div
ref="root" class="sv-modal-mask mvu-overlay" role="dialog" aria-modal="true" aria-labelledby="mvu-title"
    @click.self="cancel">
    <section class="mvu-sheet">
      <header><h2 id="mvu-title">{{ title }}</h2>
        <button type="button" class="sv-icon-btn" aria-label="关闭" :disabled="working === 'saving'" @click="cancel">✕</button>
      </header>
      <div class="mvu-body">
        <template v-if="action === 'compact'">
          <p>仅整理可还原的显示和变化记录。聊天正文、实际变量、手动快照和每 50 条的快照都会保留。</p>
          <label>保留最近多少条消息
            <input v-model.number="keep" class="sv-inp" type="number" min="1" max="1000000" inputmode="numeric" :disabled="!!working" />
          </label>
        </template>
        <template v-else-if="action === 'retry'">
          <p>用「{{ dialog.model || '当前模型' }}」重新分析最后一条角色回复，可能产生额外费用。确认应用前不会修改进度。</p>
          <p class="mvu-summary">{{ targets.at(-1)?.label }}</p>
        </template>
        <template v-else>
          <p v-if="action === 'replay'">从起点的下一条开始重算，包含目标楼层。只读取已有回复，不调用模型。</p>
          <p v-else>选中的快照会在清理时保留，可作为以后重演的起点。</p>
          <label v-if="targets.length">{{ action === 'replay' ? '重演到' : '保护楼层' }}
            <select v-model="end" class="sv-select" :disabled="!!working">
              <option v-for="f in targets" :key="f.index" :value="f.index">{{ f.label }}</option>
            </select>
          </label>
          <p v-else class="mvu-summary">暂无可保护的变量快照。</p>
          <label v-if="action === 'replay'">起点
            <select v-model="start" class="sv-select" :disabled="!!working">
              <option :value="-1">从开场前开始</option>
              <option v-for="f in sources" :key="f.index" :value="f.index">{{ f.label }}</option>
            </select>
          </label>
          <p v-if="action === 'pin' && pinned" class="mvu-summary">该楼已受到保护。</p>
        </template>
        <div v-if="preview" class="mvu-result" role="status">
          <p>{{ preview.description }}</p>
          <div v-for="(row, i) in preview.changes" :key="i" class="mvu-change">
            <strong>{{ row.path }}</strong>
            <div><span>{{ row.from }}</span><span aria-hidden="true">→</span><b>{{ row.to }}</b></div>
          </div>
        </div>
        <p v-if="problem" role="alert">{{ problem }}</p>
      </div>
      <footer>
        <button type="button" class="sv-btn ghost" :disabled="working === 'saving'" @click="cancel">{{ preview && !preview.save ? '关闭' : '取消' }}</button>
        <button v-if="!preview || preview.save" type="button" class="sv-btn primary" :disabled="!ready" @click="run">
          {{ working === 'saving' ? '保存中…' : working ? '处理中…' : preview ? action === 'compact' ? '确认清理' : '应用变化' : submit }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.sv-modal-mask.mvu-overlay { z-index:11490; display:grid; place-items:center; padding:16px; }
.mvu-sheet { color:var(--sv-ink); background:var(--sv-white); width:min(440px, 100%); min-width:0;
  border:1px solid var(--sv-line-strong); border-radius:var(--radius-lg, 16px); box-shadow:var(--shadow-modal);
  display:flex; flex-direction:column; max-height:min(82dvh, 660px); overflow:hidden; }
header,footer { display:flex; align-items:center; gap:12px; padding:14px 18px; }
header { justify-content:space-between; border-bottom:1px solid var(--sv-line); }
footer { justify-content:flex-end; border-top:1px solid var(--sv-line); }
h2,p { margin:0; }
h2 { font-size:17px; }
.mvu-body { padding:16px 18px; display:grid; gap:14px; overflow-y:auto; overflow-wrap:anywhere; font-size:14px; line-height:1.55; }
label { display:grid; gap:6px; min-width:0; font-weight:600; }
select,input { width:100%; max-width:100%; min-width:0; min-height:42px; font-weight:400; }
p { white-space:pre-line; }
.mvu-summary,.mvu-result { padding:12px; background:var(--sv-bg); border-radius:var(--radius,10px); }
.mvu-change { border-top:1px solid var(--sv-line); padding-top:8px; margin-top:8px; }
.mvu-change div { display:grid; grid-template-columns:minmax(0,1fr) auto minmax(0,1fr); gap:8px; }
.mvu-change span { color:var(--sv-ink-muted, var(--sv-ink)); }
.mvu-change b { color:var(--sv-accent, var(--sv-ink)); }
[role=alert] { color:var(--sv-danger, var(--sv-ink)); }
footer button { min-height:40px; }
</style>
