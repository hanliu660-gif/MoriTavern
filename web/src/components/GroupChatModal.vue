<script setup lang="ts">
// Phase 4.1：多角色群聊创建与管理弹窗（新建群聊 / 群聊列表 / 管理当前群成员与发言策略）。
import { computed, defineAsyncComponent, onMounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { useSlidingIndicator } from '../composables/useSlidingIndicator';
import {
  createGroupChat,
  deleteGroupChat,
  getSessionGroupChat,
  listGroupChats,
  updateGroupChat,
  type GroupChatConfig,
  type GroupChatListItem,
  type GroupGenerationMode,
  type GroupStrategy,
} from '../api/phase4';
import type { CharacterRecord } from '../api';
import { askConfirm, showToast } from '../composables/useFeedback';

const CharacterExtractModal = defineAsyncComponent(
  () => import('./sidebar/CharacterExtractModal.vue'),
);

const store = useAppStore();
const { characters, currentSessionId, currentCharacterId } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
function close(): void {
  store.closeGroupChat();
}
useDialogFocus(modalMask, close);

const activeTab = ref<'create' | 'manage'>('create');
const tabsRef = ref<HTMLElement | null>(null);
const { thumbStyle, hasThumb } = useSlidingIndicator(tabsRef, () => activeTab.value, {
  selector: '.kd-gc-tab.active',
});

const loading = ref(false);
const busy = ref(false);
const groups = ref<GroupChatListItem[]>([]);
const currentGroup = ref<GroupChatConfig | null>(null);

// 新建 / 编辑表单
const groupName = ref('');
const selectedIds = ref<string[]>([]);
const mutedIds = ref<string[]>([]);
const strategy = ref<GroupStrategy>('ensemble');
const generationMode = ref<GroupGenerationMode>('append_disabled');
const greetingSource = ref<'auto' | 'member' | 'custom'>('auto');
const greetingCharId = ref('');
const customGreeting = ref('');
const stagePrompt = ref('');
const mergeWorldbooks = ref(true);
const extractModalOpen = ref(false);
// 转为单人聊：展开内联目标角色选择器（允许保留任意一位群成员）
const convertOpen = ref(false);
const keepCharacterId = ref('');

function onExtractedCharacter(ch: CharacterRecord): void {
  if (!selectedIds.value.includes(ch.id)) {
    selectedIds.value = [...selectedIds.value, ch.id];
  }
}

const canCreate = computed(() => selectedIds.value.length >= 2 && !busy.value);
const selectedCharacters = computed(() =>
  selectedIds.value
    .map((id) => characters.value.find((c) => c.id === id))
    .filter((c): c is NonNullable<typeof c> => Boolean(c)),
);

function charAvatarUrl(avatarPath?: string | null): string | null {
  if (!avatarPath) return null;
  const base = avatarPath.split(/[/\\]/).pop();
  return base ? `/api/avatars/${encodeURIComponent(base)}` : null;
}

function toggleMember(id: string): void {
  if (selectedIds.value.includes(id)) {
    selectedIds.value = selectedIds.value.filter((x) => x !== id);
    mutedIds.value = mutedIds.value.filter((x) => x !== id);
  } else {
    selectedIds.value = [...selectedIds.value, id];
  }
}

function toggleMuted(id: string): void {
  if (mutedIds.value.includes(id)) {
    mutedIds.value = mutedIds.value.filter((x) => x !== id);
  } else {
    mutedIds.value = [...mutedIds.value, id];
  }
}

async function refresh(): Promise<void> {
  loading.value = true;
  try {
    const [list, cur] = await Promise.all([
      listGroupChats(),
      currentSessionId.value ? getSessionGroupChat(currentSessionId.value) : Promise.resolve({ group: null, members: [] }),
    ]);
    groups.value = list;
    currentGroup.value = cur.group;
    if (cur.group) {
      activeTab.value = 'manage';
      groupName.value = cur.group.name;
      selectedIds.value = [...cur.group.member_ids];
      mutedIds.value = [...cur.group.muted_ids];
      strategy.value = cur.group.strategy;
      generationMode.value = cur.group.generation_mode ?? 'append_disabled';
      stagePrompt.value = cur.group.stage_prompt ?? '';
      mergeWorldbooks.value = cur.group.merge_worldbooks ?? true;
      keepCharacterId.value =
        cur.group.member_ids.find((id) => !cur.group?.muted_ids.includes(id)) ??
        cur.group.member_ids[0] ??
        '';
      convertOpen.value = false;
    } else if (selectedIds.value.length === 0) {
      // 默认勾选当前角色（方便快速再挑 1 位组群）
      const seed = currentCharacterId.value
        ? [currentCharacterId.value]
        : characters.value.slice(0, 2).map((c) => c.id);
      selectedIds.value = seed;
      greetingCharId.value = seed[0] ?? '';
    }
  } catch (e: unknown) {
    showToast(`加载群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function onCreateGroup(): Promise<void> {
  if (selectedIds.value.length < 2) {
    showToast('请至少选择 2 位角色卡组成群聊', 'error');
    return;
  }
  busy.value = true;
  try {
    const pickedGreetingChar =
      greetingSource.value === 'member'
        ? greetingCharId.value || selectedIds.value[0]
        : undefined;
    const res = await createGroupChat({
      name: groupName.value.trim(),
      member_ids: selectedIds.value,
      strategy: strategy.value,
      generation_mode: generationMode.value,
      muted_ids: mutedIds.value,
      stage_prompt: stagePrompt.value.trim(),
      merge_worldbooks: mergeWorldbooks.value,
      greeting: greetingSource.value === 'custom' ? customGreeting.value.trim() || undefined : undefined,
      greeting_character_id: pickedGreetingChar,
    });
    await store.selectCharacter(res.session.character_id);
    await store.switchSession(res.session.id);
    window.dispatchEvent(new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: res.session.id } }));
    showToast(`已创建群聊「${res.group.name}」`, 'success');
    store.cancelSettingsReturn();
    window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
    close();
  } catch (e: unknown) {
    showToast(`创建群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onSaveCurrentGroup(): Promise<void> {
  if (!currentSessionId.value) return;
  if (selectedIds.value.length < 2) {
    showToast('群聊至少需要保留 2 位角色', 'error');
    return;
  }
  busy.value = true;
  try {
    await updateGroupChat(currentSessionId.value, {
      name: groupName.value.trim() || '多角色群聊',
      member_ids: selectedIds.value,
      strategy: strategy.value,
      generation_mode: generationMode.value,
      muted_ids: mutedIds.value,
      stage_prompt: stagePrompt.value.trim(),
      merge_worldbooks: mergeWorldbooks.value,
    });
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: currentSessionId.value } }),
    );
    showToast('群聊成员与策略已更新', 'success');
    await refresh();
  } catch (e: unknown) {
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

function openConvertToSingle(): void {
  if (!currentGroup.value) return;
  if (!keepCharacterId.value || !currentGroup.value.member_ids.includes(keepCharacterId.value)) {
    keepCharacterId.value =
      currentGroup.value.member_ids.find((id) => !currentGroup.value?.muted_ids.includes(id)) ??
      currentGroup.value.member_ids[0] ??
      '';
  }
  convertOpen.value = !convertOpen.value;
}

async function onDissolveCurrentGroup(): Promise<void> {
  if (!currentSessionId.value) return;
  const sid = currentSessionId.value;
  const targetCharId = keepCharacterId.value || undefined;
  busy.value = true;
  try {
    const res = await deleteGroupChat(sid, targetCharId);
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: sid } }),
    );
    convertOpen.value = false;
    currentGroup.value = null;
    if (res.character_id && res.character_id !== currentCharacterId.value) {
      await store.selectCharacter(res.character_id);
      await store.switchSession(sid);
    }
    const keptName = characters.value.find((c) => c.id === (res.character_id ?? targetCharId))?.chara_name;
    showToast(
      keptName
        ? `已转为「${keptName}」单人会话（历史记录完整保留）`
        : '已转为单人会话（历史记录完整保留）',
      'success',
    );
    activeTab.value = 'create';
    await refresh();
  } catch (e: unknown) {
    showToast(`操作失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onOpenGroup(g: GroupChatListItem): Promise<void> {
  try {
    if (g.character_id) {
      await store.selectCharacter(g.character_id);
    }
    await store.switchSession(g.session_id);
    window.dispatchEvent(new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: g.session_id } }));
    store.cancelSettingsReturn();
    window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
    close();
  } catch (e: unknown) {
    showToast(`切换群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onDeleteGroupItem(g: GroupChatListItem): Promise<void> {
  const ok = await askConfirm({
    title: '删除群聊',
    message: `确定删除群聊「${g.name}」？该群聊会话与聊天记录将一并删除。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  busy.value = true;
  try {
    const wasActive = currentSessionId.value === g.session_id;
    await deleteGroupChat(g.session_id, undefined, true);
    groups.value = groups.value.filter((x) => x.session_id !== g.session_id);
    if (wasActive) {
      currentGroup.value = null;
      const fallbackCharId = currentCharacterId.value || g.character_id || characters.value[0]?.id;
      if (fallbackCharId) {
        await store.selectCharacter(fallbackCharId);
      }
    }
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: g.session_id } }),
    );
    showToast(`已删除群聊「${g.name}」`, 'success');
  } catch (e: unknown) {
    showToast(`删除群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

onMounted(() => {
  void refresh();
});
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal kd-gc-modal" role="dialog" aria-modal="true" aria-label="多角色群聊">
      <div class="sv-modal-head">
        <h2 class="flex items-center gap-2">
          <span class="sv-supreme pink" /> 多角色群聊
        </h2>
        <nav ref="tabsRef" class="kd-gc-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist">
          <span class="sv-seg-thumb kd-gc-thumb" :style="thumbStyle" aria-hidden="true" />
          <button
            type="button"
            class="kd-gc-tab"
            :class="{ active: activeTab === 'create' }"
            @click="activeTab = 'create'"
          >新建群聊</button>
          <button
            type="button"
            class="kd-gc-tab"
            :class="{ active: activeTab === 'manage' }"
            @click="activeTab = 'manage'"
          >群聊管理（{{ groups.length }}）</button>
        </nav>
        <button type="button" class="sv-btn ghost sv-btn-square" aria-label="关闭" @click="close">✕</button>
      </div>

      <div class="sv-modal-body kd-gc-body">
        <!-- 分页 1：新建多角色群聊 -->
        <template v-if="activeTab === 'create'">
          <p class="sv-note">
            挑选 2 位以上角色卡同场互动（如日常修罗场、茶话会、冒险小队），每条回复自动匹配该角色的头像、署名与专属 TTS 音色。
          </p>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">群聊名称</label>
            <input
              v-model="groupName"
              type="text"
              class="sv-input"
              placeholder="留空自动按成员名生成，如：宿舍午后茶话会"
            />
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">发言策略</label>
            <select v-model="strategy" class="sv-select">
              <option value="ensemble">同屏合写（导演自由调度所有在场角色同屏互动）</option>
              <option value="natural">自然接话（优先响应被点名角色，否则自动避重轮换）</option>
              <option value="round_robin">轮流发言（按成员顺序依次接力）</option>
              <option value="manual">手动点将（由你在群成员条点击指定发言人）</option>
            </select>
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">卡片合并</label>
            <select v-model="generationMode" class="sv-select">
              <option value="append_disabled">合并全部卡片 · 含仅背景卡（推荐，共享世界书且最稳缓存）</option>
              <option value="append">仅合并在场卡片（仅背景/静音卡不注入）</option>
              <option value="swap">单卡切换 · ST Swap（每轮只加载当前发言单卡，最省 Token）</option>
            </select>
          </div>

          <div class="kd-gc-pick-head">
            <strong>选择入群卡片（已选 {{ selectedIds.length }} 张，至少 2 张；世界观卡可点「仅背景」防抢话）</strong>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm kd-gc-extract-btn"
              :disabled="busy || characters.length === 0"
              @click="extractModalOpen = true"
            >从重型卡提取单人</button>
          </div>
          <div class="kd-gc-grid">
            <div
              v-for="c in characters"
              :key="c.id"
              class="kd-gc-char-edit"
              :class="{ selected: selectedIds.includes(c.id) }"
            >
              <button
                type="button"
                class="kd-gc-char kd-gc-char-toggle"
                :class="{ selected: selectedIds.includes(c.id) }"
                @click="toggleMember(c.id)"
              >
                <span class="kd-gc-av">
                  <img v-if="charAvatarUrl(c.avatar_path)" :src="charAvatarUrl(c.avatar_path)!" alt="" />
                  <template v-else>{{ (c.chara_name || c.name).charAt(0) }}</template>
                </span>
                <span class="kd-gc-cname">{{ c.chara_name || c.name }}</span>
                <span v-if="!selectedIds.includes(c.id)" class="kd-gc-check">＋</span>
              </button>
              <button
                v-if="selectedIds.includes(c.id)"
                type="button"
                class="kd-gc-mute-btn"
                :class="{ muted: mutedIds.includes(c.id) }"
                :title="mutedIds.includes(c.id) ? '仅作背景与世界观设定生效，不作为发言人物' : '可参与发言互动，点击切换为仅背景卡'"
                @click="toggleMuted(c.id)"
              >{{ mutedIds.includes(c.id) ? '仅背景' : '在场' }}</button>
            </div>
          </div>

          <div class="kd-gc-stage-box">
            <label class="kd-gc-stage-label" for="kd-gc-stage-create">群聊独立舞台与共同场景（可选，防止被某张重型卡原剧情绑架）</label>
            <textarea
              id="kd-gc-stage-create"
              v-model="stagePrompt"
              rows="2"
              class="sv-textarea"
              placeholder="例如：周末午后的甜品店包厢，大家刚忙完聚在一起闲聊……留空则由对话自然展开"
            />
            <label class="kd-gc-wb-toggle">
              <input v-model="mergeWorldbooks" type="checkbox" />
              <span>合并成员世界书（已自动过滤原卡 MVU 与数值状态栏；混搭重型 RPG 卡时可关闭，仅保留纯人设）</span>
            </label>
          </div>

          <div class="kd-gc-greet">
            <div class="sv-inp-row">
              <label class="sv-inp-tag">开场白来源</label>
              <select v-model="greetingSource" class="sv-select">
                <option value="auto">群聊自动入场提示</option>
                <option value="member">直接选用某张成员卡的开场白</option>
                <option value="custom">自定义群聊开场白</option>
              </select>
            </div>
            <div v-if="greetingSource === 'member' && selectedCharacters.length" class="sv-inp-row">
              <label class="sv-inp-tag">开场角色卡</label>
              <select v-model="greetingCharId" class="sv-select">
                <option v-for="c in selectedCharacters" :key="`gr-${c.id}`" :value="c.id">
                  {{ c.chara_name || c.name }}
                </option>
              </select>
            </div>
            <textarea
              v-if="greetingSource === 'custom'"
              v-model="customGreeting"
              rows="2"
              class="sv-textarea"
              placeholder="例如：午后的社团活动室里，阳光斜斜照在桌面上，几个人同时抬头看向刚推门进来的你……"
            />
          </div>

          <div class="sv-btn-row">
            <button
              type="button"
              class="sv-btn primary sv-btn-fill"
              :disabled="!canCreate"
              @click="onCreateGroup"
            >{{ busy ? '创建中…' : `开启 ${selectedIds.length} 人群聊` }}</button>
          </div>
        </template>

        <!-- 分页 2：当前群设置 + 我的群聊列表 -->
        <template v-else>
          <section v-if="currentGroup" class="kd-gc-card">
            <div class="kd-gc-card-head">
              <strong>当前会话群聊配置</strong>
              <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="openConvertToSingle">
                {{ convertOpen ? '取消转换' : '转为单人聊' }}
              </button>
            </div>
            <div v-if="convertOpen" class="kd-gc-convert-box">
              <span class="sv-note">选择要保留的单角色（历史记录完整保留，并切换会话归属至该角色）：</span>
              <div class="kd-gc-convert-row">
                <select v-model="keepCharacterId" class="sv-select">
                  <option v-for="c in selectedCharacters" :key="`keep-${c.id}`" :value="c.id">
                    {{ c.chara_name || c.name }}
                  </option>
                </select>
                <button type="button" class="sv-btn primary sv-btn-sm" :disabled="busy" @click="onDissolveCurrentGroup">
                  确认转为单人聊
                </button>
              </div>
            </div>
            <div class="sv-inp-row">
              <label class="sv-inp-tag">群名称</label>
              <input v-model="groupName" type="text" class="sv-input" />
            </div>
            <div class="sv-inp-row">
              <label class="sv-inp-tag">发言策略</label>
              <select v-model="strategy" class="sv-select">
                <option value="ensemble">同屏合写（导演自由调度）</option>
                <option value="natural">自然接话</option>
                <option value="round_robin">轮流发言</option>
                <option value="manual">手动点将</option>
              </select>
            </div>
            <div class="sv-inp-row">
              <label class="sv-inp-tag">卡片合并</label>
              <select v-model="generationMode" class="sv-select">
                <option value="append_disabled">合并全部卡片 · 含仅背景卡（推荐）</option>
                <option value="append">仅合并在场卡片</option>
                <option value="swap">单卡切换 · ST Swap</option>
              </select>
            </div>
            <div class="kd-gc-stage-box">
              <label class="kd-gc-stage-label" for="kd-gc-stage-edit">群聊独立舞台（可选）</label>
              <textarea
                id="kd-gc-stage-edit"
                v-model="stagePrompt"
                rows="2"
                class="sv-textarea"
                placeholder="填写共同场景或活动背景，留空则由对话自然推进"
              />
              <label class="kd-gc-wb-toggle">
                <input v-model="mergeWorldbooks" type="checkbox" />
                <span>合并成员世界书（自动过滤原卡 MVU 与数值规则；重型卡跨界混搭可关闭）</span>
              </label>
            </div>
            <div class="kd-gc-pick-head">
              <strong>群成员管理（已选 {{ selectedIds.length }} 张）</strong>
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm kd-gc-extract-btn"
                :disabled="busy || characters.length === 0"
                @click="extractModalOpen = true"
              >从重型卡提取单人</button>
            </div>
            <div class="kd-gc-grid">
              <div
                v-for="c in characters"
                :key="`edit-${c.id}`"
                class="kd-gc-char-edit"
                :class="{ selected: selectedIds.includes(c.id) }"
              >
                <button type="button" class="kd-gc-char-toggle" @click="toggleMember(c.id)">
                  <span class="kd-gc-av">
                    <img v-if="charAvatarUrl(c.avatar_path)" :src="charAvatarUrl(c.avatar_path)!" alt="" />
                    <template v-else>{{ (c.chara_name || c.name).charAt(0) }}</template>
                  </span>
                  <span class="kd-gc-cname">{{ c.chara_name || c.name }}</span>
                </button>
                <button
                  v-if="selectedIds.includes(c.id)"
                  type="button"
                  class="kd-gc-mute-btn"
                  :class="{ muted: mutedIds.includes(c.id) }"
                  :title="mutedIds.includes(c.id) ? '仅作背景与世界观设定生效，不作为发言人物' : '可参与发言互动，点击切换为仅背景卡'"
                  @click="toggleMuted(c.id)"
                >{{ mutedIds.includes(c.id) ? '仅背景' : '在场' }}</button>
              </div>
            </div>
            <div class="sv-btn-row">
              <button
                type="button"
                class="sv-btn primary sv-btn-sm"
                :disabled="busy || selectedIds.length < 2"
                @click="onSaveCurrentGroup"
              >保存群设置</button>
            </div>
          </section>

          <section class="kd-gc-card">
            <div class="kd-gc-card-head">
              <strong>已有群聊（{{ groups.length }}）</strong>
            </div>
            <div v-if="loading" class="sv-note">加载中…</div>
            <div v-else-if="groups.length === 0" class="sv-note">
              还没有创建过群聊，切到「新建群聊」挑 2 位以上角色卡即可开始！
            </div>
            <div v-else class="kd-gc-list">
              <div
                v-for="g in groups"
                :key="g.session_id"
                class="kd-gc-row-wrap"
              >
                <button
                  type="button"
                  class="kd-gc-row"
                  @click="onOpenGroup(g)"
                >
                  <div class="kd-gc-row-info">
                    <strong>{{ g.name }}</strong>
                    <span class="sv-note">
                      {{ g.members.map((m) => m.chara_name).join(' · ') }}
                    </span>
                  </div>
                  <span class="kd-gc-enter">进入 →</span>
                </button>
                <button
                  type="button"
                  class="sv-btn ghost sv-btn-sm kd-gc-del-btn"
                  :disabled="busy"
                  :title="`删除群聊「${g.name}」`"
                  @click="onDeleteGroupItem(g)"
                >删除</button>
              </div>
            </div>
          </section>
        </template>
      </div>
    </div>
    <CharacterExtractModal
      v-if="extractModalOpen"
      :character="null"
      @close="extractModalOpen = false"
      @extracted="onExtractedCharacter"
    />
  </div>
</template>

<style scoped>
.kd-gc-modal {
  width: min(760px, calc(100vw - 40px));
  max-height: min(86vh, 720px);
}
@media (max-width: 767px) {
  .kd-gc-modal {
    width: 100%;
    height: 100%;
    max-height: none;
    border-radius: 0;
  }
}
.kd-gc-tabs {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  margin-left: auto;
  margin-right: var(--space-2);
}
.kd-gc-thumb {
  border-radius: 999px;
  background: var(--sv-pink-deep);
}
.kd-gc-tab {
  position: relative;
  z-index: 1;
  padding: var(--space-1) var(--space-2-5);
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
}
.kd-gc-tab.active {
  color: var(--sv-accent-fg);
}
.kd-gc-tabs:not(.has-thumb) .kd-gc-tab.active {
  background: var(--sv-pink-deep);
}
.kd-gc-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-width: 0;
}
.kd-gc-body .sv-input,
.kd-gc-body .sv-select {
  width: 100%;
  min-width: 0;
  max-width: 100%;
  box-sizing: border-box;
}
.kd-gc-pick-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink);
}
.kd-gc-extract-btn {
  flex-shrink: 0;
}
.kd-gc-stage-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-gc-stage-label {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink);
}
.kd-gc-wb-toggle {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.45;
  cursor: pointer;
}
.kd-gc-wb-toggle input {
  margin-top: calc(var(--space-1) / 2);
  flex-shrink: 0;
}
.kd-gc-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(156px, 1fr));
  gap: var(--space-2);
}
.kd-gc-char,
.kd-gc-char-edit {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-1-5) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-gc-char.selected,
.kd-gc-char-edit.selected {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-gc-char-toggle {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
  text-align: left;
}
.kd-gc-av {
  width: 28px;
  height: 28px;
  border-radius: 50%;
  overflow: hidden;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-xs);
  font-weight: 700;
}
.kd-gc-av img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.kd-gc-cname {
  flex: 1;
  min-width: 0;
  font-size: var(--text-xs);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: left;
}
.kd-gc-check {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-pink-deep);
}
.kd-gc-mute-btn {
  padding: calc(var(--space-1) / 2) var(--space-1-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-gc-mute-btn.muted {
  color: var(--sv-red);
  border-color: var(--sv-red);
}
.kd-gc-greet {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-gc-convert-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: var(--sv-surface);
}
.kd-gc-convert-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.kd-gc-convert-row .sv-select {
  flex: 1;
  min-width: 0;
}
.kd-gc-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-gc-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-xs);
}
.kd-gc-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-gc-row-wrap {
  display: flex;
  align-items: stretch;
  gap: var(--space-1-5);
}
.kd-gc-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  flex: 1;
  min-width: 0;
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.kd-gc-del-btn {
  flex-shrink: 0;
  color: var(--sv-red);
  border-color: var(--sv-line);
}
.kd-gc-del-btn:hover {
  border-color: var(--sv-red);
}
.kd-gc-row:hover {
  border-color: var(--sv-pink-deep);
}
.kd-gc-row-info {
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
  min-width: 0;
}
.kd-gc-row-info strong {
  font-size: var(--text-xs);
}
.kd-gc-enter {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-pink-deep);
  flex-shrink: 0;
}
@media (max-width: 767px) {
  .kd-gc-modal .sv-modal-head {
    flex-wrap: wrap;
    row-gap: var(--space-2);
  }
  .kd-gc-tabs {
    order: 3;
    width: 100%;
    margin-left: 0;
    margin-right: 0;
  }
  .kd-gc-tab {
    flex: 1;
    min-height: 36px;
    text-align: center;
  }
  .kd-gc-body .sv-inp-row {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-1);
  }
  .kd-gc-body .sv-inp-row > .sv-inp-tag {
    flex: 0 0 auto;
    width: auto;
  }
  .kd-gc-body .sv-inp-row > .sv-input,
  .kd-gc-body .sv-inp-row > .sv-select {
    flex: 0 0 auto;
    width: 100%;
    min-width: 0;
    max-width: 100%;
    box-sizing: border-box;
  }
  .kd-gc-grid {
    grid-template-columns: 1fr;
  }
  .kd-gc-char,
  .kd-gc-char-edit,
  .kd-gc-row,
  .kd-gc-extract-btn {
    min-height: 44px;
  }
  .kd-gc-convert-row {
    flex-direction: column;
    align-items: stretch;
  }
  .kd-gc-convert-row .sv-select {
    flex: 0 0 auto;
  }
}
</style>
