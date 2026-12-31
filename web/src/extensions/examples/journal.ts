import { example } from './source';
import journal from '../../../../examples/mori/journal/manifest.json?raw';
import journalMain from '../../../../examples/mori/journal/main.js?raw';
import journalReadme from '../../../../examples/mori/journal/README.md?raw';

export function loadJournal() {
  return example(journal, journalMain, journalReadme);
}
