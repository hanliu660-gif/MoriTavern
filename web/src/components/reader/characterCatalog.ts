import { computed, ref, shallowRef, watch, type Ref } from 'vue';
import type { CharacterRecord } from '../../api';
import { getCharacterBookshelf, type CharacterBookshelfStat } from '../../api/phase3';

export function normalizeTags(tags: unknown): string[] {
  if (!Array.isArray(tags)) return [];
  return [...new Set(tags.flatMap(value => typeof value === 'string' && value.trim() ? [value.trim()] : []))];
}

/** 明确空数组表示已经清空标签，不能再从过时的书架统计中找回来。 */
function tagSource(card: CharacterRecord): unknown[] | undefined {
  if (Array.isArray(card.tags)) return card.tags;
  const raw = card.data_raw;
  if (Array.isArray(raw?.tags)) return raw.tags;
  const data = raw?.data;
  if (data && typeof data === 'object' && 'tags' in data && Array.isArray(data.tags)) return data.tags;
}

export function useCharacterCatalog(
  characters: Readonly<Ref<CharacterRecord[]>>, query: Readonly<Ref<string>>, page: string,
) {
  const selectedTag = ref('');
  const loading = ref(false);
  const statsFailed = ref(false);
  const statsMap = shallowRef<Record<string, CharacterBookshelfStat>>(Object.create(null));
  let requested = false;
  async function loadShelf() {
    if (loading.value) return;
    requested = true;
    loading.value = true;
    statsFailed.value = false;
    try {
      const entries = await getCharacterBookshelf();
      const next: Record<string, CharacterBookshelfStat> = Object.create(null);
      for (const entry of entries) next[entry.character_id] = entry;
      statsMap.value = next;
    } catch {
      statsFailed.value = true;
    } finally {
      loading.value = false;
    }
  }

  // 书架本就要字数和时间。其余页面仅在主动查找旧卡、确实缺少标签时请求一次。
  if (page === 'bookshelf' || page === 'characters' || page === 'search') {
    watch(() => {
      if (page === 'search' && !query.value.trim()) return false;
      return page === 'bookshelf' ? characters.value.length > 0 : characters.value.some(card => !tagSource(card));
    }, needed => { if (needed && !requested) void loadShelf(); }, { immediate: true });
  }

  const tagsById = computed(() => new Map(characters.value.map(card => [
    card.id, normalizeTags(tagSource(card) ?? statsMap.value[card.id]?.tags),
  ])));
  const allTags = computed(() => [...new Set([...tagsById.value.values()].flat())]);
  if (page === 'characters' || page === 'bookshelf') {
    watch(allTags, tags => {
      if (selectedTag.value && !tags.includes(selectedTag.value)) selectedTag.value = '';
    });
  }
  const needle = computed(() => query.value.trim().toLowerCase());
  const matchingCharacters = computed(() => {
    const keyword = needle.value;
    if (!keyword && !selectedTag.value) return characters.value;
    return characters.value.filter(card => {
      const tags = tagsById.value.get(card.id) ?? [];
      if (selectedTag.value && !tags.includes(selectedTag.value)) return false;
      return !keyword || card.chara_name.toLowerCase().includes(keyword)
        || (card.description || '').toLowerCase().includes(keyword)
        || tags.some(tag => tag.toLowerCase().includes(keyword));
    });
  });
  function shownTags(id: string): string[] {
    const tags = tagsById.value.get(id) ?? [];
    if (tags.length <= 3 || (!selectedTag.value && !needle.value)) return tags.slice(0, 3);
    const matched = needle.value && tags.find(tag => tag.toLowerCase().includes(needle.value));
    const preferred = [selectedTag.value, matched || ''].filter(Boolean);
    return [...new Set([...preferred, ...tags])].slice(0, 3);
  }
  return { matchingCharacters, selectedTag, shownTags, allTags, statsMap, statsFailed, loading, loadShelf };
}
