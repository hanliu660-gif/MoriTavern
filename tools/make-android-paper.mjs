// Regenerate after editing the reader backgrounds. Run with Node + ffmpeg + playwright-core (set
// PLAYWRIGHT_CORE to its module path and CHROME to an existing Chromium executable if needed).
// Only CSS and static theme art are present. No Vue, controls, user content or network.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE || 'playwright-core');
const out = new URL('../src-tauri/gen/android/app/src/main/assets/launch/', import.meta.url);
const original = new URL('../web/src/components/reader/original/', import.meta.url);
const plates = await Promise.all(['fibre','stardust','stoneware'].map(async name => {
  const src = new URL('../web/src/theme/worlds/art/' + name + '.webp', import.meta.url);
  return '--plate-' + name + ':url(data:image/webp;base64,' + await readFile(src, 'base64') + ')';
}));
const css = await Promise.all(['style.css','themes.css'].map(name => readFile(new URL(name, original),'utf8')));
await mkdir(out, { recursive:true });
const browser = await chromium.launch({ executablePath:process.env.CHROME, args:['--disable-gpu'] });
try {
  const page = await browser.newPage({ viewport:{ width:412, height:915 }, offline:true });
  await page.setContent('<!doctype html><div id="demo"><div id="stage" data-opening-paper><div id="app"></div></div></div>');
  await page.addStyleTag({ content:css.join('\n') + '\n:root{' + plates.join(';') + '}' });
  for (const skin of ['glass','dusk','wood','sage']) for (const mode of ['light','dark']) {
    await page.evaluate(async ([skin,mode]) => {
      document.body.dataset.skin = skin;
      document.body.className = mode;
      const app = document.getElementById('app');
      if (getComputedStyle(app).backgroundImage === 'none') throw Error('Missing paper');
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    },[skin,mode]);
    const data = execFileSync('ffmpeg',['-loglevel','error','-i','pipe:0','-c:v','libwebp','-lossless','1',
      '-compression_level','6','-f','webp','pipe:1'],{ input:await page.screenshot() });
    await writeFile(new URL(skin + '_' + mode + '.webp',out),data);
  }
} finally {
  await browser.close();
}
