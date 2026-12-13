<script setup lang="ts">
// 综合导入 / SillyTavern 一键迁入 / 双向导出弹窗（3 页签现代化架构）。
// 页签一：一键迁入 ST（本机目录只读探测 / 官方备份 ZIP）
// 页签二：文件拖拽导入（Kedai bundle v1 + 7 类 ST 独立文件宽进嗅探 + 逐段回执）
// 页签三：导出（Kedai bundle v1 + ST 7 类原生双向导出）
import { computed, defineAsyncComponent, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { askConfirm } from '../composables/useFeedback';
import { reportExportSuccess } from '../composables/useExportFeedback';
import * as api from '../api';
import { saveExportFile } from '../exportFile';
import type { ImportSection, ParsedBundle } from '../utils/importBundle';
import type { ImportSectionResult } from '../api';
import {
  IMPORT_FILE_HINT,
  ROLEPLAY_ONLY_SECTIONS,
  SECTION_KEYS,
  SECTION_LABELS,
  appendFloors,
  importReportMessage,
  mergeRegexEntries,
  parseImportBundle,
} from '../utils/importBundle';
import {
  type StStandaloneAsset,
  sniffStBinaryFile,
  sniffStChatJsonl,
  sniffStJsonAsset,
} from '../utils/stFileSniffer';
const StMigrateTab = defineAsyncComponent(() => import('./StMigrateTab.vue'));
const KedaiMigrateTab = defineAsyncComponent(() => import('./KedaiMigrateTab.vue'));
const StNativeExportPanel = defineAsyncComponent(() => import('./StNativeExportPanel.vue'));

const store = useAppStore();
const { appMode, characters, currentCharacterId } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
const close = (): void => {
  store.importBundleOpen = false;
};
useDialogFocus(modalMask, close);

// ===== 4 页签 =====
type ModalTab = 'st-migrate' | 'kedai-migrate' | 'import' | 'export';
const tab = ref<ModalTab>(appMode.value === 'task' ? 'kedai-migrate' : 'st-migrate');
const pendingMigrateZip = ref<File | null>(null);
const pendingKedaiFile = ref<File | null>(null);

// ===== 文件拖拽导入页签状态 =====
const fileInput = ref<HTMLInputElement | null>(null);
const fileDragging = ref(false);
const pickedName = ref('');
const pickedFile = ref<File | null>(null);
const pickedText = ref('');
const parsed = ref<ParsedBundle | null>(null);
const standalone = ref<StStandaloneAsset | null>(null);
const targetCharId = ref('');
const parseError = ref('');
const selected = ref<Record<string, boolean>>({});
const presetStrategy = ref<'replace' | 'append'>('replace');
const presetStrictOrder = ref(true);
const flowConflict = ref<'rename' | 'replace'>('rename');
const regexStrategy = ref<'replace' | 'append'>('replace');
const running = ref(false);
const results = ref<ImportSectionResult[]>([]);
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const chosenSections = computed(() =>
  (parsed.value?.sections ?? []).filter((s) => selected.value[s.key]),
);

function resetImportState(): void {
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
  pickedFile.value = file;
  pickedName.value = file.name;
  resetImportState();
  try {
    // -1. 原生 Kedai SQLite 数据库（.db）直接转交「原生 Kedai 迁入」页签
    if (/\.db$/i.test(file.name)) {
      pendingKedaiFile.value = file;
      tab.value = 'kedai-migrate';
      return;
    }

    // 0. 备份 ZIP 包（ST / TT / SillyDroid）自动转交「一键迁入」页签解压预览，防止用户拖错页签报 JSON 解析失败
    if (appMode.value !== 'task' && /\.zip(?:\.\d+)?$/i.test(file.name)) {
      pendingMigrateZip.value = file;
      tab.value = 'st-migrate';
      return;
    }

    // 1. 二进制 ST 角色卡（.png / .charx）直接识别，不尝试 UTF-8 解析
    const binAsset = sniffStBinaryFile(file.name);
    if (binAsset) {
      standalone.value = binAsset;
      return;
    }

    // 检查二进制魔数：若未带 .zip 后缀（如移动端改名）但头 4 字节为 PK\x03\x04，同样转交 ZIP 迁入
    if (appMode.value !== 'task') {
      const head = new Uint8Array(await file.slice(0, 4).arrayBuffer());
      if (head.length === 4 && head[0] === 0x50 && head[1] === 0x4b && head[2] === 0x03 && head[3] === 0x04) {
        pendingMigrateZip.value = file;
        tab.value = 'st-migrate';
        return;
      }
    }

    if (file.size > 64 * 1024 * 1024) {
      throw new Error('该非 ZIP 文件超过 64MB，若为整库备份请确认为 .zip（SillyDroid / ST）或 .db 文件');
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

    const isText = /\.(md|txt)$/i.test(file.name);
    let data: unknown = text;
    if (!isText) {
      try {
        data = JSON.parse(text);
      } catch {
        throw new Error('文件不是有效的 JSON 或 .jsonl 聊天记录');
      }
    }

    // 3. 优先走 ST 独立资产嗅探（正则数组 / 单条正则 / QR / Persona / 世界书 / 角色卡 JSON），
    //    避免被 parseImportBundle 的泛化规则（如裸数组→技能）误判。
    if (!isText) {
      const stJson = sniffStJsonAsset(data, file.name);
      if (stJson) {
        if (stJson.kind === 'worldbook' && characters.value.length === 0) {
          await store.loadCharacters(false);
        }
        standalone.value = stJson;
        return;
      }
    }

    // 4. Kedai bundle v1 / 酒馆预设 / 流程 / 技能 / 插件 / .md 提示词
    const out = parseImportBundle(data, appMode.value, { fileName: file.name });
    parsed.value = out;
    selected.value = Object.fromEntries(out.sections.map((s) => [s.key, true]));
    if (out.sections.length === 0) {
      msg.value = { kind: 'err', text: '该文件在当前模式下没有可导入的段（见下方说明）。' };
    }
  } catch (err) {
    parseError.value = (err as Error).message;
  }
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
  if (!asset || !file || running.value) return;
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
      case 'chat_jsonl': {
        if (!targetCharId.value) throw new Error('请先选择该聊天记录所属的目标角色');
        const title = `ST 导入 · ${file.name.replace(/\.(jsonl|json|txt)$/i, '')}`;
        const sess = await api.createSession(targetCharId.value, title);
        const res = await api.importChatJsonl(sess.id, pickedText.value);
        if (store.currentCharacterId === targetCharId.value) {
          await store.loadSessions(targetCharId.value);
        }
        results.value = [
          { section: '聊天记录', status: 'ok', summary: `已新建会话并导入 ${res.imported} 条消息`, errors: [] },
        ];
        msg.value = { kind: 'ok', text: `聊天记录导入成功（共 ${res.imported} 条消息）。` };
        break;
      }
      case 'worldbook': {
        const rec = await api.uploadWorldBook(file, targetCharId.value || undefined);
        await store.loadWorldBooks();
        results.value = [
          { section: '世界书', status: 'ok', summary: `已导入世界书「${rec.name}」`, errors: [] },
        ];
        msg.value = { kind: 'ok', text: `世界书「${rec.name}」导入成功。` };
        break;
      }
      case 'regex_scripts': {
        if (regexStrategy.value === 'append') {
          const current = await api.getRegexScripts();
          const { merged, added } = mergeRegexEntries(current, asset.items);
          const res = await store.saveRegexScripts(merged);
          msg.value = { kind: 'ok', text: `已追加 ${added} 条正则（全局库共 ${res.count} 条）。` };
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
          msg.value = { kind: 'ok', text: `已替换全局正则库（共 ${res.count} 条）。` };
        }
        break;
      }
      case 'quick_replies': {
        let added = 0;
        for (const item of asset.items) {
          await api.createQuickReply(item);
          added += 1;
        }
        await store.loadQuickReplies();
        msg.value = { kind: 'ok', text: `已导入 ${added} 条 SillyTavern 快速回复。` };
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
    if (s.key === 'preset_entries' && s.payload.format === 'kedai_inject' && presetStrategy.value === 'replace') {
      parts.push('①预设条目（替换全部楼层）');
    }
    if (s.key === 'flows' && flowConflict.value === 'replace') parts.push('②执行流程（覆盖同 id 流程）');
    if (s.key === 'regex_scripts' && regexStrategy.value === 'replace') parts.push('⑥预设正则（替换全局正则库）');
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
        if (p.format === 'st_preset') {
          const file = new File([p.text], p.fileName || 'preset.json', { type: 'application/json' });
          const res = await api.importPresetFile(file, { activate: true });
          await store.loadPromptInject();
          return {
            ...base,
            status: 'ok',
            summary: `已导入并激活原生 ST 预设「${res.preset.name}」（${res.preset.document.prompts.length} 项，保留 12 锚点）`,
          };
        }
        if (presetStrategy.value === 'append') {
          const current = await api.getPromptInject();
          const merged = appendFloors(current, p.config);
          const saved = await api.savePromptInject(merged);
          await store.loadPromptInject();
          return { ...base, status: 'ok', summary: `已追加楼层（库内共 ${saved.floors.length} 条）` };
        }
        const saved = await api.savePromptInject(p.config);
        await store.loadPromptInject();
        return {
          ...base,
          status: 'ok',
          summary: `已替换注入配置（${saved.floors.length} 条楼层，${saved.mode === 'simple' ? '简单' : '复杂'}模式）`,
        };
      }
      case 'flows': {
        const onConflict = flowConflict.value === 'replace' ? ('replace' as const) : undefined;
        const report = await store.importAgentFlows(section.payload.flows, section.payload.rootId, onConflict);
        return { ...base, status: 'ok', summary: importReportMessage(report) };
      }
      case 'prompts': {
        const p = section.payload;
        const isTask = appMode.value === 'task';
        const mode = isTask ? '任务' : '角色扮演';
        const variant = isTask ? p.system.task : p.system.roleplay;
        const wrote: string[] = [];
        if (variant) {
          await store.saveSettings({ agent_system_prompt: variant });
          wrote.push(`系统提示词（${mode}）`);
        }
        if (p.runtime) {
          await api.saveAgentPromptMd(p.runtime, 'roleplay');
          wrote.push('运行时主提示词（角色扮演）');
        }
        if (p.runtimeTask) {
          await api.saveAgentPromptMd(p.runtimeTask, 'task');
          wrote.push('运行时主提示词（任务）');
        }
        if (wrote.length === 0) {
          return { ...base, status: 'skipped', summary: '段内为空（空串 = 未自定义），未覆盖本机' };
        }
        return { ...base, status: 'ok', summary: `已写入 ${wrote.join(' + ')}` };
      }
      case 'skills': {
        const res = await api.importSkills(section.payload);
        await store.loadSkills();
        return { ...base, status: 'ok', summary: `已导入 ${res.imported} 个技能（同名覆盖）` };
      }
      case 'regex_scripts': {
        if (regexStrategy.value === 'append') {
          const current = await api.getRegexScripts();
          const { merged, added } = mergeRegexEntries(current, section.payload);
          const res = await store.saveRegexScripts(merged);
          return {
            ...base,
            status: 'ok',
            summary: `已追加 ${added} 条正则（库内共 ${res.count} 条${res.skipped ? `，跳过 ${res.skipped} 条无效` : ''}）`,
          };
        }
        const res = await store.saveRegexScripts(section.payload);
        return {
          ...base,
          status: 'ok',
          summary: `已替换全局正则库（${res.count} 条${res.skipped ? `，跳过 ${res.skipped} 条无效` : ''}）`,
        };
      }
      case 'plugins': {
        const res = await api.importPluginTools(section.payload);
        return { ...base, status: 'ok', summary: `已导入 ${res.imported} 个插件（已注册 ${res.loaded} 个）` };
      }
    }
  } catch (e) {
    const text = (e as Error).message || String(e);
    return { ...base, status: 'failed', summary: `失败：${text}`, errors: [text] };
  }
}

