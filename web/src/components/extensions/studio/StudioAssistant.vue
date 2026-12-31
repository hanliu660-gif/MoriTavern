<script setup lang="ts">
import { computed } from 'vue';
import type { Studio } from '../../../extensions/studio/usePluginStudio';
import { AI_FILE_BYTES, diffLines } from '../../../extensions/studio/proposal';
import { fileSize, readManifest, sizeLabel } from '../../../extensions/studio/files';
import Icon from '../../reader/Icon.vue';

const props = defineProps<{ studio: Studio }>();
const s = props.studio;
const instruction = computed({ get: () => s.work?.instruction ?? '', set: value => s.setInstruction(value) });
const texts = computed(() => s.work?.files.filter(f => f.text !== undefined) ?? []);
const selected = computed(() => texts.value.filter(f => s.selected.includes(f.path)));
const bytes = computed(() => selected.value.reduce((sum, item) => sum + fileSize(item), 0));
const labels = { added: '新增', changed: '修改', removed: '删除' };
const prefix = { added: '+ ', removed: '− ', same: '  ' };
const edits = computed(() => s.proposal?.edits.map(edit => ({ ...edit, diff: diffLines(edit.before, edit.after) })));
const extraPermissions = computed(() => {
  if (!s.proposal) return [];
  const next = readManifest(s.proposal.files);
  try {
    const current = readManifest(s.proposal.original.files);
    return next.permissions.filter(permission => !current.permissions.includes(permission));
  } catch { return next.permissions; }
});
function checked(e: Event) {
  return e.target instanceof HTMLInputElement && e.target.checked;
}
</script>

<template>
  <section class="ms-scroll ms-body ms-assistant" aria-label="AI 制作">
    <template v-if="s.proposal">
      <h3 class="ms-subhead">核对改动</h3>
      <p class="ms-message">{{ s.proposal.summary }}</p>
      <p v-if="s.conflict" role="alert" class="ms-risk">草稿在生成后发生了变化。请撤销新修改，或放弃提案后重新生成。</p>
      <p v-if="extraPermissions.length" class="ms-risk">请核对新增权限 · {{ extraPermissions.join('、') }}</p>
      <p v-for="(issue, index) in s.proposal.issues" :key="index" class="ms-risk">
        main.js 第 {{ issue.line }} 行 · {{ issue.message }}
      </p>
      <details v-for="edit in edits" :key="edit.path" class="ms-compare" open>
        <summary>{{ labels[edit.kind] }} · {{ edit.path }}</summary>
        <pre v-if="edit.diff" class="ms-diff"><span v-for="(item, i) in edit.diff" :key="i" :class="item.kind">{{ prefix[item.kind] + item.line }}</span></pre>
        <template v-else>
          <h4>修改前</h4><pre class="ms-snip">{{ edit.before || '空文件' }}</pre>
          <h4>修改后</h4><pre class="ms-snip">{{ edit.after || '空文件' }}</pre>
        </template>
      </details>
      <p class="ms-note">采纳会在本机保存修改前后的两个版本。不会运行或安装插件。</p>
      <div class="ms-bar">
        <button type="button" class="ms-btn" :disabled="!!s.busy" @click="s.rejectProposal()">放弃提案</button>
        <button type="button" class="ms-btn ms-primary" :disabled="s.conflict || !!s.busy" @click="s.applyProposal()">采纳并保存</button>
      </div>
    </template>

    <template v-else>
      <h3 class="ms-subhead">描述你想做的插件</h3>
      <textarea
        v-model="instruction" class="ms-ask ms-input" aria-label="给 AI 的制作说明"
        :readonly="!!s.busy" rows="6" maxlength="4000" placeholder="例如，在会话里放一个旅途札记面板。每次点击“记一笔”都加一条简短的旅行记录。" />
      <div class="ms-bar ms-between">
        <span class="ms-note">{{ instruction.length }} / 4000</span>
        <span :class="bytes > AI_FILE_BYTES ? 'ms-risk' : 'ms-note'">{{ sizeLabel(bytes) }} / 96 KiB</span>
      </div>
      <p class="ms-note">模型会收到本次说明和勾选的文本。发送前请检查敏感内容。二进制资源与酒馆会话不会发送。</p>
      <fieldset class="ms-choices" :disabled="!!s.busy">
        <legend>允许发送的文件</legend>
        <label v-for="item in texts" :key="item.path" class="ms-check">
          <input
            type="checkbox" :checked="s.selected.includes(item.path)" :aria-label="'发送 ' + item.path"
            @change="s.shareText(item.path, checked($event))">
          <span>{{ item.path }}</span><small>{{ sizeLabel(fileSize(item)) }}</small>
        </label>
        <label v-if="s.work?.history.length" class="ms-check">
          <input type="checkbox" :checked="s.sendHistory" aria-label="发送制作历史" @change="s.shareHistory(checked($event))">
          <span>发送最近的制作历史</span>
        </label>
      </fieldset>
      <details v-if="s.work?.history.length" class="ms-compare">
        <summary>已采纳的制作历史</summary>
        <div v-for="(turn, i) in s.work.history" :key="i" class="ms-turn">
          <strong>{{ turn.role === 'user' ? '你的要求' : '提案摘要' }}</strong>
          <p class="ms-message">{{ turn.text }}</p>
        </div>
      </details>
      <details class="ms-compare">
        <summary>查看将发送的内容</summary>
        <h4>制作说明</h4><pre class="ms-snip">{{ instruction.trim() || '未填写' }}</pre>
        <template v-for="item in selected" :key="item.path">
          <h4>{{ item.path }}</h4><pre class="ms-snip">{{ item.text || '空文件' }}</pre>
        </template>
        <template v-if="s.sendHistory">
          <pre v-for="(turn, i) in s.work?.history" :key="i" class="ms-snip">{{ turn.text }}</pre>
        </template>
      </details>
      <button v-if="s.busy === 'generate'" type="button" class="ms-btn ms-full" @click="s.cancelGeneration()">取消生成</button>
      <button
        v-else type="button" class="ms-btn ms-primary ms-full"
        :disabled="!!s.busy || !instruction.trim() || bytes > AI_FILE_BYTES" @click="s.generate()">
        <Icon name="send" :size="16" />生成提案
      </button>
      <p class="ms-note">每次最多修改 8 个文本文件。生成后可以逐行核对，再决定是否采纳。</p>
    </template>
  </section>
</template>
