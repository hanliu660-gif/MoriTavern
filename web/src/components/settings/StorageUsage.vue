<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { request } from '../../api/client';

const props = withDefaults(defineProps<{ show?: boolean }>(), { show: true });
const fields = [
  ['character_bytes', '角色资料'], ['session_bytes', '会话与消息'], ['image_bytes', '图片和头像'],
  ['backup_bytes', '本机备份'], ['cache_bytes', '语音缓存'], ['other_bytes', '其他文件与索引'],
] as const;
type Usage = Record<typeof fields[number][0], number> & {
  characters: number; sessions: number; images: number; partial: boolean;
  candidates: { count: number; bytes: number; preview: string };
};
const usage = ref<Usage>();
const confirming = ref(false);
const busy = ref(false);
const note = ref('');
const total = computed(() => fields.reduce((sum, [k]) => sum + (usage.value?.[k] || 0), 0));

function size(n: number) {
  let i = 0;
  while (n >= 1024 && i < 4) { n /= 1024; i++; }
  return Number(n.toFixed(1)) + ' ' + ['B', 'KiB', 'MiB', 'GiB', 'TiB'][i];
}
async function refresh(clean = false) {
  if (busy.value) return;
  busy.value = true;
  const preview = usage.value?.candidates.preview;
  const remove = clean && confirming.value && preview;
  confirming.value = false;
  note.value = '';
  if (remove) {
    try {
      const result = await request<{ removed: number; bytes: number }>('/storage/cleanup', {
        method: 'POST', body: JSON.stringify({ preview, confirm: true }),
      });
      note.value = '已清理 ' + result.removed + ' 个文件，释放 ' + size(result.bytes);
    } catch {
      note.value = '缓存可能已变化，请查看最新用量并重新确认。';
    }
  }
  try {
    usage.value = await request<Usage>('/storage/usage');
  } catch {
    usage.value = undefined;
    note.value += ' 统计失败，请稍后刷新。';
  } finally { busy.value = false; }
}
watch(() => props.show, (show) => {
  if (show && typeof window !== 'undefined') void refresh();
  else confirming.value = false;
}, { immediate: true });
</script>

<template>
  <section class="usage" aria-label="存储占用">
    <header><h4>存储占用</h4><button type="button" class="storage-refresh" :disabled="busy" @click="refresh()">{{ busy ? '统计中…' : '刷新用量' }}</button></header>
    <template v-if="usage">
      <p><strong>{{ size(total) }}</strong></p>
      <p>{{ usage.characters }} 个角色 · {{ usage.sessions }} 个会话 · {{ usage.images }} 张图片</p>
      <dl>
        <div v-for="[key,label] in fields" :key="key">
          <dt>{{ label }}</dt><dd>{{ size(usage[key]) }}</dd>
        </div>
      </dl>
      <p v-if="usage.partial">部分文件或数据库分类未计入，统计仅供参考。</p>
      <p>只清理 7 天前生成的语音缓存，保留音色样本和聊天附件。</p>
      <div v-if="confirming" class="confirm">
        <p>将清理 {{ usage.candidates.count }} 个文件，共 {{ size(usage.candidates.bytes) }}。再次朗读需重新生成，可能消耗额度。</p>
        <button type="button" class="cache-cancel" @click="confirming = false">取消</button>
        <button type="button" class="cache-confirm" @click="refresh(true)">确认清理</button>
      </div>
      <button v-else type="button" class="cache-clean" :disabled="busy || !usage.candidates.count" @click="confirming = true">
        {{ usage.candidates.count ? '清理过期缓存 · ' + size(usage.candidates.bytes) : '暂无过期缓存' }}
      </button>
    </template>
    <p role="status">{{ note }}</p>
  </section>
</template>

<style scoped>
.usage { padding: var(--space-4) 0; border-bottom: 1px solid var(--sv-line); font-variant-numeric: tabular-nums; }
header, dl div { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-2); }
h4, p, dd { margin: 0; }
h4, button { color: var(--sv-pink-deep); font-size: 14px; }
strong { font-size: 23px; color: var(--sv-ink); font-weight: 600; }
dl { margin: var(--space-3) 0; font-size: 14px; }
dl div { padding: var(--space-1) 0; }
p, dt { color: var(--sv-ink-soft); font-size: 13px; }
button { padding: var(--space-2) 0; min-height: 42px; background: transparent; border: 0; cursor: pointer; font-weight: 600; }
button:disabled { color: var(--sv-ink-dim); cursor: default; }
button:focus-visible { outline: 2px solid currentColor; }
.confirm { margin-top: var(--space-2); padding: var(--space-3) var(--space-3) 0; border: 1px solid var(--sv-line); border-radius: 10px; }
.cache-confirm { margin-left: var(--space-6); }
</style>
