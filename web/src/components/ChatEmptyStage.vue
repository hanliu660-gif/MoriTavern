<script setup lang="ts">
// 角色扮演空态首屏（MoriTavern 实体欢迎卡 + 三联状态仪表台 + 角色快捷索引）：
// 替代原留白发空的两栏极简空态，去除构成主义黑方块残影，让首屏既有沉浸封面感又自带实用状态仪。
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import type { CharacterRecord } from '../api';

const store = useAppStore();
const {
  characters,
  currentCharacterId,
  currentCharacter,
  currentCharacterName,
  sessions,
  model,
  connStatus,
  htmlRenderDepth,
  notifyOnBackgroundReply,
} = storeToRefs(store);

const connectionLabel = computed(() => {
  switch (connStatus.value) {
    case 'ok':
      return '已连接';
    case 'fail':
      return '未连接';
    default:
      return '检测中';
  }
});

const quickStartCharacters = computed<CharacterRecord[]>(() => {
  const cur = currentCharacter.value;
  const list = characters.value;
  if (!cur) return list.slice(0, 4);
  const rest = list.filter((c) => c.id !== cur.id);
  return [cur, ...rest].slice(0, 4);
});

const heroAvatar = computed<string | null>(() => {
  const c = currentCharacter.value;
  return c ? charAvatar(c) : null;
});

const renderDepthLabel = computed(() =>
  htmlRenderDepth.value === 0 ? '全部楼层' : `最近 ${htmlRenderDepth.value} 楼`,
);

function charAvatar(c: { avatar_path?: string | null }): string | null {
  if (!c.avatar_path) return null;
  return `/api/avatars/${c.avatar_path.split(/[\\/]/).pop()}`;
}

function requestCharacterImport(): void {
  window.dispatchEvent(new CustomEvent('kedai:open-character-import'));
}

function openConnections(): void {
  store.openSettingsAt('connections');
}

function openStMigrate(): void {
  store.openSettingsPanel('importBundle');
}

function openGroupChat(): void {
  store.openGroupChat();
}

function openDataManagement(): void {
  store.openSettingsAt('data');
}
</script>

