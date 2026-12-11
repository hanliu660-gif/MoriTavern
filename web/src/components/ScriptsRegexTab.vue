<script setup lang="ts">
// 脚本与正则 · 页签 1「正则」：
// 一屏聚合展示当前对话的三层正则（全局 / 当前 ST 预设 / 当前角色卡），
// 支持按来源筛选、仅看已激活、关键词搜索、一键开关与内联编辑全局正则，以及直导 ST 正则 JSON。
import { computed, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { isAndroid } from '../platform';
import type * as api from '../api';
import { extractRegexScriptsFromImport } from '../scriptTreeIO';
import { askConfirm } from '../composables/useFeedback';

type RegexScopeKind = 'global' | 'preset' | 'character';
type ScopeFilter = 'all' | RegexScopeKind;

interface DisplayRegexRow {
  key: string;
  scope: RegexScopeKind;
  scopeLabel: string;
  script: api.RegexScript;
  editable: boolean;
}

const store = useAppStore();
const { regexScripts, presetRegexScripts, currentCharacter } = storeToRefs(store);

const scopeFilter = ref<ScopeFilter>('all');
const onlyActive = ref(false);
const query = ref('');
const busy = ref(false);
const expandedKey = ref<string | null>(null);
const feedback = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);
const importInput = ref<HTMLInputElement | null>(null);

const editingGlobalId = ref<string | null>(null);
const draft = ref({
  script_name: '',
  find_regex: '',
  replace_string: '',
  markdown_only: true,
  prompt_only: false,
  enabled: true,
});

function flash(kind: 'ok' | 'err', text: string): void {
  feedback.value = { kind, text };
  if (kind === 'ok') {
    setTimeout(() => {
      if (feedback.value?.text === text) feedback.value = null;
    }, 3000);
  }
}

const charRegexList = computed<api.RegexScript[]>(() => currentCharacter.value?.regex_scripts ?? []);

const allRows = computed<DisplayRegexRow[]>(() => {
  const out: DisplayRegexRow[] = [];
  for (let i = 0; i < regexScripts.value.length; i++) {
    const script = regexScripts.value[i];
    out.push({
      key: `global:${script.id || i}`,
      scope: 'global',
      scopeLabel: '全局',
      script,
      editable: true,
    });
  }
  for (let i = 0; i < presetRegexScripts.value.length; i++) {
    const script = presetRegexScripts.value[i];
    out.push({
      key: `preset:${script.id || i}`,
      scope: 'preset',
      scopeLabel: '预设',
      script,
      editable: false,
    });
  }
  for (let i = 0; i < charRegexList.value.length; i++) {
    const script = charRegexList.value[i];
    out.push({
      key: `character:${script.id || i}`,
      scope: 'character',
      scopeLabel: '角色卡',
      script,
      editable: false,
    });
  }
  return out;
});

const counts = computed(() => ({
  all: allRows.value.length,
  active: allRows.value.filter((r) => r.script.enabled).length,
  global: regexScripts.value.length,
  preset: presetRegexScripts.value.length,
  character: charRegexList.value.length,
}));

const visibleRows = computed<DisplayRegexRow[]>(() => {
  const kw = query.value.trim().toLowerCase();
  const matched = allRows.value.filter((row) => {
    if (scopeFilter.value !== 'all' && row.scope !== scopeFilter.value) return false;
    if (onlyActive.value && !row.script.enabled) return false;
    if (!kw) return true;
    return (
      (row.script.script_name ?? '').toLowerCase().includes(kw) ||
      (row.script.find_regex ?? '').toLowerCase().includes(kw) ||
      (row.script.replace_string ?? '').toLowerCase().includes(kw)
    );
  });
  // 已激活的正则始终置顶，停用项归在下方，避免被全局停用旧规则淹没首屏
  const enabled: DisplayRegexRow[] = [];
  const disabled: DisplayRegexRow[] = [];
  for (const row of matched) {
    if (row.script.enabled) enabled.push(row);
    else disabled.push(row);
  }
  return [...enabled, ...disabled];
});

function modeLabel(s: api.RegexScript): string {
  if (s.prompt_only) return '仅发给 AI';
  if (s.markdown_only) return '仅显示';
  return '显示与发送';
}

