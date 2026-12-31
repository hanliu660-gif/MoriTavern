import type { material } from './openingArt';

// 取自本项目 src-tauri/icons/icon.png 的 512 方形坐标。把书脊、封底、前页、嫩芽
// 拆开，图标在两层纸之间出现。全是本地固定路径，不读角色、封面或额外图片。
const ns = 'http://www.w3.org/2000/svg';

function svgLayer(parent: HTMLElement, height: number) {
  const svg = parent.ownerDocument.createElementNS(ns,'svg');
  svg.setAttribute('viewBox','0 0 512 512');
  svg.style.cssText = 'position:absolute;left:50%;top:49.7%;pointer-events:none;overflow:visible;' +
    'margin:' + (-height / 2) + 'px;width:' + height + 'px;height:' + height +
    'px;max-width:none;opacity:1;fill:none;stroke:none;transform-origin:50% 50%';
  parent.append(svg);
  return svg;
}

function ink(svg: SVGSVGElement, id: string, start: string, end: string) {
  const gradient = svg.ownerDocument.createElementNS(ns,'linearGradient');
  gradient.id = 'mori-entry-' + id;
  gradient.setAttribute('x2','.4');
  gradient.setAttribute('y2','1');
  for (const [i,color] of [start,end].entries()) {
    const stop = svg.ownerDocument.createElementNS(ns,'stop');
    stop.setAttribute('offset',String(i));
    stop.setAttribute('stop-color',color);
    gradient.append(stop);
  }
  svg.append(gradient);
  return 'url(#' + gradient.id + ')';
}

function draw(svg: SVGSVGElement, fill: string, d: string) {
  const path = svg.ownerDocument.createElementNS(ns,'path');
  path.setAttribute('d',d);
  path.setAttribute('fill',fill);
  svg.append(path);
  return path;
}

export function launchBook(layer: HTMLElement, group: HTMLElement, size: number, book: ReturnType<typeof material>['book']) {
  const rear = svgLayer(layer,size);
  rear.dataset.launchPage = 'rear';
  layer.insertBefore(rear,group);
  const cover = ink(rear,'cover',book.coverTop,book.coverBase);
  draw(rear,cover,'M118 236Q118 227 130 226Q210 212 256 254Q294 214 382 226Q395 227 395 236V370Q395 380 385 380H281Q256 410 231 380H128Q118 380 118 371Z');
  draw(rear,book.pageBase,'M126 222Q128 218 138 219V325Q138 338 145 337Q214 331 252 371H260Q299 331 368 337Q376 338 376 325V219Q384 219 387 224V355Q341 341 291 363Q334 352 387 367V372H278Q256 397 234 372H126V367Q181 352 222 363Q187 343 126 356Z');

  const front = svgLayer(layer,size);
  front.dataset.launchPage = 'front';
  const page = ink(front,'paper',book.pageTop,book.pageBase);
  draw(front,page,'M145 205Q145 198 153 198C193 196 232 205 253 231V366Q217 325 151 328Q145 329 145 323Z');
  draw(front,page,'M367 205Q367 198 359 198C319 196 280 205 260 231V366Q295 325 361 328Q367 329 367 323Z');
  draw(front,book.pageTop,'M146 209Q210 205 251 239Q223 207 146 204ZM366 209Q302 205 262 239Q290 207 366 204Z');

  // 约半个 dp 的上缘，浅色纸张和背景相接时也能看出翻页的轮廓。
  const rim = draw(front,'none','M145 220V205Q145 198 153 198C193 196 232 205 253 231M260 231C280 205 319 196 359 198Q367 198 367 205V220');
  rim.setAttribute('stroke',book.vein);
  rim.setAttribute('stroke-opacity','0.34');
  rim.setAttribute('stroke-width','2.2');
  rim.setAttribute('stroke-linecap','round');

  const leaf = svgLayer(layer,size);
  const sprout = ink(leaf,'sprout',book.leafTop,book.leafBase);
  const shade = ink(leaf,'stem',book.leafBase,book.vein);
  draw(leaf,book.leafTop,'M254 254C209 167 290 135 345 117Q358 235 274 248L258 274Z');
  draw(leaf,sprout,'M257 251C221 170 292 137 340 125Q352 230 263 245L259 269Z');
  draw(leaf,sprout,'M250 268Q207 269 195 223Q243 223 250 268Z');
  draw(leaf,shade,'M252 366V297C252 270 232 250 216 237Q242 247 254 276Q269 192 329 141Q261 215 261 303V366Z');
  draw(leaf,book.leafTop,'M283 202Q311 192 337 168Q320 191 283 202ZM270 210L260 180Q261 202 268 213ZM281 189Q286 158 298 140L292 180Z');
  draw(leaf,book.pageTop,'M273 164Q286 149 285 160Q280 169 273 164M268 173a2.7 2.7 0 1 0 5.4 0a2.7 2.7 0 1 0-5.4 0');
  draw(leaf,book.vein,'M298 212Q311 198 316 212Q314 228 300 224Q292 222 298 212Z');
  draw(leaf,book.leafTop,'M299 211Q311 201 314 211Q313 223 300 222Q294 220 299 211Z');
  draw(leaf,'#fff','M302 210a3 3 0 1 0 6 0a3 3 0 1 0-6 0');
  return { rear, front, leaf };
}
