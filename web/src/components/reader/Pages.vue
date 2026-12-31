<script setup lang="ts">
import { readerPage } from './readerTool';
import { useCharacterCatalog } from './characterCatalog';
import { openReaderTarget } from './readerTarget';
import ReaderFontSize from './ReaderFontSize.vue';
import ReaderTabs from './ReaderTabs.vue';
import { computed, ref, nextTick, watch } from 'vue';
import { isDark, themeMode, setThemeMode, motionMode, setMotionMode } from '../../theme';
import { canReplaceGreeting, pickChatGreeting } from '../../stores/chatGreeting';
import type { useChatInputController } from '../chat/useChatInputController';
import { type Chat, type MenuAction, sections, settingsGroups, settingTitles, toolGroups, toolTitles, messageActions, searchableActions } from './menu';
import { skins, portrait, when, type useVolume } from './library';
import { readPins } from './toolbox';
import Library from './Library.vue';
import ReaderLeave from './ReaderLeave.vue';
import { canRegenerate } from './reading';
import Face from './Face.vue';
import Icon from './Icon.vue';

const ReaderPins = readerPage(() => import('./ReaderPins.vue'));
const ReaderPrompt = readerPage(() => import('./ReaderPrompt.vue'));
const ReaderSummary = readerPage(() => import('./ReaderSummary.vue'));
const ReaderScripts = readerPage(() => import('./ReaderScripts.vue'));
const props = defineProps<{
  page: string; covered: boolean; searchText: string; nested: boolean; editing: boolean; book: ReturnType<typeof useVolume>; chat: Chat;
  input: ReturnType<typeof useChatInputController>; items: Record<string, MenuAction>;
  initialSessions?: number;
  selected?: { id: number; role: string };
}>();
const emit = defineEmits<{ open: [id: string]; search: [query: string]; close: []; back: []; action: [id: number, op: string] }>();
const { store, currentGreetings, topbarStats } = props.chat;
const { quickBar } = props.input;
const layouts = [['theater', '书卷'], ['bubble', '气泡']] as const;
const { settings, phone, skin, recent, characters, active } = props.book;
const filter = ref(['search','settings','characters','sessions'].includes(props.page) ? props.searchText : '');
const searchBox = ref<HTMLInputElement>();
const searchHint = computed(() => {
  if (props.page === 'settings') return '搜索设置，如回复上限、预设…';
  if (props.page === 'characters') return '搜索角色名、设定或标签…';
  if (props.page === 'search') return '搜索角色、标签、会话或功能…';
  return '搜索会话名称…';
});
function clearSearch() {
  filter.value = '';
  searchBox.value?.focus({ preventScroll: true });
}
const prompt = ref<InstanceType<typeof ReaderPrompt>>();
function intercept(_next: () => void) {
  return !!prompt.value?.busy;
}
defineExpose({ intercept });
const busy = ref(false);
const labels: Record<string, string[]> = {
  ...Object.fromEntries(Object.entries(sections).map(([id, row]) => [id, [...row]])),
  tools: ['酒馆工具箱','layout-grid'], more: ['当前会话','ellipsis'], actions: ['消息操作','ellipsis'],
  side: ['角色与会话','menu'], search: ['搜索','search'], leave: ['退出酒馆','arrow-left'],
  custom: ['自定义快捷栏','sliders-horizontal'],
  mobile: [phone.value ? '返回桌面' : '手机预览','smartphone'],
};
const label = (id: string) => labels[id]?.[0] ?? props.items[id]?.label ?? '';
const icon = (id: string) => labels[id]?.[1] ?? props.items[id]?.icon ?? 'chevron-right';
const tips: Record<string, string> = {
  preset: '选择默认预设或导入酒馆预设',
  manage: '重命名、切换、分支与清空',
  export: '选择用于迁移或只读分享的格式',
};
const caption = (id: string) => tips[id] || labels[id]?.[2]?.split(' ').slice(0,3).map(label).join(' · ') || props.items[id]?.detail;
const matches = (name: string) => name.toLowerCase().includes(filter.value.trim().toLowerCase());
// 先按全量标题搜索，再限制挂载数量。按返回键时恢复先前展开的范围和焦点。
const batch = 40;
const { matchingCharacters, selectedTag, allTags, shownTags, statsFailed, loading: loadingTags, loadShelf } =
  useCharacterCatalog(characters, filter, props.page);
