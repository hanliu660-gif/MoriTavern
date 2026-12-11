<script setup lang="ts">
// 设置区:MCP 服务(批次 6.2,L3 隔离;默认关;PLGM 3.2 加管理面)。
// 紧凑单行状态卡(名称/状态徽章/工具数/启停/重连/展开编辑) + 按需展开新增表单 + 吸底保存条。
import { onMounted, ref } from 'vue';
import { useAppStore } from '../../store';
import { storeToRefs } from 'pinia';
import type { McpServerConfig } from '../../api/types';
import * as mcpApi from '../../api/mcp';
import { askConfirm } from '../../composables/useFeedback';

withDefaults(defineProps<{
  /** 是否显示(embedded 模式按 activeSection 切换;standalone 恒 true) */
  show?: boolean;
}>(), {
  show: true,
});

const store = useAppStore();
const { mcpEnabled, mcpServers } = storeToRefs(store);

// ===== 运行状态(PLGM 3.2;辅助信息,拉取失败静默保留旧值,不阻塞设置编辑) =====
const statuses = ref<Record<string, mcpApi.McpServerStatus>>({});
const acting = ref<string | null>(null);
const expandedMap = ref<Record<number, boolean>>({});

function isExpanded(i: number): boolean {
  return Boolean(expandedMap.value[i]);
}
function toggleExpand(i: number): void {
  expandedMap.value = { ...expandedMap.value, [i]: !expandedMap.value[i] };
}

async function loadStatus(): Promise<void> {
  try {
    const r = await mcpApi.listMcpServers();
    const map: Record<string, mcpApi.McpServerStatus> = {};
    for (const s of r.servers) map[s.name] = s;
    statuses.value = map;
  } catch {
    // 状态只影响徽章展示;后端不可达/未启用时保持旧值
  }
}
function statusOf(name: string): mcpApi.McpServerStatus | undefined {
  return statuses.value[name];
}
const STATE_LABEL: Record<string, string> = {
  running: '运行中',
  failed: '失败',
  stopped: '已停止',
  disabled: '已禁用',
};
function stateLabel(state?: string): string {
  return (state && STATE_LABEL[state]) || '未装配';
}
function stateClass(state?: string): string {
  return state === 'running' ? 'done' : state === 'failed' ? 'fail' : state === 'stopped' ? 'pending' : '';
}

/** 重连 / 停止 / 启动(动作后刷新状态;失败展示原因) */
async function act(name: string, action: 'restart' | 'stop' | 'start'): Promise<void> {
  if (acting.value) return;
  acting.value = name;
  saveMsg.value = '';
  try {
    const fn =
      action === 'restart'
        ? mcpApi.restartMcpServer
        : action === 'stop'
          ? mcpApi.stopMcpServer
          : mcpApi.startMcpServer;
    await fn(name);
    await loadStatus();
  } catch (e) {
    saveMsg.value = `操作失败:${(e as Error).message}`;
  } finally {
    acting.value = null;
  }
}

// ===== 新增行表单(本地草稿,添加后清空) =====
const newName = ref('');
const newCommand = ref('');
const newArgs = ref('');

function argsText(s: McpServerConfig): string {
  return (s.args ?? []).join(' ');
}
function setArgs(s: McpServerConfig, v: string): void {
  s.args = v.split(/\s+/).filter(Boolean);
}

function addServer(): void {
  const name = newName.value.trim();
  const command = newCommand.value.trim();
  if (!name || !command) return;
  mcpServers.value.push({
    name,
    command,
    args: newArgs.value.split(/\s+/).filter(Boolean),
    enabled: true,
  });
  newName.value = '';
  newCommand.value = '';
  newArgs.value = '';
}

