<script setup lang="ts">
// 聊天顶栏(自 ChatWindow 拆出):会话切换/新建、开场切换入口、HTML 渲染开关、
// JS 脚本授权按钮、Agent 面板开关、token 统计,以及顶栏下的渲染引导条。
// 全部状态直读 store(与 ChatInput 等组件同一约定);多开场入口经事件上抛父组件。
import { computed, defineAsyncComponent } from 'vue';
import { isDark, toggleDarkMode } from '../theme';
import { formatSessionUpdatedAt, useChatTopbarController } from './chat/useChatTopbarController';

const AuthorNoteModal = defineAsyncComponent(() => import('./AuthorNoteModal.vue'));
const PromptInspectorModal = defineAsyncComponent(() => import('./PromptInspectorModal.vue'));
const SessionListSheet = defineAsyncComponent(() => import('./SessionListSheet.vue'));

const emit = defineEmits<{
  /** 打开开场选择器(new=新建会话时选择;switch=当前会话内重置开场) */
  (e: 'open-greeting-picker', mode: 'new' | 'switch'): void;
}>();

const {
  store, currentMaskList, activeCharMaskId, activeMaskBadge,
  presetList, activeCharPresetId, activePresetBadge,
  onPickCharacterPreset, onPickCharacterMask,
  currentSessionId, currentCharacterId, sessions, currentCharacterName,
  currentGreetings, renderHtml, currentScriptAuthorized,
  authorNoteOpen, promptInspectorOpen, sessionSheetOpen,
  dispatchNav, openSessionSheet, renderHintVisible, dismissRenderHint,
  enableRenderFromHint, jsAuthHintVisible, dismissJsAuthHint,
  onRenameCurrentSession, confirmScriptAuthorization,
  topbarStats, statsTitle, openCacheHealth, moreOpen, topbarEl,
  onClearCurrentSession, openAuthorNoteFromMenu, openBranchTreeFromMenu,
  exportCleanFromMenu, exportJsonlFromMenu, openAudioPlayerFromMenu,
} = useChatTopbarController();

const currentSession = computed(() =>
  sessions.value.find((s) => s.id === currentSessionId.value) ?? sessions.value[0] ?? null,
);
const sessionPillTime = computed(() =>
  currentSession.value ? formatSessionUpdatedAt(currentSession.value.updated_at) : '',
);
function openSessionPicker(): void {
  moreOpen.value = false;
  sessionSheetOpen.value = true;
}
</script>