async function runImport(): Promise<void> {
  const bundle = parsed.value;
  if (!bundle || running.value) return;
  const chosen = chosenSections.value;
  if (chosen.length === 0) {
    msg.value = { kind: 'err', text: '未勾选任何段。' };
    return;
  }
  const confirmText = replaceConfirmText(chosen);
  if (confirmText) {
    const ok = await askConfirm({
      title: '确认替换导入',
      message: confirmText,
      confirmText: '继续导入',
      danger: true,
    });
    if (!ok) return;
  }
  running.value = true;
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
const exportableSections = computed(() =>
  SECTION_KEYS.filter((k) => appMode.value !== 'task' || !ROLEPLAY_ONLY_SECTIONS.has(k)),
);

async function runExport(): Promise<void> {
  if (exporting.value) return;
  const keys = exportableSections.value.filter((k) => exportSelected.value[k]);
  if (keys.length === 0) {
    msg.value = { kind: 'err', text: '未勾选任何段。' };
    return;
  }
  exporting.value = true;
  msg.value = null;
  try {
    const { bundle, warnings } = await api.exportBundle(appMode.value);
    const sections: Record<string, unknown> = {};
    for (const k of keys) {
      if (bundle.sections[k] !== undefined) sections[k] = bundle.sections[k];
    }
    const out = { ...bundle, sections };
    const res = await saveExportFile(
      `kedai-bundle-${new Date().toISOString().slice(0, 10)}.json`,
      JSON.stringify(out, null, 2),
    );
    if (!res.saved) return;
    const summary =
      warnings.length > 0
        ? `已导出森屿酒馆综合导出件（跳过 ${warnings.length} 个解析失败的插件文件）`
        : '已导出森屿酒馆综合导出件';
    msg.value = { kind: 'ok', text: reportExportSuccess(res, summary) };
  } catch (e) {
    msg.value = { kind: 'err', text: `导出失败：${(e as Error).message}` };
  } finally {
    exporting.value = false;
  }
}
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal lg">
      <div class="sv-modal-head">
        <h2 class="flex items-center gap-2">
          <span class="sv-supreme pink" /> 迁移与导入导出中心
        </h2>
        <button class="sv-btn ghost sv-btn-square" @click="close">✕</button>
      </div>

      <div class="sv-modal-body">
        <!-- 4 页签分段胶囊 -->
        <div class="impb-tabs">
          <button
            v-if="appMode !== 'task'"
            type="button"
            class="impb-tab"
            :class="{ active: tab === 'st-migrate' }"
            @click="tab = 'st-migrate'"
          >
            生态一键迁入
          </button>
          <button
            type="button"
            class="impb-tab"
            :class="{ active: tab === 'kedai-migrate' }"
            @click="tab = 'kedai-migrate'"
          >
            原生 Kedai 迁入
          </button>
          <button
            type="button"
            class="impb-tab"
            :class="{ active: tab === 'import' }"
            @click="tab = 'import'"
          >
            文件导入
          </button>
          <button
            type="button"
            class="impb-tab"
            :class="{ active: tab === 'export' }"
            @click="tab = 'export'"
          >
            备份导出
          </button>
        </div>

        <!-- ===== 页签 1：酒馆生态一键迁入 ===== -->
        <StMigrateTab v-if="appMode !== 'task' && tab === 'st-migrate'" :initial-zip="pendingMigrateZip" />

        <!-- ===== 页签 2：原生 Kedai 整库迁入（含全部累计 Token 与配置/图片/插件） ===== -->
        <KedaiMigrateTab v-if="tab === 'kedai-migrate'" :initial-file="pendingKedaiFile" />

        <!-- ===== 页签 2：文件导入 ===== -->
        <div v-show="tab === 'import'" class="sv-stack">
          <div
            class="impb-dropzone"
            :class="{ dragging: fileDragging }"
            @dragover.prevent="fileDragging = true"
            @dragleave.prevent="fileDragging = false"
            @drop.prevent="onFileDrop"
            @click="fileInput?.click()"
          >
            <b class="impb-drop-title">{{ pickedName || '拖拽或点击选择角色卡、预设、世界书或备份文件' }}</b>
            <span class="sv-note impb-summary">{{ IMPORT_FILE_HINT }}</span>
            <button type="button" class="sv-btn primary sv-btn-sm">选择文件</button>
          </div>
          <!-- 宽进文件选择：不限制严苛 MIME，避免 Android 浏览器将 .jsonl 置灰无法选取 -->
          <input ref="fileInput" type="file" class="hidden" @change="onFilePicked" />

          <div v-if="parseError" class="sv-feedback err">解析失败：{{ parseError }}</div>

          <!-- 独立 ST 资产预览卡 -->
          <div v-if="standalone" class="impb-section">
            <div class="impb-head">
              <b>已识别 SillyTavern 文件</b>
              <span class="impb-count">{{ standalone.fileName }}</span>
            </div>
            <p class="sv-note impb-summary">{{ standalone.summary }}</p>

            <div v-if="standalone.kind === 'chat_jsonl'" class="sv-inp-row">
              <label class="sv-inp-tag">归属角色卡</label>
              <select v-model="targetCharId" class="sv-select">
                <option value="">请选择目标角色卡</option>
                <option v-for="c in characters" :key="c.id" :value="c.id">
                  {{ c.chara_name || c.name }}
                </option>
              </select>
            </div>

            <div v-else-if="standalone.kind === 'worldbook'" class="sv-inp-row">
              <label class="sv-inp-tag">绑定方式</label>
              <select v-model="targetCharId" class="sv-select">
                <option value="">全局世界书（不绑定单个角色）</option>
                <option v-for="c in characters" :key="c.id" :value="c.id">
                  绑定到角色：{{ c.chara_name || c.name }}
                </option>
              </select>
            </div>

            <div v-else-if="standalone.kind === 'regex_scripts'" class="sv-inp-row">
              <label class="sv-inp-tag">导入方式</label>
              <select v-model="regexStrategy" class="sv-select">
                <option value="append">追加到全局正则库（按名称+查找式去重）</option>
                <option value="replace">替换全局正则库</option>
              </select>
            </div>

            <div class="sv-btn-row">
              <button
                type="button"
                class="sv-btn primary sv-btn-fill"
                :disabled="running || (standalone.kind === 'chat_jsonl' && !targetCharId)"
                @click="runStandaloneImport"
              >
                {{ running ? '导入中…' : '立即导入' }}
              </button>
            </div>
          </div>

          <!-- Kedai bundle / 预设 / 流程 / 技能 / 插件段预览 -->
          <template v-if="parsed">
            <div class="sv-note">
              来源：{{ parsed.source }}{{ pickedName ? `（文件 ${pickedName}）` : '' }}
            </div>

            <div v-for="s in parsed.sections" :key="s.key" class="impb-section">
              <label class="impb-head" :for="`impb-sel-${s.key}`">
                <input :id="`impb-sel-${s.key}`" v-model="selected[s.key]" type="checkbox" />
                <b>{{ s.label }}</b>
                <span class="impb-count">共 {{ s.count }} 项</span>
              </label>
              <p class="sv-note impb-summary">{{ s.summary }}</p>
              <div v-if="s.option === 'preset'" class="sv-stack">
                <div v-if="s.key === 'preset_entries' && s.payload.format !== 'st_preset'" class="sv-inp-row">
                  <label class="sv-inp-tag">导入方式</label>
                  <select v-model="presetStrategy" class="sv-select">
                    <option value="replace">替换现有全部楼层（默认）</option>
                    <option value="append">追加到现有楼层之后</option>
                  </select>
                </div>
                <label
                  v-if="s.key === 'preset_entries' && s.payload.format === 'st_preset'"
                  class="impb-head"
                >
                  <input v-model="presetStrictOrder" type="checkbox" />
                  <span>严格按 prompt_order 启用（未列入顺序的孤立条目默认停用）</span>
                </label>
              </div>
              <div v-else-if="s.option === 'flows'" class="sv-inp-row">
                <label class="sv-inp-tag">冲突处理</label>
                <select v-model="flowConflict" class="sv-select">
                  <option value="rename">新增副本（同 id 分配新 id；默认）</option>
                  <option value="replace">覆盖同 id 流程（不可逆）</option>
                </select>
              </div>
              <div v-else-if="s.option === 'regex'" class="sv-inp-row">
                <label class="sv-inp-tag">导入方式</label>
                <select v-model="regexStrategy" class="sv-select">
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
                :disabled="running || chosenSections.length === 0"
                @click="runImport"
              >
                {{ running ? '导入中…' : `开始导入（${chosenSections.length} 段）` }}
              </button>
            </div>
          </template>

          <div v-if="msg" class="sv-feedback" :class="msg.kind === 'err' ? 'err' : 'ok'">{{ msg.text }}</div>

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

        <!-- ===== 页签 3：导出（MoriTavern + ST） ===== -->
        <div v-show="tab === 'export'" class="sv-stack">
          <div class="sv-field-label">
            <span class="sv-supreme pink" /> 森屿酒馆综合导出件（bundle v1）
          </div>
          <p class="sv-note impb-summary">
            当前模式：{{ appMode === 'task' ? '任务（①预设条目 / ⑥预设正则 不适用）' : '角色扮演' }}；不含 API 连接与密钥。
          </p>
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
            <button type="button" class="sv-btn primary sv-btn-fill" :disabled="exporting" @click="runExport">
              {{ exporting ? '导出中…' : '导出森屿酒馆综合导出件（JSON）' }}
            </button>
          </div>
          <div v-if="msg" class="sv-feedback" :class="msg.kind === 'err' ? 'err' : 'ok'">{{ msg.text }}</div>

          <!-- ST 7 类原生双向导出 -->
          <StNativeExportPanel v-if="appMode !== 'task'" />
        </div>
      </div>

      <div class="sv-modal-foot">
        <button class="sv-btn primary" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.impb-tabs { display: flex; flex-wrap: wrap; justify-content: space-between; gap: var(--space-1); padding: var(--space-1); border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); background: var(--sv-surface); margin-bottom: var(--space-3); }
.impb-tab { flex: 1 1 auto; min-width: max-content; white-space: nowrap; text-align: center; border: 0; background: transparent; padding: var(--space-1-5) var(--space-2-5); border-radius: calc(var(--radius) - 2px); font-size: var(--text-xs); font-weight: 700; color: var(--sv-ink-soft); cursor: pointer; transition: background var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out); }
.impb-tab.active { background: var(--sv-pink-deep); color: var(--sv-accent-fg); }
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
