<script setup lang="ts">
// 底部输入区:多行文本域,Enter 发送 / Shift+Enter 换行;
// slash 联想(输入 / 开头时下拉补全命令)+ 快速回复(快捷填入常用消息);
// 最底部工具栏:模式切换 + 授权模式 + 模型选择 + 文件上传
import { defineAsyncComponent } from 'vue';
import { isAndroid } from '../platform';
import {
  AUTH_MODES,
  MODES,
  REASONING_LABELS,
  REASONING_OPTIONS,
  useChatInputController,
} from './chat/useChatInputController';

const ModelPicker = defineAsyncComponent(() => import('./ModelPicker.vue'));
const GroupChatBar = defineAsyncComponent(() => import('./GroupChatBar.vue'));
const QuickBar = defineAsyncComponent(() => import('./QuickBar.vue'));

const {
  store, generating, stopping, currentCharacterId, currentSessionId,
  agentMode, authorizationMode, model, models, reasoningEffort,
  antiTruncHint, text, sending, textareaRef, narrowViewport, composerPlaceholder,
  composerRootRef, mobileDrawerOpen, mobileQrOpen, quickBar, quickBarExpanded,
  showCollapsibleQuickBarTrigger, quickBarDesktopBadge, quickBarDesktopTitle,
  hasMobileComposerTweaks, modeSegRef, authSegRef, modeHasThumb, modeThumbStyle,
  authHasThumb, authThumbStyle, closeMobileDrawer, toggleMobileDrawer,
  toggleQuickBarPanel, onDesktopQuickBarClick, onQuickBarPrompt,
  onOpenQuickBarManagerFromDrawer, toggleMobileQr, pickFileFromMobileDrawer,
  attachments, fileInput, composing, onFilePicked, onPaste, onDropFiles,
  removeAttachment, getFilePreview, send, onKeydown, quickAutoSend,
  toggleQuickAutoSend, enabledQuickReplies, fillQuickReply, openQuickRepliesManager,
  slashMenuOpen, slashFiltered, slashIndex, updateSlashMenu, closeSlashMenu,
  applySlash, switchingModel, onModelSelect,
} = useChatInputController();
</script>