async function removeServer(index: number): Promise<void> {
  const target = mcpServers.value[index];
  if (!target) return;
  const ok = await askConfirm({
    title: '删除 MCP 服务器',
    message: `确定删除 MCP 服务器「${target.name || '未命名'}」？保存后生效。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  mcpServers.value.splice(index, 1);
  expandedMap.value = {};
}

// ===== 保存(全量替换语义;保存后点该行「重连」生效) =====
const saving = ref(false);
const saveMsg = ref('');

async function saveNow(): Promise<void> {
  saving.value = true;
  saveMsg.value = '';
  try {
    await store.saveSettings({
      mcp_enabled: mcpEnabled.value,
      mcp_servers: mcpServers.value,
    });
    saveMsg.value = '已保存,点该行「重连」即生效';
    setTimeout(() => (saveMsg.value = ''), 2500);
  } catch (e) {
    saveMsg.value = `保存失败:${(e as Error).message}`;
  } finally {
    saving.value = false;
  }
}

onMounted(() => void loadStatus());
</script>

<template>
  <div v-show="show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme blue" /> MCP 服务</div>
    <div class="sv-stack">
      <div class="sv-data-row">
        <div class="info">
          <b>启用 MCP 服务</b>
          <span>连接本机 MCP stdio 服务器，其工具以 mcp_ 前缀注入 Agent(未知工具默认按危险级需授权)。改配置后点该行「重连」即生效</span>
        </div>
        <button
          type="button"
          class="sv-btn ghost"
          :class="{ 'sv-btn-on': mcpEnabled }"
          :aria-pressed="mcpEnabled"
          @click="mcpEnabled = !mcpEnabled"
        >
          {{ mcpEnabled ? '已开启' : '已关闭' }}
        </button>
      </div>

      <div v-if="mcpServers.length === 0" class="sv-note">
        尚未配置 MCP 服务器，可展开下方「＋ 新增服务器」添加。
      </div>

      <!-- 紧凑服务器状态卡：默认单行，点「编辑」展开命令与参数 -->
      <div
        v-for="(s, i) in mcpServers"
        :key="`${s.name}-${i}`"
        class="kd-mcp-card"
        :class="{ 'is-disabled': !s.enabled }"
      >
        <div class="kd-mcp-head">
          <button
            type="button"
            class="kd-mcp-summary"
            :aria-expanded="isExpanded(i)"
            @click="toggleExpand(i)"
          >
            <strong class="kd-mcp-name">{{ s.name || '(未命名)' }}</strong>
            <span class="sv-badge" :class="stateClass(statusOf(s.name)?.state)">
              {{ stateLabel(statusOf(s.name)?.state) }}
            </span>
            <span v-if="statusOf(s.name)?.state === 'running'" class="sv-note-mini">
              工具 {{ statusOf(s.name)?.tool_count }} 个
            </span>
            <code class="kd-mcp-cmd-pill" :title="`${s.command} ${argsText(s)}`">
              {{ s.command || '未填命令' }}{{ argsText(s) ? ` ${argsText(s)}` : '' }}
            </code>
          </button>

          <div class="kd-mcp-ops">
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="acting === s.name"
              @click="act(s.name, 'restart')"
            >重连</button>
            <button
              v-if="statusOf(s.name)?.state === 'running'"
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="acting === s.name"
              @click="act(s.name, 'stop')"
            >停止</button>
            <button
              v-else
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="acting === s.name || !s.name.trim() || !s.command.trim()"
              @click="act(s.name, 'start')"
            >启动</button>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :class="{ 'sv-btn-on': s.enabled }"
              :aria-pressed="s.enabled"
              @click="s.enabled = !s.enabled"
            >{{ s.enabled ? '启用中' : '已停用' }}</button>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              @click="toggleExpand(i)"
            >{{ isExpanded(i) ? '收起 ▴' : '编辑 ▾' }}</button>
          </div>
        </div>

        <p v-if="statusOf(s.name)?.last_error" class="sv-note-mini err kd-mcp-err">
          {{ statusOf(s.name)?.last_error }}
        </p>

        <div v-show="isExpanded(i)" class="kd-mcp-body">
          <div class="sv-inp-row">
            <label class="sv-inp-tag">名称</label>
            <input v-model="s.name" class="sv-input" placeholder="如 filesystem" title="服务器名,注册工具前缀 mcp_{名称}_{工具}" />
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">命令</label>
            <input v-model="s.command" class="sv-input" placeholder="如 npx" title="可执行命令" />
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">参数</label>
            <input
              :value="argsText(s)"
              class="sv-input"
              placeholder="空格分隔,如 -y @modelcontextprotocol/server-filesystem"
              title="命令行参数(空格分隔)"
              @input="setArgs(s, ($event.target as HTMLInputElement).value)"
            />
          </div>
          <div class="kd-mcp-body-foot">
            <button type="button" class="sv-btn danger sv-btn-sm" @click="removeServer(i)">删除</button>
          </div>
        </div>
      </div>

      <!-- 新增服务器：默认折叠为一行，按需展开填写 -->
      <details class="kd-mcp-add">
        <summary class="kd-mcp-add-summary">＋ 新增服务器</summary>
        <div class="kd-mcp-add-body">
          <div class="sv-inp-row">
            <label class="sv-inp-tag">名称</label>
            <input v-model="newName" class="sv-input" placeholder="唯一名称" />
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">命令</label>
            <input v-model="newCommand" class="sv-input" placeholder="可执行命令" />
          </div>
          <div class="sv-inp-row">
            <label class="sv-inp-tag">参数</label>
            <input v-model="newArgs" class="sv-input" placeholder="空格分隔参数(可空)" />
          </div>
          <div class="kd-mcp-body-foot">
            <button type="button" class="sv-btn primary sv-btn-sm" :disabled="!newName.trim() || !newCommand.trim()" @click="addServer">
              添加到列表
            </button>
          </div>
        </div>
      </details>

      <p class="sv-note">
        改开关/服务器列表后点「保存 MCP 设置」,再点该行「重连」即生效(无需重启应用);「停止/启动」为显式动作，
        不受该行「启用/停用」影响。服务器启动失败只影响该台，失败原因显示在该行下方。
      </p>

      <div class="kd-mcp-sticky-bar">
        <div v-if="saveMsg" class="sv-feedback ok sv-feedback-flex">{{ saveMsg }}</div>
        <div class="kd-mcp-sticky-actions">
          <button type="button" class="sv-btn ghost" :disabled="!!acting" @click="loadStatus">刷新状态</button>
          <button type="button" class="sv-btn primary" :disabled="saving" @click="saveNow">
            {{ saving ? '保存中...' : '保存 MCP 设置' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-mcp-card {
  display: flex;
  flex-direction: column;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
}
.kd-mcp-card.is-disabled {
  opacity: 0.72;
}
.kd-mcp-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
}
.kd-mcp-summary {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
  border: 0;
  padding: 0;
  background: transparent;
  text-align: left;
  cursor: pointer;
  color: var(--sv-ink);
}
.kd-mcp-name {
  font-size: var(--text-sm);
}
.kd-mcp-cmd-pill {
  padding: 0 var(--space-1-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  color: var(--sv-ink-dim);
  font-size: var(--text-2xs);
  font-family: var(--font-mono);
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.kd-mcp-ops {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.kd-mcp-err {
  margin: 0;
  padding: 0 var(--space-3) var(--space-2);
}
.kd-mcp-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-top: var(--bw-thin) solid var(--sv-line);
}
.kd-mcp-body-foot {
  display: flex;
  justify-content: flex-end;
}
.kd-mcp-add {
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: var(--sv-surface);
}
.kd-mcp-add-summary {
  padding: var(--space-2-5) var(--space-3);
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-pink-deep);
  cursor: pointer;
}
.kd-mcp-add-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: 0 var(--space-3) var(--space-3);
}
.kd-mcp-sticky-bar {
  position: sticky;
  bottom: 0;
  z-index: 5;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-modal);
}
.kd-mcp-sticky-actions {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  margin-left: auto;
}
@media (max-width: 767px) {
  .kd-mcp-sticky-bar {
    position: static;
    bottom: auto;
    box-shadow: none;
  }
}
</style>