<template>
  <!-- 顶栏 -->
  <header ref="topbarEl" class="sv-topbar">
    <!-- 手机端左上角入口（桌面端隐藏）：角色库 + 酒馆工具箱 -->
    <span class="sv-mobile-topbar-left">
      <button
        type="button"
        class="sv-mobile-top-btn"
        aria-label="打开角色库"
        title="角色库"
        @click="dispatchNav('kedai:nav-sidebar')"
      >
        <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M4 6h16M4 12h16M4 18h16" />
        </svg>
      </button>
      <button
        type="button"
        class="sv-mobile-top-btn"
        aria-label="打开酒馆工具箱"
        title="酒馆工具箱"
        @click="dispatchNav('kedai:nav-toolbox')"
      >
        <svg viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
      </button>
    </span>

    <span class="sv-topbar-identity">
      <span class="sv-supreme blue sm" />
      <button
        type="button"
        class="sv-topbar-title-btn"
        :disabled="!currentCharacterId"
        :title="currentCharacterId ? `${currentCharacterName}（点击打开角色档案、游玩统计与全部存档）` : currentCharacterName"
        @click="openSessionSheet"
      >
        <span class="sv-topbar-title truncate min-w-0">{{ currentCharacterName }}</span>
        <span v-if="currentCharacterId" class="sv-topbar-title-caret" aria-hidden="true">▾</span>
      </button>
      <span
        v-if="activeMaskBadge"
        class="sv-topbar-mask-pill"
        :title="`当前佩戴面具：${activeMaskBadge}（可在右侧 ⋯ 菜单切换）`"
      >{{ activeMaskBadge }}</span>
      <span
        v-if="activePresetBadge"
        class="sv-topbar-mask-pill"
        :title="`当前角色专属预设：${activePresetBadge}（不改全局预设，可在右侧 ⋯ 菜单切换）`"
      >预设 · {{ activePresetBadge }}</span>
    </span>

    <span class="sv-topbar-right">
      <!-- 会话操作(桌面端常驻；点击胶囊呼出支持实时搜索的 SessionListSheet) -->
      <div class="sv-topbar-group sv-topbar-session-desktop">
        <template v-if="sessions.length > 1">
          <span class="sv-topbar-sub">会话</span>
          <button
            id="session-select"
            type="button"
            class="sv-session-select sv-session-pill-btn"
            aria-haspopup="dialog"
            :aria-expanded="sessionSheetOpen"
            :title="`${currentSession?.title || '当前会话'}${sessionPillTime ? ` · ${sessionPillTime}` : ''}（共 ${sessions.length} 条会话，点击搜索与管理）`"
            @click="openSessionPicker"
          >
            <span class="sv-session-pill-title truncate">{{ currentSession?.title || '当前会话' }}</span>
            <span v-if="sessionPillTime" class="sv-session-pill-time sv-tnum">· {{ sessionPillTime }}</span>
            <span class="sv-session-pill-count sv-tnum">共 {{ sessions.length }} 条</span>
            <span class="sv-session-pill-caret" aria-hidden="true">▾</span>
          </button>
        </template>
        <button
          v-if="currentCharacterId"
          class="sv-icon-btn"
          title="新建会话(多开场角色可先选开场)"
          @click="currentGreetings.length > 1 ? emit('open-greeting-picker', 'new') : store.newSession()"
        >＋</button>
        <!-- 开场切换(多开场角色:重置当前会话并以所选开场重新开始) -->
        <button
          v-if="currentGreetings.length > 1"
          class="sv-btn ghost sv-btn-sm"
          title="切换开场(清空当前会话并以所选开场重新开始)"
          @click="emit('open-greeting-picker', 'switch')"
        >
          开场
        </button>
      </div>
      <!-- 渲染开关:HTML 渲染 + JS 脚本授权(窄屏收进右侧「⋯」菜单) -->
      <div class="sv-topbar-group sv-topbar-render">
      <!-- HTML 渲染开关(Toggle 样式;按角色卡记忆;常驻显示——无脚本的卡同样记忆开关状态,
           只是无脚本时开关不产生 scoped 渲染效果) -->
      <button
        type="button"
        class="sv-render-toggle-v2"
        :aria-pressed="renderHtml"
        :title="renderHtml ? '安全 HTML 渲染已开启(仅此角色卡记忆)' : '安全 HTML 渲染已关闭(仅此角色卡记忆)'"
        @click="store.toggleRenderHtml()"
      >
        <span class="toggle-track" :class="{ on: renderHtml }">
          <span class="toggle-thumb" />
        </span>
        <span class="toggle-label">HTML</span>
      </button>
      <!--
        JS 授权按钮:常驻显示,无论角色卡是否带脚本。
        执行门禁是「有脚本 && 已授权」(chatMessageScriptScheduler),与 replace_string
        是否含字面 <script 无关;按旧条件,脚本不含 <script 字样的卡(如爱托邦卡)
        按钮消失 → 永远无法授权/撤销,与执行条件不一致。无脚本卡授权仅记忆状态,
        执行层因脚本数组为空永不执行。
      -->
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm sv-topbar-js"
        :aria-pressed="currentScriptAuthorized"
        :title="currentScriptAuthorized ? '撤销当前角色脚本授权' : '查看风险并授权当前角色脚本'"
        @click="confirmScriptAuthorization"
      >
        <span class="sv-topbar-js-dot" :class="{ on: currentScriptAuthorized }" />
        JS {{ currentScriptAuthorized ? '已授权' : '禁用' }}
      </button>
      <button
        v-if="currentSessionId"
        type="button"
        class="sv-btn ghost sv-btn-sm sv-topbar-js"
        title="请求透视镜：查看即将发给模型的消息树、世界书命中与脱敏 JSON"
        @click="promptInspectorOpen = true"
      >
        透视
      </button>
      <button
        v-if="currentSessionId"
        type="button"
        class="sv-btn ghost sv-btn-sm sv-topbar-js"
        title="配置当前会话的作者注（Author's Note）"
        @click="authorNoteOpen = true"
      >
        作者注
      </button>
      </div>
      <!-- 桌面端酒馆工具箱快捷入口（手机端已由左上角四宫格承担） -->
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm sv-topbar-toolbox-desktop"
        title="酒馆快捷工具箱（世界书 / 作者注 / 提示词预设 / 脚本正则 / 小手机 / 群聊等一站式入口）"
        aria-label="打开桌面端酒馆工具箱"
        @click="dispatchNav('kedai:nav-toolbox')"
      >
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
        <span>工具箱</span>
      </button>
      <!-- 追踪面板开关（原 AGENT 拨杆改名「追踪」避免与底部 AGENT 模式撞名；FAST 模式下收进 ⋯ 菜单保持顶栏清爽） -->
      <div v-if="store.agentMode !== 'fast' || store.agentPanelOpen" class="sv-topbar-group sv-topbar-agent">
        <button
          type="button"
          class="sv-render-toggle-v2"
          :aria-pressed="store.agentPanelOpen"
          :title="store.agentPanelOpen ? '右侧追踪面板已开启(Agent 状态与调用情况)' : '右侧追踪面板已关闭(Agent 状态与调用情况)'"
          @click="store.toggleAgentPanel()"
        >
          <span class="toggle-track" :class="{ on: store.agentPanelOpen }">
            <span class="toggle-thumb" />
          </span>
          <span class="toggle-label">追踪</span>
        </button>
      </div>
      <!-- 技术矩阵:1×4 发丝格,点击直达缓存健康与上下文水位;窄屏整组收进「⋯」菜单 -->
      <button
        type="button"
        class="sv-topbar-stats sv-topbar-stats-btn"
        :title="statsTitle"
        aria-label="打开缓存健康与上下文用量面板"
        @click="openCacheHealth"
      >
        <span v-for="s in topbarStats" :key="s.key" class="sv-topbar-stat">
          <span class="sv-topbar-stat-k">{{ s.label }}</span>
          <span
            class="sv-topbar-stat-v sv-tnum"
            :class="{
              'sv-budget-over': s.over,
              'sv-hit-good': s.tone === 'good',
              'sv-hit-low': s.tone === 'low',
              'sv-hit-muted': s.tone === 'muted',
            }"
          >{{ s.value }}</span>
        </span>
      </button>

      <!-- 更多会话与渲染菜单(宽窄屏均可用:桌面承载重命名/清空等低频会话管理,窄屏同时承接 HTML/JS/作者注/用量) -->
      <div class="sv-topbar-more">
        <button
          type="button"
          class="sv-icon-btn sv-topbar-more-btn"
          :class="{ 'has-active': renderHtml || currentScriptAuthorized }"
          :aria-expanded="moreOpen"
          aria-haspopup="menu"
          aria-label="更多会话与渲染设置"
          title="更多会话与渲染设置"
          @click="moreOpen = !moreOpen"
        >⋯</button>
        <Transition name="sv-pop">
        <div v-if="moreOpen" class="sv-topbar-more-menu" role="menu">
          <div class="sv-topbar-narrow-only">
            <div class="sv-topbar-more-title sv-topbar-stats-menu-title">上下文与缓存（点此看详情）</div>
            <button
              type="button"
              class="sv-topbar-stats sv-topbar-stats-menu sv-topbar-stats-btn"
              :class="{ 'is-three': topbarStats.length === 3 }"
              :title="statsTitle"
              role="menuitem"
              @click="openCacheHealth"
            >
              <span v-for="s in topbarStats" :key="`menu-${s.key}`" class="sv-topbar-stat">
                <span class="sv-topbar-stat-k">{{ s.label }}</span>
                <span
                  class="sv-topbar-stat-v sv-tnum"
                  :class="{
                    'sv-budget-over': s.over,
                    'sv-hit-good': s.tone === 'good',
                    'sv-hit-low': s.tone === 'low',
                    'sv-hit-muted': s.tone === 'muted',
                  }"
                >{{ s.value }}</span>
              </span>
            </button>
          </div>
          <div class="sv-topbar-more-title">剧情工具</div>
          <div class="sv-topbar-tile-grid">
            <button
              type="button"
              class="sv-topbar-tile"
              role="menuitem"
              @click="moreOpen = false; store.openMemory()"
            ><b>记忆与压缩</b><span>表格 / 总结</span></button>
            <button
              type="button"
              class="sv-topbar-tile"
              role="menuitem"
              @click="moreOpen = false; store.openImageGallery()"
            ><b>艺术画廊</b><span>配图与书页</span></button>
            <button
              type="button"
              class="sv-topbar-tile"
              role="menuitem"
              @click="moreOpen = false; store.openGroupChat()"
            ><b>多角色群聊</b><span>建群 / 点将</span></button>
            <button
              type="button"
              class="sv-topbar-tile"
              role="menuitem"
              :disabled="!currentSessionId"
              @click="moreOpen = false; store.openPhoneSim()"
            ><b>剧情小手机</b><span>朋友圈 / 剧场</span></button>
          </div>
          <div class="sv-topbar-narrow-only">
            <div class="sv-topbar-more-title">渲染与脚本</div>
            <button
              type="button"
              class="sv-topbar-more-item"
              role="menuitemcheckbox"
              :aria-checked="renderHtml"
              @click="store.toggleRenderHtml()"
            >
              <span>HTML 渲染</span><b>{{ renderHtml ? '开' : '关' }}</b>
            </button>
            <button
              type="button"
              class="sv-topbar-more-item"
              role="menuitemcheckbox"
              :aria-checked="currentScriptAuthorized"
              @click="confirmScriptAuthorization"
            >
              <span>角色卡 JS</span><b>{{ currentScriptAuthorized ? '已授权' : '未授权' }}</b>
            </button>
            <button
              v-if="currentSessionId"
              type="button"
              class="sv-topbar-more-item"
              role="menuitem"
              @click="openAuthorNoteFromMenu"
            >
              <span>作者注</span><b>配置</b>
            </button>
          </div>
          <button
            v-if="store.agentMode === 'fast' && !store.agentPanelOpen"
            type="button"
            class="sv-topbar-more-item"
            role="menuitemcheckbox"
            :aria-checked="store.agentPanelOpen"
            @click="moreOpen = false; store.toggleAgentPanel()"
          >
            <span>右侧追踪面板</span><b>关</b>
          </button>
          <button
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="moreOpen = false; promptInspectorOpen = true"
          >
            <span>请求透视镜（Prompt Inspector）</span><b>查看</b>
          </button>
          <button
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="moreOpen = false; store.worldBooksOpen = true"
          >
            <span>世界书管理</span><b>打开</b>
          </button>
          <button
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="moreOpen = false; store.scriptsOpen = true"
          >
            <span>脚本与正则管理</span><b>打开</b>
          </button>
          <button
            type="button"
            class="sv-topbar-more-item"
            role="menuitemcheckbox"
            :aria-checked="store.audioOpen"
            @click="openAudioPlayerFromMenu"
          >
            <span>音频播放器（BGM / 音效）</span><b>{{ store.audioOpen ? '开' : '关' }}</b>
          </button>
          <template v-if="currentCharacterId && currentMaskList.length > 0">
            <div class="sv-topbar-more-title">当前角色面具</div>
            <button
              type="button"
              class="sv-topbar-more-item"
              role="menuitemradio"
              :aria-checked="!activeCharMaskId"
              @click="onPickCharacterMask(null)"
            >
              <span>跟随全局默认</span><b>{{ !activeCharMaskId ? '✓' : '' }}</b>
            </button>
            <button
              v-for="m in currentMaskList"
              :key="m.id"
              type="button"
              class="sv-topbar-more-item"
              role="menuitemradio"
              :aria-checked="activeCharMaskId === m.id"
              @click="onPickCharacterMask(m.id)"
            >
              <span>{{ m.name.trim() || '未命名面具' }}</span><b>{{ activeCharMaskId === m.id ? '✓' : '' }}</b>
            </button>
          </template>
          <template v-if="currentCharacterId && presetList.length > 0">
            <div class="sv-topbar-more-title">当前角色专属预设</div>
            <button
              type="button"
              class="sv-topbar-more-item"
              role="menuitemradio"
              :aria-checked="!activeCharPresetId"
              @click="onPickCharacterPreset(null)"
            >
              <span>跟随全局预设</span><b>{{ !activeCharPresetId ? '✓' : '' }}</b>
            </button>
            <button
              v-for="p in presetList"
              :key="p.id"
              type="button"
              class="sv-topbar-more-item"
              role="menuitemradio"
              :aria-checked="activeCharPresetId === p.id"
              @click="onPickCharacterPreset(p.id)"
            >
              <span>{{ p.name }}</span><b>{{ activeCharPresetId === p.id ? '✓' : '' }}</b>
            </button>
          </template>
          <div v-if="currentSessionId" class="sv-topbar-more-title">会话管理</div>
          <button
            v-if="currentCharacterId"
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="moreOpen = false; store.openCharacterHub(currentCharacterId, 'stats')"
          >
            <span>角色档案与统计</span><b>打开</b>
          </button>
          <button
            v-if="currentCharacterId"
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="openBranchTreeFromMenu"
          >
            <span>剧情分支树</span><b>{{ sessions.length }} 线</b>
          </button>
          <div v-if="currentSessionId" class="sv-topbar-export-row">
            <button type="button" class="sv-topbar-export-btn" role="menuitem" @click="exportCleanFromMenu('html')">
              阅读 HTML
            </button>
            <button type="button" class="sv-topbar-export-btn" role="menuitem" @click="exportCleanFromMenu('md')">
              阅读 MD
            </button>
          </div>
          <button
            v-if="currentSessionId"
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="exportJsonlFromMenu"
          >
            <span>导出酒馆聊天记录</span><b>.jsonl</b>
          </button>
          <button
            v-if="currentSessionId"
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="moreOpen = false; onRenameCurrentSession()"
          >
            <span>重命名会话</span>
          </button>
          <button
            v-if="currentGreetings.length > 1"
            type="button"
            class="sv-topbar-more-item"
            role="menuitem"
            @click="moreOpen = false; emit('open-greeting-picker', 'switch')"
          >
            <span>切换开场</span>
          </button>
          <button
            v-if="currentSessionId"
            type="button"
            class="sv-topbar-more-item sv-topbar-more-danger"
            role="menuitem"
            @click="onClearCurrentSession"
          >
            <span>清空当前会话</span>
          </button>
          <div class="sv-topbar-narrow-only">
            <div class="sv-topbar-more-title">系统</div>
            <button
              type="button"
              class="sv-topbar-more-item"
              role="menuitem"
              @click="dispatchNav('kedai:nav-settings')"
            >
              <span>综合设置</span><b>打开</b>
            </button>
          </div>
        </div>
        </Transition>
      </div>
      <!-- 手机端右上角一键切换黑夜 / 浅色模式（桌面端隐藏） -->
      <button
        type="button"
        class="sv-mobile-top-btn sv-mobile-theme-btn"
        :aria-pressed="isDark"
        :aria-label="isDark ? '切换浅色模式' : '切换黑夜模式'"
        :title="isDark ? '切换浅色模式' : '切换黑夜模式'"
        @click="toggleDarkMode()"
      >
        <svg v-if="isDark" viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="4" />
          <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" />
        </svg>
        <svg v-else viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
        </svg>
      </button>
    </span>
  </header>

  <!-- 渲染引导条:角色卡含界面脚本但当前纯文本显示时,给一键开启入口(bug 4 可发现性修复) -->
  <div v-if="renderHintVisible" class="sv-render-hint" role="status">
    <span class="sv-render-hint-text">此角色卡带有界面脚本，当前以纯文本显示，可能看不到状态栏/开场界面。</span>
    <button type="button" class="sv-btn ghost sv-btn-sm" @click="enableRenderFromHint">开启 HTML 渲染</button>
    <button type="button" class="sv-btn ghost sv-btn-sm" title="查看风险后为当前角色卡启用 JavaScript" @click="confirmScriptAuthorization">授权 JS</button>
    <button type="button" class="sv-icon-btn" title="不再提示(仅此角色)" @click="dismissRenderHint">✕</button>
  </div>

  <!-- JS 授权引导条:界面已显示但脚本未授权,交互不会生效(赛马娘卡首楼点击全失效的可发现性缺口) -->
  <div v-if="jsAuthHintVisible" class="sv-render-hint" role="status">
    <span class="sv-render-hint-text">此角色卡的界面脚本尚未授权 JS,界面上的下拉/按钮点击不会生效。</span>
    <button type="button" class="sv-btn ghost sv-btn-sm" title="查看风险后为当前角色卡启用 JavaScript" @click="confirmScriptAuthorization">授权 JS</button>
    <button type="button" class="sv-icon-btn" title="不再提示(仅此角色)" @click="dismissJsAuthHint">✕</button>
  </div>

  <AuthorNoteModal
    :open="authorNoteOpen"
    :session-id="currentSessionId"
    @close="authorNoteOpen = false"
  />
  <PromptInspectorModal
    v-if="promptInspectorOpen"
    :open="promptInspectorOpen"
    @close="promptInspectorOpen = false"
  />
  <SessionListSheet
    :open="sessionSheetOpen"
    @close="sessionSheetOpen = false"
    @open-greeting-picker="(mode) => emit('open-greeting-picker', mode)"
  />
