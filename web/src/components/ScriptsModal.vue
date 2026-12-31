<script setup lang="ts">
import { useDraftExit } from '../composables/useDraftExit';
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 用户脚本管理模态框(阶段三 3c):ScriptTree 树形编辑。
//   - 两级作用域:global(全应用)/ character(随角色卡 extensions.tavern_helper 导出)
//   - 树形列表:顶层 script / folder;folder 内可再含 script(一层)
//   - 编辑面板:名称/启用/内容(script)、图标/子脚本(folder)、按钮组(script)
//   - 保存:全量 PUT /api/scripts/tree(角色脚本在下次消息生成后由后端执行)
import { ref, computed, defineAsyncComponent, onMounted } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useCharacterEditor } from '../stores/characterEditor';
import { isAndroid } from '../platform';
import * as api from '../api';
import { openScriptPanel, reloadGlobalScripts } from '../composables/useGlobalTavernScripts';
import { analyzeTavernScriptCapabilities } from '../utils/tavernScriptDetect';
import { useDialogFocus } from '../composables/useDialogFocus';
import { askConfirm } from '../composables/useFeedback';
import {
  isHighPrivilegeScriptsEnabled,
  setHighPrivilegeScriptsEnabled,
} from '../utils/scriptPrivilege';
import SkeletonBlock from './SkeletonBlock.vue';
import ScriptsRegexTab from './ScriptsRegexTab.vue';

// 默认正则页同步挂载以便检查未保存草稿；确认切换到变量页后才加载树形视图。
const ScriptsMvuTab = defineAsyncComponent({
  loader: () => import('./ScriptsMvuTab.vue'),
  loadingComponent: SkeletonBlock,
});

type ScriptsHubTab = 'regex' | 'mvu' | 'scripts';

const store = useAppStore();
const { characters, currentCharacterId, regexScripts, presetRegexScripts, currentCharacter, mvuVariables } =
  storeToRefs(store);

const editorTarget = useCharacterEditor().take('scriptsOpen', currentCharacterId.value);
const targetId = editorTarget.id;
// 正则和 MVU 属于正在阅读的对话。从另一份角色档案进来时只打开该卡脚本。
const fromOtherCharacter = targetId !== currentCharacterId.value;
const activeTab = ref<ScriptsHubTab>(fromOtherCharacter ? 'scripts' : 'regex');
const activeRegexCount = computed<number>(() => {
  const g = regexScripts.value.filter((r) => r.enabled).length;
  const p = presetRegexScripts.value.filter((r) => r.enabled).length;
  const c = (currentCharacter.value?.regex_scripts ?? []).filter((r) => r.enabled).length;
  return g + p + c;
});
const mvuGroupCount = computed<number>(() => {
  const stat = mvuVariables.value?.stat_data;
  if (!stat || typeof stat !== 'object') return 0;
  return Object.keys(stat).filter((k) => k !== '$meta').length;
});

const scope = ref<api.ScriptScope>(targetId ? 'character' : 'global');
/** 角色级脚本的目标角色(默认取当前选中角色) */
const characterId = ref<string>(targetId ?? '');
const trees = ref<api.ScriptTree>([]);
const loaded = ref(false);
const loadFailed = ref(false);
const scriptOwner = computed(() => characters.value.find(c => c.id === characterId.value));
const canWriteTree = computed(() => loaded.value && !loadFailed.value && (scope.value === 'global' || !!characterId.value));
const canOpenPanel = computed(() => scope.value === 'global' ||
  (characterId.value === currentCharacterId.value && !store.chatUnavailable));
