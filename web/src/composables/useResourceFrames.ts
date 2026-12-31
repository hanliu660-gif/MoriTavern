// 远程资源卡片宿主 composable(自 ChatWindow 拆出,逻辑原样迁移):
// 卡片渲染后,父页面(带 token)经 /api/resource/proxy 取作者页面 HTML,投递给独立
// 宿主文档 /resource-frame.html(iframe src 加载,不继承父页面 CSP,作者脚本可执行;
// 宿主文档 DOM 重建触发脚本,详见其模板)。绕开作者服务器 X-Frame-Options 与 CSP 对
// srcdoc/iframe 直嵌的拦截;iframe sandbox 无 same-origin,与主页面完全隔离。
//
// reload 自举(吸血鬼卡「下载资源→进游戏界面」的关键):
// 作者页面下载完成后 location.reload(),iframe 重载回来的是空宿主文档。
// 本模块对每个框架保持常驻消息监听,收到 reload 后的 ready 即以缓存 HTML +
// 最新存储快照(resourceStore:localStorage/sessionStorage/Cache shim 持久化)
// 重新 boot——作者脚本初始化时命中快照,跳过下载页直接进游戏界面,重启 App 后仍有效。
//
// 监听器接线:宽屏按钮点击委托在 composable 挂载时自动绑定到消息画布(卡片由 v-html
// 动态注入,委托重渲染不丢),卸载自动移除;window 的 message 常驻监听由调用方
// (ChatWindow)显式接线,保持与拆出前一致的注册时序。

import { onBeforeUnmount, onMounted, watch } from 'vue';
import { ApiError, apiErrorMessage, authorizedFetch, BASE } from '../api/client';
import { getCharacter } from '../api/characters';
import { showToast } from './useFeedback';
import { applyResourceSync, loadResourceSnapshot, type ResourceSyncMessage } from '../resourceStore';
import { allowResourceDomain, isResourceDomainAllowed, resourceDomainOf } from '../resourceDomains';
import { inlineCardPayload } from '../inlineCardRegistry';
import { clearScriptErrorNotices } from '../render';
import { rewriteViewportHeightUnits } from '../renderPanel';
import { unwrapStatTree } from '../mvu/unwrap';

/** 卡片说明区默认文案(与 render.ts::buildRemoteResourceHtml 的初值同源,单处维护) */
const DEFAULT_RESOURCE_NOTE =
  '资源页面由角色卡作者提供,已隔离加载;若未显示,请使用上方链接在新窗口打开。';

/**
 * FE-5 C(2026-10-06 R1 裁决):TavernHelper.generate 的节流与上限。
 *
 * 资源页是**不可信的第三方代码**,generate 消耗用户额度(经宿主带 token 转发
 * /api/chat/generate-raw)。正常卡片(吸血鬼卡等)的开场白/总结是个人规模调用,
 * 门槛取「够用但不失控」:60s 滑动窗口内最多 6 次;单框架生命周期最多 120 次
 * (reload 自举不重置计数——同一卡反复重生成也会触顶)。超限回**显式 error**:
 * 作者页的 await 得到 reject,不再静默挂起。
 */

import { getCharacterWorldEntries } from '../api/worldbooks';
import {
  characterGreetingsOf,
  escapeAttr,
  logTavernCall,
  reportFrameTelemetry,
  sanitizePlaneObject,
  type MvuVarsSnapshot,
  type ResourceEntry,
  type UseResourceFramesOptions,
} from './resourceFrameUtils';

export type { MvuVarsSnapshot, UseResourceFramesOptions };

