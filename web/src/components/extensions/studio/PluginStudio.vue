<script setup lang="ts">
import { reactive, ref } from 'vue';
import { useDialogFocus } from '../../../composables/useDialogFocus';
import type { StudioHandle, StudioHost, StudioSource } from '../../../extensions/studio-contract';
import { usePluginStudio } from '../../../extensions/studio/usePluginStudio';
import Icon from '../../reader/Icon.vue';
import { useLocalPanel } from '../../../composables/useLocalPanel';

const props = defineProps<{ host: StudioHost; initial?: StudioSource }>();
const s = reactive(usePluginStudio(() => props.host, props.initial));
defineExpose<StudioHandle>({ requestClose: s.requestClose });
const { component: Workspace, failed: loadFailed, retry } = useLocalPanel(
  () => !!s.work, () => import('./StudioWorkspace.vue'),
);
const dialog = ref<HTMLElement | null>(null);
useDialogFocus(dialog, () => s.answer('cancel'));
function updateName(e: Event) {
  if (e.target instanceof HTMLInputElement) s.setName(e.target.value);
}
const date = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit',
});
</script>

<template>
  <section class="mori-studio" aria-label="插件工作台">
    <div class="ms-content" :inert="!!s.question">
      <header v-if="s.work" class="ms-top">
        <div class="ms-title">
          <button type="button" class="ms-btn ms-quiet" :disabled="s.locked" @click="s.goHome()">
            <Icon name="library" :size="17" />全部草稿
          </button>
          <input
            class="ms-name" aria-label="草稿名称" title="草稿名称只用于本机管理" placeholder="草稿名称"
            :value="s.work.name" :disabled="s.locked" maxlength="100" @input="updateName">
          <span class="ms-note ms-state" :class="{ changed: s.dirty }">{{ s.dirty ? '未保存' : '已保存' }}</span>
        </div>
        <div class="ms-tools" role="group" aria-label="插件操作">
          <button type="button" class="ms-btn" :disabled="!!s.busy" @click="s.save()">保存版本</button>
          <button type="button" class="ms-btn" :disabled="!!s.busy" @click="s.perform('check')">检查插件</button>
          <button type="button" class="ms-btn ms-primary" :disabled="!!s.busy" @click="s.simulate()">运行预览</button>
          <button type="button" class="ms-btn" :disabled="!!s.busy" @click="s.perform('pack')">导出插件</button>
          <button type="button" class="ms-btn" :disabled="!!s.busy" @click="s.perform('install')">安装插件</button>
        </div>
      </header>

      <div v-if="s.progress || s.error || s.notice || s.storageIssue" class="ms-alerts">
        <span v-if="s.progress" role="status">{{ s.progress }}</span>
        <span v-else-if="s.error" role="alert" class="ms-risk">{{ s.error }}</span>
        <span v-else-if="s.notice" role="status">{{ s.notice }}</span>
        <div v-if="s.storageIssue" class="ms-bar ms-risk">
          <span>本机草稿库暂不可用。{{ s.storageIssue }}</span>
          <button type="button" class="ms-btn" :disabled="s.listing" @click="s.refresh()">重试</button>
        </div>
      </div>

      <div v-if="!s.work" class="ms-home-scroll">
        <div class="ms-home">
          <header class="ms-lead">
            <div>
              <h2>从一个想法开始</h2>
              <p>手写插件，或请 AI 提出修改。先在模拟会话中试用，满意后再安装。</p>
            </div>
            <button type="button" class="ms-btn ms-primary" :disabled="!!s.busy" @click="s.openSource()">
              <Icon name="plus" />新建空白插件
            </button>
          </header>
          <section v-if="host.examples.length" class="ms-examples">
            <h3 class="ms-subhead">从示例开始</h3>
            <div class="ms-samples">
              <button
                v-for="example in host.examples" :key="example.id" type="button" class="ms-sample"
                :aria-label="'打开示例 ' + example.name"
                :aria-busy="s.loadingExample === example.id"
                :disabled="!!s.busy || s.loadingExample === example.id" @click="s.openExample(example)">
                <Icon :name="example.id === 'mori.paper' ? 'palette' : 'notebook-pen'" :size="25" />
                <span><strong>{{ example.name }}</strong><small>{{ s.loadingExample === example.id ? '正在读取示例…' : example.summary }}</small></span>
                <Icon name="chevron-right" />
              </button>
            </div>
          </section>
          <section>
            <div class="ms-bar ms-between">
              <h3 class="ms-subhead">本机草稿</h3>
              <button type="button" class="ms-btn ms-quiet" :disabled="s.listing || !!s.busy" @click="s.refresh()">刷新</button>
            </div>
            <p class="ms-note">仅保存在这台设备的当前资料库中。清除应用数据前，请先导出需要的插件包。</p>
            <p v-if="s.listing && !s.drafts.length" class="ms-placeholder">正在读取草稿…</p>
            <p v-else-if="!s.drafts.length && !s.storageIssue" class="ms-placeholder">保存第一个版本后，草稿会出现在这里。</p>
            <ul v-else class="ms-list">
              <li v-for="item in s.drafts" :key="item.id" class="ms-draft">
                <button
                  type="button" class="ms-draft-link" :disabled="!!s.busy" :aria-label="'打开草稿 ' + item.name"
                  @click="s.load(item.id)">
                  <strong>{{ item.name }}</strong>
                  <small>版本 {{ item.revision }} · {{ date.format(item.time) }}</small>
                </button>
                <button
                  type="button" class="ms-btn ms-quiet ms-risk" :disabled="!!s.busy"
                  :aria-label="'删除草稿 ' + item.name" @click="s.removeDraft(item)">删除</button>
              </li>
            </ul>
          </section>
        </div>
      </div>

      <Workspace v-else-if="Workspace" :studio="s" />
      <div v-else-if="loadFailed" role="alert" class="ms-body ms-scroll">
        未能加载编辑区。草稿仍在，可以重试或返回草稿列表。
        <button type="button" class="ms-btn" @click="retry">重试编辑区</button>
      </div>
      <p v-else role="status" class="ms-body">正在加载编辑区…</p>
    </div>

    <div v-if="s.question" class="ms-shade">
      <section
        ref="dialog" data-dialog-sheet role="alertdialog" tabindex="-1" aria-modal="true"
        :aria-label="s.question.title" class="ms-dialog">
        <h3 class="ms-subhead">{{ s.question.title }}</h3>
        <p>{{ s.question.body }}</p>
        <div class="ms-bar">
          <button type="button" class="ms-btn" data-dialog-initial @click="s.answer('cancel')">取消</button>
          <button type="button" class="ms-btn ms-risk" @click="s.answer('confirm')">{{ s.question.confirmLabel }}</button>
          <button v-if="s.question.allowSave" type="button" class="ms-btn ms-primary" @click="s.answer('save')">保存并离开</button>
        </div>
      </section>
    </div>
  </section>
</template>

<style src="./studio.css"></style>
