import { example } from './source';
import paper from '../../../../examples/mori/paper/manifest.json?raw';
import paperMain from '../../../../examples/mori/paper/main.js?raw';
import paperReadme from '../../../../examples/mori/paper/README.md?raw';
import grain from '../../../../examples/mori/paper/assets/grain.png?inline';
import sprig from '../../../../examples/mori/paper/assets/sprig.png?inline';

export function loadPaper() {
  return example(paper, paperMain, paperReadme, { 'assets/grain.png': grain, 'assets/sprig.png': sprig });
}
