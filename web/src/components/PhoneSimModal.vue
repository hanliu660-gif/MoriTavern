<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
import { useReaderMode } from './reader/readerMode';
// Phase 4.2：剧情联动小手机（朋友圈互动 / 角色内心日记 / 番外小剧场）。
// 独立可开关、副 API 驱动、按会话隔离存储，绝不污染主聊天历史。
import { onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { useSlidingIndicator } from '../composables/useSlidingIndicator';
import { getSettings } from '../api/settings';
import {
  commentPhoneMomentWithMeta,
  deletePhoneItem,
  generatePhoneDiary,
  generatePhoneMoment,
  generatePhoneTheater,
  getSessionGroupChat,
  getSessionPhoneData,
  savePhoneSimConfig,
  togglePhoneMomentLike,
  type GroupMemberView,
  type PhoneSimConfig,
  type SessionPhoneData,
} from '../api/phase4';
import { showToast } from '../composables/useFeedback';

const store = useAppStore();
const { currentSessionId } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
function close(): void {
  store.closePhoneSim();
}
useDialogFocus(modalMask, close);

const activeTab = ref<'moments' | 'diary' | 'theater'>('moments');
const tabsRef = ref<HTMLElement | null>(null);
const { thumbStyle, hasThumb } = useSlidingIndicator(tabsRef, () => activeTab.value, {
  selector: '.kd-ph-tab.active',
});

const loading = ref(false);
const busy = ref(false);
const showConfig = ref(false);

const cfg = ref<PhoneSimConfig>({
  enabled: false,
  connection_id: '',
  model_override: '',
  inject_moments_into_chat: false,
});
const data = ref<SessionPhoneData>({ moments: [], diaries: [], theaters: [] });
const groupMembers = ref<GroupMemberView[]>([]);
const pickedCharId = ref('');
const connections = ref<Array<{ id: string; name: string; model: string }>>([]);

const commentDrafts = ref<Record<string, string>>({});
const replyingMomentId = ref('');
const theaterTheme = ref('雨夜独处');
const THEATER_PRESETS = ['雨夜独处', '醋意小插曲', '现代校园 AU', '幕后花絮', '温柔日常'];

async function loadAll(): Promise<void> {
  if (!currentSessionId.value) return;
  loading.value = true;
  try {
    const [res, grp] = await Promise.all([
      getSessionPhoneData(currentSessionId.value),
      getSessionGroupChat(currentSessionId.value).catch(() => ({ group: null, members: [] })),
    ]);
    cfg.value = { ...res.config };
    data.value = res.data;
    groupMembers.value = grp.members ?? [];
  } catch (e: unknown) {
    showToast(`加载小手机失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function onSaveConfig(): Promise<void> {
  busy.value = true;
  try {
    cfg.value = await savePhoneSimConfig({ ...cfg.value });
    showToast('小手机副 API 与联动设置已保存', 'success');
  } catch (e: unknown) {
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function ensureEnabled(): Promise<void> {
  if (!cfg.value.enabled) {
    cfg.value.enabled = true;
    await savePhoneSimConfig({ ...cfg.value }).catch(() => {});
  }
}

async function onGenerateMoment(): Promise<void> {
  if (!currentSessionId.value) return;
  busy.value = true;
  try {
    await ensureEnabled();
    data.value = await generatePhoneMoment(currentSessionId.value, pickedCharId.value || undefined);
    showToast('已刷出一条新朋友圈动态', 'success');
  } catch (e: unknown) {
    showToast(`生成朋友圈失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onToggleLike(momentId: string): Promise<void> {
  if (!currentSessionId.value) return;
  try {
    data.value = await togglePhoneMomentLike(currentSessionId.value, momentId);
  } catch (e: unknown) {
    showToast(`点赞失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onSendComment(momentId: string): Promise<void> {
  if (!currentSessionId.value) return;
  const text = (commentDrafts.value[momentId] ?? '').trim();
  if (!text) return;
  busy.value = true;
  replyingMomentId.value = momentId;
  try {
    const res = await commentPhoneMomentWithMeta(currentSessionId.value, momentId, text);
    data.value = res.data;
    commentDrafts.value = { ...commentDrafts.value, [momentId]: '' };
    if (res.replyError) {
      showToast(`评论已发送，但角色回复失败：${res.replyError}`, 'error');
    }
  } catch (e: unknown) {
    showToast(`评论失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
    replyingMomentId.value = '';
  }
}

async function onGenerateDiary(): Promise<void> {
  if (!currentSessionId.value) return;
  busy.value = true;
  try {
    await ensureEnabled();
    data.value = await generatePhoneDiary(currentSessionId.value, pickedCharId.value || undefined);
    showToast('已偷看到一条新的内心日记', 'success');
  } catch (e: unknown) {
    showToast(`生成日记失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onGenerateTheater(): Promise<void> {
  if (!currentSessionId.value) return;
  busy.value = true;
  try {
    await ensureEnabled();
    data.value = await generatePhoneTheater(
      currentSessionId.value,
      theaterTheme.value.trim() || '雨夜独处',
      pickedCharId.value || undefined,
    );
    showToast('已生成一篇番外小剧场', 'success');
  } catch (e: unknown) {
    showToast(`生成小剧场失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onDeleteItem(kind: 'moment' | 'diary' | 'theater', id: string): Promise<void> {
  if (!currentSessionId.value) return;
  try {
    data.value = await deletePhoneItem(currentSessionId.value, kind, id);
  } catch (e: unknown) {
    showToast(`删除失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

function fmtTime(iso: string): string {
  if (!iso) return '';
  const d = new Date(iso);
  return Number.isNaN(d.getTime())
    ? ''
    : d.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false });
}

watch(currentSessionId, () => {
  void loadAll();
});

onMounted(() => {
  void loadAll();
  void getSettings()
    .then((s) => {
      connections.value = (s.connections ?? []).map((c) => ({
        id: c.id,
        name: c.name || c.id,
        model: c.model || '',
      }));
    })
    .catch(() => {});
});

const reading = useReaderMode();
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal kd-ph-modal" role="dialog" aria-modal="true" aria-label="剧情联动小手机">
      <!-- 顶部栏 -->
      <ToolWindowHead v-if="reading" title="剧情小手机" icon="smartphone" @close="close" />
      <header class="kd-ph-head">
        <div class="kd-ph-title-row">
          <span v-if="!reading" class="kd-ph-title">
            <span class="sv-supreme pink" />
            <strong>剧情小手机</strong>
          </span>
          <span class="kd-ph-badge">{{ cfg.inject_moments_into_chat ? '已联动主线' : '独立沙盒' }}</span>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm kd-ph-cfg-btn"
            @click="showConfig = !showConfig"
          >{{ showConfig ? '收起设置' : '副 API 与联动' }}</button>
          <button v-if="!reading" type="button" class="sv-btn ghost sv-btn-square" aria-label="关闭" @click="close">✕</button>
        </div>

        <nav ref="tabsRef" class="kd-ph-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist">
          <span class="sv-seg-thumb kd-ph-thumb" :style="thumbStyle" aria-hidden="true" />
          <button
            type="button"
            class="kd-ph-tab"
            :class="{ active: activeTab === 'moments' }"
            @click="activeTab = 'moments'"
          >朋友圈（{{ data.moments.length }}）</button>
          <button
            type="button"
            class="kd-ph-tab"
            :class="{ active: activeTab === 'diary' }"
            @click="activeTab = 'diary'"
          >内心日记（{{ data.diaries.length }}）</button>
          <button
            type="button"
            class="kd-ph-tab"
            :class="{ active: activeTab === 'theater' }"
            @click="activeTab = 'theater'"
          >小剧场（{{ data.theaters.length }}）</button>
        </nav>
      </header>

      <div class="kd-ph-body">
        <!-- 折叠设置抽屉 -->
        <section v-if="showConfig" class="kd-ph-card kd-ph-cfg">
          <div class="sv-inp-row">
            <label class="sv-inp-tag">副 API 连接</label>
            <select v-model="cfg.connection_id" class="sv-select">
              <option value="">跟随当前主连接</option>
              <option v-for="c in connections" :key="c.id" :value="c.id">
                {{ c.name }}（{{ c.model || '未填模型' }}）
              </option>
            </select>
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">副模型覆盖</label>
            <input
              v-model="cfg.model_override"
              type="text"
              class="sv-input"
              placeholder="留空用所选连接默认模型（推荐 Flash 等快模型）"
            />
          </div>
          <label class="kd-ph-check">
            <input v-model="cfg.enabled" type="checkbox" />
            <span>启用剧情小手机模块</span>
          </label>
          <label class="kd-ph-check">
            <input v-model="cfg.inject_moments_into_chat" type="checkbox" />
            <span>将最新 2 条朋友圈与你的评论轻量回灌到主线上下文（角色会记得你的点赞和留言）</span>
          </label>
          <div class="sv-btn-row">
            <button type="button" class="sv-btn primary sv-btn-sm" :disabled="busy" @click="onSaveConfig">
              保存设置
            </button>
          </div>
        </section>

        <div v-if="!currentSessionId" class="kd-ph-empty">
          请先打开一个角色会话。独立使用时，朋友圈不会带入主线聊天。
        </div>

        <section v-else-if="!cfg.enabled && !showConfig" class="kd-ph-card kd-ph-welcome">
          <strong>开启剧情联动小手机</strong>
          <p class="sv-note">
            独立沙盒存放角色朋友圈、内心日记与番外小剧场，默认不污染主聊天记录，并自动继承你在「连接配置」中设定的全局默认副 API。
          </p>
          <label class="kd-ph-check">
            <input v-model="cfg.inject_moments_into_chat" type="checkbox" />
            <span>顺便把最新 2 条朋友圈与评论轻量回灌主线（角色会记得你的点赞和留言）</span>
          </label>
          <button
            type="button"
            class="sv-btn primary sv-btn-fill"
            :disabled="busy || loading"
            @click="cfg.enabled = true; onSaveConfig()"
          >{{ busy ? '开启中…' : '一键开启剧情小手机' }}</button>
        </section>

        <template v-else>
          <!-- 群聊角色切换器 -->
          <div v-if="groupMembers.length > 1" class="kd-ph-char-pick">
            <span class="sv-note">指定视角角色：</span>
            <select v-model="pickedCharId" class="sv-select">
              <option value="">默认主角</option>
              <option v-for="m in groupMembers" :key="m.id" :value="m.id">{{ m.chara_name }}</option>
            </select>
          </div>

          <!-- Tab 1: 朋友圈 -->
          <template v-if="activeTab === 'moments'">
            <button
              type="button"
              class="sv-btn primary sv-btn-fill"
              :disabled="busy || loading"
              @click="onGenerateMoment"
            >{{ busy ? '刷动态中…' : '✨ 刷一条剧情朋友圈' }}</button>

            <div v-if="data.moments.length === 0" class="kd-ph-empty">
              朋友圈空空如也，点上方按钮看看角色此刻会发什么动态吧。
            </div>

            <article v-for="m in data.moments" :key="m.id" class="kd-ph-card">
              <div class="kd-ph-m-head">
                <span class="kd-ph-av">
                  <img v-if="m.author_avatar" :src="`/api/avatars/${encodeURIComponent(m.author_avatar)}`" alt="" />
                  <template v-else>{{ m.author_name.charAt(0) }}</template>
                </span>
                <div class="kd-ph-m-meta">
                  <strong>{{ m.author_name }}</strong>
                  <span class="sv-note">
                    {{ fmtTime(m.created_at) }}
                    <template v-if="m.location"> · {{ m.location }}</template>
                  </span>
                </div>
                <span v-if="m.mood" class="kd-ph-mood">{{ m.mood }}</span>
                <button type="button" class="kd-ph-del" title="删除" @click="onDeleteItem('moment', m.id)">✕</button>
              </div>
              <p class="kd-ph-text">{{ m.content }}</p>
              <div class="kd-ph-m-actions">
                <button
                  type="button"
                  class="kd-ph-like-btn"
                  :class="{ liked: m.liked_by_user }"
                  @click="onToggleLike(m.id)"
                >{{ m.liked_by_user ? '❤️ 已赞' : '🤍 赞' }}</button>
                <span v-if="m.likes.length > 0" class="sv-note">
                  ♡ {{ m.likes.join('、') }}
                </span>
              </div>
              <div v-if="m.comments.length > 0" class="kd-ph-comments">
                <div v-for="c in m.comments" :key="c.id" class="kd-ph-comment">
                  <b>{{ c.author }}：</b><span>{{ c.content }}</span>
                </div>
              </div>
              <div class="kd-ph-c-row">
                <input
                  v-model="commentDrafts[m.id]"
                  type="text"
                  class="sv-input"
                  placeholder="留一句评论，角色会立刻回复你…"
                  @keydown.enter="onSendComment(m.id)"
                />
                <button
                  type="button"
                  class="sv-btn ghost sv-btn-sm"
                  :disabled="busy || !(commentDrafts[m.id] || '').trim()"
                  @click="onSendComment(m.id)"
                >{{ replyingMomentId === m.id ? '回复中…' : '发送' }}</button>
              </div>
            </article>
          </template>

          <!-- Tab 2: 角色内心日记 -->
          <template v-else-if="activeTab === 'diary'">
            <button
              type="button"
              class="sv-btn primary sv-btn-fill"
              :disabled="busy || loading"
              @click="onGenerateDiary"
            >{{ busy ? '偷看心声中…' : '📝 偷看此刻内心日记' }}</button>

            <div v-if="data.diaries.length === 0" class="kd-ph-empty">
              还没翻开角色的私密备忘录，点击上方按钮偷看 TA 没说出口的真实想法。
            </div>

            <article v-for="d in data.diaries" :key="d.id" class="kd-ph-card kd-ph-diary">
              <div class="kd-ph-m-head">
                <div class="kd-ph-m-meta">
                  <strong>{{ d.title }}</strong>
                  <span class="sv-note">{{ d.author_name }} · {{ fmtTime(d.created_at) }}</span>
                </div>
                <span v-if="d.mood" class="kd-ph-mood">{{ d.mood }}</span>
                <button type="button" class="kd-ph-del" title="删除" @click="onDeleteItem('diary', d.id)">✕</button>
              </div>
              <p class="kd-ph-text">{{ d.content }}</p>
            </article>
          </template>

          <!-- Tab 3: 小剧场番外 -->
          <template v-else>
            <div class="kd-ph-themes">
              <button
                v-for="t in THEATER_PRESETS"
                :key="t"
                type="button"
                class="kd-ph-chip"
                :class="{ active: theaterTheme === t }"
                @click="theaterTheme = t"
              >{{ t }}</button>
            </div>
            <div class="kd-ph-c-row">
              <input
                v-model="theaterTheme"
                type="text"
                class="sv-input"
                placeholder="输入任意番外主题，如：停电夜的烛光晚餐"
              />
              <button
                type="button"
                class="sv-btn primary sv-btn-sm"
                :disabled="busy || loading"
                @click="onGenerateTheater"
              >{{ busy ? '创作中…' : '🎬 生成番外' }}</button>
            </div>

            <div v-if="data.theaters.length === 0" class="kd-ph-empty">
              选一个主题或自定义脑洞，生成不破坏主线的独立番外小剧场。
            </div>

            <article v-for="th in data.theaters" :key="th.id" class="kd-ph-card">
              <div class="kd-ph-m-head">
                <div class="kd-ph-m-meta">
                  <strong>{{ th.title }}</strong>
                  <span class="sv-note">主题：{{ th.theme }} · {{ fmtTime(th.created_at) }}</span>
                </div>
                <button type="button" class="kd-ph-del" title="删除" @click="onDeleteItem('theater', th.id)">✕</button>
              </div>
              <p class="kd-ph-text">{{ th.content }}</p>
            </article>
          </template>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-ph-modal {
  width: min(520px, calc(100vw - 32px));
  height: min(86vh, 780px);
  display: flex;
  flex-direction: column;
  padding: 0;
  overflow: hidden;
}
@media (max-width: 767px) {
  .kd-ph-modal {
    width: 100%;
    height: 100%;
    max-height: none;
    border-radius: 0;
  }
}
.kd-ph-head {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3) var(--space-3-5);
  border-bottom: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.kd-ph-title-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-sm);
}
.kd-ph-title {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
}
.kd-ph-badge {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
}
.kd-ph-cfg-btn {
  margin-left: auto;
}
.kd-ph-tabs {
  position: relative;
  display: flex;
  padding: calc(var(--space-1) / 2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
}
.kd-ph-thumb {
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-pink-deep);
}
.kd-ph-tab {
  position: relative;
  z-index: 1;
  flex: 1;
  padding: var(--space-1-5) var(--space-2);
  border: 0;
  border-radius: calc(var(--radius) * 0.7);
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
}
.kd-ph-tab.active {
  color: var(--sv-accent-fg);
}
.kd-ph-tabs:not(.has-thumb) .kd-ph-tab.active {
  background: var(--sv-pink-deep);
}
.kd-ph-body {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-3-5);
  background: var(--sv-bg);
}
.kd-ph-body .sv-btn-fill {
  flex: 0 0 auto;
  width: 100%;
}
@media (max-width: 767px) {
  .kd-ph-body {
    padding-bottom: calc(var(--space-4) + var(--safe-bottom));
  }
}
.kd-ph-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-ph-diary {
  border-left: 3px solid var(--sv-pink-deep);
}
.kd-ph-m-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.kd-ph-av {
  width: 34px;
  height: 34px;
  border-radius: 50%;
  overflow: hidden;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-ph-av img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.kd-ph-m-meta {
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
  flex: 1;
  min-width: 0;
  font-size: var(--text-xs);
}
.kd-ph-mood {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
}
.kd-ph-del {
  border: 0;
  background: transparent;
  color: var(--sv-ink-faint);
  cursor: pointer;
  padding: var(--space-1);
}
.kd-ph-del:hover {
  color: var(--sv-red);
}
.kd-ph-text {
  margin: 0;
  font-size: var(--text-xs);
  line-height: 1.75;
  color: var(--sv-ink);
  white-space: pre-wrap;
}
.kd-ph-m-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.kd-ph-like-btn {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-ph-like-btn.liked {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-ph-comments {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-2);
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-bg);
  font-size: var(--text-2xs);
  line-height: 1.5;
}
.kd-ph-comment b {
  color: var(--sv-pink-deep);
}
.kd-ph-c-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.kd-ph-c-row .sv-input {
  flex: 1;
  min-width: 0;
}
.kd-ph-themes {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.kd-ph-chip {
  padding: calc(var(--space-1) / 2) var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-ph-chip.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-ph-char-pick {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.kd-ph-char-pick .sv-select {
  flex: 1;
}
.kd-ph-check {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.kd-ph-empty {
  padding: var(--space-4);
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
</style>