<template>
  <div class="sv-start mori-stage">
    <!-- 顶部实体角色欢迎横幅卡 -->
    <section class="mori-hero">
      <div class="mori-cover" aria-hidden="true">
        <img v-if="heroAvatar" :src="heroAvatar" alt="" class="mori-cover-img" />
        <div v-else class="mori-cover-emblem">
          <img src="/logo.png" alt="MoriTavern" class="mori-cover-logo" draggable="false" />
          <span class="mori-cover-sub">MORITAVERN</span>
        </div>
      </div>

      <div class="mori-hero-body">
        <div class="mori-badges">
          <span class="mori-seal">开箱免装四件套</span>
          <span class="mori-kit-meta">酒馆助手 · EJS 模板 · 记忆表格 · 剧情小手机</span>
        </div>
        <h2 class="mori-hero-title">
          {{ currentCharacter ? `和 ${currentCharacterName} 开始对话` : '先选一个角色' }}
        </h2>
        <p class="mori-hero-desc">
          {{ currentCharacter?.description?.trim()
            ? currentCharacter.description.slice(0, 110)
            : currentCharacter
              ? '直接在下方输入消息开启对话，或先配置连接与单卡专属预设；角色与模式随时可切。'
              : '从左侧角色卡匣挑选角色，或直接导入 PNG / CHARX 角色卡与 SillyTavern 备份。' }}
        </p>

        <div class="mori-hero-actions">
          <button
            v-if="!characters.length"
            type="button"
            class="sv-btn primary sv-btn-sm"
            @click="requestCharacterImport"
          >
            ＋ 导入角色卡
          </button>
          <button
            v-else
            type="button"
            class="sv-btn primary sv-btn-sm"
            @click="openConnections"
          >
            连接与模型
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="!currentCharacterId"
            @click="store.newSession()"
          >
            新建会话
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            @click="openStMigrate"
          >
            ST / TT 搬家
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            @click="openGroupChat"
          >
            多角色群聊
          </button>
        </div>
      </div>
    </section>

    <!-- 中段实体 Bento 三联状态仪表卡 -->
    <section class="mori-bento" aria-label="当前工作台状态">
      <div class="mori-deck-card">
        <div class="mori-deck-head">
          <span>模型与连接</span>
          <span class="mori-dot" :class="connStatus" />
        </div>
        <div class="mori-deck-well">
          <div class="mori-deck-val">{{ model || '未配置模型' }}</div>
          <div class="mori-deck-sub">状态：{{ connectionLabel }} · 会话 {{ sessions.length }} 个</div>
        </div>
        <button type="button" class="sv-btn ghost sv-btn-sm mori-deck-btn" @click="openConnections">
          配置主 / 副 API →
        </button>
      </div>

      <div class="mori-deck-card">
        <div class="mori-deck-head">
          <span>剧场与兼容保护</span>
          <span class="mori-deck-tag">MVU 容错</span>
        </div>
        <div class="mori-deck-well">
          <div class="mori-deck-val">HTML 渲染：{{ renderDepthLabel }}</div>
          <div class="mori-deck-sub">默认快速对话；切深思 / AGENT 启用推理与工具</div>
        </div>
        <button type="button" class="sv-btn ghost sv-btn-sm mori-deck-btn" @click="store.openSettingsAt('ui')">
          外观与排版设置 →
        </button>
      </div>

      <div class="mori-deck-card">
        <div class="mori-deck-head">
          <span>后台通知与安全护航</span>
          <span class="mori-deck-tag">{{ notifyOnBackgroundReply ? '通知开' : '通知关' }}</span>
        </div>
        <div class="mori-deck-well">
          <div class="mori-deck-val">安全模式 &amp; 零密钥抢救备份</div>
          <div class="mori-deck-sub">支持后台回复提醒与异常启动自动进安全模式</div>
        </div>
        <button type="button" class="sv-btn ghost sv-btn-sm mori-deck-btn" @click="openDataManagement">
          整库抢救备份 →
        </button>
      </div>
    </section>

    <!-- 底部角色快捷卡匣 -->
    <section class="mori-cast" aria-labelledby="mori-cast-head">
      <div id="mori-cast-head" class="mori-cast-head">
        <span>角色快捷卡匣</span>
        <span class="sv-tnum">{{ quickStartCharacters.length }} / {{ characters.length }}</span>
      </div>
      <div v-if="quickStartCharacters.length" class="mori-cast-grid">
        <button
          v-for="c in quickStartCharacters"
          :key="c.id"
          type="button"
          class="mori-cast-item"
          :class="{ active: c.id === currentCharacterId }"
          @click="store.selectCharacter(c.id)"
        >
          <span class="sv-avatar small char">
            <img v-if="charAvatar(c)" :src="charAvatar(c)!" alt="" />
            <template v-else>{{ c.chara_name.charAt(0) }}</template>
          </span>
          <span class="mori-cast-meta">
            <span class="mori-cast-name">{{ c.chara_name }}</span>
            <span class="mori-cast-desc">{{ c.description || '点击切换角色并自动载入开场白' }}</span>
          </span>
        </button>
      </div>
      <div v-else class="mori-cast-empty">
        <span>还没有导入角色卡，点上方「导入角色卡」或「ST 一键搬家」即可立刻开聊。</span>
      </div>
    </section>
  </div>
</template>

