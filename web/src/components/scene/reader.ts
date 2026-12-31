import { computed, ref } from 'vue';
import { paletteId } from '../../theme';
import { paletteById } from '../../theme/palettes';

export const illustrated = computed(() => Boolean(paletteById(paletteId.value).artwork));
export const readerFolded = ref(false);

export function requestSession(action: 'list' | 'new'): void {
  window.dispatchEvent(new CustomEvent('kedai:reader-session', { detail: action }));
}

export function clockLabel(value?: string): string {
  if (!value) return '';
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return '';
  return [date.getHours(), date.getMinutes()].map(n => String(n).padStart(2, '0')).join(':');
}

export const compactSidebar = ref(false);
export function collapseLibrary(): void {
  readerFolded.value = true;
  compactSidebar.value = false;
}
