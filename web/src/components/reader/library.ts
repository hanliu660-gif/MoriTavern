import { computed, ref, watch } from 'vue';
import { useToolPins } from './toolbox';
import { useAppStore } from '../../store';
import { paletteId, isDark, motionMode, selectPalette, setThemeMode, prefersReducedMotion, syncAndroidSurfaceColor } from '../../theme';
import { applyReaderPalette } from './readerPalette';
import { CHAT_FONT_SIZE_DEFAULT, CHAT_FONT_SIZE_KEY, CHAT_FONT_SIZE_MAX, chatFontSizeToRem } from '../../stores/uiPrefs';
import { clockLabel } from '../scene/reader';

export const skins = [
  ['dusk', 'dusk', '暮海', '月照雾港 · 雾紫与星金', 'moon-star'],
  ['lagoon', 'glass', '深海液态玻璃', '鲸游深蓝 · 水光与折射', 'waves'],
  ['lodge', 'wood', '森屿木屋', '炉火藏书 · 胡桃木与黄铜', 'book-open'],
  ['celadon-matte', 'sage', '鼠尾草陶瓷', '林间溪谷 · 细砂与哑光釉', 'sprout'],
] as const;

export function portrait(path?: string | null): string {
  return path ? '/api/avatars/' + encodeURIComponent(path.split(/[\\/]/).pop()!) : '';
}

export function when(value: string): string {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return '';
  return date.toDateString() === new Date().toDateString() ? clockLabel(value) : (date.getMonth() + 1) + '/' + date.getDate();
}

export function useVolume() {
  const store = useAppStore();
  const skin = computed(() => skins.find(s => s[0] === paletteId.value) ?? skins[0]);
  const settings = ref({ folded: false, wide: false, showArt: true, showTime: true });
  const key = 'mori.volume.layout.1';
  try {
    const data = JSON.parse(localStorage.getItem(key) || '{}');
    for (const k of ['folded', 'wide', 'showArt', 'showTime'] as const) {
      if (typeof data[k] === 'boolean') settings.value[k] = data[k];
    }
    // 原版保存布局时也会写入默认 16。仅在共享字号未指定时沿用旧版自定义值。
    if (Object.hasOwn(data, 'font')) {
      const transfer = store.chatFontSize === null && Number.isInteger(data.font) &&
        data.font >= 13 && data.font <= CHAT_FONT_SIZE_MAX && data.font !== CHAT_FONT_SIZE_DEFAULT;
      if (transfer) store.setChatFontSize(data.font);
      // 持久化失败时保留旧值，成功或有明确共享选择才退役旧字段。
      if (!transfer || localStorage.getItem(CHAT_FONT_SIZE_KEY) === String(data.font)) {
        delete data.font;
        localStorage.setItem(key, JSON.stringify(data));
      }
    }
  } catch { /* 浏览器禁用存储时，只在本次阅读中生效。 */ }
  watch(settings, () => {
    try { localStorage.setItem(key, JSON.stringify(settings.value)); } catch { /* 保留内存状态。 */ }
  }, { deep: true });
  const phone = ref(false);
  const stage = ref<HTMLElement>();
  const stream = ref<HTMLElement>();
  const active = computed(() => store.sessions.find(s => s.id === store.currentSessionId));
  const recent = computed(() => [...store.sessions].sort((a, b) => Date.parse(b.updated_at) - Date.parse(a.updated_at)));
  // 置顶顺序由用户决定。其余角色按中文名称自然排序，切换角色不改变位置。
  const names = new Intl.Collator('zh-CN', { numeric: true });
  const characters = computed(() => {
    const rank = new Map(store.pinnedCharacterIds.map((id, index) => [id, index]));
    const unpinned = rank.size;
    return [...store.characters].sort((a, b) => {
      const pin = (rank.get(a.id) ?? unpinned) - (rank.get(b.id) ?? unpinned);
      if (pin) return pin;
      if (store.characterSortMode === 'recent') {
        const delta = (Date.parse(b.created_at ?? '') || 0) - (Date.parse(a.created_at ?? '') || 0);
        if (delta) return delta;
      }
      return names.compare(a.chara_name, b.chara_name);
    });
  });
  watch([stage,skin,isDark,motionMode], ([el,selected,dark,motion],_,onCleanup) => {
    const doc = el?.ownerDocument;
    if (!doc) return;
    doc.documentElement.dataset.motion = motion;
    const cancel = applyReaderPalette(doc,selected[1],dark,prefersReducedMotion(),() => syncAndroidSurfaceColor(doc));
    if (cancel) onCleanup(cancel);
  }, { immediate: true });
  // 字号、栏宽和折叠不重刷外观，也不重复访问系统栏桥。
  watch([stage,phone,() => settings.value.folded,() => store.chatFontSize,() => settings.value.wide], () => {
    const doc = stage.value?.ownerDocument;
    if (!doc) return;
    doc.body.classList.toggle('phone', phone.value);
    doc.body.classList.toggle('fold', settings.value.folded);
    doc.documentElement.style.setProperty('--fs', chatFontSizeToRem(store.chatFontSize ?? CHAT_FONT_SIZE_DEFAULT));
    doc.documentElement.toggleAttribute('data-explicit-chat-size', store.chatFontSize !== null);
    doc.documentElement.style.setProperty('--mw', settings.value.wide ? '1120px' : '920px');
  }, { immediate: true });
  function chooseSkin(id: string) {
    if (skins.some(s => s[0] === id)) selectPalette(id);
  }
  function light(value: boolean) {
    setThemeMode(value ? 'light' : 'dark');
  }
  return { pins: useToolPins(), skin, settings, stage, stream, active, recent, characters, phone, chooseSkin, light };
}