<style scoped>
.mori-stage {
  max-width: 960px;
  margin: var(--space-2) auto 0;
  padding: 0 0 var(--space-4);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.mori-hero {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-3-5);
  padding: var(--space-4);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-card);
}
.mori-cover {
  width: 96px;
  height: 112px;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  overflow: hidden;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: var(--shadow-sm);
}
.mori-cover-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.mori-cover-emblem {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-1-5);
}
.mori-cover-logo {
  width: 56px;
  height: 56px;
  border-radius: var(--radius);
  display: block;
}
.mori-cover-sub {
  font-size: 9px;
  font-weight: 800;
  letter-spacing: 0.04em;
  line-height: 1.1;
  color: var(--sv-ink-dim);
  max-width: 100%;
  text-align: center;
  white-space: nowrap;
}
.mori-hero-body {
  flex: 1 1 280px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.mori-badges {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.mori-seal {
  display: inline-flex;
  align-items: center;
  padding: 4px 10px;
  border-radius: 999px;
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
  font-size: var(--text-2xs);
  font-weight: 800;
  line-height: 1.25;
  white-space: nowrap;
}
.mori-kit-meta {
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
.mori-hero-title {
  margin: 0;
  font: 700 var(--text-xl)/var(--lh-tight) var(--font-reading-title);
  color: var(--sv-ink);
}
.mori-hero-desc {
  margin: 0;
  font-size: var(--text-sm);
  line-height: var(--lh-body);
  color: var(--sv-ink-soft);
}
.mori-hero-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  margin-top: var(--space-1);
}
.mori-bento {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--space-3);
}
.mori-deck-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-card);
  min-width: 0;
}
.mori-deck-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-xs);
  font-weight: 800;
  color: var(--sv-ink-soft);
}
.mori-deck-tag {
  padding: var(--space-0-5) var(--space-1-5);
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
}
.mori-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--sv-yellow);
}
.mori-dot.ok { background: var(--sv-green); }
.mori-dot.fail { background: var(--sv-red); }
.mori-deck-well {
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  background: var(--sv-surface);
  border: var(--bw-thin) solid var(--sv-line);
  box-shadow: var(--shadow-sunk);
  display: flex;
  flex-direction: column;
  gap: var(--space-0-5);
  min-width: 0;
}
.mori-deck-val {
  font-size: var(--text-sm);
  font-weight: 800;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mori-deck-sub {
  font-size: var(--text-2xs);
  color: var(--sv-ink-dim);
  line-height: 1.45;
}
.mori-deck-btn {
  align-self: flex-start;
  margin-top: auto;
}
.mori-cast {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-card);
}
.mori-cast-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: var(--text-xs);
  font-weight: 800;
  color: var(--sv-ink-soft);
}
.mori-cast-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
  gap: var(--space-2);
}
.mori-cast-item {
  display: flex;
  align-items: center;
  gap: var(--space-2-5);
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.mori-cast-item:hover,
.mori-cast-item.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.mori-cast-meta {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-0-5);
}
.mori-cast-name {
  font-size: var(--text-sm);
  font-weight: 800;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mori-cast-desc {
  font-size: var(--text-2xs);
  color: var(--sv-ink-dim);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mori-cast-empty {
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
@media (max-width: 900px) {
  .mori-bento { grid-template-columns: 1fr; }
}
/* 折叠屏展开态 / 矮视口平板（768–1099px 或高度 <=780px）：收紧纵向留白，避免首屏仪表卡被底部输入坞拦腰截断 */
@media (min-width: 768px) and (max-width: 1099px), (min-width: 768px) and (max-height: 780px) {
  .mori-stage {
    margin-top: var(--space-1);
    gap: var(--space-2-5);
    padding-bottom: var(--space-2);
  }
  .mori-hero {
    padding: var(--space-3);
    gap: var(--space-3);
  }
  .mori-cover {
    width: 76px;
    height: 88px;
  }
  .mori-cover-logo {
    width: 44px;
    height: 44px;
  }
  .mori-hero-body {
    gap: var(--space-1-5);
  }
  .mori-deck-card {
    padding: var(--space-2-5);
    gap: var(--space-1-5);
  }
  .mori-deck-well {
    padding: var(--space-1-5) var(--space-2);
  }
}
@media (max-width: 767px) {
  .mori-stage {
    margin-top: var(--space-1-5);
    gap: var(--space-2-5);
  }
  .mori-hero {
    padding: var(--space-3);
    gap: var(--space-2-5);
    align-items: flex-start;
  }
  .mori-cover { width: 72px; height: 84px; padding: 4px; }
  .mori-cover-logo { width: 42px; height: 42px; }
  .mori-cover-sub { font-size: 8px; letter-spacing: 0.02em; }
  .mori-hero-body {
    flex: 1 1 200px;
    gap: var(--space-1-5);
  }
  /* 窄屏 4 枚快捷按钮改为工整 2×2 网格，消除「3+1 孤立按钮」折行断层 */
  .mori-hero-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
    width: 100%;
  }
  .mori-hero-actions .sv-btn {
    width: 100%;
    justify-content: center;
  }
}
</style>