const roleLimit = ref(batch);
watch([filter, selectedTag], () => { roleLimit.value = batch; });
async function moreCharacters(event: MouseEvent) {
  const body = (event.currentTarget as HTMLElement).parentElement;
  const first = roleLimit.value;
  roleLimit.value += batch;
  await nextTick();
  body?.querySelectorAll<HTMLButtonElement>('.person')[first]?.focus({ preventScroll: true });
}
const limit = ref(Math.max(batch, props.initialSessions ?? 0));
const matchingSessions = computed(() => filter.value.trim() ? recent.value.filter(s => matches(s.title)) : recent.value);
watch(filter, () => { limit.value = batch; });
async function moreSessions(event: MouseEvent) {
  const body = (event.currentTarget as HTMLElement).parentElement;
  const first = limit.value;
  limit.value += batch;
  await nextTick();
  body?.querySelectorAll<HTMLButtonElement>('.sess')[first]?.focus({ preventScroll: true });
}
const { pins } = props.book;
const favorites = computed(() => readPins(pins.saved.value, quickBar.visibleItems.value.map(i => i.builtinAction || '')));
const toolLabel = (id: string) => toolTitles[id] || label(id);
const groups = computed(() => [
  ['我的常用', favorites.value.join(' ')],
  ...toolGroups,
]);
const settingRows = settingsGroups.flatMap(group => group.ids);
const rows = computed(() => {
  const id = props.page;
  if (id === 'settings' && !filter.value.trim()) return settingRows;
  if (id === 'more') return 'new sessions manage branch export promptInspector html permission trace settings'.split(' ');
  if (id === 'search' || id === 'settings') return (id === 'settings' ? settingRows : searchableActions(props.items)).filter(k => {
    if (['leave','mobile'].includes(k)) return false;
    const aliases = k === 'data' ? '数据、备份与同步 本机数据 存档 导入导出中心 迁移 搬家 恢复 局域网 配对 云端 WebDAV LAN 同步 存储位置 空间'
      : k === 'connections' ? '聊天模型 模型与连接 连接配置 默认模型 当前模型 副 API 回复参数 生成与预算 生成参数 回复上限 温度 Top P 生成模式 聊天模式 酒馆工具 思考强度 上下文窗口 生成长度 采样参数 随机性'
      : k === 'memory' ? '压缩与记忆规则 规则设置 上下文压缩 自动压缩 压缩阈值 保留原文 消息裁剪 记忆容量 记忆条数 蒸馏 世界书归档'
      : k === 'budget' ? '可用上下文 上下文预算 缓存护盾 缓存命中率 优化面板'
      : k === 'preset' ? '管理预设 导入预设 JSON SillyTavern ST 自带' : k === 'mask' ? '管理面具 我是谁 身份' : k === 'manage' ? '清空 更换开场 重命名' : '';
    const group = settingsGroups.find(group => group.ids.includes(k));
    const extra = k === 'ui' ? '后台提醒 工具回退快照 撤销 前端渲染深度 脚本授权记录'
      : k === 'theme' ? '夜间 日间 黑夜 深色 浅色 字体 字号 明暗 排版 书卷 气泡 动效 正文文字大小 插画 时间'
      : k === 'custom' ? 'Quick Bar 常驻 折叠 配置按钮'
      : k === 'diagnostics' ? '生成诊断 事件监控 宏调试 排错'
      : k === 'tutorial' ? '教程 帮助 新手 关于与教程' : '';
    return matches([label(k), caption(k), aliases, extra, group?.title, settingTitles[k], toolTitles[k]].join(' '));
  });
  return (labels[id]?.[2] || '').split(' ').filter(k => k && (k !== 'greeting' || currentGreetings.value.length > 1));
});
const enter = (id: string) => {
  if (['settings','search'].includes(props.page)) emit('search', filter.value);
  if (id === 'mobile') { phone.value = !phone.value; emit('close'); }
  else if (id === 'connections' && /参数|预算|回复|温度|采样|思考|模式|酒馆工具|上限|压缩|top ?p/i.test(filter.value.trim()) && !/模型与回复/.test(filter.value)) emit('open', 'params');
  else emit('open', id);
};
async function select(id: string, character = false) {
  if (store.generating || busy.value) return;
  busy.value = true;
  try {
    if (await openReaderTarget(store, id, character)) emit('close');
  } finally { busy.value = false; }
}
const replaceGreeting = computed(() => canReplaceGreeting(store.messages, store.currentGreetings));
async function begin(index: number) {
  if (busy.value || store.generating || store.chatUnavailable) return;
  busy.value = true;
  try {
    if (await pickChatGreeting(store, index, props.page === 'new' ? 'new' : 'switch')) emit('close');
  } finally { busy.value = false; }
}
const flags = [['showArt','显示章节插画'],['showTime','显示时间'],['wide','加宽正文']] as const;
const msgOps = computed(() => messageActions(
  props.selected?.role || '', props.selected?.id === store.messages.at(-1)?.id,
  canRegenerate(store.messages, props.selected?.id ?? 0),
));
</script>

