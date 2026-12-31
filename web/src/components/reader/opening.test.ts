import { expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { openingSkin, openingPhase, anchors, motionAt, openingPose, motionMs } from './opening';
import app from '../../App.vue?raw';
import splash from '../SplashScreen.vue?raw';

it('开屏复用四套阅读配色，未知配色回到暮海', () => {
  expect(['dusk', 'lagoon', 'lodge', 'celadon-matte', 'missing'].map(openingSkin))
    .toEqual(['dusk', 'glass', 'wood', 'sage', 'dusk']);
});

it('等首屏就绪后才释放阅读区，超时保底，等待落点时保持主景', () => {
  expect(openingPhase(0, true, null, false)).toBe('release');
  expect(openingPhase(110, true, null, false)).toBe('release');
  expect(openingPhase(1350, false, null, false)).toBe('intro');
  expect(openingPhase(1350, true, null, false)).toBe('release');
  expect(openingPhase(2200, false, null, false)).toBe('release');
  expect(openingPhase(1400, true, 1350, false)).toBe('wait');
  expect(openingPhase(1400, true, 1350, true)).toBe('land');
  expect(openingPhase(1700, true, 1350, false)).toBe('land');
});

it('开场固定四个控件，任何可配置项目均不能替补', () => {
  expect(anchors.map(({ glyph }) => glyph)).toEqual(['menu','layout-grid','cpu','send']);
  expect(anchors.every(a => !/quick|cover|avatar|face|pill|palette/.test(a.selector))).toBe(true);
});

it('无字首帧紧凑且四个落点与终态角度精确匹配', () => {
  const dest = [{ x:29, y:60 },{ x:275, y:60 },{ x:37, y:786 },{ x:305, y:787 }];
  const first = anchors.map((a, i) => {
    const end = { ...dest[i], angle: i === 3 ? 10 : 0, width: 17 };
    const pose = (ms:number) => openingPose(a, ms, 390, 844, end);
    expect(pose(0).alpha).toBe(1);
    expect(pose(0).handoff).toBe(0);
    const last = pose(motionMs);
    expect(last.x).toBeCloseTo(end.x, 4);
    expect(last.y).toBeCloseTo(end.y, 4);
    expect(last.angle).toBeCloseTo(end.angle, 4);
    expect(last.iconScale).toBeCloseTo(1, 4);
    expect(last.handoff).toBe(1);
    expect(last.alpha).toBe(0);
    return [Math.round(pose(0).x), Math.round(pose(0).y)];
  });
  expect(first).toEqual([[151,380],[235,370],[147,459],[238,465]]);
  expect(motionMs).toBe(504);
});

it('图标错峰飞出，所有按钮的速度都连续', () => {
  const halves: number[] = [];
  for (const a of anchors) {
    const motion = Array.from({ length: motionMs + 1 }, (_, t) => motionAt(a, t));
    halves.push(motion.findIndex(p => p.v >= .5));
    let last = 0, maxChange = 0, minStep = 1, maxStep = 0;
    for (let t = 1; t <= motionMs; t++) {
      const speed = motion[t].v - motion[t - 1].v;
      maxChange = Math.max(maxChange, Math.abs(speed - last));
      minStep = Math.min(minStep, speed);
      maxStep = Math.max(maxStep, speed);
      last = speed;
    }
    expect(minStep).toBeGreaterThanOrEqual(0);
    expect(maxStep).toBeLessThan(.0066);
    expect(maxChange).toBeLessThan(.00022);
  }
  expect(Math.max(...halves) - Math.min(...halves)).toBeGreaterThan(18);
  expect(Math.max(...halves) - Math.min(...halves)).toBeLessThan(40);
});

it('工具箱与发送按钮偏内时也只向外舒展，不越过落点再回收', () => {
  for (const [width,height] of [[320,680],[390,844],[448,956],[820,1100]]) {
    const targets = [[28,60],[width-105,60],[39,height-53],[width-82,height-55]];
    for (const [i,a] of anchors.entries()) {
      const [x,y] = targets[i];
      const at = (t: number) => openingPose(a,t,width,height,{x,y,angle:0,width:18});
      let last = at(0);
      for (let t = 1; t <= motionMs; t++) {
        const p = at(t);
        expect(Math.abs(p.x - x)).toBeLessThanOrEqual(Math.abs(last.x - x) + .0001);
        expect(Math.abs(p.y - y)).toBeLessThanOrEqual(Math.abs(last.y - y) + .0001);
        expect((p.x - last.x) * Math.sign(a.x)).toBeGreaterThanOrEqual(-.0001);
        expect((p.y - last.y) * Math.sign(a.y)).toBeGreaterThanOrEqual(-.0001);
        expect(p.tileScale).toBeGreaterThanOrEqual(last.tileScale - .0001);
        expect(Math.abs(p.angle)).toBeLessThanOrEqual(Math.abs(last.angle) + .0001);
        last = p;
      }
      expect(at(430).handoff).toBe(1);
    }
  }
});

it('冷启动只预绘四个无字图标，资源不依赖会话插画', () => {
  expect(splash).not.toContain('new Image(');
  expect(splash).not.toContain('theme/worlds/art');
  const scene = readFileSync(new URL('./openingScene.ts', import.meta.url), 'utf8');
  expect(scene).not.toMatch(/fillText|drawImage|scrollTop\s*=/);
});

it('只有实际视口变化才打断动效，重复通知不重建', () => {
  const source = readFileSync(new URL('./startOpening.ts', import.meta.url), 'utf8');
  expect(source).toContain('surface.clientWidth !== widthAtLaunch');
  expect(source).toContain('resize');
  expect(source).not.toContain("cancelAnimationFrame(frame);\n  });\n  window.addEventListener('resize'");
});

it('安卓主题开屏单独退场，阅读层先解除 inert，减弱动效沿用原流程', () => {
  expect(app).toContain('const androidReader = !store.splashDone && isAndroidTauri');
  expect(app).toContain('const opening = ref(androidReader)');
  expect(app).toContain(':inert="!store.splashDone"');
  expect(app).not.toContain(':inert="!store.splashDone || opening"');
  expect(app).toContain('!prefersReducedMotion()');
  expect(app).toContain('window.innerWidth < readerBreakpoint');
  expect(app).toContain('!store.splashDone || opening');
  expect(splash).toContain('startOpening(');
  expect(splash).toContain('onBeforeUnmount');
});

it('安卓仅冷启动播放开屏，后台恢复与再次点桌面图标不重新发出播放信号', () => {
  const activity = readFileSync(new URL('../../../../src-tauri/gen/android/app/src/main/java/com/kedai/app/MainActivity.kt', import.meta.url), 'utf8');
  expect(activity).toContain("new Event('mori:launch')");
  expect(activity).not.toContain('mori:resume');
  expect(app).not.toContain('mori:resume');
  expect(app).not.toContain('store.splashDone = false');
});

it('阅读区单独取色，不能把外壳背景当成 iframe 的背景', () => {
  const source = readFileSync(new URL('./library.ts', import.meta.url), 'utf8');
  expect(source).toContain('syncAndroidSurfaceColor(doc)');
});

it('阅读器按需载入，首屏使用唯一角色库与侧栏', () => {
  expect(app).toContain("defineAsyncComponent(() => import('./components/reader/Volume.vue'))");
  expect(app).not.toMatch(/Sidebar\.vue|<Sidebar|<TaskBoard/);
  const volume = readFileSync(new URL('./Volume.vue', import.meta.url), 'utf8');
  expect(volume).toContain('<Library v-if="sidebarReady"');
  expect(volume).toContain("await import('../ChatWindow.vue')");
});

it('系统启动窗使用同一本书的原生起势，不改变桌面图标', () => {
  const native = (name: string) => readFileSync(new URL(
    '../../../../src-tauri/gen/android/app/src/main/' + name, import.meta.url), 'utf8');
  const defaults = native('res/values/themes.xml');
  expect(defaults).toContain('name="Theme.MoriTavern.Starting" parent="MoriLaunchDuskSystem"');
  expect(defaults).toContain('windowSplashScreenAnimatedIcon">@drawable/mori_book_entry<');
  expect(native('res/values-night/themes.xml')).not.toContain('name="Theme.MoriTavern.Starting"');
  const activity = native('java/com/kedai/app/MainActivity.kt');
  expect(activity).toContain('fun prepareReaderOpening()');
  expect(activity).not.toContain('splashViewProvider.iconView');
  expect(activity).toContain("new Event('mori:launch')");
});

it('系统书页提前接管底纹，网页就绪立即移除，不等待第二次整屏淡出', () => {
  const activity = readFileSync(new URL('../../../../src-tauri/gen/android/app/src/main/java/com/kedai/app/MainActivity.kt', import.meta.url), 'utf8');
  const exit = activity.slice(activity.indexOf('splashScreen.setOnExitAnimationListener'),activity.indexOf('super.onCreate(savedInstanceState)'));
  expect(activity).toContain('splashScreen.setKeepOnScreenCondition');
  const create = activity.slice(activity.indexOf('override fun onCreate('));
  expect(create).toContain('preparePaper(paper)');
  expect(create.indexOf('preparePaper(paper)')).toBeLessThan(create.indexOf('splashScreen.setOnExitAnimationListener'));
  expect(activity).toContain('pendingSplash?.let { showPaper(it,name) }');
  expect(activity).not.toContain('paperFade');
  expect(exit).toContain('showPaper(splashViewProvider,paper)');
  expect(exit).toContain('postDelayed(releaseOnTimeout, remaining)');
  expect(activity).toContain('provider.view.background');
  expect(activity).toContain('provider.remove()');
  const ready = activity.slice(activity.indexOf('fun notifyFirstFrameReady()')).split('\n    }')[0];
  expect(ready).toMatch(/webFirstFrameReady = true\s+runOnUiThread\s*\{\s*joinReader\(\)/);
  expect(exit).toContain('else if (webFirstFrameReady)');
  expect(activity).toContain('override fun onStop()');
  expect(activity).toContain('pendingSplash !== provider');
  expect(activity).toContain('visiblePaper.ifEmpty');
  expect(exit).not.toContain('setStartDelay');
  expect(exit).not.toContain('splashView.animate()');
});

it('安卓阅读页同时关闭静态 HTML 底图，其他入口保留原有样式', () => {
  const html = readFileSync(new URL('../../../index.html', import.meta.url), 'utf8');
  expect(html).toContain(':root[data-mori-boot="icons"] #kd-boot-splash { display: none; }');
  expect(html).toContain('id="kd-boot-splash"');
});

it('安卓原生启动色与四个阅读主题一致，跟随系统模式可在进程关闭时切换', async () => {
  const { material } = await import('./openingArt');
  const res = (rel: string) => readFileSync(new URL(
    '../../../../src-tauri/gen/android/app/src/main/res/' + rel, import.meta.url), 'utf8');
  const colors = res('values/colors.xml');
  const day = res('values/launch_themes.xml');
  const night = res('values-night/launch_themes.xml');
  for (const skin of ['dusk','glass','wood','sage'] as const) {
    const style = 'MoriLaunch' + skin[0].toUpperCase() + skin.slice(1);
    for (const dark of [false,true]) {
      const variant = dark ? 'Dark' : 'Light';
      const id = 'mori_' + skin + '_' + variant.toLowerCase();
      expect(colors.toLowerCase()).toContain('<color name="' + id + '">' + material(skin,dark).paper + '</color>');
      const block = day.split('name="' + style + variant + '"')[1]?.split('</style>')[0];
      expect(block).toContain('parent="MoriLaunchBase"');
      expect(block).toContain('name="windowSplashScreenBackground">@color/' + id + '</item>');
      expect(dark ? night : day).toContain('name="' + style + 'System" parent="' + style + variant + '"');
    }
  }
});

it('安卓日夜启动主题均允许首帧动画，阅读页就绪立即交接', () => {
  for (const variant of ['values', 'values-night']) {
    const read = (name: string) => readFileSync(new URL(
      '../../../../src-tauri/gen/android/app/src/main/res/' + variant + '/' + name, import.meta.url), 'utf8');
    const theme = readFileSync(new URL(
      '../../../../src-tauri/gen/android/app/src/main/res/values/themes.xml',import.meta.url),'utf8')
      .split('name="MoriLaunchBase"')[1].split('</style>')[0];
    expect(theme).not.toMatch(/window(?:DisablePreview|IsTranslucent)">true/);
    expect(theme).toContain('windowSplashScreenBehavior" tools:targetApi="33">icon_preferred<');
    expect(theme).toContain('windowSplashScreenAnimationDuration">1120<');
    expect(theme).toContain('<item name="postSplashScreenTheme">@style/Theme.kedai_desktop</item>');
    const reader = read('themes.xml').split('name="Theme.kedai_desktop"')[1].split('</style>')[0];
    expect(reader).toContain('<item name="android:windowIsTranslucent">false</item>');
    expect(read('launch_themes.xml')).not.toMatch(/window(?:DisablePreview|IsTranslucent|SplashScreenAnimatedIcon)/);
  }
  expect(splash).toContain('startOpening(');
});

it('系统矢量书与网页共用书页和嫩芽轮廓，起势不循环、不延迟首个动作', () => {
  const xml = readFileSync(new URL(
    '../../../../src-tauri/gen/android/app/src/main/res/drawable/mori_book_entry.xml', import.meta.url), 'utf8');
  const webBook = readFileSync(new URL('./launchBook.ts', import.meta.url), 'utf8');
  const paths = [...webBook.matchAll(/draw\(\w+,[^,]+,'([^']+)'\)/g)].map(m => m[1]);
  expect(paths.length).toBeGreaterThan(10);
  for (const d of paths) expect(xml).toContain('android:pathData="' + d + '"');
  expect(xml).toContain('<animated-vector');
  expect(xml).not.toMatch(/repeatCount|startOffset|@mipmap/);
  const parts = [...xml.matchAll(/<target android:name="([^"]+)"/g)].map(m => m[1]);
  expect(parts.length).toBeGreaterThanOrEqual(4);
  for (const part of parts) expect(xml).toContain('<group android:name="' + part + '"');
  const times = [...xml.matchAll(/android:duration="(\d+)"/g)].map(m => Number(m[1]));
  expect(Math.max(...times)).toBe(1120);
});

it('四个图标按各自进度淡出，模型图标晚出发也能接近落点再隐去', () => {
  const pose = (i: number, ms: number) => openingPose(anchors[i], ms, 390, 844, { x:37,y:786,angle:0,width:17 });
  for (const i of [0,1,2,3]) {
    let last = 1;
    expect(pose(i,0).presence).toBe(1);
    for (let ms = 0; ms <= motionMs; ms += 10) {
      const p = pose(i,ms).presence;
      expect(p).toBeGreaterThanOrEqual(0);
      expect(p).toBeLessThanOrEqual(last + .00001);
      last = p;
    }
    expect(last).toBe(0);
  }
  expect(pose(2,motionMs*2/3).presence).toBeGreaterThan(.35);
  expect(pose(2,motionMs*2/3).presence).toBeGreaterThan(pose(0,motionMs*2/3).presence);
});

it('书页上缘在首帧和网页使用相同的细描边', () => {
  const xml = readFileSync(new URL(
    '../../../../src-tauri/gen/android/app/src/main/res/drawable/mori_book_entry.xml', import.meta.url), 'utf8');
  const svg = readFileSync(new URL('./launchBook.ts', import.meta.url), 'utf8');
  expect(xml).toContain('android:strokeColor="?attr/moriVein"');
  expect(xml).toContain('android:strokeWidth="2.2"');
  expect(svg).toContain("setAttribute('stroke',book.vein)");
  expect(svg).toContain("setAttribute('stroke-width','2.2')");
});

it('图标最初收在书内，跟随原生书页展开，不等网页重新补出', () => {
  const xml = readFileSync(new URL(
    '../../../../src-tauri/gen/android/app/src/main/res/drawable/mori_book_entry.xml', import.meta.url), 'utf8');
  for (const {key,x,y} of anchors) {
    const id = 'tile_' + key;
    expect(xml).toContain('<group android:name="' + id + '"');
    const group = xml.split('<group android:name="' + id + '"')[1].split('>')[0];
    expect(group).toContain('android:scaleX="0.0"');
    expect(group).toContain('android:scaleY="0.0"');
    const animation = xml.split('<target android:name="' + id + '">')[1].split('</target>')[0];
    for (const [name,end] of Object.entries({translateX:x,translateY:y,scaleX:.61,scaleY:.61})) {
      const section = animation.split('android:propertyName="' + name + '"')[1].split('</propertyValuesHolder>')[0];
      const values = [...section.matchAll(/android:value="([-.0-9]+)"/g)].map(m => Number(m[1]));
      expect(values.at(-1)).toBe(end);
      if (name.startsWith('scale')) {
        expect(values[0]).toBe(0);
        expect(values[2]).toBeGreaterThan(.1);
      } else expect(Math.abs(values[0])).toBeLessThan(15);
    }
    expect(animation).not.toContain('android:propertyName="alpha"');
  }
});

it('安卓首帧的全部颜色逐项匹配网页书页及四个按钮，渐变也取自当前主题', async () => {
  const { material,tileColors } = await import('./openingArt');
  const res = (name: string) => readFileSync(new URL(
    '../../../../src-tauri/gen/android/app/src/main/res/' + name,import.meta.url),'utf8');
  const avd = res('drawable/mori_book_entry.xml');
  const xml = res('values/launch_themes.xml');
  const cap = (k: string) => k[0].toUpperCase() + k.slice(1);
  const roles = new Set([...avd.matchAll(/\?attr\/(mori\w+)/g)].map(m => m[1]));
  expect(avd.match(/Color="#[0-9a-f]+"/gi)).toEqual(['Color="#ffffff"']);
  for (const role of roles) expect(xml).toContain('<attr name="' + role + '" format="color"');
  for (const skin of ['dusk','glass','wood','sage'] as const) for (const dark of [false,true]) {
    const m = material(skin,dark);
    const style = 'MoriLaunch' + cap(skin) + (dark ? 'Dark' : 'Light');
    const block = xml.split('name="' + style + '"')[1].split('</style>')[0];
    const attrs = Object.fromEntries([...block.matchAll(/<item name="(mori\w+)">(#[a-f0-9]{6})</g)].map(m => [m[1],m[2]]));
    const expected: Record<string,string> = {};
    for (const [k,v] of Object.entries(m.book)) expected['mori' + cap(k)] = v;
    for (const { key } of anchors) {
      const { fill,color } = tileColors(m,key);
      const id = 'mori' + cap(key);
      expected[id + 'Paper'] = fill;
      expected[id + 'Ink'] = color;
      const tile = avd.split('android:name="tile_' + key + '"')[1].split('</group>')[0];
      expect(tile).toContain('android:fillColor="?attr/' + id + 'Paper"');
      expect(tile).toContain('android:strokeColor="?attr/' + id + 'Ink"');
    }
    expect(roles).toEqual(new Set(Object.keys(expected)));
    expect(attrs).toEqual(expected);
  }
});

it('启动底纹只使用内置阅读主题，不包含控件或读者内容', () => {
  const base = new URL('../../../../src-tauri/gen/android/app/src/main/', import.meta.url);
  const activity = readFileSync(new URL('java/com/kedai/app/MainActivity.kt', base),'utf8');
  for (const skin of ['glass','wood','dusk','sage']) for (const mode of ['light','dark']) {
    const id = skin + '_' + mode;
    expect(activity).toContain('R.color.mori_' + id + ' -> "' + id + '"');
    const data = readFileSync(new URL('assets/launch/' + id + '.webp',base));
    expect(data.toString('ascii',8,12)).toBe('WEBP');
    expect(data.byteLength).toBeLessThan(350 * 1024);
  }
});

it('静止书页提交后再续播，系统书下一帧释放，首触仍然透传', () => {
  const activity = readFileSync(new URL('../../../../src-tauri/gen/android/app/src/main/java/com/kedai/app/MainActivity.kt', import.meta.url), 'utf8');
  const join = activity.slice(activity.indexOf('private fun joinReader()'),activity.indexOf('private fun finishSplash()'));
  const steps = ['view.postVisualStateCallback','provider.view.background = null','val committed = Runnable',
    'resumeReader()', 'decor.postOnAnimation { if (pendingSplash === provider) finishSplash() }',
    'registerFrameCommitCallback(committed)','view.invalidate()'].map(name => join.indexOf(name));
  expect(steps.every((pos,i) => pos >= 0 && (i === 0 || pos > steps[i-1]))).toBe(true);
  expect(join).toContain('pendingSplash !== provider');
  expect(join).not.toContain('evaluateJavascript');
  expect(join).toContain('postDelayed(releaseOnTimeout');
  expect(join).toContain('MotionEvent.ACTION_DOWN && readerOpening && pendingSplash != null');
  expect(join).toContain('return super.dispatchTouchEvent(event)');
  expect(join).not.toContain('provider.remove()');
  expect(activity).toContain('if (resumeSent || !readerOpening');
  expect(activity.match(/new Event\('mori:launch'\)/g)).toHaveLength(1);
});
