<script setup lang="ts">
// 设置区:用户设定与多面具人设库(USERPERSONA-1 / Phase 2)。
// 支持多套主角面具、一键设为全局默认、按当前角色卡绑定专属面具，并自动联动生图导演外貌参考。
import { askConfirm } from '../../composables/useFeedback';
import { guardConnectionExit } from '../../composables/useConnectionEdits';
import Icon from '../reader/Icon.vue';
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import { useUserPersona } from '../../composables/useUserPersona';
import type { UserPersonaItem } from '../../api';

const props = withDefaults(defineProps<{
  show?: boolean;
}>(), {
  show: true,
});

const store = useAppStore();
const { draft, loading, saving, error, load, save } = useUserPersona();
const savedOk = ref(false);
const selectedId = ref('');
const nameInput = ref<HTMLInputElement>();
const snapshot = ref('');
const loaded = ref(false);
const dirty = computed(() => loaded.value && JSON.stringify(draft.value) !== snapshot.value);
guardConnectionExit(computed(() => dirty.value ? ['面具与角色绑定'] : []), saving);
watch(dirty, changed => { if (changed) savedOk.value = false; });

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

function editNew(id: string) {
  selectedId.value = id;
  void nextTick(() => { nameInput.value?.focus(); nameInput.value?.select(); });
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
  editNew(id);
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
  editNew(id);
}