<template>
  <footer ref="composerRootRef" class="sv-inputbar">
    <!-- Phase 4.1 群聊点将条（仅当前会话为群聊时渲染，单人会话零占位） -->
    <GroupChatBar v-if="currentSessionId" />

    <!-- 附件预览条 -->
    <div v-if="attachments.length" class="sv-attach-bar">
      <div v-for="(f, i) in attachments" :key="i" class="sv-attach-chip">
        <img v-if="getFilePreview(f)" :src="getFilePreview(f)!" alt="" />
        <span class="name">{{ f.name }}</span>
        <button class="remove" title="移除" @click="removeAttachment(i)">✕</button>
      </div>
    </div>

    <!-- Android 不传 accept，防止 Tauri WebView 只取 image/* 把 txt/md/json 灰掉 -->
    <input
      ref="fileInput"
      type="file"
      multiple
      :accept="isAndroid ? undefined : 'image/*,.txt,.md,.json,.js,.ts,.py,.html,.css,.pdf,.doc,.docx'"
      class="hidden"
      @change="onFilePicked"
    />

    <!-- 可自定义快捷栏（默认关闭；支持常驻横滑或折叠按需弹出） -->
    <QuickBar
      v-if="quickBar.config.value.enabled"
      :expanded="quickBarExpanded"
      @close="quickBarExpanded = false"
      @fill-prompt="onQuickBarPrompt"
    />

    <!-- 手机端 `+` 折叠功能面板：把低频的模型/模式/思考强度/快捷回复/附件统一收拢，日常聊卡零打扰 -->
    <Transition name="sv-pop">
      <div v-if="narrowViewport && mobileDrawerOpen" class="sv-mobile-composer-drawer" role="region" aria-label="更多输入选项">
        <div class="sv-mcd-actions">
          <button type="button" class="sv-mcd-action-btn" @click="pickFileFromMobileDrawer">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
            </svg>
            <span>图片 / 文件</span>
          </button>
          <button
            type="button"
            class="sv-mcd-action-btn"
            :class="{ active: mobileQrOpen }"
            :aria-expanded="mobileQrOpen"
            @click="toggleMobileQr"
          >
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
            </svg>
            <span>快捷回复</span>
            <span v-if="enabledQuickReplies.length" class="sv-mcd-badge sv-tnum">{{ enabledQuickReplies.length }}</span>
          </button>
        </div>

        <div v-if="mobileQrOpen" class="sv-mcd-qr-panel">
          <div class="sv-mcd-qr-head">
            <label class="sv-mcd-qr-auto">
              <input type="checkbox" :checked="quickAutoSend" @change="toggleQuickAutoSend" />
              <span>点击直发</span>
            </label>
            <button type="button" class="sv-btn ghost sv-btn-sm sv-mcd-qr-manage" @click="openQuickRepliesManager">
              管理…
            </button>
          </div>
          <div v-if="enabledQuickReplies.length" class="sv-mcd-qr-list">
            <button
              v-for="r in enabledQuickReplies"
              :key="r.id"
              type="button"
              class="sv-mcd-qr-item"
              @click="fillQuickReply(r)"
            >
              <b>{{ r.label || r.name }}</b>
              <span>{{ r.content }}</span>
            </button>
          </div>
          <div v-else class="sv-mcd-qr-empty">
            暂无启用的快捷回复，点右上角「管理…」可一键添加常用词
          </div>
        </div>

        <div class="sv-mcd-row sv-mcd-model">
          <span class="sv-mcd-label">模型</span>
          <ModelPicker
            :model-value="model"
            :models="models"
            :disabled="switchingModel"
            :narrow="true"
            :form-field="true"
            @select="onModelSelect"
          />
        </div>

        <div class="sv-mcd-row">
          <span class="sv-mcd-label">模式</span>
          <div class="sv-mcd-seg sv-mcd-seg-4" role="radiogroup" aria-label="生成模式">
            <button
              v-for="m in MODES"
              :key="m.key"
              type="button"
              class="sv-mcd-chip"
              :class="{ active: agentMode === m.key }"
              role="radio"
              :aria-checked="agentMode === m.key"
              :title="m.title"
              @click="store.setAgentMode(m.key)"
            >
              {{ m.label }}
            </button>
          </div>
        </div>

        <div v-if="agentMode === 'agent' || agentMode === 'custom'" class="sv-mcd-row">
          <span class="sv-mcd-label">工具权限</span>
          <div class="sv-mcd-seg sv-mcd-seg-3" role="radiogroup" aria-label="工具权限">
            <button
              v-for="a in AUTH_MODES"
              :key="a.key"
              type="button"
              class="sv-mcd-chip"
              :class="{ active: authorizationMode === a.key }"
              role="radio"
              :aria-checked="authorizationMode === a.key"
              :title="a.title"
              @click="store.setAuthorizationMode(a.key)"
            >
              {{ a.label }}
            </button>
          </div>
        </div>

        <div class="sv-mcd-row">
          <span class="sv-mcd-label">思考强度</span>
          <div class="sv-mcd-seg sv-mcd-seg-4" role="radiogroup" aria-label="思考强度">
            <button
              v-for="opt in REASONING_OPTIONS"
              :key="opt.key"
              type="button"
              class="sv-mcd-chip"
              :class="{ active: reasoningEffort === opt.key, warn: antiTruncHint && reasoningEffort === opt.key }"
              role="radio"
              :aria-checked="reasoningEffort === opt.key"
              @click="store.setReasoningEffort(opt.key)"
            >
              {{ opt.label }}
            </button>
          </div>
        </div>

        <div class="sv-mcd-row">
          <span class="sv-mcd-label">快捷栏</span>
          <div class="sv-mcd-qbar-ops">
            <button
              type="button"
              class="sv-mcd-qbar-btn"
              :class="{ active: quickBar.config.value.enabled }"
              @click="quickBar.setEnabled(!quickBar.config.value.enabled)"
            >
              {{ quickBar.config.value.enabled ? '已启用' : '未启用' }}
            </button>
            <button type="button" class="sv-mcd-qbar-btn" @click="onOpenQuickBarManagerFromDrawer">
              自定义按钮…
            </button>
          </div>
        </div>
      </div>
    </Transition>

    <!-- 一体化输入卡：桌面端保持双层输入+工具栏；手机端收成单行 [ ＋ ][ 输入框 ][ 发送/停止 ] -->
    <div class="sv-composer-card" :class="{ 'is-mobile-slim': narrowViewport }">
    <!-- 输入框 -->
    <div class="sv-inputbox" :class="{ 'sv-mobile-slim-row': narrowViewport }" @dragover.prevent @drop.prevent="onDropFiles">
      <button
        v-if="narrowViewport"
        type="button"
        class="sv-mobile-plus-btn"
        :class="{ open: mobileDrawerOpen }"
        :aria-expanded="mobileDrawerOpen"
        aria-label="展开更多输入选项"
        title="模型、模式、思考强度、快捷回复与附件"
        @click="toggleMobileDrawer"
      >
        <svg viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
          <path d="M12 5v14M5 12h14" />
        </svg>
        <span v-if="hasMobileComposerTweaks && !mobileDrawerOpen" class="sv-mobile-plus-dot" aria-hidden="true" />
      </button>

      <textarea
        ref="textareaRef"
        v-model="text"
        :rows="narrowViewport ? 1 : 2"
        :placeholder="composerPlaceholder"
        @focus="narrowViewport && (closeMobileDrawer(), quickBarExpanded = false)"
        @input="updateSlashMenu"
        @blur="closeSlashMenu"
        @compositionstart="composing = true"
        @compositionend="composing = false"
        @paste="onPaste"
        @keydown="onKeydown"
      />

      <!-- 手机端行内发送/停止键（启用折叠式快捷栏时紧邻发送键放一枚清爽小开关） -->
      <template v-if="narrowViewport">
        <button
          v-if="showCollapsibleQuickBarTrigger"
          type="button"
          class="sv-mobile-qbar-btn"
          :class="{ open: quickBarExpanded }"
          :aria-expanded="quickBarExpanded"
          aria-label="展开快捷栏"
          title="展开 / 收起自定义快捷栏"
          @click="toggleQuickBarPanel"
        >
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="3" width="7" height="18" rx="1.8" />
            <rect x="14" y="3" width="7" height="7" rx="1.8" />
            <rect x="14" y="14" width="7" height="7" rx="1.8" />
          </svg>
        </button>
        <button
          v-if="generating"
          type="button"
          class="sv-btn-send sv-btn-send-inline stop"
          :disabled="stopping"
          :title="stopping ? '正在停止…' : '停止生成'"
          :aria-label="stopping ? '正在停止' : '停止生成'"
          @click="store.stop()"
        >
          <svg v-if="stopping" viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <circle cx="12" cy="12" r="5" opacity="0.45" />
          </svg>
          <svg v-else viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <rect x="6" y="6" width="12" height="12" />
          </svg>
        </button>
        <button
          v-else
          type="button"
          class="sv-btn-send sv-btn-send-inline"
          :disabled="sending || (!text.trim() && !attachments.length) || !currentCharacterId"
          :title="sending ? '正在发送…' : '发送'"
          :aria-label="sending ? '正在发送' : '发送'"
          @click="send()"
        >
          <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <polygon points="5,3 19,12 5,21 5,3" />
          </svg>
        </button>
      </template>

      <!-- slash 命令联想下拉(向上弹出) -->
      <Transition name="sv-pop">
      <div
        v-if="slashMenuOpen && slashFiltered.length"
        class="sv-slash-menu sv-popover"
      >
        <button
          v-for="(c, i) in slashFiltered"
          :key="c.name"
          class="sv-slash-item"
          :class="{ active: i === slashIndex }"
          title="Enter/Tab 补全,↑↓ 选择,Esc 关闭"
          @mousedown.prevent="applySlash(c.name)"
        >
          <b>/{{ c.name }}</b>
          <span class="sv-slash-desc">{{ c.description }}</span>
        </button>
      </div>
      </Transition>
    </div>

    <!-- 桌面端底部工具栏（手机端已收纳进 `+` 折叠抽屉） -->
    <div v-if="!narrowViewport" class="sv-input-toolbar">
      <div ref="modeSegRef" class="sv-mode" :class="{ 'has-thumb': modeHasThumb }">
        <span class="sv-seg-thumb" :style="modeThumbStyle" aria-hidden="true" />
        <button
          v-for="(m, i) in MODES"
          :key="m.key"
          :class="{ active: agentMode === m.key }"
          :title="m.title"
          @click="store.setAgentMode(m.key)"
        >
          <span class="sv-mode-idx">{{ (i + 1).toString().padStart(2, '0') }}</span>{{ m.label }}
        </button>
      </div>

      <!-- 文件工具权限(三档;P1-4 仅 AGENT/CUSTOM 模式展示，与顶栏「JS 授权」去歧义) -->
      <div v-if="agentMode === 'agent' || agentMode === 'custom'" class="sv-auth-mode">
        <span class="sv-auth-mode-label">工具权限</span>
        <div ref="authSegRef" class="sv-auth-toggle" :class="{ 'has-thumb': authHasThumb }">
          <span class="sv-seg-thumb" :style="authThumbStyle" aria-hidden="true" />
          <button
            v-for="m in AUTH_MODES"
            :key="m.key"
            :class="{ active: authorizationMode === m.key }"
            :title="m.title"
            @click="store.setAuthorizationMode(m.key)"
          >
            {{ m.label }}
          </button>
        </div>
      </div>

      <!-- 自定义模型选择（桌面向上平滑弹层 + 搜索，移动端现代底部 Sheet） -->
      <ModelPicker
        :model-value="model"
        :models="models"
        :disabled="switchingModel"
        :narrow="narrowViewport"
        @select="onModelSelect"
      />

      <!-- 思考强度 + 快捷栏 + 发送/停止键（桌面端已将「快速回复」与「附件」收拢进快捷栏；Ctrl+V 贴图与拖拽文件仍随时可用） -->
      <div class="sv-composer-actions">
        <button
          type="button"
          class="sv-think-pill"
          :class="{ active: reasoningEffort !== 'auto', warn: antiTruncHint }"
          :title="antiTruncHint
            ? `思考强度：${REASONING_LABELS[reasoningEffort]}（点击切换；当前使用抗截断前缀模型，请关闭预设内置抗截断防 499/502 冲突）`
            : `思考强度：${REASONING_LABELS[reasoningEffort]}（点击循环切换默认/低/中/高；≤60K 推荐中/高，80K+ 或长剧情推荐低）`"
          @click="store.cycleReasoningEffort()"
        >
          {{ `思考：${REASONING_LABELS[reasoningEffort]}` }}
        </button>

        <!-- 桌面端自定义快捷栏入口（常驻显眼胶囊：未开时点击一键启用并展开，折叠态点击展合，常驻态点击直达按钮管理） -->
        <button
          type="button"
          class="sv-btn-attach sv-btn-qbar-desktop"
          :class="{
            'is-qbar-enabled': quickBar.config.value.enabled,
            'is-qbar-pinned': quickBar.config.value.enabled && quickBar.config.value.displayMode === 'always',
            'is-qbar-open': quickBarExpanded,
          }"
          :aria-expanded="quickBar.config.value.displayMode === 'collapsible' ? quickBarExpanded : undefined"
          aria-label="自定义快捷栏"
          :title="quickBarDesktopTitle"
          @click="onDesktopQuickBarClick"
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="3" width="7" height="18" rx="1.8" />
            <rect x="14" y="3" width="7" height="7" rx="1.8" />
            <rect x="14" y="14" width="7" height="7" rx="1.8" />
          </svg>
          <span class="sv-btn-label">快捷栏</span>
          <span v-if="quickBarDesktopBadge > 0" class="sv-qbar-trigger-count sv-tnum">{{ quickBarDesktopBadge }}</span>
        </button>

        <!-- 停止 / 发送(SENDFIX-2:「停止中」为等服务端收尾的过渡态,期间不可发送) -->
        <button
          v-if="generating"
          class="sv-btn-send sv-btn-send-inline stop"
          :disabled="stopping"
          :title="stopping ? '正在停止…' : '停止生成'"
          :aria-label="stopping ? '正在停止' : '停止生成'"
          @click="store.stop()"
        >
          <svg v-if="stopping" viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <circle cx="12" cy="12" r="5" opacity="0.45" />
          </svg>
          <svg v-else viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <rect x="6" y="6" width="12" height="12" />
          </svg>
        </button>
        <button
          v-else
          class="sv-btn-send sv-btn-send-inline"
          :disabled="sending || (!text.trim() && !attachments.length) || !currentCharacterId"
          :title="sending ? '正在发送…' : '发送'"
          :aria-label="sending ? '正在发送' : '发送'"
          @click="send()"
        >
          <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <polygon points="5,3 19,12 5,21 5,3" />
          </svg>
        </button>
      </div>
    </div>
    </div>
  </footer>
</template>

<style scoped>
.sv-composer-actions { display: flex; align-items: center; gap: var(--space-1-5); flex: none; margin-left: auto; }
.sv-mode, .sv-auth-toggle { position: relative; }
.sv-mode button, .sv-auth-toggle button { position: relative; z-index: 1; }
.sv-mode.has-thumb button.active,
.sv-auth-toggle.has-thumb button.active { background: transparent; box-shadow: none; }
/* 桌面工具栏：统一控件高度 32px，框线退后，只有选中态承担强调。 */
@media (min-width: 768px) {
  .sv-mode, .sv-auth-toggle { border-width: var(--bw-thin); box-shadow: none; }
  .sv-mode button, .sv-auth-toggle button { min-height: 28px; height: 28px; padding-top: 0; padding-bottom: 0; }
  .sv-mode button:not(.active), .sv-auth-toggle button:not(.active) { background: transparent; }
  .sv-mode-idx { display: none; }
  .sv-composer-actions .sv-btn-attach { height: 32px; min-height: 32px; border-color: var(--sv-line-strong); box-shadow: none; }
  .sv-composer-actions .sv-btn-qbar-desktop {
    gap: 5px;
    padding: 0 10px;
    border-color: var(--sv-pink-medium);
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
    font-weight: 700;
  }
  .sv-composer-actions .sv-btn-qbar-desktop:hover {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-light);
    filter: brightness(0.97);
  }
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-open,
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-pinned {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg, #fff);
  }
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-open .sv-qbar-trigger-count,
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-pinned .sv-qbar-trigger-count {
    background: rgba(255, 255, 255, 0.22);
    color: var(--sv-accent-fg, #fff);
  }
  .sv-qbar-trigger-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--sv-white);
    color: var(--sv-pink-deep);
    font-size: 10.5px;
    font-weight: 800;
    line-height: 1;
  }
  .sv-composer-actions .sv-think-pill { height: 32px; }
  .sv-input-toolbar :deep(.sv-mp-trigger) { height: 32px; min-height: 32px; }
}
/* 折叠屏展开态 / 矮视口平板（768–1099px 或高度 <=780px）：
   收紧桌面输入坞垂直占位与工具栏间距，释放正文/首屏可视空间，避免底部输入卡占满近半屏幕。 */