<template>
  <div id="layers" :inert="covered">
    <div class="shade" @click="emit('close')" />
    <section class="drawer" :class="'page-' + page" role="dialog" aria-modal="true" :aria-label="label(page)">
      <div class="panelHead">
        <button v-if="page !== 'side' && (page !== 'tools' || nested)" class="ib" :aria-label="nested ? '上一级' : '返回'" @click="emit('back')"><Icon name="arrow-left" /></button>
        <h2><Icon v-if="page !== 'tools'" :name="icon(page)" :size="19" />{{ label(page) }}</h2>
        <button v-if="page === 'tools'" class="ib" aria-label="搜索功能" @click="enter('search')"><Icon name="search" /></button>
        <button class="ib" aria-label="关闭" @click="emit('close')"><Icon name="x" /></button>
      </div>
      <div v-if="page === 'characters'" class="pair libraryActions">
        <button class="primary" @click="store.openBookshelf()">管理角色</button>
        <button class="outline" @click="enter('import')">导入角色卡</button>
      </div>
      <div class="drawerBody">
        <Library v-if="page === 'side'" :book="book" @open="enter" @close="emit('close')" />
        <template v-else-if="page === 'tools'">
          <div v-for="([title, keys], i) in groups" :key="title" :class="i ? 'toolGroup g' + (i-1) : 'favorites'">
            <div v-if="!i" class="boxHead"><h3>{{ title }}</h3><button class="linky" data-entry="pins" @click="enter('pins')">编辑</button></div>
            <h3 v-else>{{ title }}</h3>
            <div v-if="keys" class="tiles">
              <button
                v-for="id in keys.split(' ')" :key="id" class="tile" :data-entry="id"
                :disabled="items[id]?.disabled" :title="caption(id) || label(id)" @click="enter(id)">
                <Icon :name="icon(id)" :size="17" /><span>{{ toolLabel(id) }}</span>
              </button>
            </div>
            <p v-else class="tip">点「编辑」添加常用工具。</p>
          </div>
          <button class="outline full" @click="enter('settings')"><Icon name="settings" />设置</button>
        </template>
        <ReaderPins v-else-if="page === 'pins'" :pins="favorites" :temporary="pins.temporary.value" :label="toolLabel" :icon="icon" @save="pins.save" @custom="enter('custom')" />
        <ReaderSummary v-else-if="page === 'summary'" @memory="enter('memory')" />
        <ReaderScripts v-else-if="page === 'scriptPanel'" @open="enter" @close="emit('close')" />
        <template v-else-if="page === 'theme'">
          <div class="boxHead"><h3>界面主题</h3><button class="linky" @click="emit('close')">完成</button></div>
          <div class="themePicker">
            <button v-for="s in skins" :key="s[0]" class="themeChoice" :class="{active:skin===s}" :aria-pressed="skin===s" @click="book.chooseSkin(s[0])">
              <i class="themeImg" :class="s[1]" /><span class="names"><b>{{ s[2] }}</b><small>{{ s[3] }}</small></span>
              <Icon :name="skin===s?'check':s[4]" :size="18" />
            </button>
          </div>
          <h3>明暗模式</h3>
          <ReaderTabs :active="themeMode">
            <button :aria-pressed="themeMode === 'light'" :class="{on:!isDark && themeMode !== 'system'}" @click="book.light(true)"><Icon name="sun" :size="16" />日间</button>
            <button :aria-pressed="themeMode === 'dark'" :class="{on:isDark && themeMode !== 'system'}" @click="book.light(false)"><Icon name="moon-star" :size="16" />夜间</button>
            <button :aria-pressed="themeMode === 'system'" :class="{on:themeMode === 'system'}" @click="setThemeMode('system')"><Icon name="monitor" :size="16" />跟随系统</button>
          </ReaderTabs>
          <h3>阅读与布局</h3>
          <ReaderTabs :active="store.chatLayoutStyle">
            <button
              v-for="[value, name] in layouts" :key="value" :class="{on:store.chatLayoutStyle === value}"
              :aria-pressed="store.chatLayoutStyle === value" @click="store.setChatLayoutStyle(value)">{{ name }}</button>
          </ReaderTabs>
          <button
            class="row option" role="switch" :aria-checked="motionMode === 'reduced'"
            @click="setMotionMode(motionMode === 'reduced' ? 'full' : 'reduced')">
            <span class="names"><b>减弱界面动效</b></span><i class="toggle" :class="{on:motionMode === 'reduced'}" />
          </button>
          <ReaderFontSize />
          <button v-for="[key,name] in flags" :key="key" class="row option" role="switch" :aria-checked="settings[key]" @click="settings[key] = !settings[key]">
            <span class="names"><b>{{ name }}</b></span><i class="toggle" :class="{on:settings[key]}" />
          </button>
        </template>
        <ReaderPrompt v-else-if="page === 'preset'" ref="prompt" :chat="chat" />
        <template v-else-if="page === 'new' || page === 'greeting'">
          <h3>{{ page === 'new' || !replaceGreeting ? '保留原剧情，用所选开场新建会话' : '更换当前会话的开场' }}</h3>
          <button v-for="(line, i) in currentGreetings" :key="i" class="row option" :disabled="busy || store.generating || store.chatUnavailable" @click="begin(i)">
            <span class="names"><b>开场 {{ i+1 }}</b><small>{{ line }}</small></span><Icon name="chevron-right" />
          </button>
        </template>
        <ReaderLeave v-else-if="page === 'leave'" :editing="editing" @stay="emit('close')" @leave="enter('exit')" />
        <template v-else-if="page === 'actions' && selected">
          <button v-for="[id,name,symbol] in msgOps" :key="id" :data-op="id" class="row option" :class="{danger:id==='remove'||(id==='regenerate' && selected.id!==store.messages.at(-1)?.id)}" :disabled="id !== 'copy' && (store.generating || store.chatUnavailable)" @click="emit('action',selected.id,id)">
            <Icon :name="symbol" /><span class="names"><b>{{ name }}</b></span>
          </button>
        </template>
        <template v-else>
          <div v-if="['settings','search','sessions','characters'].includes(page)" class="readerSearch">
            <input ref="searchBox" v-model="filter" class="search" type="search" aria-label="搜索" :placeholder="searchHint" />
            <button v-if="filter" type="button" class="ib" aria-label="清空搜索" @click="clearSearch"><Icon name="x" /></button>
          </div>
          <template v-if="page === 'characters' || page === 'search'">
            <h3 v-if="page === 'search'">角色库</h3>
            <div v-if="page === 'characters' && characters.length" class="roleFilters">
              <select v-if="allTags.length" v-model="selectedTag" aria-label="按角色标签筛选">
                <option value="">全部标签</option>
                <option v-for="tag in allTags" :key="tag" :value="tag">{{ tag }}</option>
              </select>
              <small role="status">{{ matchingCharacters.length }} 张角色卡</small>
            </div>
            <p v-if="statsFailed" role="alert" class="tip">部分标签未能读取。<button class="linky" @click="loadShelf">重试</button></p>
            <p v-if="loadingTags" role="status" class="tip">正在读取标签…</p>
            <p v-else-if="!characters.length && page === 'characters'" class="tip">还没有角色。点击上方「导入角色卡」，选择图片、JSON 或 CHARX 文件。</p>
            <p v-else-if="!matchingCharacters.length && (page === 'characters' || filter.trim())" class="tip">没有找到匹配的角色。</p>
            <button
              v-for="c in matchingCharacters.slice(0, roleLimit)" :key="c.id" class="row person"
              :class="{selected:c.id===store.currentCharacterId}" :disabled="busy || store.generating" :title="c.chara_name" @click="select(c.id,true)">
              <Face :name="c.chara_name" :url="portrait(c.avatar_path)" :size="37" />
              <span class="names">
                <b>{{ c.chara_name }}</b><small v-if="c.description">{{ c.description }}</small>
                <span class="roleLabels"><span v-for="tag in shownTags(c.id)" :key="tag" :title="tag">{{ tag }}</span></span>
              </span>
              <Icon v-if="c.id === store.currentCharacterId" name="check" :size="16" />
            </button>
            <button v-if="matchingCharacters.length > roleLimit" class="outline full moreCharacters" @click="moreCharacters">
              查看更多角色（还有 {{ matchingCharacters.length - roleLimit }} 张）
            </button>
          </template>
          <template v-if="page === 'sessions' || page === 'search'">
            <h3>当前角色的会话</h3>
            <p v-if="store.generating" role="status" class="tip">正在生成回复，结束或停止后可切换会话。</p>
            <button v-for="s in matchingSessions.slice(0, limit)" :key="s.id" class="row sess" :class="{selected:s.id===store.currentSessionId}" :disabled="busy || store.generating" @click="select(s.id)">
              <Icon name="message-square" :size="16" /><span class="cut">{{ s.title }}</span><time>{{ when(s.updated_at) }}</time>
            </button>
            <button v-if="matchingSessions.length > limit" class="outline full moreSessions" @click="moreSessions">
              查看更多会话（还有 {{ matchingSessions.length - limit }} 条）
            </button>
            <button v-if="page==='sessions'" class="row option" data-entry="character" @click="enter('character')">
              <Icon name="notebook-pen" /><span class="names"><b>角色档案</b><small>查找、导入与导出会话</small></span><Icon name="chevron-right" />
            </button>
            <button v-if="page==='sessions'" class="outline full" :disabled="!store.currentCharacterId || store.generating || store.chatUnavailable" @click="enter('new')">新建会话</button>
          </template>
          <h3 v-if="page==='search'">功能</h3>
          <p v-if="page === 'export'" class="tip">当前分支「{{ active?.title || '当前会话' }}」。导出聊天仅包含本会话。其他存档可在角色档案中导出。</p>
          <p v-if="page === 'manage'" class="tip">正在管理「{{ active?.title || '当前会话' }}」</p>
          <button v-if="page==='more'" type="button" class="tiny" @click="enter('budget')">
            <span v-for="s in topbarStats" :key="s.key">{{ s.label }} {{ s.value }}</span>
          </button>
          <h3 v-if="page === 'settings' && filter.trim()">搜索结果</h3>
          <p v-if="page === 'settings' && !rows.length" class="tip">没有找到相关设置。</p>
          <template v-if="page === 'settings' && !filter.trim()">
            <section v-for="group in settingsGroups" :key="group.title" class="settingsShelf">
              <h3 class="settingGroup"><Icon :name="group.icon" :size="16" />{{ group.title }}</h3>
              <div class="tiles">
                <button
                  v-for="id in group.ids" :key="id" class="tile" :data-entry="id"
                  :aria-label="label(id)" :title="[label(id), caption(id)].filter(Boolean).join(' · ')"
                  :disabled="items[id]?.disabled" @click="enter(id)">
                  <Icon :name="icon(id)" /><span>{{ settingTitles[id] || label(id) }}</span>
                </button>
              </div>
            </section>
          </template>
          <template v-else>
            <button v-for="id in rows" :key="id" class="row option" :class="{danger:items[id]?.danger}" :data-entry="id" :disabled="items[id]?.disabled" @click="enter(id)">
              <Icon :name="icon(id)" /><span class="names"><b>{{ label(id) }}</b><small v-if="caption(id)">{{ caption(id) }}</small></span><Icon name="chevron-right" :size="16" />
            </button>
          </template>
        </template>
      </div>
    </section>
  </div>
</template>
