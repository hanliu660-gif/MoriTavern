import { ref } from 'vue';
import { mount } from '@vue/test-utils';
import { vi } from 'vitest';
import { useAppStore } from '../../store';
import { menuActions, type Chat } from './menu';
import Pages from './Pages.vue';
import ReaderSection from './ReaderSection.vue';

export function settingsHarness() {
  const store = useAppStore();
  const chat = { store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat;
  const items = menuActions(chat, vi.fn(), vi.fn(), vi.fn());
  const section = () => mount(ReaderSection, { props: { items }, attachTo: document.body });
  const index = () => mount(Pages, {
    props: {
      page: 'settings', covered: false, nested: false, searchText: '', editing: false,
      chat, items, input: {} as InstanceType<typeof Pages>['$props']['input'],
      book: { phone: ref(false) } as InstanceType<typeof Pages>['$props']['book'],
    },
  });
  return { store, items, section, index };
}