const saving = ref(false);
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
/** 正在编辑的节点位置:folder=顶层索引(null=顶层 script),script=子脚本索引(null=节点本身是 folder/顶层 script) */
const editing = ref<{ folder: number | null; script: number | null } | null>(null);
// ===== 导入导出(阶段六 6e) =====
/** 导出时仅保留 data/button(按 export_with 语义剥离 content/info) */
const onlyDataButton = ref(false);
/** 高权限脚本写入独立安全开关（默认关闭；与逐卡 JS 授权独立） */
const highPrivilegeEnabled = ref(isHighPrivilegeScriptsEnabled());
function onToggleHighPrivilege(): void {
  highPrivilegeEnabled.value = setHighPrivilegeScriptsEnabled(highPrivilegeEnabled.value);
  msg.value = {
    kind: 'ok',
    text: highPrivilegeEnabled.value
      ? '已开启高权限脚本写入（允许已授权脚本修改世界书条目与高权限 RPC）'
      : '已关闭高权限脚本写入（恢复默认安全只读限制）',
  };
}
const exporting = ref(false);
const importing = ref(false);
/** 导入后已替换列表但未保存(提示用户点「保存脚本」写入) */
const imported = ref(false);
const importFile = ref<HTMLInputElement | null>(null);

const modalMask = ref<HTMLElement | null>(null);
const globalCount = ref<number | null>(null);
const charCount = ref<number | null>(null);
let autoSwitchedOnce = false;

function countScripts(tree: api.ScriptTree): number {
  let total = 0;
  for (const node of tree) {
    if (node.type === 'folder') total += node.scripts.length;
    else total += 1;
  }
  return total;
}

const regexTab = ref<InstanceType<typeof ScriptsRegexTab>>();
let savedTree = '[]';
const writing = () => saving.value || importing.value || !!regexTab.value?.busy;
const treeDirty = () => JSON.stringify(trees.value) !== savedTree;
const exitTool = useDraftExit('脚本与正则', writing, () => treeDirty() || !!regexTab.value?.dirty);
const exitRegex = useDraftExit('正则', writing, () => !!regexTab.value?.dirty);
const exitScope = useDraftExit('脚本', () => !loaded.value || writing(), treeDirty);

function close() {
  void exitTool(() => {
    store.scriptsOpen = false;
    editorTarget.back();
  });
}
function changeTab(tab: ScriptsHubTab) {
  if (tab !== activeTab.value) void exitRegex(() => { activeTab.value = tab; });
}
useDialogFocus(modalMask, close);

async function load(allowAutoSwitch = false): Promise<void> {
  loaded.value = false;
  loadFailed.value = false;
  msg.value = null;
  try {
    if (scope.value === 'character') {
      const [charTree, globalTree] = await Promise.all([
        characterId.value ? api.getScriptTree('character', characterId.value) : Promise.resolve<api.ScriptTree>([]),
        api.getScriptTree('global').catch(() => null),
      ]);
      if (!Array.isArray(charTree)) throw new Error('角色脚本数据格式不正确');
      const safeChar = charTree;
      charCount.value = countScripts(safeChar);
      if (Array.isArray(globalTree)) {
        globalCount.value = countScripts(globalTree);
        if (allowAutoSwitch && !autoSwitchedOnce && charCount.value === 0 && globalCount.value >= 1) {
          autoSwitchedOnce = true;
          scope.value = 'global';
          trees.value = globalTree;
          return;
        }
      }
      trees.value = safeChar;
      return;
    }
    const [globalTree, charTree] = await Promise.all([
      api.getScriptTree('global'),
      characterId.value ? api.getScriptTree('character', characterId.value).catch(() => null) : Promise.resolve(null),
    ]);
    if (!Array.isArray(globalTree)) throw new Error('全局脚本数据格式不正确');
    const safeGlobal = globalTree;
    trees.value = safeGlobal;
    globalCount.value = countScripts(safeGlobal);
    if (Array.isArray(charTree)) {
      charCount.value = countScripts(charTree);
    } else if (!characterId.value) {
      charCount.value = 0;
    }
  } catch (err) {
    loadFailed.value = true;
    msg.value = { kind: 'err', text: `加载脚本失败:${(err as Error).message}` };
  } finally {
    savedTree = JSON.stringify(trees.value);
    loaded.value = true;
  }
}

