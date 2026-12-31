import { type Anchor, type Skin, openingPose, openingScale, anchors } from './opening';
import fibre from '../../theme/worlds/art/fibre.webp';
import clay from '../../theme/worlds/art/stoneware.webp';
import stars from '../../theme/worlds/art/stardust.webp';

// 纹理只画在图标卡片里。整页背景始终由真实阅读页提供。
const palettes = {
  dusk: {
    dark: ['#131526','#6f50a9','#382d56','#ebd9ff','#bca2ff','#211537','#ffe0a4'],
    light: ['#f6f6fc','#c6aff5','#f2eaff','#492c77','#eddcff','#584077','#743c25'],
    radius:'32%', texture:stars, shine:.22, border:'#ffe0a678',
  },
  // 玻璃首帧取整张渐变的平均色，避免浅色闪白、深色闪黑。
  glass: {
    dark: ['#0f2d48','#0b6682','#153951','#b1f7e7','#9eeafa','#14354d','#ffe3ac'],
    light: ['#ceeaf8','#62bfcf','#d9f2fb','#075265','#12678d','#f0ffff','#72452a'],
    radius:'34%', texture:'', shine:.24, border:'#eaffff57',
  },
  wood: {
    dark: ['#211915','#ae623a','#4d3123','#ffdda4','#eabc78','#341d10','#f4ce97'],
    light: ['#f7ecd6','#d8914d','#78472a','#fff2cf','#f4cb8c','#533116','#70523f'],
    radius:'18%', texture:fibre, shine:.18, border:'#ffe1a276',
  },
  sage: {
    dark: ['#1b2c28','#56876a','#304d40','#d9efca','#c4dfa8','#1c3b28','#ffe1b4'],
    light: ['#e8eee3','#87a287','#f5f5e9','#375840','#3c654e','#f1fbe8','#744d30'],
    radius:'37% 23% 36% 26%', texture:clay, shine:.09, border:'#f8ffdf65',
  },
} as const;

// 书、嫩芽和线稿从第一帧就用阅读主题。opening.test.ts 校验每项与安卓资源一致。
const binding = {
  dusk: {
    light: ['#af98e7','#634294','#fffaff','#e7dbf8','#ead1ff','#9653ce','#603292','#9069c4','#ac83c3'],
    dark: ['#c9affd','#8c6ad1','#735b9b','#392f57','#fff0bb','#e9a553','#fff5d9','#957cb5','#e0c3ff'],
  },
  glass: {
    light: ['#62b9ca','#13628e','#faffff','#cfe8fc','#9af4e8','#0e99ac','#0b546e','#5aa0b9','#4095ad'],
    dark: ['#82f7f4','#3c93b9','#426686','#1d344e','#b0fff7','#4fcec8','#c5ffee','#5e9fb4','#c6fdff'],
  },
  wood: {
    light: ['#da9b58','#814327','#ffefcb','#ebc98e','#ffcc6c','#cd6922','#804322','#bd8a53','#ae6938'],
    dark: ['#d69350','#975c3b','#97613b','#492b1c','#fff0a8','#f6a13b','#ffecbf','#ba8859','#f4ce97'],
  },
  sage: {
    light: ['#95b897','#406e58','#fffdef','#e4ead1','#d6ed99','#65a66a','#3b6848','#75987a','#63865b'],
    dark: ['#a6cd9c','#54876a','#5f816c','#304d40','#edffac','#90ce79','#f1ffd7','#85ad84','#ddf2bd'],
  },
} as const;

export function material(skin: Skin, dark: boolean) {
  const p = palettes[skin], [paper, glow, fill, ink, send, sendInk, gold] = dark ? p.dark : p.light;
  const [coverTop,coverBase,pageTop,pageBase,leafTop,leafBase,vein,rim,sendRim] = binding[skin][dark ? 'dark' : 'light'];
  const book = { coverTop,coverBase,pageTop,pageBase,leafTop,leafBase,vein,rim,sendRim };
  return { skin, dark, paper, glow, fill, ink, send, sendInk, gold, book,
    radius: p.radius, texture: p.texture, shine: p.shine, border: p.border };
}
type Material = ReturnType<typeof material>;

function panel(parent: HTMLElement, css: string) {
  const el = parent.ownerDocument.createElement('div');
  el.style.cssText = 'position:absolute;pointer-events:none;' + css;
  parent.append(el);
  return el;
}

export function flightLayer(parent: HTMLElement, m: Material, width: number, height: number, fromAndroid = false) {
  const layer = panel(parent, 'inset:0;overflow:hidden;isolation:isolate;z-index:4;contain:strict');
  layer.setAttribute('aria-hidden','true');
  layer.dataset.readerFlight = m.skin;
  const group = panel(layer, 'inset:0;transform-origin:50% 49.7%');
  const unit = openingScale(width,height,fromAndroid);
  // 同一个局部坐标原点约束材质和符号，翻出后直接交给各自的落点动画。
  const holders = anchors.map(a => {
    const x = width / 2 + a.x * unit, y = height * .497 + a.y * unit;
    const holder = panel(group, 'top:0;left:0;width:0;height:0;transform-origin:' + x + 'px ' + y + 'px');
    holder.dataset.launchItem = a.key;
    return holder;
  });
  return { layer, group, holders, unit, material:m };
}

