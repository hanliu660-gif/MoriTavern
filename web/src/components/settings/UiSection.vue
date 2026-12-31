<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import type { useDataManager } from '../../composables/useDataManager';
import type { HtmlRenderDepth } from '../../stores/uiPrefs';

const HTML_DEPTH_OPTIONS: Array<{ value: HtmlRenderDepth; label: string }> = [
  { value: 3, label: '最近 3 楼' },
  { value: 5, label: '最近 5 楼（推荐）' },
  { value: 10, label: '最近 10 楼' },
  { value: 0, label: '全部楼层' },
];

const props = withDefaults(defineProps<{
  /** 共享撤销快照与脚本授权操作。 */
  state: ReturnType<typeof useDataManager>;
  show?: boolean;
}>(), {
  show: true,
});

const { characterLabel, confirmRevokeScriptAuthorization, undoEnabled, undoSaving, undoMsg, saveUndoEnabled } = props.state;
function toggleUndo(): void {
  if (undoSaving.value) return;
  undoEnabled.value = !undoEnabled.value;
  void saveUndoEnabled();
}

const store = useAppStore();
const { scriptAuthorizations } = storeToRefs(store);
</script>

<template>
  <div v-show="props.show" class="sv-datalist utilitySettings">
    <div class="sv-data-row">
      <div class="info">
        <b>后台生成完成通知</b>
        <span>回复完成时提醒我。通知可能显示角色名和回复摘要。</span>
      </div>
      <button
        type="button" class="sv-btn ghost" aria-label="后台生成完成通知"
        :class="{ 'sv-btn-on': store.notifyOnBackgroundReply }"
        :aria-pressed="store.notifyOnBackgroundReply"
        @click="store.setNotifyOnBackgroundReply(!store.notifyOnBackgroundReply)"
      >
        {{ store.notifyOnBackgroundReply ? '已开启' : '已关闭' }}
      </button>
    </div>
    <div class="sv-data-row">
      <div class="info">
        <b>工具回退快照</b>
        <span>修改变量或记忆前保存快照，便于撤销。</span>
        <span v-if="undoMsg" role="status" :class="{ 'sv-feedback err': undoMsg.startsWith('保存失败') }">{{ undoMsg }}</span>
      </div>
      <button
        type="button" class="sv-btn ghost" aria-label="工具回退快照"
        :class="{ 'sv-btn-on': undoEnabled }" :aria-pressed="undoEnabled"
        :disabled="undoSaving" @click="toggleUndo"
      >
        {{ undoSaving ? '保存中…' : undoEnabled ? '已开启' : '已关闭' }}
      </button>
    </div>
    <div class="sv-data-row detail">
      <div class="info">
        <b>前端渲染深度</b>
        <span>自动显示近期消息的互动卡片。更早的卡片可点开查看。</span>
      </div>
      <div class="depth" role="group" aria-label="前端渲染深度">
        <button
          v-for="opt in HTML_DEPTH_OPTIONS" :key="opt.value" type="button"
          class="sv-btn ghost" :class="{ 'sv-btn-on': store.htmlRenderDepth === opt.value }"
          :aria-pressed="store.htmlRenderDepth === opt.value"
          @click="store.setHtmlRenderDepth(opt.value)"
        >
          {{ opt.label }}
        </button>
      </div>
    </div>
    <div class="sv-data-row detail">
      <div class="info">
        <b>脚本授权记录</b>
        <span v-if="scriptAuthorizations.length">本机已授权的角色卡。撤销后仍可显示静态 HTML。</span>
        <span v-else>暂无已授权角色卡。</span>
      </div>
      <div v-for="grant in scriptAuthorizations" :key="grant.characterId" class="grant">
        <div class="info">
          <b>{{ characterLabel(grant.characterId) }}</b>
          <span>{{ new Date(grant.authorizedAt).toLocaleString('zh-CN', { hour12: false }) }}</span>
        </div>
        <button
          type="button" class="sv-btn ghost" :aria-label="'撤销' + characterLabel(grant.characterId) + '的脚本授权'"
          @click="confirmRevokeScriptAuthorization(grant.characterId)"
        >撤销</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.utilitySettings .info { display:grid; gap:var(--space-1); overflow-wrap:anywhere }
.utilitySettings .info b { font-size:14px }
.utilitySettings .info span { font-size:12px; line-height:1.6 }
.utilitySettings .sv-data-row { flex-wrap:nowrap }
.utilitySettings .detail { flex-direction:column; align-items:stretch; container-type:inline-size }
.utilitySettings .sv-btn { flex:none; min-height:40px; white-space:normal }
.depth { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:var(--space-2) }
@container (min-width: 520px) { .depth { grid-template-columns:repeat(4,minmax(0,1fr)) } }
.depth .sv-btn { padding-inline:var(--space-1); min-width:0 }
.grant { display:flex; align-items:center; justify-content:space-between; gap:var(--space-2); padding-top:var(--space-2); border-top:1px solid var(--sv-line) }
.grant .info { min-width:0 }
</style>