@media (min-width: 768px) and (max-width: 1099px), (min-width: 768px) and (max-height: 780px) {
  .sv-inputbar {
    padding: var(--space-1-5) var(--space-3) var(--space-2);
  }
  .sv-inputbox textarea {
    min-height: 36px;
    max-height: 112px;
    padding: var(--space-1-5) var(--space-3) var(--space-1);
    line-height: 1.45;
  }
  .sv-composer-card .sv-input-toolbar {
    padding: var(--space-1) var(--space-2) var(--space-1-5);
    gap: var(--space-1-5);
  }
  .sv-mode button,
  .sv-auth-toggle button {
    padding-left: var(--space-1-5);
    padding-right: var(--space-1-5);
    font-size: 11.5px;
  }
  .sv-composer-actions {
    gap: var(--space-1-5);
  }
  .sv-composer-actions .sv-think-pill,
  .sv-composer-actions .sv-btn-qbar-desktop,
  .sv-input-toolbar :deep(.sv-mp-trigger) {
    height: 28px;
    min-height: 28px;
    font-size: 11.5px;
  }
  .sv-btn-send-inline {
    width: 30px;
    min-width: 30px;
    height: 28px;
  }
}
/* ===== 一体化输入卡：消除双层叠罗汉 + 清理旧聚焦红线与悬停纯黑残留 ===== */
.sv-composer-card {
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  box-shadow: var(--shadow-card);
  transition: border-color var(--dur-fast) var(--ease-standard), box-shadow var(--dur-fast) var(--ease-standard);
}
.sv-composer-card:focus-within {
  border-color: var(--sv-pink-deep);
  box-shadow: var(--shadow-pink-strong);
}
.sv-inputbox {
  align-items: flex-end;
  gap: var(--space-2);
  position: relative;
}
.sv-inputbox textarea {
  border: 0;
  background: transparent;
  line-height: var(--lh-ui);
  padding: var(--space-3) var(--space-3-5) var(--space-1-5);
  box-shadow: none;
}
.sv-inputbox textarea:focus,
.sv-inputbox textarea:focus-visible {
  border: 0;
  box-shadow: none;
  outline: none;
}
.sv-inputbox textarea::placeholder {
  color: var(--sv-ink-faint);
}
.sv-composer-card .sv-input-toolbar {
  padding: var(--space-1-5) var(--space-2-5) var(--space-2);
  border-top: 1px solid var(--sv-line);
}
.sv-btn-send-inline {
  width: 34px;
  min-width: 34px;
  height: 32px;
  padding: 0;
  border-radius: var(--radius);
}
/* 发送键：统一随主题主色，悬停仅提亮微抬，不再闪回纯黑 */
.sv-btn-send {
  box-shadow: var(--shadow-sm);
  transition: transform var(--dur-fast) var(--ease-standard),
    box-shadow var(--dur-fast) var(--ease-standard),
    filter var(--dur-fast) var(--ease-standard);
}
.sv-btn-send:hover:not(:disabled) {
  background: var(--sv-pink-dark);
  border-color: var(--sv-pink-dark);
  box-shadow: var(--shadow-hover);
  transform: translate(-2px, -2px);
}
.sv-btn-send:active:not(:disabled) {
  box-shadow: var(--shadow-press);
  transform: translate(2px, 2px);
}

