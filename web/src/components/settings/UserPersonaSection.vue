<script setup lang="ts">
// 设置区:用户设定与多面具人设库(USERPERSONA-1 / Phase 2)。
// 支持多套主角面具、一键设为全局默认、按当前角色卡绑定专属面具，并自动联动生图导演外貌参考。
import { computed, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import { useUserPersona } from '../../composables/useUserPersona';
import type { UserPersonaItem } from '../../api';

const props = withDefaults(defineProps<{
  show?: boolean;
}>(), {
  show: true,
});

const store = useAppStore();
const { draft, loading, saving, error, load, save, bindCharacter } = useUserPersona();
const savedOk = ref(false);
const selectedId = ref('');

function ensureList(): UserPersonaItem[] {
  if (!draft.value.personas) draft.value.personas = [];
  if (draft.value.personas.length === 0) {
    draft.value.personas.push({
      id: 'default',
      name: draft.value.name || '',
      description: draft.value.description || '',
      visual_tags: '',
    });
    draft.value.default_persona_id = 'default';
  }
  return draft.value.personas;
}

const maskList = computed<UserPersonaItem[]>(() => draft.value.personas ?? []);
ensureList();

const activeMask = computed<UserPersonaItem | null>(() => {
  const list = maskList.value;
  if (!list.length) return null;
  return list.find((m) => m.id === selectedId.value) ?? list[0];
});

watch(
  () => maskList.value.map((m) => m.id).join(','),
  () => {
    const list = maskList.value;
    if (!list.length) {
      selectedId.value = '';
      return;
    }
    if (!list.some((m) => m.id === selectedId.value)) {
      selectedId.value = draft.value.default_persona_id || list[0].id;
    }
  },
  { immediate: true },
);

function syncDefaultFields(): void {
  const list = draft.value.personas ?? [];
  const def = list.find((m) => m.id === draft.value.default_persona_id) ?? list[0];
  draft.value.name = def?.name ?? '';
  draft.value.description = def?.description ?? '';
  if (def && !draft.value.default_persona_id) draft.value.default_persona_id = def.id;
}

function addMask(): void {
  const list = ensureList();
  const id = `mask-${Date.now().toString(36)}`;
  list.push({
    id,
    name: `新面具 ${list.length + 1}`,
    description: '',
    visual_tags: '',
  });
  selectedId.value = id;
  savedOk.value = false;
}

function duplicateMask(): void {
  const cur = activeMask.value;
  if (!cur) return;
  const list = ensureList();
  const id = `mask-${Date.now().toString(36)}`;
  list.push({
    id,
    name: `${cur.name || '未命名'} 副本`.slice(0, 64),
    description: cur.description,
    visual_tags: cur.visual_tags ?? '',
  });
  selectedId.value = id;
  savedOk.value = false;
}

function removeMask(): void {
  const cur = activeMask.value;
  if (!cur || !draft.value.personas) return;
  if (draft.value.personas.length <= 1) {
    cur.name = '';
    cur.description = '';
    cur.visual_tags = '';
    syncDefaultFields();
    return;
  }
  draft.value.personas = draft.value.personas.filter((m) => m.id !== cur.id);
  if (draft.value.default_persona_id === cur.id) {
    draft.value.default_persona_id = draft.value.personas[0]?.id ?? '';
  }
  if (draft.value.character_bindings) {
    for (const [cid, pid] of Object.entries(draft.value.character_bindings)) {
      if (pid === cur.id) delete draft.value.character_bindings[cid];
    }
  }
  selectedId.value = draft.value.personas[0]?.id ?? '';
  syncDefaultFields();
  savedOk.value = false;
}

function setAsDefault(id: string): void {
  draft.value.default_persona_id = id;
  syncDefaultFields();
  savedOk.value = false;
}

const currentCharBinding = computed(() => {
  const cid = store.currentCharacterId;
  if (!cid) return '';
  return draft.value.character_bindings?.[cid] ?? '';
});

async function onChangeCurrentCharBinding(e: Event): Promise<void> {
  const cid = store.currentCharacterId;
  if (!cid) return;
  const val = (e.target as HTMLSelectElement).value;
  if (!draft.value.character_bindings) draft.value.character_bindings = {};
  if (val) {
    draft.value.character_bindings[cid] = val;
  } else {
    delete draft.value.character_bindings[cid];
  }
  const ok = await bindCharacter(cid, val || null);
  if (ok && store.currentSessionId) {
    void store.loadHistory(store.currentSessionId);
  }
}

async function onSave(): Promise<void> {
  savedOk.value = false;
  syncDefaultFields();
  await save();
  if (!error.value) {
    savedOk.value = true;
    if (store.currentSessionId) void store.loadHistory(store.currentSessionId);
  }
}

onMounted(() => {
  void load().then(() => {
    ensureList();
    selectedId.value = draft.value.default_persona_id || draft.value.personas?.[0]?.id || '';
  });
});
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme blue" /> 用户设定与多面具库</div>
    <div class="sv-stack">
      <p class="sv-note">
        仅角色扮演模式生效；任务模式不注入、不替换称呼。启用后：
        <code v-pre>{{user}}</code> / <code v-pre>{{user_name}}</code> 替换为当前面具称呼，
        系统提示词追加【用户角色】段，并自动联动生图导演外貌参考。
      </p>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">启用面具</label>
        <button
          type="button"
          class="sv-btn ghost"
          :class="{ 'sv-btn-on': draft.enabled }"
          @click="draft.enabled = !draft.enabled; savedOk = false"
        >
          {{ draft.enabled ? '已启用' : '已关闭' }}
        </button>
        <span class="sv-note">关闭时不注入任何用户设定，留空字段一律不发送给模型</span>
      </div>

      <!-- 面具胶囊切换栏 -->
      <div class="kd-mask-bar">
        <button
          v-for="m in maskList"
          :key="m.id"
          type="button"
          class="kd-mask-chip"
          :class="{ active: activeMask?.id === m.id }"
          @click="selectedId = m.id"
        >
          <span v-if="m.id === draft.default_persona_id" class="kd-mask-star" title="全局默认面具">★</span>
          <span>{{ m.name.trim() || '未命名面具' }}</span>
        </button>
        <button type="button" class="kd-mask-chip add" @click="addMask">＋ 新建面具</button>
      </div>

      <!-- 当前选中面具编辑卡 -->
      <div v-if="activeMask" class="kd-mask-card">
        <div class="kd-mask-card-head">
          <strong class="kd-mask-card-title">
            {{ activeMask.name.trim() || '未命名面具' }}
            <span v-if="activeMask.id === draft.default_persona_id" class="kd-mask-badge">全局默认</span>
          </strong>
          <div class="kd-mask-card-ops">
            <button
              v-if="activeMask.id !== draft.default_persona_id"
              type="button"
              class="sv-btn ghost sv-btn-sm"
              @click="setAsDefault(activeMask.id)"
            >设为默认</button>
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="duplicateMask">复制</button>
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="removeMask">
              {{ maskList.length > 1 ? '删除' : '清空' }}
            </button>
          </div>
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">主角称呼</label>
          <input
            v-model="activeMask.name"
            type="text"
            maxlength="64"
            class="sv-input"
            placeholder="例如：千夏 / 林"
            :disabled="!draft.enabled"
            spellcheck="false"
            @input="savedOk = false"
          />
        </div>

        <div class="sv-inp-row" style="align-items: flex-start">
          <label class="sv-inp-tag">角色设定</label>
          <textarea
            v-model="activeMask.description"
            rows="5"
            maxlength="4000"
            class="sv-input"
            placeholder="身份背景、性格、外貌描写、与角色的关系……"
            :disabled="!draft.enabled"
            spellcheck="false"
            @input="savedOk = false"
          />
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">生图外貌词</label>
          <input
            v-model="activeMask.visual_tags"
            type="text"
            maxlength="500"
            class="sv-input"
            placeholder="可选（如：long black hair, navy blazer）；仅双人/主角出场配图时参考"
            :disabled="!draft.enabled"
            spellcheck="false"
            @input="savedOk = false"
          />
        </div>
      </div>

      <!-- 当前正在聊天的角色快捷绑定 -->
      <div v-if="store.currentCharacterId" class="sv-inp-row">
        <label class="sv-inp-tag">当前角色绑定</label>
        <select
          class="sv-select"
          :value="currentCharBinding"
          :disabled="!draft.enabled || saving"
          @change="onChangeCurrentCharBinding"
        >
          <option value="">跟随全局默认面具</option>
          <option v-for="m in maskList" :key="m.id" :value="m.id">
            {{ m.name.trim() || '未命名面具' }}
          </option>
        </select>
        <span class="sv-note">「{{ store.currentCharacterName }}」切换后立即生效，也可在聊天顶栏 ⋯ 菜单一键切换</span>
      </div>

      <div class="sv-btn-row">
        <button type="button" class="sv-btn primary sv-btn-fill" :disabled="saving || loading" @click="onSave">
          {{ saving ? '保存中…' : '保存用户设定' }}
        </button>
        <div v-if="error" class="sv-feedback err sv-feedback-flex">{{ error }}</div>
        <div v-else-if="saving" class="sv-note">正在保存…</div>
        <div v-else-if="savedOk" class="sv-feedback ok sv-feedback-flex">已保存</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-mask-bar {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.kd-mask-chip {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1-5) var(--space-3);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard);
}
.kd-mask-chip.active {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.kd-mask-chip.add {
  border-style: dashed;
  color: var(--sv-pink-deep);
}
.kd-mask-star {
  font-size: var(--text-2xs);
}
.kd-mask-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-mask-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding-bottom: var(--space-2);
  border-bottom: 1px solid var(--sv-line);
}
.kd-mask-card-title {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-mask-badge {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
}
.kd-mask-card-ops {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
}
</style>
