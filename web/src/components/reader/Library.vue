<script setup lang="ts">
import { openReaderTarget } from './readerTarget';
import { useAppStore } from '../../store';
import { isDark, toggleDarkMode } from '../../theme';
import { portrait, when, type useVolume } from './library';
import ShelfList from './ShelfList.vue';
import Logo from './Logo.vue';
import Icon from './Icon.vue';
import Face from './Face.vue';

const props = defineProps<{ book: ReturnType<typeof useVolume> }>();
const emit = defineEmits<{ open: [page: string]; close: [] }>();
const store = useAppStore();
const { characters, recent, settings, phone } = props.book;
async function select(id: string, role: boolean) {
  if (await openReaderTarget(store, id, role)) emit('close');
}
</script>
<template>
  <div class="sideTop">
    <button class="brand" aria-label="关于森屿酒馆" @click="emit('open','info')">
      <Logo /><strong>森屿酒馆</strong>
      <small class="tag">{{ store.connStatus === 'fail' ? '离线' : '本机' }}</small>
    </button>
    <button class="ib desktop" aria-label="收起侧栏" @click="settings.folded = true"><Icon name="panel-left-close" /></button>
  </div>
  <div class="sideScroll">
    <div class="pair">
      <button class="newBtn" :disabled="store.generating || store.chatUnavailable" @click="emit('open',store.currentCharacterId ? 'new' : 'characters')">
        <Icon name="message-circle-plus" :size="17" />{{ store.currentCharacterId ? '新建会话' : '角色库' }}
      </button>
      <button class="ib searchBtn" aria-label="搜索角色、标签、会话和功能" @click="emit('open','search')"><Icon name="search" /></button>
    </div>
    <div class="subhead"><span><Icon name="library" :size="16" />角色库 <small>{{ characters.length }}</small></span><button class="ib" aria-label="浏览角色" @click="emit('open','characters')"><Icon name="chevron-right" /></button></div>
    <ShelfList v-slot="{ limit }" class="people" :count="characters.length" label="角色">
      <button v-for="c in characters.slice(0, limit)" :key="c.id" class="row person" :class="{ selected: c.id === store.currentCharacterId }" :disabled="store.generating" @click="select(c.id, true)">
        <Face :url="portrait(c.avatar_path)" :name="c.chara_name" :size="37" />
        <span class="names"><b>{{ c.chara_name }}</b><small>{{ c.description }}</small></span>
        <Icon v-if="c.id === store.currentCharacterId" name="check" :size="16" />
      </button>
    </ShelfList>
    <div class="divider" />
    <div class="subhead"><span><Icon name="messages-square" :size="16" />最近会话 <small>{{ recent.length }}</small></span><button class="ib" aria-label="所有会话" @click="emit('open','sessions')"><Icon name="history" /></button></div>
    <ShelfList :key="store.currentCharacterId ?? 'empty'" v-slot="{ limit }" class="chats" :count="recent.length" label="会话">
      <button v-for="a in recent.slice(0, limit)" :key="a.id" class="row sess" :class="{ selected: a.id === store.currentSessionId }" :title="a.title" :disabled="store.generating" @click="select(a.id, false)">
        <Icon name="message-square" :size="16" /><span class="cut">{{ a.title }}</span><time>{{ when(a.updated_at) }}</time>
      </button>
    </ShelfList>
  </div>
  <footer>
    <button class="sideSet" @click="emit('open','settings')"><Icon name="settings" :size="17" />设置</button>
    <button class="ib" data-do="open:theme" aria-label="切换主题" @click="emit('open','theme')"><Icon name="palette" /></button>
    <button class="ib desktop" aria-label="手机预览" @click="phone = true"><Icon name="smartphone" /></button>
    <button class="ib" :aria-label="isDark ? '浅色模式' : '深色模式'" @click="toggleDarkMode()"><Icon :name="isDark ? 'sun' : 'moon'" /></button>
  </footer>
</template>
