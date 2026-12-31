<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 宏调试面板(阶段六 6b):模板输入 + 「展开」按钮手动触发(避免击键防抖复杂度),
// 可选上下文区(角色名/用户名/变量 key::value 行,供 {{getvar::}} 调试),
// 展开结果只读展示;未知宏保留原样提示。
import { ref } from 'vue';
import { useAppStore } from '../store';
import * as api from '../api';
import { parseVarsLines } from '../api/macros';
import { useDialogFocus } from '../composables/useDialogFocus';

const props = defineProps<{ embedded?: boolean }>();
const store = useAppStore();

const text = ref('');
const characterName = ref('');
const userName = ref('');
/** 变量文本区(每行 key::value) */
const varsLines = ref('');
const expanded = ref('');
const expanding = ref(false);
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const modalMask = ref<HTMLElement | null>(null);
const close = (): void => {
  store.macrosOpen = false;
};
if (!props.embedded) useDialogFocus(modalMask, close);

async function expandNow(): Promise<void> {
  if (expanding.value) return;
  if (!text.value.trim()) {
    expanded.value = '';
    msg.value = { kind: 'ok', text: '输入为空,请在模板里填写 {{...}} 宏' };
    return;
  }
  expanding.value = true;
  msg.value = null;
  try {
    const ctx: api.MacroExpandCtx = {
      character_name: characterName.value || undefined,
      user_name: userName.value || undefined,
      vars: Object.keys(parseVarsLines(varsLines.value)).length ? parseVarsLines(varsLines.value) : undefined,
    };
    expanded.value = await api.expandMacros(text.value, ctx);
  } catch (err) {
    msg.value = { kind: 'err', text: `展开失败:${(err as Error).message}` };
  } finally {
    expanding.value = false;
  }
}

const MACRO_HINTS = [
  '{{char}} 角色名', '{{user}} 用户', '{{time}} 时间', '{{datetime}} 日期时间',
  '{{random:1,100}} 随机数', '{{roll:1d20}} 骰子', '{{newline}} 换行',
  '{{lastMessage}} 上一条消息', '{{lastUserMessage}} 最近用户消息', '{{lastCharMessage}} 最近角色消息',
  '{{firstMessage}} 首条消息', '{{personality}} 个性', '{{scenario}} 情景',
  '{{setvar::键::值}} 设置变量', '{{addvar::键::追加}} 追加变量', '{{getvar::键}} 读取变量',
  '{{trim}} 修饰下一宏去空白', '{{//注释}} 注释到行尾',
];
</script>

<template>
  <div ref="modalMask" :class="embedded ? 'diagnostic-detail' : 'sv-modal-mask'" @click.self="!embedded && close()">
    <div :class="{ 'sv-modal wb-modal': !embedded }" :role="embedded ? undefined : 'dialog'" :aria-modal="!embedded || undefined" aria-label="宏预览">
      <ToolWindowHead v-if="!embedded" title="宏预览" icon="terminal" @close="close" />
      <div :class="{ 'sv-modal-body': !embedded }">
        <div class="sv-field">
          <p class="sv-note">宏是会被替换的占位符。例如 <code v-pre>{{char}}</code> 代表角色名。写卡时可以在这里预览替换结果，不会发送对话。</p>
          <p class="sv-note">可填入测试用的称呼和角色名。变量每行一个，格式是 <code>好感::88</code>。</p>
        </div>
        <!-- 模板输入 -->
        <div class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme yellow" /> 模板</div>
          <textarea
            v-model="text"
            rows="6"
            class="sv-input sv-area"
            placeholder="如:{{char}} 对 {{user}} 说 {{getvar::好感}}"
            spellcheck="false"
          ></textarea>
          <div class="sv-wb-edit-foot">
            <button class="sv-btn primary sv-btn-sm" :disabled="expanding" @click="expandNow">
              {{ expanding ? '展开中…' : '展开' }}
            </button>
          </div>
        </div>

        <!-- 可选上下文 -->
        <div class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme pink" /> 上下文(可选)</div>
          <div class="flex items-center gap-2">
            <input v-model="characterName" type="text" class="sv-input sv-wb-comment" placeholder="角色名({{char}})" spellcheck="false" />
            <input v-model="userName" type="text" class="sv-input sv-wb-comment" placeholder="用户名({{user}},默认「用户」)" spellcheck="false" />
          </div>
          <textarea
            v-model="varsLines"
            rows="4"
            class="sv-input sv-area mt-1.5"
            placeholder="变量(每行 键::值,如:好感::88&#10;开关::true)"
            spellcheck="false"
          ></textarea>
        </div>

        <!-- 展开结果 -->
        <div class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme green" /> 展开结果</div>
          <div v-if="!expanded && !msg" class="sv-empty" style="padding: var(--space-4) var(--space-3)">
            <p style="font-size: 12px">点击「展开」查看结果。未知宏会保留原样。</p>
          </div>
          <pre v-else class="sv-input" style="white-space: pre-wrap; line-height: 1.7; margin: 0; min-height: 60px">{{ expanded }}</pre>
          <div v-if="msg" class="sv-feedback" :class="msg.kind" style="margin-top: var(--space-1-5)">{{ msg.text }}</div>
        </div>

        <!-- 常用宏速查 -->
        <div class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme purple" /> 常用宏速查</div>
          <p class="sv-note" style="margin: 0; line-height: 2">{{ MACRO_HINTS.join(' · ') }}</p>
        </div>
      </div>

      <div v-if="!embedded" class="sv-modal-foot">
        <button class="sv-btn primary" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>
