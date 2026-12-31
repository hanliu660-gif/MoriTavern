<script setup lang="ts">
import { ref, watch } from 'vue';
import { useAppStore } from '../store';
import { storeToRefs } from 'pinia';

const store = useAppStore();
const { agent } = storeToRefs(store);
const openKeys = ref<Set<string>>(new Set());
function isOpen(key: string): boolean {
  return openKeys.value.has(key);
}
function toggle(key: string): void {
  const next = new Set(openKeys.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  openKeys.value = next;
}


watch(() => store.chatRevision, () => { openKeys.value = new Set(); });
function toolStatusDot(status: string): { cls: string; icon: string } {
  if (status === 'running') return { cls: 'running', icon: '...' };
  if (status === 'done') return { cls: 'done', icon: '✓' };
  if (status === 'error') return { cls: 'error', icon: '✗' };
  return { cls: 'authorization_required', icon: '!' };
}

/** 工具调用状态中文文案 */
function toolStatusText(status: string): string {
  if (status === 'running') return '执行中';
  if (status === 'done') return '完成';
  if (status === 'error') return '失败';
  return '待授权';
}

/** 工具出参序列化(展示用) */
function outputText(v: unknown): string {
  return typeof v === 'string' ? v : JSON.stringify(v, null, 2);
}

/** tab 激活(v-show 常驻)/挂载/切换任务且记录为空时,主动拉取一次调用记录 */
</script>
<template>
  <div class="sv-calltrace-tab">
      <div>
        <div class="sv-agent-section-label">推理链({{ agent.chain.length }})</div>
        <ol v-if="agent.chain.length" class="sv-timeline">
          <li v-for="(c, i) in agent.chain" :key="i" class="sv-timeline-item">
            {{ c.text }}
            <span v-if="c.detail" class="step-detail">{{ c.detail }}</span>
          </li>
        </ol>
        <div v-else class="sv-empty panel">
          <p class="sv-note-mini">暂无调用记录</p>
        </div>
      </div>

      <div>
        <div class="sv-agent-section-label">工具调用({{ agent.toolCalls.length }})</div>
        <template v-if="agent.toolCalls.length">
          <div
            v-for="(t, i) in agent.toolCalls"
            :key="t.callId ?? i"
            class="sv-tool-panel-card"
            :class="{ running: t.status === 'running', failed: t.status === 'error' }"
          >
            <div class="tool-name">
              <span class="tool-status" :class="toolStatusDot(t.status).cls">
                {{ toolStatusDot(t.status).icon }}
              </span>
              {{ t.name }}
              <span
                v-if="t.risk"
                class="sv-badge sv-ml-auto"
                :class="t.risk === 'safe' ? 'done' : t.risk === 'sensitive' ? 'pending' : 'fail'"
              >{{ t.risk }}</span>
              <span class="sv-badge" :class="t.status === 'done' ? 'done' : t.status === 'error' ? 'fail' : t.status === 'running' ? 'run' : 'pending'">
                {{ toolStatusText(t.status) }}
              </span>
            </div>
            <div v-if="t.output !== undefined" class="sv-mt6">
              <button type="button" class="sv-tool-io-toggle" @click="toggle('out:' + (t.callId ?? i))">
                {{ isOpen('out:' + (t.callId ?? i)) ? '收起输出' : '展开输出' }}
              </button>
              <pre v-if="isOpen('out:' + (t.callId ?? i))" class="sv-calltrace-pre">{{ outputText(t.output) }}</pre>
            </div>
          </div>
        </template>
        <div v-else class="sv-empty panel">
          <p class="sv-note-mini">暂无调用记录</p>
        </div>
      </div>
  </div>
</template>
