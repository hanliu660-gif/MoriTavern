<script setup lang="ts">
// 通用「从重型/多角色卡提取单人角色」弹窗：
// 零开销扫描源卡内嵌世界书的人物候选，调用副 API 或当前模型蒸馏出一张干净、无单卡 MVU/数值绑定的独立 ST V2 单人卡。
import { computed, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { showToast } from '../../composables/useFeedback';
import {
  extractSingleCharacter,
  getCharacterExtractCandidates,
  type CharacterRecord,
  type ExtractCandidate,
} from '../../api';

const props = defineProps<{
  character?: CharacterRecord | null;
}>();
const emit = defineEmits<{
  close: [];
  extracted: [character: CharacterRecord];
}>();

const store = useAppStore();
const { characters } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
function close(): void {
  if (extracting.value) return;
  emit('close');
}
useDialogFocus(modalMask, close);

const sourceId = ref<string>(props.character?.id ?? characters.value[0]?.id ?? '');
const scanning = ref(false);
const extracting = ref(false);
const candidates = ref<ExtractCandidate[]>([]);
const targetName = ref('');
const inheritAvatar = ref(true);
const errorMsg = ref('');

const currentSource = computed(
  () => props.character ?? characters.value.find((c) => c.id === sourceId.value) ?? null,
);
const canSubmit = computed(
  () => Boolean(sourceId.value) && targetName.value.trim().length > 0 && !extracting.value,
);

async function scanCandidates(cid: string): Promise<void> {
  if (!cid) {
    candidates.value = [];
    return;
  }
  scanning.value = true;
  errorMsg.value = '';
  try {
    const res = await getCharacterExtractCandidates(cid);
    candidates.value = res.candidates;
  } catch (e: unknown) {
    candidates.value = [];
    errorMsg.value = `扫描候选人物失败：${e instanceof Error ? e.message : String(e)}`;
  } finally {
    scanning.value = false;
  }
}

function pickCandidate(c: ExtractCandidate): void {
  targetName.value = c.name;
}

async function onExtract(): Promise<void> {
  const name = targetName.value.trim();
  if (!sourceId.value || !name || extracting.value) return;
  extracting.value = true;
  errorMsg.value = '';
  try {
    const res = await extractSingleCharacter(sourceId.value, {
      target_name: name,
      inherit_avatar: inheritAvatar.value,
    });
    await store.loadCharacters();
    showToast(`已提取独立单人角色「${res.character.chara_name}」`, 'success');
    emit('extracted', res.character);
    emit('close');
  } catch (e: unknown) {
    errorMsg.value = e instanceof Error ? e.message : String(e);
    showToast(`提取失败：${errorMsg.value}`, 'error');
  } finally {
    extracting.value = false;
  }
}

watch(
  () => props.character?.id,
  (id) => {
    if (id && id !== sourceId.value) {
      sourceId.value = id;
    }
  },
);

watch(sourceId, (cid) => {
  targetName.value = '';
  void scanCandidates(cid);
});

onMounted(() => {
  if (sourceId.value) {
    void scanCandidates(sourceId.value);
  }
});
</script>

<template>
  <Teleport to="body">
    <div ref="modalMask" class="sv-modal-mask" @click.self="close">
      <div class="sv-modal kd-ex-modal" role="dialog" aria-modal="true" aria-label="从角色卡提取单人角色">
        <div class="sv-modal-head">
          <h2 class="flex items-center gap-2">
            <span class="sv-supreme blue" /> 提取单人角色
          </h2>
          <button
            type="button"
            class="sv-btn ghost sv-btn-square"
            aria-label="关闭"
            :disabled="extracting"
            @click="close"
          >✕</button>
        </div>

        <div class="sv-modal-body kd-ex-body">
          <p class="sv-note">
            从多角色或重型 RPG 卡中拆出一位干净独立的单人角色卡，自动剔除原卡数值系统、状态栏与单线剧情锁，便于单聊或跨卡群聊。
          </p>

          <div class="kd-ex-field">
            <label class="kd-ex-label" for="kd-ex-source">来源角色卡</label>
            <select
              v-if="!props.character"
              id="kd-ex-source"
              v-model="sourceId"
              class="sv-select"
              :disabled="extracting"
            >
              <option v-for="c in characters" :key="c.id" :value="c.id">
                {{ c.chara_name || c.name }}
              </option>
            </select>
            <div v-else class="kd-ex-source-pill">
              {{ currentSource?.chara_name || currentSource?.name }}
            </div>
          </div>

          <div class="kd-ex-field">
            <div class="kd-ex-label-row">
              <span class="kd-ex-label">已扫描到的卡内人物</span>
              <span v-if="scanning" class="sv-note">扫描中…</span>
              <span v-else class="sv-note">{{ candidates.length }} 位候选</span>
            </div>

            <div v-if="!scanning && candidates.length > 0" class="kd-ex-chips">
              <button
                v-for="cand in candidates"
                :key="cand.name"
                type="button"
                class="kd-ex-chip"
                :class="{ active: targetName.trim() === cand.name }"
                :disabled="extracting"
                @click="pickCandidate(cand)"
              >
                <span class="kd-ex-chip-top">
                  <strong>{{ cand.name }}</strong>
                  <span class="kd-ex-chip-meta">{{ cand.source_entries }} 条</span>
                </span>
                <span v-if="cand.preview" class="kd-ex-chip-prev">{{ cand.preview }}</span>
              </button>
            </div>
            <p v-else-if="!scanning" class="sv-note">
              未在内嵌世界书扫描到独立人物条目，可直接输入你想提取的人物名称。
            </p>
          </div>

          <div class="kd-ex-field">
            <label class="kd-ex-label" for="kd-ex-name">目标角色名称</label>
            <input
              id="kd-ex-name"
              v-model="targetName"
              type="text"
              class="sv-input"
              maxlength="24"
              placeholder="点选上方人物，或手动输入角色名（如：星宫澪）"
              :disabled="extracting"
            />
          </div>

          <label class="kd-ex-check">
            <input v-model="inheritAvatar" type="checkbox" :disabled="extracting" />
            <span>继承原卡头像（创建后可在角色列表继续编辑提示词）</span>
          </label>

          <p v-if="errorMsg" class="kd-ex-err">{{ errorMsg }}</p>

          <div class="kd-ex-actions">
            <button type="button" class="sv-btn ghost" :disabled="extracting" @click="close">
              取消
            </button>
            <button
              type="button"
              class="sv-btn primary kd-ex-submit"
              :disabled="!canSubmit"
              @click="onExtract"
            >
              {{ extracting ? '正在蒸馏生成单人卡…' : '提取为独立单人卡' }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.kd-ex-modal {
  width: min(600px, calc(100vw - 32px));
  max-height: min(86vh, 680px);
}
.kd-ex-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-ex-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-ex-label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-ex-label {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink);
}
.kd-ex-source-pill {
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink);
}
.kd-ex-chips {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
  gap: var(--space-2);
  max-height: 220px;
  overflow-y: auto;
}
.kd-ex-chip {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-ex-chip:hover,
.kd-ex-chip.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-ex-chip-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-1);
  font-size: var(--text-xs);
}
.kd-ex-chip-meta {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  flex-shrink: 0;
}
.kd-ex-chip-prev {
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
  line-height: 1.4;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.kd-ex-check {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.kd-ex-err {
  margin: 0;
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-red);
  color: var(--sv-red);
  font-size: var(--text-xs);
}
.kd-ex-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2);
}
.kd-ex-submit {
  min-width: 148px;
}
@media (max-width: 767px) {
  .kd-ex-modal {
    width: 100%;
    height: 100%;
    max-height: none;
    border-radius: 0;
  }
  .kd-ex-chips {
    grid-template-columns: 1fr;
    max-height: 240px;
  }
  .kd-ex-chip,
  .kd-ex-actions button {
    min-height: 44px;
  }
  .kd-ex-actions {
    flex-direction: column-reverse;
    align-items: stretch;
  }
}
</style>