/* 模型选择样式已随自定义 ModelPicker.vue 独立封装（彻底移除原生 <select>） */

/* 窄屏(<768px)单行极简输入条 + `+` 折叠抽屉：
   1) 常态仅保留 [ ＋ ] [ 输入框 ] [ 发送/停止 ] 单行圆润胶囊，彻底释放酒馆正文阅读视野；
   2) 低频的模型/模式/工具权限/思考强度/快捷回复/附件统一收拢进可随时展开的 `+` 卡片抽屉。 */
@media (max-width: 767px) {
  .sv-inputbar {
    position: relative;
    padding: 6px var(--space-2-5) 8px;
    border: 0;
    border-top: 1px solid var(--sv-line);
    background: var(--sv-surface);
  }
  .sv-composer-card.is-mobile-slim {
    border-radius: 22px;
    box-shadow: none;
  }
  .sv-inputbox.sv-mobile-slim-row {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    position: relative;
    padding: 4px 5px 4px 5px;
  }
  .sv-inputbox textarea {
    display: block;
    flex: 1;
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
    min-height: 36px;
    padding: 6px 4px;
    border: 0;
    background: transparent;
    font-size: 16px;
    line-height: 24px;
    overflow-y: hidden;
    scrollbar-width: none;
  }
  .sv-inputbox textarea::-webkit-scrollbar {
    display: none;
  }
  .sv-inputbox textarea:focus,
  .sv-inputbox textarea:focus-visible {
    border: 0;
    box-shadow: none;
    outline: none;
  }
  .sv-mobile-plus-btn {
    position: relative;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    margin-bottom: 1px;
    border: 0;
    border-radius: 999px;
    background: var(--sv-surface);
    color: var(--sv-ink-soft);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard);
  }
  .sv-mobile-plus-btn svg {
    transition: transform var(--dur-fast) var(--ease-standard);
  }
  .sv-mobile-plus-btn.open {
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-mobile-plus-btn.open svg {
    transform: rotate(45deg);
  }
  .sv-mobile-plus-dot {
    position: absolute;
    top: 5px;
    right: 5px;
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--sv-pink-deep);
  }
  .sv-btn-send {
    position: static;
    flex: none;
    width: 34px;
    min-width: 34px;
    height: 34px;
    min-height: 34px;
    margin-bottom: 1px;
    padding: 0;
    border: 1px solid var(--sv-pink-deep);
    border-radius: 999px;
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    box-shadow: none;
  }
  .sv-btn-send:disabled {
    background: var(--sv-surface);
    border-color: var(--sv-line-strong);
    color: var(--sv-ink-faint);
  }

  /* `+` 折叠抽屉面板 */
  .sv-mobile-composer-drawer {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-bottom: 8px;
    padding: 12px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 16px;
    background: var(--sv-white);
    box-shadow: var(--shadow-lg);
  }
  .sv-mcd-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .sv-mcd-action-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 38px;
    padding: 0 10px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 12px;
    background: var(--sv-surface);
    color: var(--sv-ink);
    font-size: var(--text-xs);
    font-weight: 600;
    cursor: pointer;
  }
  .sv-mcd-action-btn.active {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-mcd-badge {
    padding: 0 6px;
    border-radius: 999px;
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    font-size: 10px;
    line-height: 16px;
  }
  .sv-mcd-qr-panel {
    border: 1px solid var(--sv-line);
    border-radius: 12px;
    background: var(--sv-surface);
    overflow: hidden;
  }
  .sv-mcd-qr-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-bottom: 1px solid var(--sv-line);
    font-size: 11px;
  }
  .sv-mcd-qr-auto {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--sv-ink-dim);
    cursor: pointer;
  }
  .sv-mcd-qr-manage {
    padding: 2px 8px;
    font-size: 11px;
  }
  .sv-mcd-qr-list {
    display: flex;
    flex-direction: column;
    max-height: 148px;
    overflow-y: auto;
  }
  .sv-mcd-qr-item {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    width: 100%;
    padding: 8px 10px;
    border: 0;
    border-bottom: 1px solid var(--sv-line);
    background: transparent;
    color: var(--sv-ink);
    text-align: left;
    cursor: pointer;
  }
  .sv-mcd-qr-item:last-child { border-bottom: 0; }
  .sv-mcd-qr-item:active { background: var(--sv-pink-light); }
  .sv-mcd-qr-item b { font-size: var(--text-xs); font-weight: 700; }
  .sv-mcd-qr-item span {
    font-size: 11px;
    color: var(--sv-ink-faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .sv-mcd-qr-empty {
    padding: 12px 10px;
    font-size: 11px;
    color: var(--sv-ink-faint);
    text-align: center;
  }
  .sv-mcd-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .sv-mcd-label {
    flex: none;
    width: 52px;
    font-size: 11px;
    font-weight: 700;
    color: var(--sv-ink-faint);
  }
  .sv-mcd-model :deep(.sv-mp-wrap) {
    flex: 1;
    min-width: 0;
  }
  .sv-mcd-model :deep(.sv-mp-trigger) {
    width: 100%;
    height: 34px;
    min-height: 34px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 10px;
    background: var(--sv-surface);
    padding: 0 10px;
    font-size: var(--text-xs);
  }
  .sv-mcd-seg {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 4px;
    padding: 3px;
    border: 1px solid var(--sv-line);
    border-radius: 10px;
    background: var(--sv-surface);
  }
  .sv-mcd-seg-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  .sv-mcd-seg-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .sv-mcd-chip {
    min-height: 28px;
    padding: 0 4px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--sv-ink-soft);
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
  .sv-mcd-chip.active {
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
  }
  .sv-mcd-chip.warn {
    outline: 1px dashed var(--sv-pink-deep);
  }
  .sv-mcd-qbar-ops {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  .sv-mcd-qbar-btn {
    min-height: 32px;
    padding: 0 8px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 10px;
    background: var(--sv-surface);
    color: var(--sv-ink-soft);
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
  .sv-mcd-qbar-btn.active {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-mobile-qbar-btn {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    margin-bottom: 1px;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--sv-ink-soft);
    cursor: pointer;
  }
  .sv-mobile-qbar-btn.open {
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
}
.sv-btn-attach.is-qbar-open {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.sv-think-pill {
  flex: none;
  height: 30px;
  padding: 0 var(--space-2);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: 999px;
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  font-weight: 700;
  white-space: nowrap;
  cursor: pointer;
}
.sv-think-pill:hover {
  border-color: var(--sv-pink-deep);
  color: var(--sv-ink);
}
.sv-think-pill.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.sv-think-pill.warn {
  border-style: dashed;
}
</style>
