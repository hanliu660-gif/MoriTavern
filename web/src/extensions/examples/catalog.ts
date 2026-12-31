import type { StudioExampleEntry } from '../studio-contract';
import paper from '../../../../examples/mori/paper/manifest.json?raw';
import journal from '../../../../examples/mori/journal/manifest.json?raw';
import { metadata } from './source';

/** 目录仅含本机清单。打开一个项目时才读取其脚本、说明和图片。 */
export function exampleCatalog(): StudioExampleEntry[] {
  return [
    { ...metadata(paper), load: async () => (await import('./paper')).loadPaper() },
    { ...metadata(journal), load: async () => (await import('./journal')).loadJournal() },
  ];
}
