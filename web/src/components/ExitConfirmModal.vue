<script setup lang="ts">
// 阅读菜单、设置、桌面窗口关闭和 Android 返回共用一个显式确认。
import { useComposerDraftsStore } from '../stores/composerDrafts';
import { computed, ref } from 'vue';
import { useDialogFocus } from '../composables/useDialogFocus';
import { useAppStore } from '../store';
import { isAndroidTauri } from '../platform';
import { showToast } from '../composables/useFeedback';

const store = useAppStore();
const dialog = ref<HTMLElement | null>(null);
const confirming = ref(false);
useDialogFocus(dialog, cancel);
const drafts = useComposerDraftsStore();
const draftHint = computed(() => {
  const { text, attachments } = drafts.exitDrafts();
  const notes = [];
  if (text === 'saved') notes.push('聊天草稿文字已保存在本机。');
  if (text === 'unsafe') notes.push('部分聊天草稿未能确认保存，请先复制文字。');
  if (attachments) notes.push('未发送的附件需要重新添加。');
  notes.push('请先保存还在编辑的设置和表单。');
  return notes.join('');
});

/** 是否展示返回取消提示(仅 Android 有返回键语义) */
const showBackHint = computed(() => isAndroidTauri);

/** 取消退出:关弹窗并通知壳复位兜底标记(失败仅记日志,不阻断关闭弹窗) */
async function cancel(): Promise<void> {
  if (confirming.value) return;
  store.cancelExit();
  try {
    const { emit } = await import('@tauri-apps/api/event');
    await emit('kedai://close-cancelled');
  } catch (e) {
    console.debug('[kedai] 取消退出通知未送达(非 Tauri 环境可忽略)', e);
  }
}

/** 确认退出:壳收到后清理端口残留并结束进程(本弹窗随进程一同消失,无需自关) */
async function confirm(): Promise<void> {
  if (confirming.value) return;
  confirming.value = true;
  try {
    const { emit } = await import('@tauri-apps/api/event');
    await emit('kedai://exit-app');
  } catch (e) {
    confirming.value = false;
    // 事件送不出去时明确告知用户,而不是留一个点了没反应的按钮
    console.warn('[kedai] 退出请求发送失败', e);
    showToast('退出请求发送失败，请手动关闭窗口', 'error');
  }
}
</script>

<template>
  <div class="sv-modal-mask" @click.self="cancel">
    <div
      ref="dialog" class="sv-modal exit-modal" role="alertdialog" aria-modal="true"
      aria-labelledby="exit-title" aria-describedby="exit-details" tabindex="-1"
    >
      <div class="sv-modal-head">
        <h2 id="exit-title" class="sv-head-title">
          <span class="sv-supreme red" />
          退出酒馆
        </h2>
        <button class="sv-btn ghost sv-btn-square" title="取消" aria-label="取消退出" :disabled="confirming" @click="cancel">✕</button>
      </div>

      <div class="sv-modal-body">
        <!-- 提问做主标题:比普通说明文字更重,用户一眼看到要决定什么 -->
        <p class="exit-question">确定要退出酒馆吗？</p>
        <p class="exit-sub">退出前，请检查生成进度和未保存的改动。</p>

        <ul id="exit-details" class="exit-warn">
          <li>
            <span class="exit-warn-mark" aria-hidden="true" />
            <span class="exit-warn-text">
              <b>正在生成的回复或图片会中断</b>
              <em>已保存的消息和图片仍可查看。</em>
            </span>
          </li>
          <li>
            <span class="exit-warn-mark" aria-hidden="true" />
            <span class="exit-warn-text">
              <b>未保存的编辑内容将丢失</b>
              <em>{{ draftHint }}</em>
            </span>
          </li>
        </ul>

        <!-- 返回键只取消确认 -->
        <p v-if="showBackHint" class="exit-tip">
          <b>再次按返回键会取消退出。</b>
        </p>

        <!-- 构成主义签名:红斜线 + 黑方块,与全站装饰语言一致(纯装饰,不参与交互) -->
        <div class="exit-mark" aria-hidden="true">
          <span class="sv-diagonal lg" />
          <span class="sv-supreme" />
        </div>
      </div>

      <div class="sv-modal-foot exit-foot">
        <button class="sv-btn primary exit-cancel" data-dialog-initial :disabled="confirming" @click="cancel">取消</button>
        <button class="sv-btn danger exit-confirm" :disabled="confirming" @click="confirm">退出酒馆</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* 卡面比默认 sm(480px)略宽:后果清单是两行「标题 + 说明」的结构,窄了会挤成多行 */
.exit-modal {
  max-width: 520px;
}

.sv-head-title {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}

/* 主体提问:最大字号,作为视觉主标题(用户第一眼要读到的就是它) */
.exit-question {
  margin: 0;
  color: var(--sv-ink);
  font-size: 17px;
  font-weight: 900;
  letter-spacing: 0.02em;
}

.exit-sub {
  margin: var(--space-2) 0 0;
  font-size: 12px;
  color: var(--sv-ink-soft);
  line-height: 1.6;
}

/* 后果清单:每项一个黑方块标记 + 「标题 + 说明」两行,层次比纯列表清楚 */
.exit-warn {
  margin: var(--space-3-5) 0 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}

.exit-warn li {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2-5);
  font-size: 12px;
  line-height: 1.6;
}

.exit-warn-mark {
  flex: none;
  width: 8px;
  height: 8px;
  margin-top: 0.45em;
  background: var(--sv-red);
}

.exit-warn-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.exit-warn-text b {
  color: var(--sv-ink);
  font-size: 13px;
}

.exit-warn-text em {
  font-style: normal;
  color: var(--sv-ink-soft);
}

/* 二次返回键提示:描边小条,与后果清单区分层级(这是操作提示,不是后果) */
.exit-tip {
  margin: var(--space-3-5) 0 0;
  padding: var(--space-2) var(--space-2-5);
  border: var(--bw-hair) dashed var(--sv-line-strong);
  font-size: 12px;
  line-height: 1.6;
  color: var(--sv-ink-soft);
}
.exit-tip b { color: var(--sv-ink); }

/* 底部装饰:斜线 + 方块右对齐收尾,呼应至上主义签名 */
.exit-mark {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2-5);
  margin-top: 18px;
}

.exit-mark .sv-supreme {
  width: 8px;
  height: 8px;
}

/* 按钮区:退出(危险)给更大的点击面积并占主位,取消退居次位——
   但取消仍是默认焦点(误触退出代价高,不鼓励盲按回车) */
.exit-foot {
  gap: var(--space-2-5);
}
.exit-cancel {
  flex: 0 0 auto;
  min-width: 96px;
}
.exit-confirm {
  flex: 1;
  font-weight: 700;
  letter-spacing: 0.04em;
}
</style>