function switchScope(next: api.ScriptScope, id = characterId.value): void {
  if (next === scope.value && id === characterId.value) return;
  void exitScope(() => {
    scope.value = next;
    characterId.value = id;
    imported.value = false;
    editing.value = null;
    trees.value = [];
    void load();
  });
}

function onCharacterChange(event: Event) {
  const select = event.target as HTMLSelectElement;
  const id = select.value;
  select.value = characterId.value;
  switchScope('character', id);
}

// ===== 节点操作 =====
function uid(): string {
  return crypto?.randomUUID?.() ?? `s-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

function newScript(): void {
  const node: api.ScriptNode = {
    type: 'script', enabled: true, name: '新脚本', id: uid(), content: '',
    info: '', button: { enabled: true, buttons: [] }, data: {},
    export_with: { data: true, button: true },
  };
  trees.value.push(node);
  editing.value = { folder: null, script: trees.value.length - 1 };
}

function newFolder(): void {
  const node: api.ScriptFolder = {
    type: 'folder', enabled: true, name: '新文件夹', id: uid(),
    icon: 'fa-solid fa-folder', color: '', scripts: [],
  };
  trees.value.push(node);
  editing.value = { folder: trees.value.length - 1, script: null };
}

function newSubScript(folderIdx: number): void {
  const f = trees.value[folderIdx];
  if (f.type !== 'folder') return;
  const node: api.ScriptNode = {
    type: 'script', enabled: true, name: '新脚本', id: uid(), content: '',
    button: { enabled: true, buttons: [] },
  };
  f.scripts.push(node);
  editing.value = { folder: folderIdx, script: f.scripts.length - 1 };
}

async function deleteNode(folder: number | null, script: number | null): Promise<void> {
  let targetName = '该脚本';
  if (folder === null && script !== null) {
    targetName = trees.value[script]?.name || '未命名脚本';
  } else if (folder !== null && script === null) {
    targetName = `文件夹「${trees.value[folder]?.name || '未命名'}」及其内全部脚本`;
  } else if (folder !== null && script !== null) {
    const f = trees.value[folder];
    if (f?.type === 'folder') targetName = f.scripts[script]?.name || '未命名子脚本';
  }
  const ok = await askConfirm({
    title: '删除脚本',
    message: `确定删除「${targetName}」并立即生效吗？`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  if (folder === null && script !== null) {
    trees.value.splice(script, 1);
  } else if (folder !== null && script === null) {
    trees.value.splice(folder, 1);
  } else if (folder !== null && script !== null) {
    const f = trees.value[folder];
    if (f.type === 'folder') f.scripts.splice(script, 1);
  }
  editing.value = null;
  await save();
}

/** 编辑中的节点引用(顶层 script / folder / 子 script) */
const editingNode = computed<api.ScriptTreeNode | null>(() => {
  if (!editing.value) return null;
  const { folder, script } = editing.value;
  if (folder === null) return script !== null ? (trees.value[script] ?? null) : null;
  const f = trees.value[folder];
  if (!f || f.type !== 'folder') return null;
  return script === null ? f : (f.scripts[script] ?? null);
});

function addButton(node: api.ScriptNode): void {
  if (!node.button) node.button = { enabled: true, buttons: [] };
  node.button.buttons.push({ name: '新按钮', visible: true });
}

function removeButton(node: api.ScriptNode, i: number): void {
  node.button?.buttons.splice(i, 1);
}

// ===== 保存 =====
async function save(): Promise<void> {
  if (!canWriteTree.value || saving.value || importing.value) return;
  saving.value = true;
  msg.value = null;
  try {
    const submitted = JSON.stringify(trees.value);
    await api.saveScriptTree(
      trees.value,
      scope.value,
      scope.value === 'character' ? characterId.value : undefined,
    );
    savedTree = submitted;
    if (scope.value === 'global') {
      globalCount.value = countScripts(trees.value);
      await reloadGlobalScripts();
    } else {
      charCount.value = countScripts(trees.value);
      await store.refreshCharacterScripts(characterId.value);
    }
    imported.value = false;
    msg.value = {
      kind: 'ok',
      text:
        scope.value === 'global'
          ? '全局酒馆脚本已保存并同步生效（点击脚本行「面板」可打开控制界面）'
          : '角色脚本已保存（在聊天中授权 JS 后自动执行，点击「面板」可打开控制界面）',
    };
    setTimeout(() => (msg.value = null), 2500);
  } catch (err) {
    msg.value = { kind: 'err', text: `保存失败:${(err as Error).message}` };
  } finally {
    saving.value = false;
  }
}

// ===== 导入导出(阶段六 6e) =====

async function exportNow(): Promise<void> {
  if (exporting.value) return;
  if (scope.value === 'character' && !characterId.value) {
    msg.value = { kind: 'err', text: '请先选择角色,再导出其角色卡脚本' };
    return;
  }
  exporting.value = true;
  msg.value = null;
  try {
    // 导出范围和目标在点击时固定，等待服务期间的选项只影响下一次操作。
    const source = scope.value;
    const onlyData = onlyDataButton.value;
    const [data, transfer] = await Promise.all([
      api.getScriptTree(source, source === 'character' ? characterId.value : undefined),
      import('./scriptTransfers'),
    ]);
    const label = await transfer.exportScripts(data, source, onlyData);
    if (label) {
      const result = { kind: 'ok' as const, text: label };
      msg.value = result;
      const current = msg.value;
      setTimeout(() => { if (msg.value === current) msg.value = null; }, 6000);
    }
  } catch (err) {
    msg.value = { kind: 'err', text: `导出失败:${(err as Error).message}` };
  } finally {
    exporting.value = false;
  }
}

function onImportPicked(e: Event): void {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file || importing.value || !canWriteTree.value) return;
  void importNow(file);
}

async function importNow(file: File): Promise<void> {
  importing.value = true;
  msg.value = null;
  try {
    const [text, transfer] = await Promise.all([file.text(), import('./scriptTransfers')]);
    const result = await transfer.importScripts(JSON.parse(text), fromOtherCharacter, store);
    if (result.nodes) {
      trees.value = [...trees.value, ...result.nodes];
      imported.value = true;
      editing.value = null;
    }
    msg.value = { kind: result.kind, text: result.text };
  } catch (err) {
    msg.value = { kind: 'err', text: `导入失败:${(err as Error).message}` };
  } finally {
    importing.value = false;
  }
}

const editingCaps = computed(() =>
  editingNode.value && editingNode.value.type === 'script'
    ? analyzeTavernScriptCapabilities(editingNode.value.content, editingNode.value.button?.buttons?.length ?? 0)
    : null,
);

function launchPanelForNode(node: api.ScriptNode): void {
  if (!canOpenPanel.value) return;
  if (!node.content.trim()) {
    msg.value = { kind: 'err', text: '脚本内容为空，无法打开控制面板' };
    return;
  }
  openScriptPanel({
    id: node.id,
    name: node.name || '未命名脚本',
    content: node.content,
    info: node.info,
    buttons: node.button?.enabled === false ? [] : node.button?.buttons,
    scope: scope.value,
  });
}

onMounted(() => {
  void load(!fromOtherCharacter);
  if (fromOtherCharacter) return;
  void store.ensureRegexScriptsLoaded();
  void store.loadPresetRegexScripts(currentCharacterId.value);
});
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal sv-scripts-modal" role="dialog" aria-modal="true" aria-label="脚本与正则">
      <ToolWindowHead title="脚本与正则" reader-title="正则与脚本" icon="code-xml" :disabled="saving || importing" @close="close" />

      <div class="sv-modal-body">
        <!-- 三页签总控：正则（默认首屏）/ MVU 变量 / 酒馆脚本 -->
        <p v-if="fromOtherCharacter" class="sv-note">{{ scope === 'global' ? '正在编辑全局脚本。' : '正在编辑「' + (scriptOwner?.chara_name || scriptOwner?.name || '所选角色') + '」的脚本。' }}要打开角色脚本面板、正则或 MVU 变量，请先进入对应角色的聊天。</p>
        <div v-else class="sv-mode sv-scripts-tabs">
          <button type="button" :class="{ active: activeTab === 'regex' }" @click="changeTab('regex')">
            正则（{{ activeRegexCount }}）
          </button>
          <button type="button" :class="{ active: activeTab === 'mvu' }" @click="changeTab('mvu')">
            MVU 变量{{ mvuGroupCount > 0 ? `（${mvuGroupCount}）` : '' }}
          </button>
          <button type="button" :class="{ active: activeTab === 'scripts' }" @click="changeTab('scripts')">
            酒馆脚本
          </button>
        </div>

        <ScriptsRegexTab v-if="activeTab === 'regex'" ref="regexTab" />
        <ScriptsMvuTab v-else-if="activeTab === 'mvu'" />

        <template v-else>
          <!-- 高级安全与导入导出收进紧凑折叠条，避免首屏被大片说明占据 -->
          <details class="sv-field sv-scripts-adv">
            <summary class="sv-scripts-adv-summary">
              <span>高级安全开关与导入导出（高权限写入：{{ highPrivilegeEnabled ? '已开' : '已关' }}）</span>
              <span>展开 ▾</span>
            </summary>
            <div class="sv-stack" style="margin-top: var(--space-2)">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <label
                    class="sv-note"
                    style="white-space: nowrap; display: flex; align-items: center; gap: var(--space-1); cursor: pointer"
                    title="独立安全开关（默认关闭）：开启后允许已授权脚本写入世界书条目或触发高权限 RPC，密钥仍由宿主隔离"
                  >
                    <input
                      v-model="highPrivilegeEnabled"
                      type="checkbox"
                      data-testid="high-privilege-scripts-toggle"
                      @change="onToggleHighPrivilege"
                    />
                    高权限写入
                  </label>
                  <label class="sv-note" style="white-space: nowrap; display: flex; align-items: center; gap: var(--space-1); cursor: pointer" title="导出时按酒馆 export_with 语义仅保留 data/button，剥离 content/info">
                    <input v-model="onlyDataButton" type="checkbox" />
                    仅 data/button
                  </label>
                </div>
                <div class="flex flex-wrap items-center gap-3">
                  <button class="sv-btn primary sv-btn-sm" :disabled="importing || !canWriteTree || saving" title="从本地 JSON 文件载入脚本树或 ST 正则" @click="importFile?.click()">
                    {{ importing ? '导入中…' : '导入脚本' }}
                  </button>
                  <button class="sv-btn ghost sv-btn-sm" :disabled="exporting" title="将当前作用域脚本树保存为本地 JSON 文件" @click="exportNow">
                    {{ exporting ? '导出中…' : '导出为 JSON' }}
                  </button>
                </div>
              </div>
              <p class="sv-note" style="margin: 0; line-height: 1.7">
                本页管理<b>酒馆助手 JS 变量脚本</b>（导卡时已自动随卡载入，普通游玩无需手动配置）。点「导入」同时兼容脚本树与 ST 正则 JSON。
              </p>
            </div>
          </details>
          <input
            ref="importFile"
            type="file"
            :accept="isAndroid ? undefined : '.json,application/json'"
            class="hidden"
            @change="onImportPicked"
          />

          <!-- 作用域与角色选择 -->
          <div class="sv-field sv-stack" style="gap: var(--space-2-5)">
            <div class="sv-field-label"><span class="sv-supreme green" /> 作用域</div>
            <div class="sv-stack" style="flex-direction: row; gap: var(--space-2)">
              <button
                class="sv-btn"
                :class="scope === 'global' ? 'primary' : 'ghost'"
                @click="switchScope('global')"
              >全局{{ globalCount !== null ? `（${globalCount}）` : '' }}</button>
              <button
                class="sv-btn"
                :class="scope === 'character' ? 'primary' : 'ghost'"
                @click="switchScope('character')"
              >角色卡{{ charCount !== null ? `（${charCount}）` : '' }}</button>
            </div>
            <div v-if="scope === 'character'" class="sv-stack" style="flex-direction: row; gap: var(--space-2); align-items: center">
              <select class="sv-wb-select" :value="characterId" @change="onCharacterChange">
                <option value="">选择角色…</option>
                <option v-for="c in characters" :key="c.id" :value="c.id">{{ c.chara_name }}</option>
              </select>
              <span class="sv-note" style="margin: 0">脚本写入该角色卡的 <code>extensions.tavern_helper</code></span>
            </div>
          </div>

          <div class="sv-field">
            <div class="sv-field-label"><span class="sv-supreme red" /> 脚本树</div>
            <div class="sv-stack" style="flex-direction: row; gap: var(--space-2); margin-bottom: var(--space-2)">
              <button class="sv-btn ghost sv-btn-sm" :disabled="!canWriteTree" @click="newScript">＋ 新增脚本</button>
              <button class="sv-btn ghost sv-btn-sm" :disabled="!canWriteTree" @click="newFolder">＋ 新增文件夹</button>
            </div>
            <SkeletonBlock v-if="!loaded" :lines="3" />
            <button v-else-if="loadFailed" class="sv-btn ghost sv-btn-sm" type="button" @click="load()">重试读取脚本</button>
            <div v-else-if="scope === 'character' && !characterId" class="sv-empty" style="padding: var(--space-4) var(--space-3)">
              <p style="font-size: 12px">请选择角色以查看/编辑其角色卡脚本。</p>
            </div>
            <div v-else-if="trees.length === 0" class="sv-empty" style="padding: var(--space-4) var(--space-3)">
              <p style="font-size: 12px">暂无脚本，点击「新增脚本」创建或点上方展开「导入」载入 JSON。</p>
            </div>
            <div v-else class="sv-scripts-layout">
              <!-- 树形列表 -->
              <div class="sv-scripts-tree">
                <template v-for="(node, i) in trees" :key="node.id">
                  <div
                    v-if="node.type === 'folder'"
                    class="sv-script-row"
                    :class="{ active: editing?.folder === i && editing?.script === null }"
                    @click="editing = { folder: i, script: null }"
                  >
                    <input v-model="node.enabled" type="checkbox" title="启用" @click.stop />
                    <span class="sv-script-name" :class="{ 'sv-script-off': !node.enabled }">📁 {{ node.name || '(未命名)' }}</span>
                    <span class="sv-script-meta">{{ node.scripts.length }} 个脚本</span>
                    <button class="sv-btn ghost sv-btn-sm" @click.stop="deleteNode(i, null)">删</button>
                  </div>
                  <div v-if="node.type === 'folder'" class="sv-script-subs">
                    <div
                      v-for="(sub, j) in node.scripts"
                      :key="sub.id"
                      class="sv-script-row sub"
                      :class="{ active: editing?.folder === i && editing?.script === j }"
                      @click="editing = { folder: i, script: j }"
                    >
                      <input v-model="sub.enabled" type="checkbox" title="启用" @click.stop />
                      <span class="sv-script-name" :class="{ 'sv-script-off': !sub.enabled }">· {{ sub.name || '(未命名)' }}</span>
                      <!-- 子级按数据约束恒为 script(parseScriptFolder 只产出 script 节点),此处仅类型收窄 -->
                      <span class="sv-script-meta">{{ (sub as api.ScriptNode).content.length }} 字</span>
                      <button
                        v-if="(sub as api.ScriptNode).content.trim()"
                        type="button"
                        class="sv-btn ghost sv-btn-sm"
                        :disabled="!canOpenPanel"
                      :title="canOpenPanel ? '在独立隔离视口中打开该脚本控制面板' : '请先进入对应角色的聊天'"
                        @click.stop="launchPanelForNode(sub as api.ScriptNode)"
                      >面板</button>
                      <button class="sv-btn ghost sv-btn-sm" @click.stop="deleteNode(i, j)">删</button>
                    </div>
                    <button class="sv-btn ghost sv-btn-sm sv-script-addsub" @click="newSubScript(i)">＋ 新增子脚本</button>
                  </div>
                  <div
                    v-else
                    class="sv-script-row"
                    :class="{ active: editing?.folder === null && editing?.script === i }"
                    @click="editing = { folder: null, script: i }"
                  >
                    <input v-model="node.enabled" type="checkbox" title="启用" @click.stop />
                    <span class="sv-script-name" :class="{ 'sv-script-off': !node.enabled }">{{ node.name || '(未命名)' }}</span>
                    <span class="sv-script-meta">{{ node.content.length }} 字</span>
                    <button
                      v-if="node.content.trim()"
                      type="button"
                      class="sv-btn ghost sv-btn-sm"
                      :disabled="!canOpenPanel"
                      :title="canOpenPanel ? '在独立隔离视口中打开该脚本控制面板' : '请先进入对应角色的聊天'"
                      @click.stop="launchPanelForNode(node)"
                    >面板</button>
                    <button class="sv-btn ghost sv-btn-sm" @click.stop="deleteNode(null, i)">删</button>
                  </div>
                </template>
              </div>

              <!-- 编辑面板 -->
              <div class="sv-scripts-editor">
                <template v-if="editingNode">
                  <div class="sv-field">
                    <div class="sv-field-label">{{ editingNode.type === 'folder' ? '文件夹' : '脚本' }}</div>
                    <label class="sv-note sv-script-enabled">
                      <input v-model="editingNode.enabled" type="checkbox" />
                      启用{{ editingNode.type === 'folder' ? '（文件夹启用不影响其中脚本的独立启用状态）' : '' }}
                    </label>
                    <input v-model="editingNode.name" type="text" class="sv-input" placeholder="名称" spellcheck="false" />
                  </div>
                  <template v-if="editingNode.type === 'script'">
                    <div class="sv-field">
                      <div class="flex flex-wrap items-center justify-between gap-2">
                        <div class="flex flex-wrap items-center gap-1.5">
                          <span v-for="tag in editingCaps?.tags ?? []" :key="tag" class="sv-tag">{{ tag }}</span>
                        </div>
                        <button
                          type="button"
                          class="sv-btn primary sv-btn-sm"
                          :disabled="!canOpenPanel || !editingNode.content.trim()"
                          @click="launchPanelForNode(editingNode)"
                        >打开控制面板</button>
                      </div>
                      <p v-if="editingCaps?.hasFetchHook" class="sv-note" style="margin: var(--space-1-5) 0 0">
                        提示：本脚本包含 ST 浏览器发包劫持，已接入森屿「零密钥出站发包钩子桥」——仅在隔离沙箱内改写请求体与参数，脚本绝不接触 API Key 或直连外网。
                      </p>
                    </div>
                    <div class="sv-field">
                      <div class="sv-field-label">脚本内容（JavaScript，消息生成后执行）</div>
                      <textarea
                        v-model="editingNode.content"
                        class="sv-input sv-script-code"
                        rows="10"
                        placeholder="// 例:TavernHelper.setVariables({ 回合数: (TavernHelper.getVariables({type:'global'}).回合数||0)+1 }, { type: 'global' })"
                        spellcheck="false"
                      ></textarea>
                    </div>
                    <div class="sv-field">
                      <div class="sv-field-label">按钮组</div>
                      <label v-if="editingNode.button" class="sv-note sv-script-enabled">
                        <input v-model="editingNode.button.enabled" type="checkbox" />
                        启用按钮
                      </label>
                      <div v-for="(b, bi) in (editingNode.button?.buttons ?? [])" :key="bi" class="sv-script-btnrow">
                        <input v-model="b.name" type="text" class="sv-input" placeholder="按钮名" spellcheck="false" />
                        <label class="sv-note" style="white-space: nowrap">
                          <input v-model="b.visible" type="checkbox" /> 可见
                        </label>
                        <button class="sv-btn ghost sv-btn-sm" @click="removeButton(editingNode, bi)">删</button>
                      </div>
                      <button class="sv-btn ghost sv-btn-sm" @click="addButton(editingNode)">＋ 按钮</button>
                    </div>
                  </template>
                  <template v-else>
                    <div class="sv-field">
                      <div class="sv-field-label">图标（可留空）</div>
                      <input v-model="editingNode.icon" type="text" class="sv-input" placeholder="fa-solid fa-folder" spellcheck="false" />
                    </div>
                  </template>
                </template>
                <div v-else class="sv-empty" style="padding: var(--space-4) var(--space-3)">
                  <p style="font-size: 12px">选中左侧节点进行编辑。</p>
                </div>
              </div>
            </div>
          </div>

          <div v-if="msg" class="sv-feedback" :class="msg.kind" style="margin-top: var(--space-2)">{{ msg.text }}</div>
        </template>
      </div>

      <div class="sv-modal-foot">
        <button v-if="activeTab === 'scripts'" class="sv-btn primary" :disabled="saving || importing || !canWriteTree" @click="save">
          {{ saving ? '保存中…' : imported ? '保存导入的脚本' : '保存脚本' }}
        </button>
        <button class="sv-btn ghost" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sv-scripts-modal {
  width: min(880px, 94vw);
}
.sv-scripts-tabs {
  margin-bottom: var(--space-3);
}
.sv-scripts-adv {
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  margin-bottom: var(--space-2-5);
}
.sv-scripts-adv-summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.sv-script-off {
  text-decoration: line-through;
  opacity: 0.56;
}
.sv-scripts-layout {
  display: grid;
  grid-template-columns: minmax(220px, 1fr) minmax(320px, 1.4fr);
  gap: var(--space-3);
  min-height: 320px;
}
/* 树和编辑区已经在同一组内，保留各自的滚动边界。 */
.sv-scripts-tree,
.sv-scripts-editor {
  min-width: 0;
  border: 1px solid var(--sv-line);
  border-radius: var(--scene-control-radius);
  overflow-y: auto;
  max-height: 420px;
}
.sv-scripts-tree {
  background: var(--sv-surface-elevated);
  padding: var(--space-2);
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.sv-scripts-editor {
  background: var(--sv-surface-elevated);
  padding: var(--space-3);
}
.sv-scripts-editor > .sv-field {
  background: transparent;
  border: 0;
  padding: 0;
  box-shadow: none;
}
.sv-scripts-editor > .sv-field + .sv-field {
  border-top: 1px solid var(--sv-line);
  border-radius: 0;
  padding-top: var(--space-3);
}
.sv-script-row {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1-5) var(--space-2);
  border: 1px solid transparent;
  border-radius: var(--scene-control-radius);
  background: transparent;
  cursor: pointer;
  font-size: 12px;
}
.sv-script-row:hover {
  background: var(--sv-pink-light);
}
.sv-script-row.active {
  background: var(--sv-pink-light);
  border-color: var(--scene-selected-line);
  color: var(--sv-pink-deep);
}
.sv-script-row.sub {
  margin-left: 18px;
}
.sv-script-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-script-meta {
  color: var(--sv-ink-faint);
  font-size: 11px;
  white-space: nowrap;
}
.sv-script-row.active .sv-script-meta {
  color: var(--sv-ink-soft);
}
.sv-script-subs {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.sv-script-addsub {
  margin: 2px 0 var(--space-1-5) 18px;
  width: fit-content;
}
.sv-script-enabled {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  margin: 0 0 var(--space-2);
}
.sv-script-code {
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.6;
  min-height: 180px;
  resize: vertical;
}
.sv-script-btnrow {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin-bottom: var(--space-1-5);
}
</style>
