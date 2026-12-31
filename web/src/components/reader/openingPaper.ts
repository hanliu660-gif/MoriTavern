import { flightMs, flightStart, type openingPose } from './opening';
import type { flightLayer } from './openingArt';

type Point = { x: number; y: number };
type Pose = ReturnType<typeof openingPose>;
type Play = (el: Element, frames: Keyframe[]) => void;
const ease = (t: number) => { const p = Math.min(1, Math.max(0, t)); return p * p * (3 - 2 * p); };
const xy = (x: number, y: number) => x.toFixed(2) + ' ' + y.toFixed(2);

// 书脊固定在中央。各帧的指令序列相同，浏览器可以直接对路径插值。
function spread([tl,tr,br,bl]: Point[], cx: number, t: number) {
  const curl = 1 - ease((t - 238) / 217);
  const lift = Math.min(72, cx * .36) * curl;
  const top = (tl.y + tr.y) / 2 + lift;
  const bottom = (bl.y + br.y) / 2 + lift * .49;
  const bow = (p: Point) => Math.abs(cx - p.x) * (.05 + .3 * curl);
  const corner = (p: Point, fraction: number) =>
    xy(cx + (p.x - cx) * .43, p.y - bow(p) * fraction);
  const side = (a: Point,b: Point,dx: number) =>
    xy((a.x + b.x) / 2 + dx,(a.y + b.y) / 2);
  const path = 'M' + xy(cx,top) + 'Q' + corner(tl,1) + ' ' + xy(tl.x,tl.y) +
    'Q' + side(tl,bl,-19) + ' ' + xy(bl.x,bl.y) + 'Q' + corner(bl,.72) + ' ' + xy(cx,bottom) +
    'Q' + corner(br,.72) + ' ' + xy(br.x,br.y) + 'Q' + side(br,tr,19) + ' ' + xy(tr.x,tr.y) +
    'Q' + corner(tr,1) + ' ' + xy(cx,top) + 'Z';
  return 'path("' + path + '")';
}

// 前段牵住四个角。纸面展开后继续越过屏边，不再受工具箱、发送按钮的内边距限制。
export function pageFrames(paths: Pose[][], width: number, height: number) {
  const cx = width / 2, cy = height * .497;
  const extent = paths.map(() => ({ x:0, y:0 }));
  return paths[0].map((_,i) => {
    const t = flightStart + i * flightMs / (paths[0].length - 1);
    const separate = ease((t - 223) / 112);
    const w = cx * .2 + (cx * .8 + 66) * ease((t - 38) / 404);
    const h = 18 + (Math.max(cy,height - cy) + 60) * ease((t - 40) / 480);
    const vertices = [0,1,3,2].map(k => {
      const p = paths[k][i], at = extent[k];
      const sx = k % 2 ? 1 : -1, sy = k < 2 ? -1 : 1;
      at.x = Math.max(at.x, sx * (p.x - cx) * (1 - separate) + w * separate);
      at.y = Math.max(at.y, sy * (p.y - cy) * (1 - separate) + h * separate);
      return { x:cx + sx * at.x, y:cy + sy * at.y };
    });
    return { d:spread(vertices,cx,t), t, vertices };
  });
}

// 轮廓只在飞行层内绘制，和图标共用采样。没有逐帧布局读取或独立计时器。
export function drawSpread(svg: SVGSVGElement, flight: ReturnType<typeof flightLayer>,
  sheet: ReturnType<typeof pageFrames>, width: number, height: number, play: Play) {
  const m = flight.material;
  const ns = 'http://www.w3.org/2000/svg';
  function line(color: string, weight: number) {
    const path = svg.ownerDocument.createElementNS(ns,'path');
    path.setAttribute('fill','none');
    path.setAttribute('stroke',color);
    path.setAttribute('stroke-width',String(weight));
    svg.append(path);
    return path;
  }
  // 轮廓透明后固定最后一帧。显式偏移避免精简采样后把路径拉长到整段飞行时间。
  function until(end: number, frame: (sample: typeof sheet[number]) => Keyframe) {
    const last = sheet.findIndex(({t}) => t >= end);
    const keys = sheet.slice(0,last < 0 ? sheet.length : last + 1).map((sample,i) => ({
      ...frame(sample),offset:i / (sheet.length - 1),
    }));
    // 末尾显式保留透明终态，否则 Web Animations 会补回元素默认的不透明度。
    if (keys.length < sheet.length) keys.push({...keys[keys.length - 1],offset:1});
    return keys;
  }
  const rim = m.dark ? m.book.coverTop : m.book.coverBase;
  const page = line(rim,1.3);
  page.setAttribute('fill',m.book.pageTop);
  play(page,until(464,({d,t}) => ({
    d, opacity:ease((t - flightStart) / 74) * (1 - ease((t - 336) / 128)) * .84,
    fillOpacity:.27 * (1 - ease((t - 206) / 173)),
  })));
  // 两侧的薄页边随外缘一起脱离视野，避免在屏幕中间突然收掉。
  const inner = line(rim,.9);
  inner.setAttribute('transform','translate(' + width * .012 + ' ' + height * .013 + ') scale(.976 .974)');
  play(inner,until(447,({d,t}) => ({
    d, opacity:.43 * ease((t - 128) / 80) * (1 - ease((t - 315) / 132)),
  })));
  const rule = line(m.dark ? m.gold : m.book.coverBase,1);
  play(rule,until(369,({t,vertices}) => {
    const v = ease((t - flightStart) / 206), cx = width / 2;
    const y = height * (.52 - .088 * v), bend = (1 - v) * 23;
    const [tl,tr,br,bl] = vertices;
    const w = Math.min(34 + (cx - 34) * v,cx - (tl.x + bl.x) / 2 + 8,(tr.x + br.x) / 2 - cx + 8);
    const d = 'M' + xy(cx - w,y - bend * .5) + 'Q' + xy(cx - w * .45,y - bend) + ' ' + xy(cx,y) +
      'Q' + xy(cx + w * .45,y - bend) + ' ' + xy(cx + w,y - bend * .5);
    return { d:'path("' + d + '")',opacity:.7 * ease((t - 116) / 66) * (1 - ease((t - 273) / 96)) };
  }));
}