// 预绘和落位使用同一套图标轮廓。冷启不阻塞于 Volume 的异步组件和图标表。
const cpu = 'M15 2v2m0 16v2M2 15h2m16 0h2M2 9h2m16 0h2M9 2v2m0 16v2';
const send = 'M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11zM21.854 2.147 10.914 13.086';
const ns = 'http://www.w3.org/2000/svg';
function primerIcon(doc: Document, key: Anchor['key']) {
  const icon = doc.createElementNS(ns, 'svg');
  icon.setAttribute('viewBox', '0 0 24 24');
  const rect = (x: number, y: number, size: number, radius: number) => {
    const el = doc.createElementNS(ns,'rect');
    for (const [name, n] of Object.entries({x, y, width:size, height:size, rx:radius})) el.setAttribute(name,String(n));
    icon.append(el);
  };
  if (key === 'tools') {
    for (const x of [3,14]) for (const y of [3,14]) rect(x,y,7,1);
  } else {
    const path = doc.createElementNS(ns, 'path');
    if (key === 'model') { rect(4,4,16,2); rect(9,9,6,1); }
    path.setAttribute('d', key === 'menu' ? 'M4 6h16M4 12h16M4 18h16' : key === 'send' ? send : cpu);
    icon.append(path);
  }
  return icon;
}

export function tileColors(m: Material, key: Anchor['key']) {
  const isSend = key === 'send';
  let color: string = isSend ? m.sendInk : key === 'model' ? m.gold : m.ink;
  let fill: string = isSend ? m.send : m.fill;
  if (m.skin === 'glass' && m.dark) {
    if (key === 'menu') fill = '#16404e';
    if (key === 'tools') { color = '#e1d8ff'; fill = '#26365b'; }
    if (key === 'model') fill = '#3b3540';
  }
  if (m.skin === 'wood' && !m.dark && key === 'model') fill = '#f9e6c7';
  if (m.skin === 'dusk' && m.dark && key === 'tools') color = m.gold;
  return { color, fill, rim:isSend ? m.book.sendRim : m.book.rim };
}

export function tile(layer: HTMLElement, m: Material, a: Anchor, source?: SVGSVGElement, w = 24, h = 24) {
  const { color, fill, rim } = tileColors(m,a.key);
  const bevel = m.skin === 'sage' ? 'inset 2px 3px 4px #ffffff36,inset -2px -4px 5px #111a1122,' : '';
  const shadow = bevel + 'inset 0 0 0 1px ' + m.border + ',0 7px 20px #00122931';
  const size = a.size + 'px';
  const base = panel(layer, 'left:0;top:0;overflow:hidden;width:' + size + ';height:' + size + ';border-radius:' +
    m.radius + ';box-shadow:' + shadow + ';background:' + fill);
  const finish = panel(base,'inset:0;background:linear-gradient(152deg,#ffffff23,transparent 60%)');
  if (m.texture) panel(finish, 'inset:0;background:url("' + m.texture + '") center/155px;opacity:' + (m.skin === 'wood' ? .17 : .11));
  if (m.skin === 'wood') panel(finish, 'inset:4px;border:1px dashed ' + color + '75;border-radius:14%');
  const light = panel(base, 'inset:-15%;opacity:0;background:linear-gradient(130deg,transparent 22%,#fffde7 50%,transparent 78%)');
  const icon = source ? source.cloneNode(true) as SVGSVGElement : primerIcon(layer.ownerDocument,a.key);
  icon.removeAttribute('class');
  icon.style.cssText = 'position:absolute;top:0;left:0;pointer-events:none;overflow:visible;transform-origin:center;' +
    'max-width:none;fill:none;stroke:currentColor;stroke-width:1.75;stroke-linecap:round;stroke-linejoin:round;' +
    'width:' + w + 'px;height:' + h + 'px;color:' + color;
  icon.dataset.landing = a.key;
  layer.append(icon);
  return { base, icon, light, color, finish, rim };
}

export function transform(x: number, y: number, w: number, h: number, angle: number, scale: number) {
  return 'translate3d(' + (x - w / 2) + 'px,' + (y - h / 2) + 'px,0) rotate(' + angle + 'deg) scale(' + scale + ')';
}

export function paintPrimer(root: HTMLElement, width: number, height: number, skin: Skin, dark: boolean, fromAndroid = false) {
  root.replaceChildren();
  const m = material(skin,dark);
  root.style.background = 'transparent';
  const flight = flightLayer(root,m,width,height,fromAndroid);
  const faces = anchors.map((a,index) => {
    const { base, icon, finish, rim } = tile(flight.holders[index],m,a);
    const pose = openingPose(a,0,width,height,{ x:0, y:0, angle:0, width:24 },flight.unit);
    base.style.transform = transform(pose.x,pose.y,a.size,a.size,pose.angle,pose.tileScale);
    icon.style.transform = transform(pose.x,pose.y,24,24,pose.angle,pose.iconScale);
    return { base, finish, rim };
  });
  return { ...flight, faces };
}