async function removeMask(): Promise<void> {
  const cur = activeMask.value;
  if (!cur || !draft.value.personas) return;
  const last = draft.value.personas.length === 1;
  const count = Object.values(draft.value.character_bindings ?? {}).filter(id => id === cur.id).length;
  if (!await askConfirm({
    title: last ? '清空这张面具？' : '删除这张面具？',
    message: last ? '将清空称呼、设定和外貌词。保存后生效。'
      : (count ? '绑定它的 ' + count + ' 个角色将改用默认面具。' : '') + '保存后生效。',
    confirmText: last ? '清空' : '删除', danger: true,
  }) || saving.value || cur !== activeMask.value) return;
  if (last) {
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

function changeBinding(event: Event) {
  const cid = store.currentCharacterId;
  if (!cid) return;
  const id = (event.target as HTMLSelectElement).value;
  const bindings = { ...draft.value.character_bindings };
  if (id) bindings[cid] = id;
  else delete bindings[cid];
  draft.value.character_bindings = bindings;
  selectedId.value = id || draft.value.default_persona_id || '';
}
function remember() {
  ensureList();
  snapshot.value = JSON.stringify(draft.value);
  loaded.value = true;
}
async function reload() {
  if (!await load()) return;
  remember();
  selectedId.value = currentCharBinding.value || draft.value.default_persona_id || '';
}
async function onSave() {
  if (!dirty.value || store.generating || saving.value) return;
  const session = store.currentSessionId;
  const revision = store.chatRevision;
  syncDefaultFields();
  if (!await save()) return;
  remember();
  savedOk.value = true;
  if (session && session === store.currentSessionId && revision === store.chatRevision &&
    !store.chatUnavailable && !store.generating) void store.loadHistory(session);
}
onMounted(reload);
</script>

<template>
  <article v-show="props.show" class="personas" aria-label="面具与角色绑定">
    <p v-if="loading" role="status">正在读取面具…</p>
    <div v-else-if="!loaded && error" role="alert">
      {{ error }} <button class="sv-btn ghost" @click="reload">重新读取</button>
    </div>
    <fieldset v-else :disabled="!loaded || saving">
      <div class="identity">
        <div>
          <h3>我的身份</h3>
          <p>启用后，称呼和角色设定会随对话发给模型。关闭后仍可编辑。</p>
        </div>
        <button class="switch" type="button" role="switch" :aria-checked="draft.enabled" aria-label="启用面具" @click="draft.enabled = !draft.enabled">
          {{ draft.enabled ? '已启用' : '已关闭' }}<i />
        </button>
      </div>

      <label v-if="store.currentCharacterId" class="binding" for="persona-binding">
        <span>与「{{ store.currentCharacterName || '当前角色' }}」对话时</span>
        <select id="persona-binding" class="sv-select" :value="currentCharBinding" @change="changeBinding">
          <option value="">跟随默认面具</option>
          <option v-for="m in maskList" :key="m.id" :value="m.id">{{ m.name.trim() || '未命名面具' }}</option>
        </select>
      </label>
      <p v-else>选择聊天角色后，可以为它单独指定一张面具。</p>

      <div class="collection">
        <div>
          <div class="actions">
            <h3>我的面具</h3>
            <button class="text-action" @click="addMask"><Icon name="plus" :size="16" />新建</button>
          </div>
          <div class="choices">
            <button v-for="m in maskList" :key="m.id" :data-mask-id="m.id" class="choice" :aria-pressed="activeMask?.id === m.id" @click="selectedId = m.id">
              <span class="portrait"><Icon name="venetian-mask" /></span>
              <span class="name">{{ m.name.trim() || '未命名面具' }}
                <small v-if="m.id === draft.default_persona_id">全局默认</small>
                <small v-if="currentCharBinding === m.id">角色专属</small>
              </span>
              <Icon v-if="activeMask?.id === m.id" name="pencil" :size="15" />
            </button>
          </div>
        </div>
        <div v-if="activeMask" class="editor">
          <div class="actions">
            <h3>编辑面具</h3>
            <button v-if="activeMask.id !== draft.default_persona_id" class="text-action" @click="setAsDefault(activeMask.id)">设为默认</button>
            <button class="text-action" @click="duplicateMask">复制</button>
            <button class="text-action remove" data-remove-mask @click="removeMask">{{ maskList.length > 1 ? '删除' : '清空' }}</button>
          </div>
          <label>称呼
            <input id="persona-name" ref="nameInput" v-model="activeMask.name" maxlength="64" class="sv-input" placeholder="希望角色怎么称呼你" />
          </label>
          <label>角色设定
            <textarea v-model="activeMask.description" rows="5" maxlength="4000" class="sv-input" placeholder="身份、性格、与角色的关系…" />
          </label>
          <label>生图外貌词 <small>可选</small>
            <input v-model="activeMask.visual_tags" maxlength="500" class="sv-input" placeholder="主角出现在配图里时，供生图参考" />
          </label>
          <p>选中面具只会打开编辑。没有单独指定面具的角色会使用默认面具。</p>
        </div>
      </div>
    </fieldset>
    <footer v-if="loaded">
      <p v-if="error" class="remove" role="alert">{{ error }}</p>
      <span v-else role="status">{{ savedOk ? '已保存' : dirty ? (store.generating ? '等本次回复结束后再保存' : '修改尚未保存') : '' }}</span>
      <button class="sv-btn primary" data-save-mask :disabled="!dirty || saving || store.generating" @click="onSave">{{ saving ? '保存中…' : '保存面具' }}</button>
    </footer>
  </article>
</template>

<style scoped>
.personas { container:personas / inline-size; font-size:14px; line-height:1.6 }
fieldset { border:0; padding:0; margin:0; min-width:0 }
h3 { margin:0 auto 0 0; font-size:15px; font-weight:650 }
p { margin:4px 0 0; color:var(--sv-ink-dim); font-size:13px }
.identity, .actions, .binding, footer { display:flex; gap:12px; align-items:center; justify-content:space-between }
.actions { flex-wrap:wrap; gap:2px 12px; min-height:40px; margin-bottom:10px }
.binding { flex-wrap:wrap; margin-top:18px }
.binding .sv-select { flex:1 1 16em; min-width:0; max-width:min(100%,360px) }
.collection { display:grid; grid-template-columns:minmax(160px, 31%) 1fr; gap:30px; margin:20px 0; padding-top:16px; border-top:1px solid var(--sv-line) }
.editor, .choices { min-width:0 }
.editor label { display:block; margin:0 0 14px; font-weight:550 }
.editor .sv-input { display:block; margin-top:6px; width:100%; font:inherit; font-weight:400; line-height:1.65 }
.editor textarea { min-height:132px; resize:vertical }
.switch,.text-action,.choice { display:flex; align-items:center; background:none; border:0; cursor:pointer; min-height:38px; font:inherit; gap:5px; color:var(--sv-pink-deep); padding:0 }
.switch { flex:none; gap:10px; color:var(--sv-ink-dim); font-size:13px }
.switch i { display:flex; width:40px; border-radius:24px; padding:3px; background:var(--sv-ink-dim) }
.switch i::after { content:''; width:16px; height:16px; border-radius:50%; background:white }
.switch[aria-checked=true] i { background:var(--sv-pink-deep); justify-content:end }
.remove { color:var(--sv-red) }
.choice { gap:10px; min-height:56px; border-radius:14px; width:100%; padding:9px 12px; text-align:left; color:var(--sv-ink) }
.choice:hover { background:var(--sv-bg) }
.choice[aria-pressed=true] { background:var(--sv-pink-light); color:var(--sv-pink-deep) }
.portrait { display:grid; place-items:center; border-radius:50%; background:var(--sv-surface); width:34px; height:34px; flex:none }
.name { min-width:0; flex:1; font-weight:600; overflow-wrap:anywhere }
small { color:var(--sv-ink-dim); font-size:12px; font-weight:400 }
.choice small { display:block }
footer { position:sticky; bottom:0; padding:12px 0 max(12px, var(--safe-bottom, 0px)); border-top:1px solid var(--sv-line); background:var(--sv-surface); color:var(--sv-ink-dim); font-size:13px }
footer button { flex:none; min-height:42px }
@container personas (max-width:610px) {
  .collection { grid-template-columns:minmax(0,1fr); gap:16px }
  .choices { display:flex; flex-wrap:wrap; max-height:164px; overflow:auto; gap:6px; padding:2px }
  .choice { width:auto; max-width:100%; padding:6px 10px; gap:6px; min-height:42px; background:var(--sv-bg) }
  .choice small { display:inline; margin-left:5px }
  .portrait { display:none }
  .binding .sv-select { max-width:100% }
}
</style>