async function toggleGlobal(script: api.RegexScript): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  try {
    const next = regexScripts.value.map((r) =>
      r.id === script.id ? { ...r, enabled: !r.enabled } : r,
    );
    await store.saveRegexScripts(next);
  } catch (err) {
    flash('err', `切换失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}

function toggleExpand(row: DisplayRegexRow): void {
  if (expandedKey.value === row.key) {
    expandedKey.value = null;
    if (row.editable) editingGlobalId.value = null;
    return;
  }
  expandedKey.value = row.key;
  if (row.editable) {
    editingGlobalId.value = row.script.id;
    draft.value = {
      script_name: row.script.script_name ?? '',
      find_regex: row.script.find_regex ?? '',
      replace_string: row.script.replace_string ?? '',
      markdown_only: Boolean(row.script.markdown_only),
      prompt_only: Boolean(row.script.prompt_only),
      enabled: Boolean(row.script.enabled),
    };
  } else {
    editingGlobalId.value = null;
  }
}

async function saveEditedGlobal(id: string): Promise<void> {
  if (busy.value) return;
  if (!draft.value.find_regex.trim()) {
    flash('err', '查找正则不能为空');
    return;
  }
  busy.value = true;
  try {
    const next = regexScripts.value.map((r) =>
      r.id === id
        ? {
            ...r,
            script_name: draft.value.script_name.trim() || '未命名正则',
            find_regex: draft.value.find_regex,
            replace_string: draft.value.replace_string,
            markdown_only: draft.value.markdown_only,
            prompt_only: draft.value.prompt_only,
            enabled: draft.value.enabled,
          }
        : r,
    );
    await store.saveRegexScripts(next);
    flash('ok', '全局正则已保存并立即生效');
  } catch (err) {
    flash('err', `保存失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}

async function createGlobalRegex(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  try {
    const id = crypto?.randomUUID?.() ?? `rx-${Date.now()}`;
    const created: api.RegexScript = {
      id,
      script_name: '新建全局正则',
      find_regex: '',
      replace_string: '',
      markdown_only: true,
      prompt_only: false,
      enabled: false,
    };
    await store.saveRegexScripts([created, ...regexScripts.value]);
    scopeFilter.value = 'all';
    onlyActive.value = false;
    expandedKey.value = `global:${id}`;
    editingGlobalId.value = id;
    draft.value = {
      script_name: created.script_name,
      find_regex: '',
      replace_string: '',
      markdown_only: true,
      prompt_only: false,
      enabled: false,
    };
    flash('ok', '已新增全局正则（请填写匹配式后保存启用）');
  } catch (err) {
    flash('err', `新增失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}

async function copyToGlobal(script: api.RegexScript): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  try {
    const id = crypto?.randomUUID?.() ?? `rx-${Date.now()}`;
    const cloned: api.RegexScript = {
      ...script,
      id,
      script_name: `${script.script_name || '正则'}（全局副本）`,
    };
    await store.saveRegexScripts([cloned, ...regexScripts.value]);
    flash('ok', `已复制「${script.script_name}」到全局正则库`);
  } catch (err) {
    flash('err', `复制失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}

async function deleteGlobal(script: api.RegexScript): Promise<void> {
  if (busy.value) return;
  const ok = await askConfirm({
    title: '删除全局正则',
    message: `确定删除全局正则「${script.script_name}」？`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  busy.value = true;
  try {
    const next = regexScripts.value.filter((r) => r.id !== script.id);
    await store.saveRegexScripts(next);
    if (editingGlobalId.value === script.id) {
      editingGlobalId.value = null;
      expandedKey.value = null;
    }
    flash('ok', `已删除「${script.script_name}」`);
  } catch (err) {
    flash('err', `删除失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}

async function clearAllGlobal(): Promise<void> {
  if (busy.value || regexScripts.value.length === 0) return;
  const total = regexScripts.value.length;
  const ok = await askConfirm({
    title: '清空全局正则',
    message: `确定清空全部 ${total} 条全局正则吗？（不影响角色卡自带正则与预设专属正则）`,
    confirmText: '全部清空',
    danger: true,
  });
  if (!ok) return;
  busy.value = true;
  try {
    await store.saveRegexScripts([]);
    editingGlobalId.value = null;
    expandedKey.value = null;
    flash('ok', `已清空 ${total} 条全局正则`);
  } catch (err) {
    flash('err', `清空失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}

async function onImportPicked(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file || busy.value) return;
  busy.value = true;
  try {
    const text = await file.text();
    const parsed: unknown = JSON.parse(text);
    const items = extractRegexScriptsFromImport(parsed);
    if (!items || items.length === 0) {
      flash('err', '未在该 JSON 中识别到有效的 SillyTavern 正则条目');
      return;
    }
    const seen = new Set(
      regexScripts.value.map(
        (r) => `${(r.script_name ?? '').trim().toLowerCase()}\u0001${r.find_regex ?? ''}`,
      ),
    );
    const added: unknown[] = [];
    for (const rawItem of items) {
      const name = String(rawItem.script_name ?? rawItem.scriptName ?? '').trim().toLowerCase();
      const find = String(rawItem.find_regex ?? rawItem.findRegex ?? '');
      const key = `${name}\u0001${find}`;
      if (seen.has(key)) continue;
      seen.add(key);
      added.push(rawItem);
    }
    if (added.length === 0) {
      flash('ok', `识别到 ${items.length} 条正则，均已存在于全局库中`);
      return;
    }
    await store.saveRegexScripts([...regexScripts.value, ...added]);
    flash('ok', `已导入 ${added.length} 条全局正则并立即生效`);
  } catch (err) {
    flash('err', `导入失败：${(err as Error).message}`);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="rx-wrap">
    <!-- 顶部状态与快捷按钮 -->
    <div class="rx-toolbar">
      <div class="rx-scopes">
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': scopeFilter === 'all' }"
          @click="scopeFilter = 'all'"
        >
          全部（{{ counts.all }}）
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': scopeFilter === 'global' }"
          @click="scopeFilter = 'global'"
        >
          全局（{{ counts.global }}）
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': scopeFilter === 'preset' }"
          @click="scopeFilter = 'preset'"
        >
          预设（{{ counts.preset }}）
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': scopeFilter === 'character' }"
          @click="scopeFilter = 'character'"
        >
          角色卡（{{ counts.character }}）
        </button>
      </div>
      <div class="rx-actions">
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="createGlobalRegex">
          ＋ 新建正则
        </button>
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="importInput?.click()">
          导入 ST 正则
        </button>
        <button
          v-if="scopeFilter === 'global' && counts.global > 0"
          type="button"
          class="sv-btn danger sv-btn-sm"
          :disabled="busy"
          @click="clearAllGlobal"
        >
          清空全局
        </button>
        <input
          ref="importInput"
          type="file"
          :accept="isAndroid ? undefined : '.json,application/json'"
          class="hidden"
          @change="onImportPicked"
        />
      </div>
    </div>

    <!-- 搜索与仅看已激活 -->
    <div class="rx-filter-row">
      <input
        v-model="query"
        type="search"
        class="sv-input"
        placeholder="搜索正则名称或匹配式…"
        spellcheck="false"
      />
      <label class="rx-only-active">
        <input v-model="onlyActive" type="checkbox" />
        仅看已激活（{{ counts.active }}）
      </label>
    </div>

    <div v-if="feedback" class="sv-feedback" :class="feedback.kind">{{ feedback.text }}</div>

    <!-- 空态 -->
    <div v-if="visibleRows.length === 0" class="sv-empty" style="padding: var(--space-5) var(--space-3)">
      <p style="font-size: 12px; margin: 0">
        {{ allRows.length === 0 ? '当前暂无已载入的正则规则，可点上方「导入 ST 正则」载入。' : '当前筛选条件下没有匹配的正则规则。' }}
      </p>
    </div>

    <!-- 清爽开关列表 -->
    <div v-else class="rx-list">
      <div v-for="row in visibleRows" :key="row.key" class="rx-row" :class="{ 'is-off': !row.script.enabled }">
        <div class="rx-row-top">
          <div class="rx-name" :class="{ 'rx-name-off': !row.script.enabled }">
            {{ row.script.script_name || '未命名正则' }}
          </div>
          <button
            v-if="row.editable"
            type="button"
            class="rx-switch"
            :class="{ 'is-on': row.script.enabled }"
            :aria-pressed="row.script.enabled"
            :disabled="busy"
            :title="row.script.enabled ? '点击停用' : '点击启用'"
            @click="toggleGlobal(row.script)"
          >
            <span class="rx-switch-thumb" />
          </button>
          <span v-else class="sv-tag" :class="{ 'sv-tag-on': row.script.enabled }">
            {{ row.script.enabled ? '已激活' : '已停用' }}
          </span>
        </div>

        <div class="rx-row-sub">
          <div class="rx-badges">
            <span class="sv-tag">{{ row.scopeLabel }}</span>
            <span class="sv-tag sv-tag-muted">{{ modeLabel(row.script) }}</span>
            <span v-if="row.editable" class="sv-tag" :class="{ 'sv-tag-on': row.script.enabled }">
              {{ row.script.enabled ? '已激活' : '已停用' }}
            </span>
          </div>

          <div class="rx-row-ops">
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="toggleExpand(row)">
              {{ expandedKey === row.key ? '收起' : row.editable ? '编辑' : '查看' }}
            </button>
            <button
              v-if="row.editable"
              type="button"
              class="sv-btn danger sv-btn-sm"
              :disabled="busy"
              @click="deleteGlobal(row.script)"
            >
              删
            </button>
          </div>
        </div>

        <!-- 展开区：全局可编辑，预设/角色卡只读预览并支持复制到全局 -->
        <div v-if="expandedKey === row.key" class="rx-detail">
          <template v-if="row.editable && editingGlobalId === row.script.id">
            <div class="sv-inp-row">
              <label class="sv-inp-tag">名称</label>
              <input v-model="draft.script_name" type="text" class="sv-input" spellcheck="false" />
            </div>
            <div class="sv-inp-row">
              <label class="sv-inp-tag">查找正则</label>
              <input v-model="draft.find_regex" type="text" class="sv-input rx-mono" placeholder="例如：/<think>[\s\S]*?<\/think>/g" spellcheck="false" />
            </div>
            <div class="sv-inp-row" style="align-items: flex-start">
              <label class="sv-inp-tag">替换为</label>
              <textarea v-model="draft.replace_string" rows="3" class="sv-input rx-mono" placeholder="留空表示删除匹配内容" spellcheck="false" />
            </div>
            <div class="rx-edit-flags">
              <label class="rx-flag"><input v-model="draft.enabled" type="checkbox" /> 启用</label>
              <label class="rx-flag"><input v-model="draft.markdown_only" type="checkbox" /> 仅显示渲染</label>
              <label class="rx-flag"><input v-model="draft.prompt_only" type="checkbox" /> 仅发给 AI 提示词</label>
            </div>
            <div class="sv-btn-row">
              <button type="button" class="sv-btn primary sv-btn-sm" :disabled="busy" @click="saveEditedGlobal(row.script.id)">
                保存正则
              </button>
            </div>
          </template>
          <template v-else>
            <div class="rx-readonly-line">
              <span class="rx-readonly-label">匹配：</span>
              <code class="rx-mono">{{ row.script.find_regex || '(空)' }}</code>
            </div>
            <div class="rx-readonly-line">
              <span class="rx-readonly-label">替换：</span>
              <code class="rx-mono">{{ row.script.replace_string || '(删除匹配文本)' }}</code>
            </div>
            <div class="rx-readonly-foot">
              <span class="sv-note" style="margin: 0">
                随当前{{ row.scopeLabel }}自动生效（执行顺序：全局 → 预设 → 角色卡）。
              </span>
              <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="copyToGlobal(row.script)">
                复制到全局覆写
              </button>
            </div>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.rx-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}
.rx-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.rx-scopes,
.rx-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
}
.rx-filter-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.rx-filter-row .sv-input {
  flex: 1 1 180px;
}
.rx-only-active {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  white-space: nowrap;
  cursor: pointer;
}
.rx-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.rx-row {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
}
.rx-row.is-off {
  border-color: var(--sv-line);
}
.rx-row-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.rx-row-sub {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-1-5);
}
.rx-name {
  min-width: 0;
  flex: 1 1 0;
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--sv-ink);
  word-break: break-word;
}
.rx-name-off {
  text-decoration: line-through;
  opacity: 0.54;
}
.rx-badges {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1);
}
.rx-row-ops {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  flex-shrink: 0;
}
@media (max-width: 560px) {
  .rx-toolbar {
    flex-direction: column;
    align-items: stretch;
  }
  .rx-scopes {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-1);
  }
  .rx-scopes > .sv-btn {
    padding-inline: var(--space-1);
    justify-content: center;
    white-space: nowrap;
  }
  .rx-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-1-5);
  }
  .rx-actions > .sv-btn {
    justify-content: center;
  }
}
.rx-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 36px;
  height: 20px;
  padding: var(--space-0-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
  cursor: pointer;
  flex-shrink: 0;
  transition: background var(--dur-fast) var(--ease-out), border-color var(--dur-fast) var(--ease-out);
}
.rx-switch.is-on {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
}
.rx-switch-thumb {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--sv-ink-faint);
  transform: translateX(0);
  transition: transform var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out);
}
.rx-switch.is-on .rx-switch-thumb {
  background: var(--sv-white);
  transform: translateX(16px);
}
.rx-detail {
  margin-top: var(--space-2-5);
  padding-top: var(--space-2-5);
  border-top: var(--bw-thin) solid var(--sv-line);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.rx-mono {
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  word-break: break-all;
}
.rx-edit-flags {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
}
.rx-flag {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.rx-readonly-line {
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.6;
}
.rx-readonly-label {
  font-weight: 600;
  color: var(--sv-ink);
}
.rx-readonly-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
</style>
