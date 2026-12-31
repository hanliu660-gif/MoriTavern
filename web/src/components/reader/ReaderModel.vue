<script setup lang="ts">
// 即时切换只改运行中的模型。连接表单保留独立草稿，绝不把草稿当成当前值。
import { computed, nextTick, ref, watch } from 'vue';
import { useAppStore } from '../../store';

const props = defineProps<{
  connection?: { name: string; model: string };
  cached: string[];
  pending: boolean;
  saving: boolean;
  revision: number;
}>();
const switching = defineModel<boolean>('switching', { required: true });
const store = useAppStore();
const open = ref(false);
const filter = ref('');
const trigger = ref<HTMLButtonElement>();
const loading = ref(false);
const unavailable = ref(false);
const message = ref('');
const locked = computed(() => props.pending || props.saving || store.generating || switching.value || loading.value);
const options = computed(() => [...new Set([
  store.model, props.connection?.model, ...store.models, ...props.cached,
].filter((m): m is string => !!m))]);
const results = computed(() => options.value.filter(m => m.toLowerCase().includes(filter.value.trim().toLowerCase())));

watch(() => props.revision, async (_, __, invalidate) => {
  let current = true;
  invalidate(() => { current = false; });
  loading.value = true;
  open.value = false;
  message.value = '';
  const ok = await store.loadModel();
  if (current) {
    unavailable.value = !ok;
    loading.value = false;
  }
}, { immediate: true });
watch(() => props.pending, value => {
  if (value) { open.value = false; message.value = ''; }
});

async function select(model: string) {
  if (locked.value || model === store.model) return;
  switching.value = true;
  message.value = '';
  try {
    await store.switchModel(model);
    message.value = '已临时切换，连接中保存的模型不变。';
    open.value = false;
    filter.value = '';
  } catch {
    message.value = '切换失败，仍在使用原来的模型。请重试。';
  } finally {
    switching.value = false;
    await nextTick();
    if (!open.value) trigger.value?.focus({ preventScroll: true });
  }
}
</script>

<template>
  <section class="currentModel" aria-label="当前模型">
    <div class="now">
      <div>
        <span>当前模型</span>
        <strong>{{ loading ? '读取中…' : unavailable ? '暂时无法读取' : store.model || '尚未配置' }}</strong>
        <small v-if="connection">{{ connection.name }}{{ !unavailable && !loading && connection.model && store.model !== connection.model ? ' · 临时切换中' : '' }}</small>
      </div>
      <button
v-if="!unavailable && options.length > 1" ref="trigger" class="sv-btn ghost sv-btn-sm"
        :disabled="locked" :aria-expanded="open" @click="open = !open; filter = ''; message = ''">
        {{ switching ? '切换中…' : open ? '收起' : '临时切换' }}
      </button>
    </div>
    <p v-if="message" class="sv-note" role="status">{{ message }}</p>
    <div v-if="open" class="choices">
      <p class="sv-note">点选后立即影响同一服务的所有对话。重新应用连接或重启服务后，会使用保存的模型。</p>
      <input v-if="options.length > 6" v-model="filter" class="sv-input" type="search" aria-label="搜索模型" placeholder="搜索模型" />
      <div class="models">
        <button v-for="m in results" :key="m" :disabled="locked || m === store.model" :aria-pressed="m === store.model" @click="select(m)">
          {{ m }}<span v-if="m === store.model">✓</span>
        </button>
        <p v-if="!results.length" class="sv-note">没有匹配的模型</p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.currentModel { padding:var(--space-1, 4px) 0 18px; border-bottom:1px solid var(--sv-line) }
.now, .models button { display:flex; align-items:center; justify-content:space-between; gap:var(--space-3, 12px) }
.now > div { min-width:0; overflow-wrap:anywhere }
.now span, .now small { font-size:13px; color:var(--sv-ink-dim) }
.now strong { display:block; font-size:18px; line-height:1.4; margin:var(--space-1, 4px) 0; color:var(--sv-ink) }
.now button { flex:none }
.choices, .currentModel p { margin:var(--space-2-5, 10px) 0 0 }
.choices input { margin-top:var(--space-2-5, 10px); width:100% }
.models { max-height:min(34dvh,280px); overflow:auto; overscroll-behavior:contain; margin-top:var(--space-2, 8px) }
.models button { width:100%; padding:var(--space-2-5, 10px); min-height:42px; font-size:14px; text-align:left; overflow-wrap:anywhere; border:0; border-radius:8px; color:var(--sv-ink); background:transparent }
.models button:is([aria-pressed=true],:hover) { background:var(--sv-pink-light); color:var(--sv-pink-deep) }
.models button:focus-visible { outline-offset:-2px }
</style>
