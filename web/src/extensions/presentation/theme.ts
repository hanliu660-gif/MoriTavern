import { effectScope, watch, type EffectScope } from 'vue';
import { isDark, syncAndroidSurfaceColor } from '../../theme';
import type { UiPresentation } from '../contract';
import { paletteVars } from './appearance';
import sheet from './theme.css?raw';

type Previous = { value: string; priority: string };
type ThemeLayer = { style: HTMLStyleElement; previous: Map<string, Previous> };
const readers = new Map<Document, number>();
const layers = new Map<Document, ThemeLayer>();
let active: UiPresentation | null = null;
let observer: EffectScope | undefined;

function restore(doc: Document) {
  const layer = layers.get(doc);
  if (!layer) return;
  layers.delete(doc);
  layer.style.remove();
  const root = doc.documentElement.style;
  for (const [name, prev] of layer.previous) {
    if (prev.value) root.setProperty(name, prev.value, prev.priority);
    else root.removeProperty(name);
  }
}

function apply(doc: Document, vars: Record<string, string>) {
  const root = doc.documentElement.style;
  let layer = layers.get(doc);
  if (!layer) {
    const style = doc.createElement('style');
    style.dataset.moriSkin = '';
    style.textContent = sheet;
    doc.head.appendChild(style);
    layer = { style, previous: new Map() };
    layers.set(doc, layer);
  }
  for (const [name, value] of Object.entries(vars)) {
    if (!layer.previous.has(name)) {
      layer.previous.set(name, { value: root.getPropertyValue(name), priority: root.getPropertyPriority(name) });
    }
    if (root.getPropertyValue(name) !== value) root.setProperty(name, value);
  }
}

function refresh() {
  const vars = active ? paletteVars(active, isDark.value) : {};
  if (Object.keys(vars).length === 0) {
    const changed = layers.size > 0;
    for (const doc of layers.keys()) restore(doc);
    if (changed) syncAndroidSurfaceColor();
    return;
  }
  apply(document, vars);
  for (const doc of readers.keys()) apply(doc, vars);
  syncAndroidSurfaceColor();
}

/** 仅真实宿主调用。单一覆盖层随宿主明暗变动，不写原生偏好。 */
export function applyPluginTheme(item: UiPresentation | null): void {
  const next = item?.view.theme ? item : null;
  if (active === next) return;
  active = next;
  if (!active) {
    observer?.stop();
    observer = undefined;
  } else if (!observer) {
    observer = effectScope(true);
    observer.run(() => watch(isDark, refresh, { flush: 'sync' }));
  }
  refresh();
}

export function removePluginTheme(id?: string): void {
  if (id === undefined || id === active?.id) applyPluginTheme(null);
}

/** 阅读文档由 srcdoc 独立创建。即使先启用主题，再打开阅读器，也能同步。 */
export function attachReaderTheme(doc: Document): () => void {
  if (doc === document) return () => {};
  readers.set(doc, (readers.get(doc) ?? 0) + 1);
  if (active) refresh();
  let live = true;
  return () => {
    if (!live) return;
    live = false;
    const remaining = (readers.get(doc) ?? 1) - 1;
    if (remaining > 0) readers.set(doc, remaining);
    else {
      readers.delete(doc);
      restore(doc);
    }
  };
}