</template>

<style scoped>
/* UIP-10:角色名超长时截断(truncate/min-w-0 负责收窄与省略号,此处给宽度上限),
   不再把右侧开关组挤出顶栏;全文走 title */
.sv-topbar-identity {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}
.sv-topbar-title { max-width: 320px; }
.sv-topbar-mask-pill {
  flex-shrink: 0;
  max-width: 96px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: calc(var(--space-1) / 2) var(--space-1-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
}
.sv-topbar-sub { max-width: 160px; white-space: nowrap; flex-shrink: 0; }
.sv-session-select { max-width: 280px; height: 30px; min-height: 30px; padding-top: 0; padding-bottom: 0; }
.sv-session-pill-btn {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: 0 var(--space-2);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.sv-session-pill-btn:hover { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.sv-session-pill-title { min-width: 0; font-weight: 600; color: var(--sv-ink); }
.sv-session-pill-time { flex: none; font-size: var(--text-2xs); color: var(--sv-ink-faint); white-space: nowrap; }
.sv-session-pill-count {
  flex: none;
  padding: 0 var(--space-1-5);
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
  white-space: nowrap;
}
.sv-session-pill-caret { flex: none; font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.sv-topbar-toolbox-desktop {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  height: 30px;
  min-height: 30px;
  padding: 0 var(--space-2);
  white-space: nowrap;
  flex-shrink: 0;
}
.sv-topbar-group > .sv-icon-btn,
.sv-topbar-group > .sv-btn:not(.sv-topbar-js),
.sv-topbar-more-btn {
  height: 30px;
  min-height: 30px;
}

/* UIPOL-1/A1:顶栏三个渲染开关统一为「裸开关」规格。
   JS 授权原本是带 2px 黑框白底的 .sv-btn(高 34px),与左右两个 22px 的 HTML/AGENT
   开关排在同一行时顶边高 6px、底边低 6px,在一条水平线上形成视觉鼓包(实测 22/34/22)。
   它和 HTML、AGENT 同属渲染管线开关、语义同级,强调应由状态本身承担,不该改变控件形态;
   故拉平到 22px 无边框无底色,状态用前缀方块表达(关闭 = 粉灰、已授权 = 粉深)。
   方块取 10px(.sv-supreme.sm 同档),与顶栏身份区的标识方块同一尺度,不抢 HTML/AGENT 的
   40×22 轨道——那两枚是「开/关」拨杆,这枚是「已授权/未授权」状态灯,视觉上刻意区分。 */
.sv-topbar-render .sv-topbar-js {
  height: 22px;
  min-height: 22px;
  padding: 0;
  border: 0;
  background: transparent;
  box-shadow: none;
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.05em;
  color: var(--sv-ink-soft);
  white-space: nowrap;
}
.sv-topbar-render .sv-topbar-js:hover:not(:disabled),
.sv-topbar-render .sv-topbar-js:active:not(:disabled) {
  background: transparent;
  border-color: transparent;
  color: var(--sv-ink);
  box-shadow: none;
  transform: none;
}
.sv-topbar-render .sv-topbar-js-dot {
  width: 10px;
  height: 10px;
  flex: none;
  background: var(--sv-line-strong);
}
.sv-topbar-render .sv-topbar-js-dot.on { background: var(--sv-pink-deep); }

/* 技术矩阵:1×4 发丝格(标签 11 / 值 12,等宽数字);只跨一格边框,不盒中盒 */
.sv-topbar-stats {
  display: flex;
  align-items: stretch;
  margin: 0;
  padding: 0;
  border: 1px solid var(--sv-line-strong);
  background: var(--sv-white);
  text-align: left;
}
.sv-topbar-stats-btn {
  cursor: pointer;
}
.sv-topbar-stats-btn:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.sv-topbar-stat {
  min-width: 60px;
  padding: var(--space-1) var(--space-2);
  display: flex;
  flex-direction: column;
  justify-content: center;
  border-right: 1px solid var(--sv-line);
}
.sv-topbar-stat:last-child { border-right: none; }
.sv-topbar-stat-k {
  font-size: var(--text-2xs);
  line-height: 1.2;
  letter-spacing: 0.08em;
  color: var(--sv-ink-faint);
  text-transform: uppercase;
}
.sv-topbar-stat-v {
  margin: var(--space-1) 0 0;
  font-size: var(--text-xs);
  line-height: 1.25;
  font-weight: 700;
  color: var(--sv-ink);
  white-space: nowrap;
}
.sv-hit-good { color: var(--sv-green); }
.sv-hit-low { color: var(--sv-orange, var(--sv-pink-deep)); }
.sv-hit-muted { color: var(--sv-ink-faint); }

/* 窄屏收容菜单 */
/* 顶栏层级高于下方画布，确保「⋯」弹出菜单不被正文或浮层遮挡 */
.sv-topbar { z-index: var(--z-popover); }
.sv-topbar-more { display: block; position: relative; }
.sv-topbar-more-btn { font-size: 16px; line-height: 1; position: relative; }
.sv-topbar-more-btn.has-active::after {
  content: '';
  position: absolute;
  top: 4px;
  right: 4px;
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--sv-pink-deep);
}
.sv-topbar-more-danger { color: var(--sv-red); }
.sv-topbar-more-danger:hover { background: var(--sv-pink-light); }
.sv-topbar-more-menu {
  position: absolute;
  right: 0;
  top: calc(100% + var(--space-2));
  z-index: var(--z-popover);
  width: 248px;
  max-height: calc(100dvh - 110px);
  overflow-y: auto;
  padding: var(--space-2);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  box-shadow: var(--shadow-hover);
}
.sv-topbar-more-title {
  padding: var(--space-1-5) var(--space-1);
  border-bottom: 1px solid var(--sv-line);
  font-size: var(--text-2xs);
  font-weight: 800;
  letter-spacing: 0.12em;
  color: var(--sv-ink-faint);
  text-transform: uppercase;
}
.sv-topbar-more-title:not(:first-child) { margin-top: var(--space-2); }
.sv-topbar-more-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  width: 100%;
  min-height: var(--control-h-sm);
  padding: var(--space-1) var(--space-1-5);
  border: none;
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-xs);
  text-align: left;
  cursor: pointer;
}
.sv-topbar-more-item:hover { background: var(--sv-pink-light); }
.sv-topbar-more-item b { font-weight: 800; color: var(--sv-ink-soft); }
.sv-topbar-tile-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-1-5);
  margin-top: var(--space-1-5);
}
.sv-topbar-tile {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: calc(var(--space-1) / 2);
  padding: var(--space-1-5) var(--space-2);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-bg);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.sv-topbar-tile:hover:not(:disabled) {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.sv-topbar-tile:disabled { opacity: 0.45; cursor: not-allowed; }
.sv-topbar-tile b { font-size: var(--text-xs); font-weight: 700; }
.sv-topbar-tile span { font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.sv-topbar-export-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-1-5);
  margin: var(--space-1) 0;
}
.sv-topbar-export-btn {
  min-height: 34px;
  padding: var(--space-1) var(--space-1-5);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: calc(var(--radius) * 0.6);
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  font-weight: 600;
  cursor: pointer;
}
.sv-topbar-export-btn:hover { border-color: var(--sv-pink-deep); color: var(--sv-ink); }
.sv-topbar-stats-menu {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  width: 100%;
  margin-top: var(--space-1-5);
}
.sv-topbar-stats-menu.is-three {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.sv-topbar-stats-menu .sv-topbar-stat {
  border-right: 1px solid var(--sv-line);
  border-bottom: 1px solid var(--sv-line);
  min-width: 0;
}
.sv-topbar-stats-menu:not(.is-three) .sv-topbar-stat:nth-child(2n) { border-right: none; }
.sv-topbar-stats-menu.is-three .sv-topbar-stat { border-bottom: none; }
.sv-topbar-stats-menu.is-three .sv-topbar-stat:last-child { border-right: none; }

/* ≥1280 宽屏顶栏已外显渲染开关与统计矩阵，⋯ 菜单内隐藏重复块保持清爽 */
@media (min-width: 1280px) {
  .sv-topbar-narrow-only { display: none; }
}

/* <1280:统计与渲染开关收进菜单,顶栏只留身份/会话/Agent（不得误隐藏菜单内的 .sv-topbar-stats-menu） */
@media (max-width: 1279px) {
  .sv-topbar-stats:not(.sv-topbar-stats-menu),
  .sv-topbar-render { display: none; }
  .sv-topbar-more { display: block; }
}
@media (max-width: 900px) {
  .sv-topbar-sub { display: none; }
  .sv-session-select { max-width: 38vw; }
}
/* 手机端顶栏新增入口默认在桌面隐藏 */
.sv-mobile-topbar-left,
.sv-mobile-theme-btn {
  display: none;
}
.sv-topbar-title-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
  max-width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
  text-align: left;
}
.sv-topbar-title-btn:disabled {
  cursor: default;
}
.sv-topbar-title-caret {
  display: none;
  font-size: 11px;
  color: var(--sv-ink-faint);
  flex: none;
}

