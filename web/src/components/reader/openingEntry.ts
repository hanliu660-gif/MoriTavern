import { anchors, entryMs, faceScale, type Anchor } from './opening';
import type { paintPrimer } from './openingArt';
import { launchBook } from './launchBook';

type Flight = ReturnType<typeof paintPrimer>;

// 两侧都在同一条舒展曲线上交接，飞行叠加在舒展末段，不回弹或重新蓄力。
export function unfold(holder: HTMLElement, a: Anchor) {
  return holder.animate([
    { transform:'scale(' + .61 / faceScale + ')' },{ transform:'scale(1)' },
  ],{
    id:'mori-entry', duration:entryMs + a.delay * .38,
    easing:'cubic-bezier(.32,0,.42,1)', fill:'both',
  });
}

// 以书脊为中心向两侧翻开，嫩芽向上舒展。全程保持主题底纹。
export function enterFromIcon({ layer, group, unit:u, holders, faces, material:m }: Flight): Animation[] {
  const clips: Animation[] = [];
  const play = (el: Element, frames: Keyframe[]) => {
    clips.push(el.animate(frames,{ id:'mori-entry', duration:entryMs, fill:'both' }));
  };
  const size = 112 * u;
  const item = (px: number, css: string) => {
    const el = layer.ownerDocument.createElement('div');
    el.style.cssText = 'position:absolute;pointer-events:none;left:50%;top:49.7%;opacity:0;' +
      'width:' + px + 'px;height:' + px + 'px;margin:' + (-px / 2) + 'px;' + css;
    layer.append(el);
    return el;
  };
  const halo = item(394 * u,'background:radial-gradient(ellipse 30% 32% at 47% 42%,' + m.book.leafTop + '72,transparent),' +
    'radial-gradient(closest-side,' + m.glow + '94,' + m.glow + '39 58%,transparent)');
  const { rear,front,leaf } = launchBook(layer,group,size,m.book);
  layer.insertBefore(halo,rear);
  const book = (y: number, sx: number, sy: number) =>
    'translate3d(0,' + y * u + 'px,0) scale(' + sx + ',' + sy + ')';
  try {
    play(halo,[
      // 原生书没有背光。第一帧保持原亮度，光晕随翻页展开，在飞离时消散。
      { opacity:0, transform:'scale(.44)', easing:'cubic-bezier(.3,0,.48,1)' },
      { offset:.46, opacity:.46, transform:'scale(.84)', easing:'cubic-bezier(.38,0,.48,1)' },
      { opacity:0, transform:'scale(1.12)' },
    ]);
    const open = (top: boolean) => [
      { opacity:1, transform:book(0,1,1), easing:'cubic-bezier(.33,0,.65,.75)' },
      { offset:.55, opacity:1, transform:book(0,1.42,1.04), easing:'ease-out' },
      { offset:.81, opacity:top ? .25 : .45, transform:book(0,1.68,1.07), easing:'ease-out' },
      { opacity:0, transform:book(0,1.76,1.08) },
    ];
    play(rear,open(false));
    play(front,open(true));
    play(leaf,[
      { opacity:1, transform:book(0,1,1), easing:'cubic-bezier(.32,0,.62,.9)' },
      { offset:.57, opacity:1, transform:book(-16,1.1,1.1) + ' rotate(-4deg)', easing:'ease-out' },
      { opacity:0, transform:book(-30,1.16,1.16) + ' rotate(-6deg)' },
    ]);
    for (const [i,a] of anchors.entries()) {
      const holder = holders[i];
      clips.push(unfold(holder,a));
      // 原生纸片的底色和笔画一直保留。只在翻开时渐入纸纹、圆角和阴影。
      const { base, finish, rim } = faces[i];
      const start = .09 + a.delay / 1600;
      const blend = (from: Keyframe, to: Keyframe) =>
        [from,{ ...from, offset:start, easing:'ease-in-out' },{ ...to, offset:.71 },to];
      play(base,blend({ borderRadius:'16px', boxShadow:'inset 0 0 0 1.55px ' + rim },
        { borderRadius:base.style.borderRadius, boxShadow:base.style.boxShadow }));
      play(finish,blend({ opacity:0 },{ opacity:1 }));
    }
    // 延续图标原有四颗露光，以微小的速度差离开叶尖，落位前全部淡出。
    for (const [x,y,r,dx,dy] of [[-8,-17,4,-16,-49],[-3,-24,2.8,6,-79],[-7,-31,1.7,-28,-74],[2,-29,2,28,-53]]) {
      const dot = item(r * u,'border-radius:50%;background:' + m.book.leafTop + ';box-shadow:0 0 9px 3px ' + m.book.leafTop + '86');
      const offset = (x: number, y: number) => 'translate3d(' + x * u + 'px,' + y * u + 'px,0)';
      play(dot,[
        { opacity:0, transform:offset(x,y), easing:'ease-out' },
        { offset:.26, opacity:.78, transform:offset(x,y-3), easing:'cubic-bezier(.25,.13,.38,1)' },
        { offset:.76, opacity:0, transform:offset(dx,dy) }, { opacity:0, transform:offset(dx,dy) },
      ]);
    }
  } catch {
    for (const clip of clips) clip.cancel();
    return [];
  }
  return clips;
}
