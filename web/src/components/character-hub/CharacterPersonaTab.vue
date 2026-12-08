<script setup lang="ts">
// 角色档案中心 · 页签 3「用户设定」：
// 可视化切换当前角色专属用户面具（User Persona）、专属提示词预设与安全渲染偏好
import { computed, onMounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { useUserPersona } from '../../composables/useUserPersona';
import { bindCharacterPreset, listPresets, type PresetLibraryMeta } from '../../api/presets';
import { showToast } from '../../composables/useFeedback';

const props = defineProps<{
  characterId: string;
  isCurrentCharacter: boolean;
}>();

const emit = defineEmits<{
  (e: 'open-persona-settings'): void;
}>();

const store = useAppStore();
const { currentSessionId, renderHtml, currentScriptAuthorized } = storeToRefs(store);
const userPersona = useUserPersona();

const presetList = ref<PresetLibraryMeta[]>([]);
const presetBindings = ref<Record<string, string>>({});
const busyPersona = ref(false);
const busyPreset = ref(false);

const activePersonaId = computed(() =>
  userPersona.config.value.character_bindings?.[props.characterId] ?? '',
);
const defaultPersona = computed(() =>
  userPersona.personas.value.find((p) => p.id === userPersona.config.value.default_persona_id) ?? null,
);
const activePresetId = computed(() => presetBindings.value[props.characterId] ?? '');

async function pickPersona(personaId: string | null): Promise<void> {
  if (busyPersona.value) return;
  busyPersona.value = true;
  try {
    const ok = await userPersona.bindCharacter(props.characterId, personaId);
    if (ok) {
      if (props.isCurrentCharacter && currentSessionId.value) {
        void store.loadHistory(currentSessionId.value);
      }
      const label = personaId
        ? (userPersona.personas.value.find((p) => p.id === personaId)?.name || '专属面具')
        : '跟随全局默认';
      showToast(`已切换角色面具为「${label}」`, 'success');
    }
  } finally {
    busyPersona.value = false;
  }
}

async function pickPreset(presetId: string | null): Promise<void> {
  if (busyPreset.value) return;
  busyPreset.value = true;
  try {
    const res = await bindCharacterPreset(props.characterId, presetId);
    presetBindings.value = res.character_bindings ?? {};
    const label = presetId
      ? (presetList.value.find((p) => p.id === presetId)?.name || '专属预设')
      : '跟随全局预设';
    showToast(`已绑定角色预设「${label}」（不改全局预设）`, 'success');
  } catch (e: unknown) {
    showToast(`绑定预设失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busyPreset.value = false;
  }
}

onMounted(async () => {
  await userPersona.load();
  try {
    const res = await listPresets();
    presetList.value = res.presets ?? [];
    presetBindings.value = res.character_bindings ?? {};
  } catch {
    /* 预设库暂不可达时不影响面具绑定 */
  }
});
</script>

<template>
  <div class="kd-ps-tab">
    <!-- 1. 用户面具绑定 -->
    <section class="kd-ps-sec">
      <div class="kd-ps-head">
        <div>
          <strong class="kd-ps-title">角色专属用户面具（User Persona）</strong>
          <p class="kd-ps-sub">
            {{ userPersona.config.value.enabled ? '为本角色指定专属主角身份，切角自动生效。' : '全局用户面具当前未开启，可前往设置启用并创建面具。' }}
          </p>
        </div>
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="emit('open-persona-settings')">
          管理面具库
        </button>
      </div>

      <div class="kd-ps-list">
        <button
          type="button"
          class="kd-ps-item"
          :class="{ active: !activePersonaId }"
          :disabled="busyPersona"
          @click="pickPersona(null)"
        >
          <div class="kd-ps-item-top">
            <strong>跟随全局默认</strong>
            <span v-if="!activePersonaId" class="kd-ps-check">生效中</span>
          </div>
          <p class="kd-ps-desc">
            {{ defaultPersona ? `当前默认：${defaultPersona.name || '未命名面具'}` : '未指定全局默认面具（称呼将使用「用户」）' }}
          </p>
        </button>

        <button
          v-for="m in userPersona.personas.value"
          :key="m.id"
          type="button"
          class="kd-ps-item"
          :class="{ active: activePersonaId === m.id }"
          :disabled="busyPersona"
          @click="pickPersona(m.id)"
        >
          <div class="kd-ps-item-top">
            <strong>{{ m.name.trim() || '未命名面具' }}</strong>
            <span v-if="activePersonaId === m.id" class="kd-ps-check">已绑定</span>
          </div>
          <p class="kd-ps-desc">{{ m.description.trim() || '无额外外貌或人设说明' }}</p>
        </button>
      </div>
    </section>

    <!-- 2. 角色专属预设 -->
    <section class="kd-ps-sec">
      <div class="kd-ps-head">
        <div>
          <strong class="kd-ps-title">单卡专属提示词预设</strong>
          <p class="kd-ps-sub">仅对当前角色生效，不改动全局默认预设。</p>
        </div>
      </div>

      <div v-if="presetList.length === 0" class="kd-ps-empty">
        预设库暂无可绑定的 ST 预设。
      </div>
      <div v-else class="kd-ps-chip-list">
        <button
          type="button"
          class="kd-ps-chip"
          :class="{ active: !activePresetId }"
          :disabled="busyPreset"
          @click="pickPreset(null)"
        >
          跟随全局预设
        </button>
        <button
          v-for="p in presetList"
          :key="p.id"
          type="button"
          class="kd-ps-chip"
          :class="{ active: activePresetId === p.id }"
          :disabled="busyPreset"
          @click="pickPreset(p.id)"
        >
          {{ p.name }}
        </button>
      </div>
    </section>

    <!-- 3. 角色级渲染与脚本状态（仅当前选中角色可直接切换） -->
    <section v-if="isCurrentCharacter" class="kd-ps-sec kd-ps-prefs">
      <div class="kd-ps-pref-row">
        <div>
          <strong class="kd-ps-title">安全 HTML 渲染</strong>
          <p class="kd-ps-sub">按角色卡记忆，开启后可渲染角色卡状态栏与前端界面。</p>
        </div>
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="store.toggleRenderHtml()">
          {{ renderHtml ? '已开启' : '已关闭' }}
        </button>
      </div>
      <div class="kd-ps-pref-row">
        <div>
          <strong class="kd-ps-title">角色卡 JS 脚本授权</strong>
          <p class="kd-ps-sub">受哈希指纹校验保护，脚本内容变动会自动失效并需重新授权。</p>
        </div>
        <span class="kd-ps-status" :class="{ ok: currentScriptAuthorized }">
          {{ currentScriptAuthorized ? '已授权' : '未授权' }}
        </span>
      </div>
    </section>
  </div>
</template>

<style scoped>
.kd-ps-tab {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}
.kd-ps-sec {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}
.kd-ps-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-ps-title {
  display: block;
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-ps-sub {
  margin: var(--space-1) 0 0;
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
.kd-ps-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-ps-item {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-ps-item:hover {
  border-color: var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-ps-item.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-ps-item-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-sm);
}
.kd-ps-check {
  padding: 0 var(--space-2);
  border-radius: 999px;
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
  font-size: var(--text-2xs);
  line-height: 1.7;
  font-weight: 600;
}
.kd-ps-desc {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.kd-ps-chip-list {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.kd-ps-chip {
  padding: var(--space-1-5) var(--space-3);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard);
}
.kd-ps-chip.active {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
  font-weight: 600;
}
.kd-ps-empty {
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-ps-prefs {
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-ps-pref-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-ps-status {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
  font-weight: 600;
}
.kd-ps-status.ok {
  color: var(--sv-green-deep);
}
</style>
