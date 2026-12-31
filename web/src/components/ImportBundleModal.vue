<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 文件导入默认只在本地识别。单项导出和目录扫描在用户进入相应分区后加载。
import { checkTransferFile, readChatMessages, readImportHeader } from '../utils/transferFiles';
import { isAndroid } from '../platform';
import { computed, defineAsyncComponent, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { writeNewChat } from '../composables/chatImport';
import { askConfirm } from '../composables/useFeedback';
import { reportExportSuccess } from '../composables/useExportFeedback';
import * as api from '../api';
import { request } from '../api/client';
import { saveExportFile } from '../exportFile';
import type { ImportSection, ParsedBundle } from '../utils/importBundle';
import type { ImportSectionResult } from '../api';
import {
  SECTION_KEYS,
  SECTION_LABELS,
  mergeRegexEntries,
  parseImportBundle,
} from '../utils/importBundle';
import type { StStandaloneAsset } from '../utils/stFileSniffer';
const StMigrateTab = defineAsyncComponent(() => import('./StMigrateTab.vue'));
const StNativeExportPanel = defineAsyncComponent(() => import('./StNativeExportPanel.vue'));

const store = useAppStore();
const { characters, currentCharacterId } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
const emit = defineEmits<{ close: [] }>();
const close = (): void => {
  if (locked.value) return;
  store.importBundleOpen = false;
  emit('close');
};
useDialogFocus(modalMask, close);

// ===== 4 页签 =====
type ModalTab = 'import' | 'assets' | 'export' | 'st-migrate';
const tab = ref<ModalTab>('import');
const pendingMigrateZip = ref<File | null>(null);
const tabs: { key: ModalTab; title: string; hint: string }[] = [
  { key: 'import', title: '文件导入', hint: '识别文件并预览' },
  { key: 'assets', title: '单项导出', hint: '角色、会话与素材' },
  { key: 'export', title: '导出配置包', hint: '预设、提示词与正则' },
  { key: 'st-migrate', title: '整库迁入', hint: isAndroid ? '酒馆备份 ZIP' : '酒馆目录或 ZIP' },
];
const reading = ref(false);
const childBusy = ref(false);
const locked = computed(() => reading.value || running.value || exporting.value || childBusy.value);
const body = ref<HTMLElement>();
function switchTab(key: ModalTab) {
  if (locked.value || tab.value === key) return;
  tab.value = key;
  if (body.value) body.value.scrollTop = 0;
  if (key !== 'st-migrate') pendingMigrateZip.value = null;
}
const fileInput = ref<HTMLInputElement | null>(null);
const fileDragging = ref(false);
const pickedName = ref('');
const pickedFile = ref<File | null>(null);
const pickedText = ref('');
const parsed = ref<ParsedBundle | null>(null);
const standalone = ref<StStandaloneAsset | {
  kind: 'chat_json'; fileName: string; summary: string; messages: api.StMessage[];
} | null>(null);
const targetCharId = ref('');
const parseError = ref('');
const selected = ref<Record<string, boolean>>({});
const activatePreset = ref(false);
const regexStrategy = ref<'replace' | 'append'>('replace');
const running = ref(false);
const results = ref<ImportSectionResult[]>([]);
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
const presetApplied = ref(false);
const imported = computed(() => msg.value?.kind === 'ok');
const ownerName = computed(() => {
  const row = characters.value.find(c => c.id === targetCharId.value);
  return row?.chara_name || row?.name || '';
});
const fileScope = computed(() => {
  switch (standalone.value?.kind) {
    case 'worldbook':
      return targetCharId.value
        ? `仅对「${ownerName.value}」生效。可在「世界书」调整绑定，条目按各自的触发条件使用。`
        : '全局世界书对所有角色可用。条目按各自的触发条件使用，可在「世界书」调整绑定和启停。';
    case 'character_binary':
    case 'character_json':
      return '导入后从「角色库」选择角色开始对话。仅在信任来源时授权卡片脚本。';
    case 'chat_json':
    case 'chat_jsonl':
      return '保留原会话。导入后到所选角色的「角色档案」查看新会话。';
    case 'regex_scripts':
      return '全局正则对所有角色可用，沿用文件中的启停状态。在「脚本与正则」可按来源检查同名规则。';
    case 'personas':
      return '导入后在「面具」核对，选择需要使用的面具。';
    case 'quick_replies':
      return '导入后在「快速回复」核对内容，再决定发送。';
    default:
      return '';
  }
});

const chosenSections = computed(() =>
  (parsed.value?.sections ?? []).filter((s) => selected.value[s.key]),
);

interface LegacyReport { characters: number; sessions: number; messages: number; restored: boolean }
const legacy = ref<LegacyReport | null>(null);
function restoreLegacy(bundle: unknown, confirm: boolean) {
  return request<LegacyReport>('/import/rescue-bundle', {
    method: 'POST', body: JSON.stringify({ bundle, confirm }),
  });
}
async function confirmLegacy() {
  if (locked.value || store.generating || !legacy.value || legacy.value.restored) return;
  running.value = true;
  try {
    if (!await askConfirm({ title: '恢复旧版内容副本', message: '仅添加角色基本资料和会话文字。遇到编号冲突将取消整次导入。', confirmText: '恢复内容' })) return;
    if (store.generating) return;
    parseError.value = '';
    legacy.value = await restoreLegacy(JSON.parse(pickedText.value), true);
  } catch (err) {
    parseError.value = (err as Error).message;
    legacy.value = null;
  } finally {
    running.value = false;
  }
}
function resetImportState(): void {
  presetApplied.value = false;
  legacy.value = null;
  pickedName.value = '';
  pickedFile.value = null;
  targetCharId.value = '';
  activatePreset.value = false;
  regexStrategy.value = 'replace';
  parsed.value = null;
  standalone.value = null;
  pickedText.value = '';
  parseError.value = '';
  results.value = [];
  msg.value = null;
}

function preselectTargetCharacter(hintName?: string): void {
  if (hintName) {
    const lower = hintName.toLowerCase();
    const matched = characters.value.find(
      (c) => c.chara_name.toLowerCase() === lower || c.name.toLowerCase() === lower,
    );
    if (matched) {
      targetCharId.value = matched.id;
      return;
    }
  }
  targetCharId.value = currentCharacterId.value || characters.value[0]?.id || '';
}

async function processPickedFile(file: File): Promise<void> {
  if (locked.value) return;
  resetImportState();
  pickedFile.value = file;
  pickedName.value = file.name;
  reading.value = true;
  try {
    if (/\.mori$/i.test(file.name)) throw new Error('请前往「数据与备份」的「本机备份」页查看当前可用的操作。支持恢复时，选择「从备份恢复」。');
    checkTransferFile(file.name);
    const head = await readImportHeader(file);
    if (/\.zip(?:\.\d+)?$/i.test(file.name)) {
      handOffZip(file);
      return;
    }
    const { sniffStBinaryFile, sniffStChatJsonl, sniffStJsonAsset } = await import('../utils/stFileSniffer');
    const binAsset = sniffStBinaryFile(file.name);
    if (binAsset) {
      standalone.value = binAsset;
      return;
    }

    // 检查二进制魔数：若未带 .zip 后缀（如移动端改名）但头 4 字节为 PK\x03\x04，同样转交 ZIP 迁入
    if (head.length === 4 && head[0] === 0x50 && head[1] === 0x4b && head[2] === 0x03 && head[3] === 0x04) {
      handOffZip(file);
      return;
    }

    if (file.size > 64 * 1024 * 1024) {
      throw new Error('单个文件不能超过 64 MB。酒馆整库备份请选择 ZIP 文件。');
    }

    const text = await file.text();
    pickedText.value = text;

    // 2. ST 聊天记录 .jsonl（兼容移动端改名 .json / .txt）
    const chatAsset = sniffStChatJsonl(text, file.name);
    if (chatAsset) {
      if (characters.value.length === 0) await store.loadCharacters(false);
      preselectTargetCharacter(chatAsset.kind === 'chat_jsonl' ? chatAsset.charName : '');
      standalone.value = chatAsset;
      return;
    }

    let data: unknown;
    try {
      data = JSON.parse(text);
    } catch {
      throw new Error('文件不是有效的 JSON 或 JSONL 聊天记录。');
    }

    if (data && typeof data === 'object' && 'moritavern_rescue_bundle' in data) {
      if (data.moritavern_rescue_bundle !== 1) throw new Error('暂不支持此副本版本。');
      legacy.value = await restoreLegacy(data, false);
      return;
    }

    const messages = readChatMessages(data);
    if (messages) {
      if (!characters.value.length) await store.loadCharacters(false);
      preselectTargetCharacter();
      standalone.value = { kind: 'chat_json', messages, fileName: file.name, summary: `会话 JSON，共 ${messages.length} 条消息。原会话会保留。` };
      return;
    }
    const stJson = sniffStJsonAsset(data, file.name);
    if (stJson) {
      if (stJson.kind === 'regex_scripts') regexStrategy.value = 'append';
      if (stJson.kind === 'worldbook' && characters.value.length === 0) {
        await store.loadCharacters(false);
      }
      standalone.value = stJson;
      return;
    }
    const out = parseImportBundle(data, { fileName: file.name });
    parsed.value = out;
    // 导入不会默认启用预设，也不会顺带替换提示词或复制专属正则到全局。
    const hasPreset = out.sections.some(s => s.key === 'preset_entries');
    selected.value = Object.fromEntries(out.sections.map(s => [
      s.key, s.key === 'preset_entries' || (s.key === 'regex_scripts' && !hasPreset),
    ]));
    if (out.sections.length === 0) {
      msg.value = { kind: 'err', text: '该文件没有可导入的酒馆内容（见下方说明）。' };
    }
  } catch (err) {
    parseError.value = (err as Error).message;
  } finally {
    reading.value = false;
  }
}

function handOffZip(file: File) {
  resetImportState();
  pendingMigrateZip.value = file;
  tab.value = 'st-migrate';
}

async function onFilePicked(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (file) await processPickedFile(file);
}

async function onFileDrop(e: DragEvent): Promise<void> {
  fileDragging.value = false;
  const file = e.dataTransfer?.files?.[0];
  if (file) await processPickedFile(file);
}

/** 执行独立 ST 资产导入 */
async function runStandaloneImport(): Promise<void> {
  const asset = standalone.value;
  const file = pickedFile.value;
  if (!asset || !file || locked.value || msg.value?.kind === 'ok') return;
  running.value = true;
  msg.value = null;
  results.value = [];
  try {
    switch (asset.kind) {
      case 'character_binary':
      case 'character_json': {
        const rec = await api.uploadCharacter(file);
        await store.loadCharacters(false);
        results.value = [
          { section: '角色卡', status: 'ok', summary: `已导入角色「${rec.chara_name || rec.name}」`, errors: [] },
        ];
        msg.value = { kind: 'ok', text: `角色卡「${rec.chara_name || rec.name}」导入成功。` };
        break;
      }
      case 'chat_json':
      case 'chat_jsonl': {
        if (store.generating) throw new Error('请在回复生成结束后导入会话。');
        if (!targetCharId.value) throw new Error('请先选择该聊天记录所属的目标角色');
        const title = `导入 · ${file.name.replace(/\.[^.]+$/, '')}`;
        const owner = targetCharId.value;
        const c = characters.value.find(item => item.id === owner);
        if (!c) throw new Error('目标角色已变化，请重新选择。');
        if (!await askConfirm({
          title: '导入为新会话', message: `为「${c.chara_name || c.name}」新建「${title}」，已有会话会保留。`, confirmText: '新建并导入',
        })) return;
        if (store.generating) throw new Error('请在回复生成结束后导入会话。');
        const res = await writeNewChat(owner, title, id => asset.kind === 'chat_json'
          ? api.importChat(id, asset.messages) : api.importChatJsonl(id, pickedText.value));
        if (store.currentCharacterId === owner) {
          await store.loadSessions(owner);
        }
        results.value = [
          { section: '聊天记录', status: 'ok', summary: `已新建会话并导入 ${res.imported} 条消息`, errors: [] },
        ];
        msg.value = { kind: 'ok', text: `聊天记录导入成功（共 ${res.imported} 条消息）。` };
        break;
      }
      case 'worldbook': {
        if (targetCharId.value && !ownerName.value) throw new Error('目标角色已变化，请重新选择。');
        const rec = await api.uploadWorldBook(file, targetCharId.value || undefined);
        await store.loadWorldBooks();
        results.value = [
          { section: '世界书', status: 'ok', summary: `已导入世界书「${rec.name}」`, errors: [] },
        ];
        const owner = characters.value.find(c => c.id === rec.character_id);
        const scope = rec.character_id ? `已绑定到「${owner?.chara_name || owner?.name || rec.character_name || '所选角色'}」` : '全局可用';
        msg.value = {
          kind: 'ok',
          text: `世界书「${rec.name}」导入成功。${scope}，${rec.enabled ? '已启用' : '当前停用'}。${store.worldBooksError ? '列表刷新失败，请重新打开世界书核对，无需重复导入。' : ''}`,
        };
        break;
      }
      case 'regex_scripts': {
        if (regexStrategy.value === 'append') {
          const current = await api.getRegexScripts();
          const { merged, added } = mergeRegexEntries(current, asset.items);
          const res = await store.saveRegexScripts(merged);
          const count = Math.max(0, added - res.skipped);
          msg.value = { kind: 'ok', text: `已追加 ${count} 条正则，全局库共 ${res.count} 条。跳过 ${asset.items.length - count} 条重复或无效规则。` };
        } else {
          const ok = await askConfirm({
            title: '确认替换全局正则库',
            message: '当前选择「替换全局正则库」，原有全局正则将被覆盖，确定继续？',
            confirmText: '继续导入',
            danger: true,
          });
          if (!ok) {
            running.value = false;
            return;
          }
          const res = await store.saveRegexScripts(asset.items);
          msg.value = { kind: 'ok', text: `已替换全局正则库，共 ${res.count} 条。跳过 ${res.skipped} 条无效规则。` };
        }
        break;
      }
      case 'quick_replies': {
        await store.loadQuickReplies(true);
        const last = store.quickReplies.reduce((max, row) => Math.max(max, row.sort_order), 0);
        let added = 0;
        try {
          for (const item of asset.items) {
            await api.createQuickReply({ ...item, sort_order: last + added + 1 });
            added++;
          }
        } catch (err) {
          asset.items.splice(0, added);
          asset.summary = `还有 ${asset.items.length} 条快速回复未导入。`;
          throw err;
        } finally {
          await store.loadQuickReplies();
        }
        msg.value = { kind: 'ok', text: `已导入 ${added} 条快速回复。` };
        break;
      }
      case 'personas': {
        const res = await api.importUserPersonaStJson(asset.raw);
        msg.value = {
          kind: 'ok',
          text: `已导入 ${res.imported} 张人设面具${res.skipped > 0 ? `（跳过 ${res.skipped} 张同名面具）` : ''}。`,
        };
        break;
      }
    }
  } catch (e) {
    const rawErr = (e as Error).message || String(e);
    const pngHint =
      asset.kind === 'character_binary' && file.name.toLowerCase().endsWith('.png')
        ? '（若该 PNG 经微信、QQ 或网盘预览图二次压缩，内嵌角色元数据会被剥离，请改用原图文件）'
        : '';
    msg.value = { kind: 'err', text: `导入失败：${rawErr}${pngHint}` };
  } finally {
    running.value = false;
  }
}

function replaceConfirmText(sections: ImportSection[]): string | null {
  const parts: string[] = [];
  for (const s of sections) {
    if (s.key === 'prompts') parts.push('自定义提示词（覆盖对应内容）');
    if (s.key === 'regex_scripts' && regexStrategy.value === 'replace') parts.push('全局正则（替换全局正则库）');
  }
  if (parts.length === 0) return null;
  return `本次导入包含替换操作：${parts.join('、')}。替换不可撤销，确定继续？`;
}

async function runSection(section: ImportSection): Promise<ImportSectionResult> {
  const base = { section: section.key as string, errors: [] as string[] };
  try {
    switch (section.key) {
      case 'preset_entries': {
        const p = section.payload;
        const file = new File([p.text], p.fileName || 'preset.json', { type: 'application/json' });
        const activate = activatePreset.value;
        const res = await api.importPresetFile(file, { activate });
        if (activate) {
          if (res.config) store.applyPromptInjectConfig(res.config);
          else await store.loadPromptInject();
          presetApplied.value = true;
          await store.loadPresetRegexScripts(store.currentCharacterId);
        }
        window.dispatchEvent(new Event('mori:presets-synced'));
        return {
          ...base,
          status: 'ok',
          summary: `预设「${res.preset.name}」已导入，共 ${res.preset.document.prompts.length} 项。${activate ? '已设为全局预设，保留当前采样参数。' : '未切换正在使用的预设。'}`,
        };
      }
      case 'prompts': {
        await store.saveSettings({ agent_system_prompt: section.payload.system });
        return { ...base, status: 'ok', summary: '已写入角色系统提示词' };
      }
      case 'regex_scripts': {
        if (regexStrategy.value === 'append') {
          const current = await api.getRegexScripts();
          const { merged, added } = mergeRegexEntries(current, section.payload);
          const res = await store.saveRegexScripts(merged);
          return {
            ...base,
            status: 'ok',
            summary: `已追加 ${Math.max(0, added - res.skipped)} 条正则（库内共 ${res.count} 条${res.skipped ? `，跳过 ${res.skipped} 条无效` : ''}）`,
          };
        }
        const res = await store.saveRegexScripts(section.payload);
        return {
          ...base,
          status: 'ok',
          summary: `已替换全局正则库（${res.count} 条${res.skipped ? `，跳过 ${res.skipped} 条无效` : ''}）`,
        };
      }
    }
  } catch (e) {
    const text = (e as Error).message || String(e);
    return { ...base, status: 'failed', summary: `失败：${text}`, errors: [text] };
  }
}

async function runImport(): Promise<void> {
  const bundle = parsed.value;
  if (!bundle || locked.value || imported.value) return;
  const chosen = chosenSections.value;
  if (chosen.length === 0) {
    msg.value = { kind: 'err', text: '未勾选任何段。' };
    return;
  }
  running.value = true;
  const confirmText = replaceConfirmText(chosen);
  if (confirmText) {
    const ok = await askConfirm({
      title: '确认替换导入',
      message: confirmText,
      confirmText: '继续导入',
      danger: true,
    });
    if (!ok) { running.value = false; return; }
  }
  msg.value = null;
  results.value = [];
  const skipped: ImportSectionResult[] = bundle.skipped.map((s) => ({
    section: s.key,
    status: 'skipped' as const,
    summary: s.reason,
    errors: [],
  }));
  const executed: ImportSectionResult[] = [];
  for (const section of chosen) {
    executed.push(await runSection(section));
  }
  results.value = [...skipped, ...executed];
  const failed = executed.filter((r) => r.status === 'failed').length;
  const okCount = executed.filter((r) => r.status === 'ok').length;
  if (failed) {
    for (const result of executed) selected.value[result.section] = result.status === 'failed';
  }
  let archiveNote = '';
  if (okCount > 0 && pickedFile.value) {
    try {
      await api.archiveImportFile(pickedFile.value);
    } catch {
      archiveNote = '（原始文件归档失败）';
    }
  }
  msg.value =
    failed > 0
      ? { kind: 'err', text: `导入完成：${okCount} 段成功，${failed} 段失败（见下方回执）${archiveNote}` }
      : { kind: 'ok', text: `导入完成：${okCount} 段成功${archiveNote}` };
  running.value = false;
}

// ===== 导出页签状态（Kedai bundle v1） =====
const exportSelected = ref<Record<string, boolean>>(
  Object.fromEntries(SECTION_KEYS.map((k) => [k, true])),
);
const exporting = ref(false);
const exportMessage = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
const isChat = computed(() => ['chat_json', 'chat_jsonl'].includes(standalone.value?.kind || ''));
const exportCount = computed(() => exportableSections.filter(k => exportSelected.value[k]).length);
const exportableSections = SECTION_KEYS;

function toggleSections() {
  const selectAll = exportCount.value !== exportableSections.length;
  for (const k of exportableSections) exportSelected.value[k] = selectAll;
}
async function runExport(): Promise<void> {
  if (exporting.value) return;
  const keys = exportableSections.filter((k) => exportSelected.value[k]);
  if (keys.length === 0) {
    exportMessage.value = { kind: 'err', text: '未勾选任何段。' };
    return;
  }
  exporting.value = true;
  exportMessage.value = null;
  try {
    const { bundle, warnings } = await api.exportBundle();
    const sections: Record<string, unknown> = {};
    for (const k of keys) {
      const value = bundle.sections[k];
      if (k === 'prompts') {
        const parsed = parseImportBundle({ kedai_import_bundle: 1, sections: { prompts: value } });
        const prompts = parsed.sections.find(section => section.key === 'prompts');
        if (prompts) sections.prompts = prompts.payload;
      } else if (value !== undefined) {
        sections[k] = value;
      }
    }
    if (!Object.keys(sections).length) throw new Error('所选内容为空，未生成配置包。');
    const { kedai_import_bundle, generator, exported_at } = bundle;
    const out = { kedai_import_bundle, generator, exported_at, sections };
    const res = await saveExportFile(
      `moritavern-bundle-${new Date().toISOString().slice(0, 10)}.json`,
      JSON.stringify(out, null, 2),
    );
    if (!res.saved) return;
    const summary =
      warnings.length > 0
        ? `已导出配置包（跳过 ${warnings.length} 项无效内容）`
        : '已导出配置包';
    exportMessage.value = { kind: 'ok', text: reportExportSuccess(res, summary) };
  } catch (e) {
    exportMessage.value = { kind: 'err', text: `导出失败：${(e as Error).message}` };
  } finally {
    exporting.value = false;
  }
}
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal lg transfer" role="dialog" aria-label="导入导出中心">
      <ToolWindowHead title="导入导出中心" icon="file-down" plain close-label="关闭导入导出中心" :disabled="locked" @close="close" />
      <div data-tour-dock :data-tour-busy="locked || undefined"></div>
      <nav class="impb-tabs" aria-label="文件操作">
        <button
          v-for="item in tabs" :key="item.key" type="button" class="impb-tab"
          :class="{ active: tab === item.key }" :aria-pressed="tab === item.key" :disabled="locked"
          @click="switchTab(item.key)"
        >
          {{ item.title }}<small>{{ item.hint }}</small>
        </button>
      </nav>
      <div ref="body" class="sv-modal-body">
        <StMigrateTab v-if="tab === 'st-migrate'" :initial-zip="pendingMigrateZip" @busy="childBusy = $event" />
        <StNativeExportPanel v-if="tab === 'assets'" @busy="childBusy = $event" />
        <div v-show="tab === 'import'" class="sv-stack" :inert="running">
          <button
            class="impb-dropzone" type="button" :disabled="locked"
            :class="{ dragging: fileDragging }"
            @dragover.prevent="fileDragging = true" @dragleave.prevent="fileDragging = false"
            @drop.prevent="onFileDrop" @click="fileInput?.click()"
          >
            <b class="impb-drop-title">{{ reading ? '正在识别…' : pickedName || '选择文件或拖到这里' }}</b>
            <span class="sv-note">{{ pickedName ? '重新选择文件' : '先预览内容，确认后再导入' }}</span>
          </button>
          <input ref="fileInput" type="file" class="hidden" :accept="isAndroid ? undefined : '.png,.charx,.json,.jsonl,.ndjson,.txt,.zip,.001'" @change="onFilePicked" />
          <div v-if="!standalone && !parsed && !legacy" class="file-guide">
              <b>角色卡</b><span>PNG 原图、CHARX 或 JSON</span>
              <b>旧版副本</b><span>森屿 JSON，可恢复角色基本资料和聊天文字</span>
              <b>会话</b><span>JSON 或 JSONL，导入为新会话。覆盖已有会话请前往角色档案。</span>
              <b>酒馆素材</b><span>世界书、预设、正则、快速回复或人设的 JSON 文件</span>
            <b>配置包</b><span>预设、角色系统提示词和全局正则，支持 JSON</span>
            <b>整库备份</b><button class="sv-btn ghost" @click="switchTab('st-migrate')">{{ isAndroid ? '选择酒馆备份 ZIP' : '从酒馆目录或 ZIP 迁入' }}</button>
          </div>
          <div v-if="parseError" class="sv-feedback err">解析失败：{{ parseError }}</div>

          <section v-if="legacy" class="legacy-rescue impb-section" aria-live="polite">
            <b>{{ legacy.restored ? '已恢复，请刷新页面查看' : '旧版内容副本' }}</b>
            <p>{{ legacy.characters }} 个角色 · {{ legacy.sessions }} 个会话 · {{ legacy.messages }} 条消息</p>
            <p class="sv-note">只恢复角色基本资料和会话文字。头像、完整卡片、原始消息时间、世界书和设置等不会导入。已有编号冲突时保留原库。</p>
            <button v-if="!legacy.restored" type="button" class="sv-btn" :disabled="locked || store.generating" @click="confirmLegacy">
              {{ store.generating ? '请等回复生成结束' : '恢复角色和会话' }}
            </button>
          </section>
          <!-- 独立 ST 资产预览卡 -->
          <div v-if="standalone" class="impb-section">
            <div class="impb-head">
              <b>导入预览</b>
              <span class="impb-count">{{ standalone.fileName }}</span>
            </div>
            <p class="sv-note impb-summary">{{ standalone.summary }}</p>
            <p v-if="fileScope" class="impb-scope">{{ fileScope }}</p>

            <span v-if="isChat && store.generating" class="sv-note">当前回复结束后可以导入。</span>
            <div v-if="isChat" class="sv-inp-row">
              <label class="sv-inp-tag" for="impb-chat-owner">新会话所属角色</label>
              <select id="impb-chat-owner" v-model="targetCharId" :disabled="imported" class="sv-select">
                <option value="">请选择目标角色卡</option>
                <option v-for="c in characters" :key="c.id" :value="c.id">
                  {{ c.chara_name || c.name }}
                </option>
              </select>
            </div>

            <div v-else-if="standalone.kind === 'worldbook'" class="sv-inp-row">
              <label class="sv-inp-tag" for="impb-world-owner">绑定方式</label>
              <select id="impb-world-owner" v-model="targetCharId" :disabled="imported" class="sv-select">
                <option value="">全局世界书（不绑定单个角色）</option>
                <option v-for="c in characters" :key="c.id" :value="c.id">
                  绑定到角色：{{ c.chara_name || c.name }}
                </option>
              </select>
            </div>

            <div v-else-if="standalone.kind === 'regex_scripts'" class="sv-inp-row">
              <label class="sv-inp-tag">导入方式</label>
              <select v-model="regexStrategy" aria-label="全局正则导入方式" :disabled="imported" class="sv-select">
                <option value="append">追加到全局正则库（按名称+查找式去重）</option>
                <option value="replace">替换全局正则库</option>
              </select>
            </div>

            <div class="sv-btn-row">
              <button
                type="button"
                class="sv-btn primary sv-btn-fill"
                :disabled="running || (isChat && (!targetCharId || store.generating)) || msg?.kind === 'ok'"
                @click="runStandaloneImport"
              >
                {{ imported ? '已导入' : running ? '导入中…' : isChat ? '导入为新会话' : '确认导入' }}
              </button>
            </div>
          </div>

          <template v-if="parsed">
            <div class="sv-note">
              来源：{{ parsed.source }}{{ pickedName ? `（文件 ${pickedName}）` : '' }}
            </div>

            <div v-for="s in parsed.sections" :key="s.key" class="impb-section">
              <label class="impb-head" :for="`impb-sel-${s.key}`">
                <input :id="`impb-sel-${s.key}`" v-model="selected[s.key]" type="checkbox" :disabled="imported" />
                <b>{{ s.label }}</b>
                <span class="impb-count">共 {{ s.count }} 项</span>
              </label>
              <p class="sv-note impb-summary">{{ s.summary }}</p>
              <div v-if="s.option === 'preset'" class="sv-stack">
                <label class="impb-head">
                  <input v-model="activatePreset" type="checkbox" :disabled="imported || !selected[s.key]" />
                  <span>导入后启用此预设</span>
                </label>
                <p class="impb-scope">
                  {{ activatePreset
                    ? '设为全局预设。已有单独绑定的角色仍用自己的预设。专属正则跟随预设，采样参数保持不变。'
                    : '仅加入预设库。需要启用时，在酒馆工具箱的「预设」中点选即可。' }}
                </p>
              </div>
              <div v-else-if="s.option === 'regex'" class="sv-inp-row">
                <label class="sv-inp-tag">导入方式</label>
                <select v-model="regexStrategy" aria-label="配置包全局正则导入方式" :disabled="imported" class="sv-select">
                  <option value="replace">替换全局正则库（默认）</option>
                  <option value="append">追加（按名称+查找式去重）</option>
                </select>
              </div>
            </div>

            <div v-if="parsed.skipped.length" class="impb-skipped">
              <p v-for="(s, i) in parsed.skipped" :key="`${s.key}-${i}`" class="sv-note">
                「{{ s.label }}」不导入：{{ s.reason }}
              </p>
            </div>

            <div class="sv-btn-row">
              <button
                type="button"
                class="sv-btn primary sv-btn-fill"
                :disabled="running || chosenSections.length === 0 || msg?.kind === 'ok'"
                @click="runImport"
              >
                {{ running ? '导入中…' : `开始导入（${chosenSections.length} 段）` }}
              </button>
            </div>
          </template>

          <div v-if="msg" role="status" class="sv-feedback" :class="msg.kind === 'err' ? 'err' : 'ok'">{{ msg.text }}</div>
          <div v-if="presetApplied && store.presetRegexStatus === 'error'" class="sv-feedback err" role="alert">
            预设已导入，但预设正则刷新失败。旧规则已停用，无需重复导入。
            <button type="button" data-retry-preset class="sv-btn ghost sv-btn-sm" @click="store.loadPresetRegexScripts(store.currentCharacterId)">重新读取预设正则</button>
          </div>

          <div v-if="results.length" class="impb-results">
            <div class="sv-field-label"><span class="sv-supreme yellow" /> 导入回执</div>
            <div v-for="r in results" :key="r.section + r.summary" class="impb-result">
              <span class="impb-status" :class="r.status">
                {{ r.status === 'ok' ? '成功' : r.status === 'skipped' ? '跳过' : '失败' }}
              </span>
              <span class="impb-result-name">
                {{ SECTION_LABELS[r.section as keyof typeof SECTION_LABELS] ?? r.section }}
              </span>
              <span class="impb-result-text">{{ r.summary }}</span>
            </div>
          </div>
        </div>

        <div v-if="tab === 'export'" class="sv-stack" :inert="exporting">
          <div class="bundle-head">
            <b>选择要带走的配置</b>
            <button class="sv-btn ghost sv-btn-sm" @click="toggleSections">{{ exportCount === exportableSections.length ? '取消全选' : '全选' }}</button>
          </div>
          <p class="sv-note">保存为一个 JSON 文件，可在「文件导入」中恢复。配置包不含连接密钥、角色卡和会话。</p>
          <div class="impb-exp-grid">
            <label
              v-for="k in exportableSections"
              :key="k"
              class="impb-head"
              :for="`impb-exp-${k}`"
            >
              <input :id="`impb-exp-${k}`" v-model="exportSelected[k]" type="checkbox" />
              <b>{{ SECTION_LABELS[k] }}</b>
            </label>
          </div>
          <div class="sv-btn-row">
            <button type="button" class="sv-btn primary sv-btn-fill" :disabled="exporting || !exportCount" @click="runExport">
              {{ exporting ? '导出中…' : `导出配置包（${exportCount} 项）` }}
            </button>
          </div>
          <div v-if="exportMessage" class="sv-feedback" :class="exportMessage.kind === 'err' ? 'err' : 'ok'">{{ exportMessage.text }}</div>

        </div>
      </div>

      <div class="sv-modal-foot">
        <button class="sv-btn primary" :disabled="locked" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.transfer { overflow-wrap: anywhere; }
.impb-scope { margin: var(--space-1) 0; color: var(--sv-ink); font-size: var(--text-sm); line-height: 1.65; }
.impb-tabs { display: flex; flex: none; padding: 0 12px; border-bottom: 1px solid var(--sv-line-strong); }
.impb-tab { flex: 1; min-width: 0; border: none; background: none; padding: 12px 2px; font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink-dim); cursor: pointer; border-bottom: 3px solid transparent; }
.impb-tab small { display: block; font-weight: 400; margin-top: 3px; }
.impb-tab.active { color: var(--sv-pink-deep); border-bottom-color: currentColor; background: var(--sv-pink-light); }
.file-guide { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 14px 20px; align-items: baseline; padding: 8px; font-size: var(--text-sm); line-height: 1.6; }
.file-guide span { color: var(--sv-ink-dim); }
.file-guide button { justify-self: start; }
.bundle-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.impb-exp-grid label { min-height: 48px; padding: 0 6px; border-bottom: 1px solid var(--sv-line); }
.impb-head input, .impb-exp-grid input { accent-color: var(--sv-pink-deep); }
.transfer select { max-width: 100%; min-width: 0; }
.transfer .sv-stack { min-width: 0; }
.impb-dropzone { width: 100%; min-height: 110px; justify-content: center; }
@media (max-width: 560px) {
  .impb-tab small { display: none; }
  .impb-tab { font-size: var(--text-xs); }
  .impb-tabs { padding: 0 4px; }
  .file-guide { padding: 0; gap: 12px; font-size: var(--text-xs); }
  .transfer .sv-inp-row { flex-wrap: wrap; }
  .transfer .impb-result { flex-wrap: wrap; }
}
.impb-dropzone { border: var(--bw-thin) dashed var(--sv-line-strong); border-radius: var(--radius); padding: var(--space-4) var(--space-3); display: flex; flex-direction: column; align-items: center; text-align: center; gap: var(--space-2); background: var(--sv-surface); cursor: pointer; transition: border-color var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out); }
.impb-dropzone.dragging { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.impb-drop-title { font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink); word-break: break-all; line-height: 1.4; max-width: 100%; }
.impb-section { border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); padding: var(--space-2-5) var(--space-3); display: flex; flex-direction: column; gap: var(--space-1-5); background: var(--sv-surface-elevated); }
.impb-head { display: flex; align-items: center; gap: var(--space-2); cursor: pointer; font-size: var(--text-sm); }
.impb-count { margin-left: auto; font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.impb-summary { margin: 0; }
.impb-skipped { border-left: var(--bw-thin) solid var(--sv-line); padding-left: var(--space-3); }
.impb-skipped .sv-note { margin: 0; }
.impb-exp-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: var(--space-2); }
.impb-results { display: flex; flex-direction: column; gap: var(--space-1-5); }
.impb-result { display: flex; align-items: baseline; gap: var(--space-2); font-size: var(--text-sm); }
.impb-status { flex: none; font-size: var(--text-2xs); padding: var(--space-1) var(--space-1-5); border: var(--bw-thin) solid var(--sv-line); }
.impb-status.ok { background: var(--sv-ink); color: var(--sv-white); border-color: var(--sv-ink); }
.impb-status.failed { color: var(--sv-red); border-color: var(--sv-red); }
.impb-result-name { flex: none; color: var(--sv-ink-dim); }
.impb-result-text { min-width: 0; }
</style>
