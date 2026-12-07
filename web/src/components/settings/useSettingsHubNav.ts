// 综合设置两级导航、深链接恢复、模式切换回退与滚动状态管理（自 SettingsHub.vue 拆分）。
import { computed, nextTick, onMounted, onUnmounted, ref, watch, type Ref } from 'vue';
import { useAppStore } from '../../store';
import { INLINE_PANEL_FLAG } from './inlinePanels';
import {
  DEV_TOOL_KEYS,
  ROLEPLAY_ONLY,
  ROLEPLAY_ONLY_ACTIONS,
  TASK_ONLY,
  resolveSectionKey,
  type Domain,
  type HubItem,
  type SectionKey,
} from './settingsHubMeta';

export function useSettingsHubNav(domains: Domain[], activeInlineKey: Ref<string | null>) {
  const store = useAppStore();

  const showDevTools = ref(false);
  const activeDomain = ref<string>('conn');
  const activeSection = ref<SectionKey>('connections');

  const visibleDomains = computed<Domain[]>(() =>
    domains
      .map((d) => ({
        ...d,
        items: d.items.filter((it) => {
          if (store.appMode === 'task') {
            if (it.type === 'section') return !ROLEPLAY_ONLY.has(it.key);
            return !ROLEPLAY_ONLY_ACTIONS.has(it.key);
          }
          if (it.type === 'section') return !TASK_ONLY.has(it.key);
          return true;
        }),
      }))
      .filter((d) => d.items.length > 0),
  );

  const activeDomainLabel = computed(
    () => visibleDomains.value.find((d) => d.key === activeDomain.value)?.label ?? '设置分区',
  );
  const switchingMode = computed(
    () => store.settingsMode !== null && store.settingsMode !== store.appMode,
  );
  const targetModeLabel = computed(() => (store.appMode === 'task' ? '任务模式' : '角色扮演模式'));

  const currentItems = computed<HubItem[]>(
    () => visibleDomains.value.find((d) => d.key === activeDomain.value)?.items ?? [],
  );
  const currentNormalItems = computed<HubItem[]>(() =>
    currentItems.value.filter((it) => !DEV_TOOL_KEYS.has(it.key)),
  );
  const currentDevItems = computed<HubItem[]>(() =>
    currentItems.value.filter((it) => DEV_TOOL_KEYS.has(it.key)),
  );
  const activeDomainHasSection = computed(() =>
    currentItems.value.some((it) => it.type === 'section'),
  );
  const currentActionItems = computed(() =>
    currentItems.value.filter((it): it is Extract<HubItem, { type: 'action' }> => it.type === 'action'),
  );

  function switchSettingsMode(mode: 'roleplay' | 'task'): void {
    store.setAppMode(mode);
  }

  function selectDomain(key: string): void {
    activeDomain.value = key;
    const items = visibleDomains.value.find((d) => d.key === key)?.items ?? [];
    const firstSection = items.find((it) => it.type === 'section');
    if (firstSection && firstSection.type === 'section') {
      activeSection.value = firstSection.key;
      activeInlineKey.value = null;
      return;
    }
    const firstAction = items.find((it) => it.type === 'action');
    activeInlineKey.value = firstAction ? firstAction.key : null;
  }

  function onItemClick(item: HubItem): void {
    if (item.type === 'section') {
      activeSection.value = item.key;
      activeInlineKey.value = null;
    } else {
      item.run();
    }
  }

  function onInlinePanelEvent(ev: Event): void {
    const key = (ev as CustomEvent<string>).detail;
    if (!key || !INLINE_PANEL_FLAG[key]) return;
    const domain = visibleDomains.value.find((d) =>
      d.items.some((it) => it.type === 'action' && it.key === key),
    );
    if (domain) activeDomain.value = domain.key;
    if (DEV_TOOL_KEYS.has(key)) showDevTools.value = true;
    activeInlineKey.value = key;
  }

  onMounted(() => {
    window.addEventListener('kedai:settings-inline', onInlinePanelEvent);
  });
  onUnmounted(() => {
    window.removeEventListener('kedai:settings-inline', onInlinePanelEvent);
  });

  watch(
    () => store.appMode,
    () => {
      const visible = visibleDomains.value;
      if (!visible.length) return;
      const curDomain = visible.find((d) => d.key === activeDomain.value);
      if (!curDomain) {
        selectDomain(visible[0].key);
        return;
      }
      if (activeInlineKey.value) {
        const stillInline = curDomain.items.some(
          (it) => it.type === 'action' && it.key === activeInlineKey.value,
        );
        if (stillInline) return;
        activeInlineKey.value = null;
      }
      const stillVisibleInCurDomain = curDomain.items.some(
        (it) => it.type === 'section' && it.key === activeSection.value,
      );
      if (!stillVisibleInCurDomain) {
        selectDomain(curDomain.key);
      }
    },
  );

  watch(
    () => store.settingsRestore,
    (target) => {
      if (!target) return;
      store.consumeSettingsRestore();
      const domain = visibleDomains.value.find((d) => d.key === target.domain);
      if (!domain) return;
      activeDomain.value = domain.key;
      const resolved = resolveSectionKey(target.section);
      const matched = domain.items.find((it) => it.type === 'section' && it.key === resolved);
      if (matched && matched.type === 'section') {
        activeSection.value = matched.key;
        return;
      }
      const firstSection = domain.items.find((it) => it.type === 'section');
      if (firstSection && firstSection.type === 'section') {
        activeSection.value = firstSection.key;
      }
    },
    { immediate: true },
  );

  watch(
    () => store.settingsNav,
    (req) => {
      if (!req) return;
      const request = req.request;
      store.clearSettingsNav();
      if (request.kind === 'panel') {
        const domain = visibleDomains.value.find((d) =>
          d.items.some((it) => it.type === 'action' && it.key === request.panel),
        );
        if (domain) {
          activeDomain.value = domain.key;
          if (DEV_TOOL_KEYS.has(request.panel)) showDevTools.value = true;
          activeInlineKey.value = request.panel;
        }
        return;
      }
      const domain = visibleDomains.value.find((d) =>
        d.items.some((it) => it.type === 'section' && it.key === resolveSectionKey(request.section)),
      );
      if (!domain) return;
      activeDomain.value = domain.key;
      activeSection.value = resolveSectionKey(request.section) as SectionKey;
      activeInlineKey.value = null;
    },
    { immediate: true },
  );

  const activeLabel = computed(() => {
    const domain = visibleDomains.value.find((d) => d.key === activeDomain.value);
    if (!domain) return '';
    if (activeInlineKey.value) {
      const act = currentItems.value.find(
        (it) => it.type === 'action' && it.key === activeInlineKey.value,
      );
      return act ? `${domain.label} · ${act.label}` : domain.label;
    }
    const item = currentItems.value.find(
      (it) => it.type === 'section' && it.key === activeSection.value,
    );
    return item ? `${domain.label} · ${item.label}` : domain.label;
  });

  const hubDomainsRef = ref<HTMLElement | null>(null);
  const hubSubRef = ref<HTMLElement | null>(null);

  function scrollActiveNavIntoView(): void {
    void nextTick(() => {
      const domEl = hubDomainsRef.value?.querySelector<HTMLElement>('.sv-hub-nav-item.active');
      if (domEl && typeof domEl.scrollIntoView === 'function') {
        domEl.scrollIntoView({ inline: 'center', block: 'nearest', behavior: 'auto' });
      }
      const subEl = hubSubRef.value?.querySelector<HTMLElement>('.hub-sub-item.active');
      if (subEl && typeof subEl.scrollIntoView === 'function') {
        subEl.scrollIntoView({ inline: 'center', block: 'nearest', behavior: 'auto' });
      }
    });
  }

  const contentEl = ref<HTMLElement | null>(null);
  const showScrollTop = ref(false);
  function onContentScroll(): void {
    showScrollTop.value = (contentEl.value?.scrollTop ?? 0) > 120;
  }
  function scrollContentToTop(): void {
    contentEl.value?.scrollTo({ top: 0, behavior: 'smooth' });
  }

  watch(
    [activeDomain, activeSection, activeInlineKey],
    () => {
      if (contentEl.value) contentEl.value.scrollTop = 0;
      showScrollTop.value = false;
      scrollActiveNavIntoView();
    },
    { immediate: true },
  );

  return {
    showDevTools,
    activeDomain,
    activeSection,
    visibleDomains,
    activeDomainLabel,
    switchingMode,
    targetModeLabel,
    currentItems,
    currentNormalItems,
    currentDevItems,
    activeDomainHasSection,
    currentActionItems,
    switchSettingsMode,
    selectDomain,
    onItemClick,
    activeLabel,
    hubDomainsRef,
    hubSubRef,
    contentEl,
    showScrollTop,
    onContentScroll,
    scrollContentToTop,
  };
}
