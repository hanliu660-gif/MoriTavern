<script setup lang="ts">
// 角色档案中心 · 页签 4「概览」：
// 展示角色元信息、作者笔记、人设/开场白预览，并支持就地编辑保存
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { CharacterRecord } from '../../api';
import { useAppStore } from '../../store';
import { showToast } from '../../composables/useFeedback';

const props = defineProps<{
  character: CharacterRecord;
  detail: CharacterRecord | null;
  greetingCount: number;
}>();

const emit = defineEmits<{
  (e: 'updated'): void;
}>();

const store = useAppStore();
const editing = ref(false);
const saving = ref(false);

const draftName = ref('');
const draftDesc = ref('');
const draftFirstMes = ref('');
const draftAlts = ref<string[]>([]);

const merged = computed(() => props.detail?.id === props.character.id ? props.detail : props.character);
let editVersion = 0;
onBeforeUnmount(() => { ++editVersion; });

const extraField = (key: string): string => {
  const raw = merged.value.data_raw as Record<string, unknown> | null | undefined;
  if (!raw) return '';
  const direct = raw[key];
  if (typeof direct === 'string' && direct.trim()) return direct.trim();
  const data = raw.data as Record<string, unknown> | undefined;
  const nested = data?.[key];
  return typeof nested === 'string' ? nested.trim() : '';
};

const personality = computed(() => extraField('personality'));
const scenario = computed(() => extraField('scenario'));

function startEdit(): void {
  ++editVersion;
  const c = merged.value;
  draftName.value = c.chara_name || '';
  draftDesc.value = c.description || '';
  draftFirstMes.value = c.first_mes || '';
  draftAlts.value = [...(c.alternate_greetings ?? [])];
  editing.value = true;
}

function cancelEdit(): void {
  editing.value = false;
}

async function saveEdit(): Promise<void> {
  if (!editing.value || saving.value) return;
  const version = editVersion;
  saving.value = true;
  try {
    await store.updateCharacterPrompt(props.character.id, {
      chara_name: draftName.value.trim() || props.character.chara_name,
      description: draftDesc.value,
      first_mes: draftFirstMes.value,
      alternate_greetings: draftAlts.value.map((s) => s.trim()).filter(Boolean),
    });
    if (version !== editVersion) return;
    editing.value = false;
    showToast('角色设定已保存', 'success');
    emit('updated');
  } catch (e: unknown) {
    if (version !== editVersion) return;
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    if (version === editVersion) saving.value = false;
  }
}

watch(
  () => props.character.id,
  () => {
    ++editVersion;
    editing.value = false;
    saving.value = false;
  },
  { flush: 'sync' },
);
</script>

<template>
  <div class="kd-ov-tab">
    <div class="kd-ov-meta-row">
      <span v-if="merged.creator" class="kd-ov-chip">作者：{{ merged.creator }}</span>
      <span v-if="merged.character_version" class="kd-ov-chip">版本：{{ merged.character_version }}</span>
      <span class="kd-ov-chip">开场白：{{ greetingCount }} 个</span>
      <span v-if="merged.created_at" class="kd-ov-chip">导入：{{ merged.created_at.slice(0, 10) }}</span>
      <span v-if="merged.card_plugins?.length" class="kd-ov-chip accent">
        内嵌插件：{{ merged.card_plugins.length }}
      </span>
      <span class="kd-ov-spacer" />
      <button v-if="!editing" type="button" class="sv-btn ghost sv-btn-sm" @click="startEdit">
        编辑设定与开场白
      </button>
    </div>

    <template v-if="editing">
      <div class="kd-ov-form" :inert="saving" :aria-busy="saving">
        <label class="kd-ov-field">
          <span class="kd-ov-label">角色名称</span>
          <input v-model="draftName" type="text" class="sv-input" />
        </label>
        <label class="kd-ov-field">
          <span class="kd-ov-label">角色设定（Description）</span>
          <textarea v-model="draftDesc" rows="8" class="sv-input" spellcheck="false" />
        </label>
        <label class="kd-ov-field">
          <span class="kd-ov-label">主开场白（First Message）</span>
          <textarea v-model="draftFirstMes" rows="5" class="sv-input" spellcheck="false" />
        </label>
        <div v-for="(_, idx) in draftAlts" :key="idx" class="kd-ov-field">
          <div class="kd-ov-alt-head">
            <span class="kd-ov-label">备用开场 {{ idx + 1 }}</span>
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="draftAlts.splice(idx, 1)">删除</button>
          </div>
          <textarea v-model="draftAlts[idx]" rows="3" class="sv-input" spellcheck="false" />
        </div>
        <div class="kd-ov-edit-ops">
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="draftAlts.push('')">＋ 备用开场</button>
          <span class="kd-ov-spacer" />
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="cancelEdit">取消</button>
          <button type="button" class="sv-btn primary sv-btn-sm" :disabled="saving" @click="saveEdit">
            {{ saving ? '保存中…' : '保存修改' }}
          </button>
        </div>
      </div>
    </template>

    <template v-else>
      <section v-if="merged.creator_notes" class="kd-ov-box">
        <strong class="kd-ov-box-title">创作者笔记</strong>
        <pre class="kd-ov-pre">{{ merged.creator_notes }}</pre>
      </section>

      <section class="kd-ov-box">
        <strong class="kd-ov-box-title">角色设定（Description）</strong>
        <pre class="kd-ov-pre">{{ merged.description?.trim() || '暂无角色设定提示词。' }}</pre>
      </section>

      <section v-if="personality" class="kd-ov-box">
        <strong class="kd-ov-box-title">性格补充（Personality）</strong>
        <pre class="kd-ov-pre">{{ personality }}</pre>
      </section>

      <section v-if="scenario" class="kd-ov-box">
        <strong class="kd-ov-box-title">场景背景（Scenario）</strong>
        <pre class="kd-ov-pre">{{ scenario }}</pre>
      </section>

      <section class="kd-ov-box">
        <strong class="kd-ov-box-title">主开场白（First Message）</strong>
        <pre class="kd-ov-pre">{{ merged.first_mes?.trim() || '未配置主开场白。' }}</pre>
      </section>
    </template>
  </div>
</template>

<style scoped>
.kd-ov-tab {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-ov-meta-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
}
.kd-ov-chip {
  padding: var(--space-1) var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  color: var(--sv-ink-dim);
  font-size: var(--text-2xs);
}
.kd-ov-chip.accent {
  border-color: var(--sv-pink-medium);
  color: var(--sv-pink-deep);
}
.kd-ov-spacer {
  flex: 1;
}
.kd-ov-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-ov-box-title {
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
}
.kd-ov-pre {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-family: var(--font-body);
  font-size: var(--text-xs);
  line-height: var(--lh-body);
  color: var(--sv-ink);
  max-height: 220px;
  overflow-y: auto;
}
.kd-ov-form {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-ov-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.kd-ov-label {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink-soft);
}
.kd-ov-alt-head,
.kd-ov-edit-ops {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
</style>