export function useResourceFrames(opts: UseResourceFramesOptions) {
  type TavernRpcInstance = ReturnType<typeof import('./useTavernFrameRpc').createTavernFrameRpc>;
  let tavernRpcInst: TavernRpcInstance | null = null;
  let tavernRpcPromise: Promise<TavernRpcInstance> | null = null;
  function getTavernRpc(): Promise<TavernRpcInstance> {
    if (!tavernRpcPromise) {
      tavernRpcPromise = import('./useTavernFrameRpc').then(async (m) => {
        await m.preloadTavernSlashBridge?.();
        tavernRpcInst = m.createTavernFrameRpc(opts);
        return tavernRpcInst;
      });
    }
    return tavernRpcPromise;
  }
  /** 已注册的资源框架:contentWindow(跨 reload 稳定)→ 条目 */
  const resourceFrames = new Map<Window, ResourceEntry>();
  // 框架可能在用户确认域名前已经就绪。这里只记标识，不登记权限、不预取内容。
  let earlyReady = new WeakMap<MessageEventSource, string>();
  let context = 0;
  function invalidateFrames(): void {
    ++context;
    earlyReady = new WeakMap();
    for (const entry of resourceFrames.values()) {
      opts.runtimeHub?.unregisterFrame('kedai-resource-frame-v1', entry.nonce);
      entry.pendingCardTexts = [];
    }
    resourceFrames.clear();
  }
  // 同步失效，防止同一个事件循环里 A → B → A 后旧卡恢复写入。
  watch([opts.currentCharacterId, () => opts.sessionId?.value], invalidateFrames, { flush: 'sync' });
  /** 作者页面 HTML 按 URL 缓存(同一作者页多条消息共享;失败不缓存,便于重试) */
  const resourceHtmlCache = new Map<string, Promise<{ html: string; base_url?: string }>>();

  /**
   * 取作者页 HTML。**成败按 HTTP 状态判定**(批次 1):后端错误体已统一为
   * `{error, code}` + 真实状态码,不再用 200 + `{ok:false}` 上报失败——若仍按
   * `body.ok` 分支,失败会被当成「html 缺失」而丢掉后端给的错误文案与 code 分类。
   */
  function fetchResourceHtml(url: string): Promise<{ html: string; base_url?: string }> {
    let p = resourceHtmlCache.get(url);
    if (!p) {
      p = (async () => {
        const res = await authorizedFetch(`${BASE}/resource/proxy?url=${encodeURIComponent(url)}`, undefined, false);
        const body = (await res.json().catch(() => ({}))) as { html?: unknown; base_url?: unknown; error?: unknown; code?: unknown };
        if (!res.ok) {
          const detail = typeof body.error === 'string' ? body.error : undefined;
          const code = typeof body.code === 'string' ? body.code : undefined;
          throw new ApiError(res.status, code, detail, apiErrorMessage(res.status, code, detail));
        }
        if (typeof body.html !== 'string') throw new Error('资源页响应缺少 html');
        return { html: body.html, base_url: typeof body.base_url === 'string' ? body.base_url : undefined };
      })();
      resourceHtmlCache.set(url, p);
      const drop = (): void => {
        if (resourceHtmlCache.get(url) === p) resourceHtmlCache.delete(url);
      };
      p.catch(drop);
    }
    return p;
  }

  /** 向框架投递 boot(HTML + 存储快照);失败退避重试,超过 3 次在卡片说明区给「重试」按钮 */
  async function bootResourceFrame(entry: ResourceEntry): Promise<void> {
    const { frame, nonce, url } = entry;
    if (!entry.isCurrent?.()) return;
    const win = frame.contentWindow;
    if (!win) return;
    try {
      // 整页脚本卡:正文来自渲染期登记的内联文档(no fetch,作者服务器不参与);
      // 登记表因容量淘汰而缺失时不下发,等下次渲染/hydrate 重试。
      let html: string;
      let inlineMeta: ReturnType<typeof inlineCardPayload> | undefined;
      if (entry.inlineNonce) {
        const payload = inlineCardPayload(entry.inlineNonce);
        if (!payload) return;
        inlineMeta = payload;
        html = payload.html;
      } else {
        const body = await fetchResourceHtml(url);
        html = body.base_url ? `<base href="${escapeAttr(body.base_url)}">\n${body.html}` : body.html;
      }
      if (!entry.isCurrent?.()) return;
      const snapshot = await loadResourceSnapshot(url);
      if (!entry.isCurrent?.()) return;
      // 酒馆助手式资源页需要当前角色卡元数据推导资源包口令(TavernHelper shim)
      const ch = opts.currentCharacter.value;
      const greetings = characterGreetingsOf(ch);
      const includeGreetingsInCharData = (() => {
        try {
          return JSON.stringify(greetings).length <= 512 * 1024;
        } catch {
          return false;
        }
      })();
      const charData = ch
        ? sanitizePlaneObject({
            name: ch.chara_name || ch.name,
            creator: ch.creator ?? null,
            character_version: ch.character_version ?? null,
            creator_notes: ch.creator_notes ?? null,
            ...(includeGreetingsInCharData
              ? { first_mes: String(ch.first_mes ?? ''), alternate_greetings: (ch.alternate_greetings ?? []).map((g) => String(g)) }
              : {}),
          })
        : null;
      // 世界书随 boot 下发:作者页 getCharWorldbookNames 是同步接口,走不了 postMessage
      // RPC,只能预发数据由 shim 读内存(吸血鬼卡的开局消息/设定与雨宫家人物登场开关均在世界书里)。
      // 优先读后端 DB 实时条目(带已持久化 enabled 开关),兜底回退 data_raw.character_book(兼容 Array/Object)。
      let worldbook: { name: string; entries: unknown[] } | null = null;
      let rawBook = (ch?.data_raw as Record<string, unknown> | undefined)?.character_book as
        | { name?: string; entries?: unknown }
        | undefined;
      if (!rawBook && ch?.id) {
        try {
          const detail = await getCharacter(ch.id);
          rawBook = (detail?.data_raw as Record<string, unknown> | undefined)?.character_book as
            | { name?: string; entries?: unknown }
            | undefined;
        } catch {
          /* 详情拉取失败:按无 data_raw 继续,仍可尝试实时世界书接口 */
        }
      }
      const rawEntries: unknown[] = Array.isArray(rawBook?.entries)
        ? rawBook.entries
        : (rawBook?.entries && typeof rawBook.entries === 'object' ? Object.values(rawBook.entries as Record<string, unknown>) : []);
      let mergedEntries: unknown[] = rawEntries;
      if (ch?.id) {
        try {
          const liveEntries = await getCharacterWorldEntries(ch.id);
          if (liveEntries.length > 0) {
            mergedEntries = liveEntries.map((e) => ({
              uid: e.id,
              id: e.id,
              comment: e.comment ?? '',
              name: e.comment ?? '',
              key: Array.isArray(e.keys) ? e.keys : [],
              keys: Array.isArray(e.keys) ? e.keys : [],
              content: e.content ?? '',
              enabled: e.enabled !== false,
              disable: e.enabled === false,
            }));
          }
        } catch {
          /* 实时读取失败则沿用 data_raw 快照 */
        }
      }
      if (mergedEntries.length > 0) {
        const wbName = (typeof rawBook?.name === 'string' && rawBook.name.trim())
          ? rawBook.name.trim()
          : (ch?.chara_name || ch?.name || 'character-book');
        try {
          // 排除巨型 [RENDER:BEFORE]/[RENDER:AFTER] 界面源码本身，避免单条 600KB+ 界面模板撑爆世界书下发上限
          const compactEntries = mergedEntries.filter((e) => {
            const c = String((e as { comment?: unknown; name?: unknown } | null)?.comment ?? (e as { name?: unknown } | null)?.name ?? '');
            return !/\[render\s*:\s*(?:before|after)\]/i.test(c);
          });
          // 必须先序列化剥离 Vue 响应式 Proxy(data_raw 来自 Pinia ref),否则 postMessage 抛 DataCloneError
          const serialized = JSON.stringify({ name: wbName, entries: compactEntries });
          if (serialized.length <= 1024 * 1024) {
            worldbook = JSON.parse(serialized) as { name: string; entries: unknown[] };
          }
        } catch {
          /* 循环引用等异常:不下发 */
        }
      }
      // MVU 变量快照:框架内 window.Mvu 与 [RENDER:*] EJS 读它就够了;写回见 mvu-replace 上行。
      // 优先使用楼层绑定的 messageMvu 快照（历史楼层回放用），否则取当前会话实时 mvuVariables。
      let mvuSnapshot: MvuVarsSnapshot | null = null;
      const rawMvu = inlineMeta?.messageMvu ?? opts.mvuVariables?.value;
      if (rawMvu) {
        try {
          // 整树解包:存储侧的 stat_data 叶子是 MagVarUpdate 的 [值, 原因] 对,而酒馆生态的
          // 作者脚本只认裸值(卡里满屏 `typeof v === 'string'`)——不解包则任何列表都过滤成空。
          // 写回方向由 store 的 replaceMvuVariables 包回(wrapStatTree),见 mvu/unwrap.ts。
          mvuSnapshot = {
            stat_data: sanitizePlaneObject(unwrapStatTree(rawMvu.stat_data ?? {})),
            display_data: sanitizePlaneObject(unwrapStatTree(rawMvu.display_data ?? rawMvu.stat_data ?? {})),
          };
        } catch {
          mvuSnapshot = null; // 循环引用等异常:按无变量继续 boot
        }
      }
      const list = opts.messages?.value ?? [];
      const msgEl = frame.closest<HTMLElement>('[data-kd-msg-id], [data-kd-vm-id]');
      // useVirtualMessages.bindRow 会向 data-kd-vm-id 写入 "n:<id>" / "s:<id>" 前缀令牌；
      // 优先读语义独立的 data-kd-msg-id，并兼容剥离 data-kd-vm-id 的前缀令牌，防止回退到 0 楼（开场白）。
      const rawDomId = msgEl?.dataset.kdMsgId ?? msgEl?.dataset.kdVmId;
      const domMsgId = rawDomId?.replace(/^[ns]:/, '');
      let floorIndex = list.length > 0 ? list.length - 1 : 0;
      if (domMsgId !== undefined) {
        const foundIdx = list.findIndex((item) => String(item.id) === domMsgId);
        if (foundIdx >= 0) floorIndex = foundIdx;
      }
      const lastMessageId = Math.max(0, list.length - 1);
      const chatMessagesForEjs = inlineMeta?.isEjsTemplate
        ? list.slice(-40).map((item, idx) => ({
            message_id: Math.max(0, list.length - Math.min(40, list.length)) + idx,
            role: item.role,
            message: String(item.content ?? ''),
          }))
        : undefined;
      const runtimeSnapshot = opts.runtimeHub?.buildSnapshot({
        currentMessageId: floorIndex,
        lastMessageId,
        iframeName: `TH-message--${floorIndex}--0`,
      });
      let compatScript: string | undefined;
      if (runtimeSnapshot && opts.buildCompatScript) {
        try {
          compatScript = await opts.buildCompatScript(runtimeSnapshot, nonce);
        } catch {
          compatScript = undefined;
        }
      }
      if (!entry.isCurrent?.()) return;
      win.postMessage(
        {
          channel: 'kedai-resource-frame-v1',
          nonce,
          type: 'boot',
          html: rewriteViewportHeightUnits(html),
          isEjsTemplate: Boolean(inlineMeta?.isEjsTemplate),
          messageContent: inlineMeta?.messageContent ?? (list[floorIndex]?.content ?? ''),
          isLast: inlineMeta?.isLast ?? (floorIndex === lastMessageId),
          charName: ch?.chara_name || ch?.name || '',
          userName: opts.userName?.value || '用户',
          chatMessages: chatMessagesForEjs,
          snapshot,
          charData,
          greetings,
          messageId: floorIndex,
          lastMessageId,
          worldbook,
          mvu: mvuSnapshot,
          mvuUnwrapped: true,
          ...(runtimeSnapshot ? { runtimeSnapshot } : {}),
          ...(compatScript ? { compatScript } : {}),
        },
        '*',
      );
      opts.runtimeHub?.registerFrame({
        win,
        nonce,
        channel: 'kedai-resource-frame-v1',
        kind: 'resource-frame',
        frame,
        messageId: floorIndex,
      });
      entry.booted = true;
      entry.attempts = 0;
      entry.repairs = 0;
      sendViewportHeight(entry);
      // 卡片界面已由隔离文档接管:气泡里若还留着沙箱兼容执行器挂的「[脚本] …」失败提示,
      // 它描述的那次尝试已经不再成立(卡在框架里正常渲染),清掉免得用户看到假故障。
      clearStaleScriptErrorNotice(frame);
    } catch (e) {
      if (!entry.isCurrent?.()) return;
      entry.attempts += 1;
      if (entry.attempts <= 3) {
        const delay = 1500 * entry.attempts;
        setTimeout(() => {
          if (!entry.booted && frame.isConnected) void bootResourceFrame(entry);
        }, delay);
      } else if (!entry.booted) {
        showResourceError(entry, String((e as Error).message || '网络错误'));
      }
    }
  }

  /** 加载失败的可见反馈:说明区追加「重试」(iframe 内仍是宿主模板文档,重试即重新 boot,无需重建框架) */
  /**
   * 清掉同一条消息里「沙箱兼容执行器」残留的脚本失败提示。
   * 整页脚本卡的 HTML 交给隔离文档后,沙箱那次镜像执行必然失败(拿不到真实 DOM),
   * 而卡本身已经在框架里跑起来了——那条红字属假故障,用户会以为卡没修好。
   */
  function clearStaleScriptErrorNotice(frame: HTMLIFrameElement): void {
    const scope = frame.closest('[data-kd-scope]') ?? frame.parentElement;
    if (!scope) return;
    clearScriptErrorNotices(scope);
  }

  function showResourceError(entry: ResourceEntry, message: string): void {
    const card = entry.frame.closest('[data-kd-resource="1"]') as HTMLElement | null;
    const note = card?.querySelector<HTMLElement>('.sv-resource-card-note');
    if (!note) return;
    if (card) card.dataset.kdResourceError = '1';
    const isNetworkOrTimeout = /timeout|abort|failed to fetch|network|502|503|504|网络|超时|不可达|连接/i.test(message);
    const hint = isNetworkOrTimeout
      ? '（外链资源站当前离线、超时或被网络拦截，可点击重试、检查代理设置，或使用上方「在新窗口打开」查看。）'
      : '（可点击重试，或使用上方「在新窗口打开」直接访问。）';
    note.textContent = `资源界面加载失败:${message}。${hint}`;
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'sv-btn ghost sv-btn-sm';
    btn.textContent = '重试';
    btn.onclick = () => {
      if (card) delete card.dataset.kdResourceError;
      note.textContent = DEFAULT_RESOURCE_NOTE;
      entry.attempts = 0;
      entry.booted = false;
      void bootResourceFrame(entry);
    };
    note.appendChild(btn);
  }

  /**
   * FE-5 A(2026-10-06 R1 裁决):首次遇新域名的**一次性确认**。
   *
   * 未确认的域名不注册框架、不预拉取(不触碰作者服务器),只在卡片说明区就地
   * 加一个确认按钮;用户确认后把域名记进本机白名单并重跑 hydrate(幂等)。
   * 「在新窗口打开」链接不受影响(T1 既有裁决的兼容面保留)。
   */
  function showResourceDomainConfirm(frame: HTMLIFrameElement, url: string): void {
    const card = frame.closest('[data-kd-resource="1"]') as HTMLElement | null;
    const note = card?.querySelector<HTMLElement>('.sv-resource-card-note');
    const host = resourceDomainOf(url) ?? url;
    if (!card || !note) return;
    // 幂等闩锁:重渲染/重复扫描不叠第二个按钮
    if (card.dataset.kdDomainPending === host) return;
    card.dataset.kdDomainPending = host;
    note.textContent = `此界面来自 ${host}。确认后，森屿会在隔离环境中运行该域名的脚本，并记住你的选择。`;
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'sv-btn ghost sv-btn-sm';
    btn.textContent = '加载此域名';
    btn.onclick = () => {
      allowResourceDomain(url);
      void hydrate();
    };
    note.appendChild(btn);
  }

  /** 常驻消息分发:ready(首载/reload 自举)、store-sync(shim 持久化桥) */
  function handleMessage(ev: MessageEvent): void {
    const m = ev.data as
      | ({ channel?: string; nonce?: string; type?: string; callId?: string; method?: string } & Partial<ResourceSyncMessage>)
      | null;
    if (!m || m.channel !== 'kedai-resource-frame-v1') return;
    // 独立脚本控制面板弹窗（ScriptPanelModal，nonce 以 sp_ 开头）由弹窗组件独立接管 RPC，
    // 不能在这里当作未登记资源卡回报错，否则会抢先拦截面板内的 TavernHelper 预设/变量调用。
    if (typeof m.nonce === 'string' && m.nonce.startsWith('sp_')) return;
    const entry = resourceFrames.get(ev.source as Window);
    if (!entry?.isCurrent?.()) {
      if (!entry && m.type === 'ready' && ev.source && typeof m.nonce === 'string' && m.nonce) {
        earlyReady.set(ev.source, m.nonce);
        return;
      }
      // FE-5 C:认不出的来源以前是**静默丢帧**——作者页 await TavernHelper.generate
      // 会一直悬挂(身份不匹配时整条上行通道全哑,如 WebView2 包装 event.source)。
      // 改为尽力回显式 error:回包由宿主窗口发出,满足模板侧 `event.source ===
      // REAL_PARENT` 校验;模板 handleTavernResult 只按 callId 路由、不校验 nonce,
      // 故不依赖来源身份也能送达。回包失败(跨源对象不可 postMessage)才退化为
      // 模板侧 120s 超时兜底。
      if (m.type === 'tavern-call' && typeof m.callId === 'string') {
        logTavernCall({ phase: 'unmatched', callId: m.callId, method: m.method ?? null });
        try {
          (ev.source as Window | null)?.postMessage?.(
            {
              channel: 'kedai-resource-frame-v1',
              type: 'tavern-result',
              callId: m.callId,
              ok: false,
              error: '资源页会话未授权或已失效',
            },
            '*',
          );
        } catch {
          /* 跨源对象不可回包:保持静默(退化到模板超时) */
        }
      }
      return;
    }
    if (m.type === 'ready') {
      if (m.nonce === entry.nonce) {
        // 首次加载或作者页面 reload 自举:新文档需要重新 boot(携带最新快照)
        entry.booted = false;
        void bootResourceFrame(entry);
      } else if (!m.nonce && entry.repairs < 2 && entry.frame.isConnected) {
        // nonce 丢失的重载(window.name 被作者页面覆写等):重建 src 恢复 hash 里的 nonce
        entry.repairs += 1;
        entry.frame.removeAttribute('srcdoc');
        entry.frame.src = `/resource-frame.html#${encodeURIComponent(entry.nonce)}`;
      }
      return;
    }
    if (m.nonce !== entry.nonce) return;
    if (
      opts.runtimeHub?.handleFrameMessage(m as Record<string, unknown>, {
        channel: 'kedai-resource-frame-v1',
        nonce: entry.nonce,
        win: entry.frame.contentWindow,
      })
    ) {
      return;
    }
    if (m.type === 'store-sync') {
      applyResourceSync(entry.url, m as ResourceSyncMessage);
      return;
    }
    if (m.type === 'tavern-call') {
      const callMsg = m as { callId?: string; method?: string; args?: unknown };
      if (tavernRpcInst) {
        void tavernRpcInst.handleTavernCall(entry, callMsg);
      } else {
        void getTavernRpc().then((rpc) => rpc.handleTavernCall(entry, callMsg));
      }
      return;
    }
    if (m.type === 'mvu-replace') {
      // 框架内 Mvu.replaceMvuData:变量真身在 host chat store,这里同步落库
      const data = (m as { data?: unknown }).data;
      if (data && typeof data === 'object') opts.onMvuReplace?.(data as MvuVarsSnapshot);
      return;
    }
    if (m.type === 'kd-error') {
      // 框架内作者脚本的运行时异常:跨源读不到 iframe 的控制台,只能由框架侧上报。
      // 只打印不落库(不含正文/变量,只有栈与消息),同时在卡片底部给出轻量可读提示，
      // 避免手机端无控制台时只看到纯白框无法定位原因。
      const detail = m as { kind?: unknown; message?: unknown };
      const what = typeof detail.kind === 'string' ? detail.kind : 'error';
      const text = typeof detail.message === 'string' ? detail.message : '';
      if (text) {
        console.warn(`[资源页脚本] ${what}: ${text}`);
        reportFrameTelemetry({ kind: `frame-${what}`, message: text.slice(0, 360), ok: false });
        const card = entry.frame.closest<HTMLElement>('[data-kd-resource="1"]');
        const note = card?.querySelector<HTMLElement>('.sv-resource-card-note');
        if (card && note && !card.dataset.kdScriptErrShown) {
          card.dataset.kdScriptErrShown = '1';
          const firstLine = text.split(/\r?\n/)[0]?.slice(0, 140) || text.slice(0, 140);
          const isCspEval = /unsafe-eval|Refused to evaluate|Content Security Policy/i.test(text);
          note.textContent = isCspEval
            ? `角色卡脚本被沙箱安全策略拦截（${firstLine}）。该卡依赖前端模板编译，请升级至最新整包（v0.4.12+）或暂时关闭 HTML 渲染查看纯文本。`
            : `角色卡脚本报错（${firstLine}）；若界面空白可关闭 HTML 渲染查看纯文本。`;
        }
      }
      return;
    }
    if (m.type === 'toast') {
      const detail = m as { level?: unknown; message?: unknown };
      const text = typeof detail.message === 'string' ? detail.message.trim() : '';
      if (text) {
        const level = detail.level === 'success' ? 'success' : detail.level === 'error' ? 'error' : 'info';
        showToast(text.slice(0, 160), level);
      }
      return;
    }
    if (m.type === 'collapse') {
      const card = entry.frame.closest<HTMLElement>('[data-kd-resource="1"]');
      if (card) setCardCollapsed(card, true);
      return;
    }
    if (m.type === 'render-empty') {
      // [RENDER:BEFORE]/[RENDER:AFTER] 条件未命中产出空串时直接隐藏容器，不留白框
      const card = entry.frame.closest<HTMLElement>('[data-kd-resource="1"]');
      if (card) card.style.display = 'none';
      return;
    }
    if (m.type === 'height') {
      // 整页卡是自然高度的长页,固定 520px 会截断;按文档上报的高度自适应。
      // 宽屏态由 CSS flex 撑满,不受这里的 inline height 影响(裁剪在 32~4000 之外的异常值)。
      // 下限取 32:收起的折叠面板(如思维链折叠条)内容仅一行标题,确保能完整缩回。
      const h = Number((m as { height?: unknown }).height);
      if (Number.isFinite(h) && h >= 32) {
        const card = entry.frame.closest<HTMLElement>('[data-kd-resource="1"]');
        if (card && card.style.display === 'none') card.style.display = '';
        const clamped = Math.min(Math.round(h), 4000);
        if (entry.frame.dataset.kdContentHeight !== String(clamped)) {
          entry.frame.dataset.kdContentHeight = String(clamped);
          entry.frame.style.height = `${clamped}px`;
        }
      }
    }
  }

  /**
   * TavernHelper RPC 桥:沙箱 iframe 内作者脚本(吸血鬼卡等)调 TavernHelper.generate
   * 生成开场白/总结;iframe 无 token,经宿主转发 /api/chat/generate-raw(一次性非流式)。
   * 作者页参数形态:{user_input, injects:[{role,content,position}], overrides:{chat_history:{prompts}}}
   * —— 组装为扁平 messages:chat_history.prompts + in_chat injects + user_input。
   */
  /** 资源卡片扫描与接线:新出现的 iframe 注册条目并预拉取作者页(幂等,kdWired 闩锁) */
  async function hydrate(): Promise<void> {
    if (!opts.scrollArea.value) return;
    // 清理已从 DOM 移除的框架条目(消息删除/虚拟滚动卸载),防 map 泄漏
    for (const [win, entry] of resourceFrames) {
      if (!entry.frame.isConnected) {
        opts.runtimeHub?.unregisterFrame('kedai-resource-frame-v1', entry.nonce);
        resourceFrames.delete(win);
      }
    }
    const owner = context;
    const frames = opts.scrollArea.value.querySelectorAll<HTMLIFrameElement>('iframe[data-kd-resource-frame="1"]');
    if (frames.length > 0 && !tavernRpcInst) {
      await getTavernRpc();
    }
    if (owner !== context) return;
    for (const frame of frames) {
      if (frame.dataset.kdWired) continue;
      const card = frame.closest('[data-kd-resource="1"]') as HTMLElement | null;
      const nonce = card?.dataset.kdResourceNonce;
      if (!card || !nonce) continue;
      // 整页脚本卡(角色卡正则脚本产出的完整文档):无 URL,正文由渲染期登记;
      // 远程资源卡:有 data-kd-resource-url,需过域名白名单再预拉取。
      const inlineNonce = card.dataset.kdInlineNonce;
      let url: string;
      if (inlineNonce) {
        url = `inline:${inlineNonce}`;
      } else {
        const rawUrl = card.dataset.kdResourceUrl;
        if (!rawUrl) continue;
        url = decodeURIComponent(rawUrl);
        // FE-5 A:未确认的域名不注册框架、不预拉取(只在卡片内就地确认,见 showResourceDomainConfirm)
        if (!isResourceDomainAllowed(url)) {
          showResourceDomainConfirm(frame, url);
          continue;
        }
        // 同一域名可能有多张卡同时等待。每张通过授权检查后再恢复显示。
        if (card.dataset.kdDomainPending) {
          delete card.dataset.kdDomainPending;
          const note = card.querySelector<HTMLElement>('.sv-resource-card-note');
          if (note) note.textContent = DEFAULT_RESOURCE_NOTE;
        }
      }
      const win = frame.contentWindow;
      if (!win) {
        // iframe 宿主文档尚未加载完成(contentWindow 为 null):延迟重试,
        // 不依赖 load 事件(load 可能先于监听触发或 lazy 加载延后,导致永不被投递)。
        // 每 300ms 重试,最多 50 次(15s);期间 kdWired 未标记,超时后放弃(卡片留有"新窗口打开"兜底)。
        const retry = (attempt: number): void => {
          if (frame.dataset.kdWired || !frame.isConnected) return;
          if (frame.contentWindow) {
            void hydrate();
          } else if (attempt < 50) {
            setTimeout(() => retry(attempt + 1), 300);
          }
        };
        setTimeout(() => retry(1), 300);
        continue;
      }
      frame.dataset.kdWired = '1';
      const entry: ResourceEntry = {
        isCurrent: () => context === owner && frame.isConnected && resourceFrames.get(win) === entry,
        url,
        nonce,
        frame,
        inlineNonce,
        booted: false,
        attempts: 0,
        repairs: 0,
        callStamps: [],
        callCount: 0,
      };
      resourceFrames.set(win, entry);
      const ready = earlyReady.get(win) === nonce;
      earlyReady.delete(win);
      // 预拉取作者页面 HTML(与模板加载并行;失败不缓存,boot 分支会退避重试)。
      // 整页脚本卡不需要网络,正文在渲染期已登记:
      // 若 ready 消息早于 hydrate 到达而被丢弃,内联卡不能傻等 12s(表现为持久白屏),
      // 改为 120ms / 700ms / 2500ms 阶梯兜底投递(宿主文档 booted 闩锁保证幂等无害)。
      if (!inlineNonce) {
        if (ready) void bootResourceFrame(entry);
        else void fetchResourceHtml(url).catch(() => undefined);
        setTimeout(() => {
          if (!entry.booted && frame.isConnected) void bootResourceFrame(entry);
        }, 12000);
      } else {
        for (const delay of [120, 700, 2500]) {
          setTimeout(() => {
            if (!entry.booted && frame.isConnected) void bootResourceFrame(entry);
          }, delay);
        }
      }
    }
  }

  /** 收起/展开整张角色卡界面卡片(零全局 CSS 改动:直接切换 iframe 与说明区显示态) */
  function setCardCollapsed(card: HTMLElement, collapsed: boolean): void {
    card.dataset.kdCollapsed = collapsed ? '1' : '';
    if (collapsed && card.dataset.kdWide === '1') {
      card.dataset.kdWide = '';
      const wideBtn = card.querySelector<HTMLElement>('[data-kd-resource-wide="1"]');
      if (wideBtn) wideBtn.textContent = '宽屏';
    }
    const frame = card.querySelector<HTMLElement>('[data-kd-resource-frame="1"]');
    const note = card.querySelector<HTMLElement>('.sv-resource-card-note');
    if (frame) frame.style.display = collapsed ? 'none' : '';
    if (note) note.style.display = collapsed ? 'none' : '';
    const btn = card.querySelector<HTMLElement>('[data-kd-resource-collapse="1"]');
    if (btn) {
      btn.textContent = collapsed ? '展开' : '收起';
      btn.setAttribute('aria-expanded', collapsed ? 'false' : 'true');
    }
  }

  /**
   * 资源卡片宽屏与收起/展开点击委托(挂在消息画布,v-html 重渲染不丢)。
   */
  function onWideClick(e: MouseEvent): void {
    const target = e.target as HTMLElement;
    const collapseBtn = target.closest<HTMLElement>('[data-kd-resource-collapse="1"]');
    if (collapseBtn && opts.scrollArea.value?.contains(collapseBtn)) {
      const card = collapseBtn.closest<HTMLElement>('[data-kd-resource="1"]');
      if (!card) return;
      setCardCollapsed(card, card.dataset.kdCollapsed !== '1');
      return;
    }
    const btn = target.closest<HTMLElement>('[data-kd-resource-wide="1"]');
    if (!btn || !opts.scrollArea.value?.contains(btn)) return;
    const card = btn.closest<HTMLElement>('[data-kd-resource="1"]');
    if (!card) return;
    if (card.dataset.kdCollapsed === '1') setCardCollapsed(card, false);
    const wide = card.dataset.kdWide !== '1';
    card.dataset.kdWide = wide ? '1' : '';
    btn.textContent = wide ? '退出宽屏' : '宽屏';
  }

  let resizeTimer: ReturnType<typeof setTimeout> | null = null;

  /** 向单个已 boot 的资源框架推送宿主视口高度(驱动 --TH-viewport-height) */
  function sendViewportHeight(entry: ResourceEntry): void {
    if (!entry.booted || !entry.frame.isConnected) return;
    const win = entry.frame.contentWindow;
    if (!win) return;
    const height = Math.round(typeof window !== 'undefined' ? window.innerHeight || 0 : 0);
    if (height <= 0) return;
    try {
      win.postMessage(
        {
          channel: 'kedai-resource-frame-v1',
          nonce: entry.nonce,
          type: 'viewport',
          height,
        },
        '*',
      );
    } catch {
      /* 跨源帧不可投递时静默忽略 */
    }
  }

  /** 向所有仍挂载在 DOM 上的资源框架广播最新宿主视口高度 */
  function broadcastViewportHeight(): void {
    for (const [win, entry] of resourceFrames) {
      if (!entry.frame.isConnected) {
        resourceFrames.delete(win);
        continue;
      }
      sendViewportHeight(entry);
    }
  }

  function onWindowResize(): void {
    if (resizeTimer !== null) clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      resizeTimer = null;
      broadcastViewportHeight();
    }, 100);
  }

  // 宽屏按钮点击委托与宿主视口 resize 广播:挂载时绑定,卸载自动移除
  onMounted(() => {
    opts.scrollArea.value?.addEventListener('click', onWideClick);
    window.addEventListener('resize', onWindowResize);
  });
  onBeforeUnmount(() => {
    invalidateFrames();
    opts.scrollArea.value?.removeEventListener('click', onWideClick);
    window.removeEventListener('resize', onWindowResize);
    if (resizeTimer !== null) {
      clearTimeout(resizeTimer);
      resizeTimer = null;
    }
  });

  return {
    /** 扫描画布内资源卡片 iframe 并完成接线/投递(重复调用幂等) */
    hydrate,
    /** 常驻 window message 分发(ready / store-sync / tavern-call),由调用方接线 */
    handleMessage,
  };
}