@media (max-width: 767px) {
  /* 手机顶栏三段式：[☰ 角色][⊞ 工具箱]  角色名▾（居中，点开自定义会话抽屉）  [⋯][⚙ 设置] */
  .sv-topbar {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    padding: calc(var(--space-1-5) + var(--safe-top)) var(--space-2-5) var(--space-1-5);
    gap: var(--space-1-5);
    border-bottom: 1px solid var(--sv-line);
    border-radius: 0;
    box-shadow: none;
  }
  .sv-mobile-topbar-left {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .sv-mobile-theme-btn {
    display: inline-flex;
  }
  .sv-mobile-top-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: 36px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--sv-ink);
    cursor: pointer;
  }
  .sv-mobile-top-btn:active {
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-topbar-identity {
    justify-content: center;
    min-width: 0;
  }
  .sv-topbar-title-btn {
    justify-content: center;
    padding: 4px 8px;
    border-radius: 999px;
  }
  .sv-topbar-title-btn:active {
    background: var(--sv-pink-light);
  }
  .sv-topbar-title-caret {
    display: inline;
  }
  .sv-topbar-title { max-width: 44vw; font-size: var(--text-md); font-weight: 800; letter-spacing: 0; }
  /* 手机端居中顶栏去蓝方块与冗余小徽标，视觉最清爽 */
  .sv-topbar-identity .sv-supreme.blue,
  .sv-topbar-mask-pill,
  .sv-topbar-session-desktop { display: none; }
  .sv-topbar-toolbox-desktop { display: none; }
  .sv-topbar-right {
    gap: 2px;
    justify-content: flex-end;
  }
  .sv-topbar-group { gap: var(--space-1); }
  .sv-session-select {
    max-width: 36vw;
    padding: 0 var(--space-4) 0 0;
    border: 0;
    background-color: transparent;
    font-size: var(--text-xs);
    color: var(--sv-ink-faint);
  }
  .sv-session-select:focus { border-color: transparent; }
  .sv-topbar-group .sv-icon-btn,
  .sv-topbar-group > .sv-btn {
    min-width: 36px;
    min-height: 36px;
    height: 36px;
    padding: 0 var(--space-1);
    border: 0;
    background: transparent;
    box-shadow: none;
    font-size: var(--text-sm);
  }
  .sv-topbar-more-btn {
    min-width: 36px;
    min-height: 36px;
    height: 36px;
    border: 0;
    background: transparent;
    box-shadow: none;
    font-size: 18px;
  }
}
</style>
