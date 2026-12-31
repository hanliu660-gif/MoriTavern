// 静态资源与自包含文档:bootstrap / 头像 / iframe 宿主文档 / SPA 回退 / 内嵌 dist
// (自 api/mod.rs 迁入,纯代码移动,行为不变)
use crate::api::app_state::AppState;
use crate::api::{err_with_code, ErrorCode};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;
use std::sync::{Arc, OnceLock};

pub(crate) async fn bootstrap(State(state): State<Arc<AppState>>) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(axum::body::Body::from(
            json!({ "token": state.config.api_token }).to_string(),
        ))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// GET /api/avatars/{file}:从 DATA_DIR/avatars 读取
pub(crate) async fn avatar_file(
    State(state): State<Arc<AppState>>,
    Path(file): Path<String>,
) -> Response {
    // 防目录穿越
    let safe: String = file
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    if safe != file {
        // 目录穿越拒绝:此前是错误体 + 200(假成功),改为真实 404 + code
        return err_with_code(ErrorCode::NotFound, "Not Found", StatusCode::NOT_FOUND);
    }
    let path = state.config.data_dir.join("avatars").join(&file);
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            // 头像真实字节嗅探优先:上传的头像一律存为 .png(历史行为),但 JSON 卡可能
            // 携带 JPEG/WebP 头像,扩展名猜测会给出错误 Content-Type,nosniff 下无法显示
            let mime = crate::utils::image_sniff::sniff_image_mime(&bytes)
                .unwrap_or_else(|| guess_mime(&file));
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::NOT_FOUND.into_response())
        }
        // 头像不存在:同为错误体 + 200 的历史出口,改为真实 404 + code
        Err(_) => err_with_code(ErrorCode::NotFound, "Not Found", StatusCode::NOT_FOUND),
    }
}

/// GET /api/images/{file}:从 DATA_DIR/images 读取(聊天贴图与工具图像;视觉能力包 D2)。
/// 文件名白名单 + 魔数嗅探,与头像路由同一安全模型;该路由在 security.rs 白名单豁免
/// token(`<img src>` 无法携带 Authorization 头,理由与头像同)。
pub(crate) async fn image_file(
    State(state): State<Arc<AppState>>,
    Path(file): Path<String>,
) -> Response {
    let Some(path) = state.images.file_path(&file) else {
        // 目录穿越/非法文件名拒绝:与头像路由同口径,真实 404 + code
        return err_with_code(ErrorCode::NotFound, "Not Found", StatusCode::NOT_FOUND);
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mime = crate::utils::image_sniff::sniff_image_mime(&bytes)
                .unwrap_or_else(|| guess_mime(&file));
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::NOT_FOUND.into_response())
        }
        Err(_) => err_with_code(ErrorCode::NotFound, "Not Found", StatusCode::NOT_FOUND),
    }
}

/// GET /sandbox.html — 角色卡脚本沙箱 bootstrap 文档。
///
/// 本身不含业务逻辑:只监听 postMessage({type:'boot', script}),把脚本体作为内联
/// `<script>` 注入自身执行。之所以需要独立文档而不用 srcdoc:srcdoc iframe 会继承
/// 父页面的 CSP,而全站 CSP 是 `script-src 'self'`(无 'unsafe-inline'),内联脚本
/// 会被直接拒绝;用 src 加载的文档则按自身响应头的 CSP 计算(见 security::sandbox_headers)。
/// 动态注入 `<script>` 走的是 script-src,不需要 'unsafe-eval'。
/// 离线前端运行时（内联注入 /sandbox.html、/resource-frame.html 与 /render-frame.html，
/// 对齐酒馆原生全局环境：真实 jQuery 3.7.1 + Lodash 4.17.21 + Vue 3 + js-yaml/YAML，零外网依赖且不放宽 CSP）。
struct FrameText {
    len: usize,
    data: &'static [u8],
}

impl FrameText {
    fn read(&self) -> Option<String> {
        String::from_utf8(mori_embed::unpack(self.data, self.len)?).ok()
    }
}

include!(concat!(env!("OUT_DIR"), "/frames.rs"));

// 三类宿主共用同一段离线脚本。首次打开时组装一次，避免每个请求都复制两次运行时。
fn vendor_tag() -> Option<&'static str> {
    static TAG: OnceLock<Option<String>> = OnceLock::new();
    TAG.get_or_init(|| {
        let jquery = JQUERY.read()?;
        let lodash = LODASH.read()?;
        let vue = VUE.read()?;
        let yaml = YAML.read()?;
        Some(format!(
        "<script>globalThis.__VUE_PROD_DEVTOOLS__=false;globalThis.__VUE_OPTIONS_API__=true;globalThis.__VUE_PROD_HYDRATION_MISMATCH_DETAILS__=false;</script>\n\
         <script>{jquery}</script>\n\
         <script>{lodash}\nif(window._&&!window.lodash)window.lodash=window._;</script>\n\
         <script>{vue}</script>\n\
         <script>{yaml}\nif(window.jsyaml&&!window.YAML){{var __kdYaml=window.jsyaml;window.YAML={{parse:function(s,opts){{return __kdYaml.load(s,opts);}},stringify:function(v,opts){{return __kdYaml.dump(v,opts);}},load:__kdYaml.load,dump:__kdYaml.dump,loadAll:__kdYaml.loadAll,parseDocument:function(s,opts){{return {{toJS:function(){{return __kdYaml.load(s,opts);}},toJSON:function(){{return __kdYaml.load(s,opts);}}}};}}}};}}</script>\n\
         <script>"
    ))
    })
    .as_deref()
}

fn inject_vendor_vue(template: &str) -> Option<String> {
    if let Some(pos) = template.find("<script>") {
        let tag = vendor_tag()?;
        let mut out = String::with_capacity(template.len() + tag.len());
        out.push_str(&template[..pos]);
        out.push_str(tag);
        out.push_str(&template[pos + "<script>".len()..]);
        Some(out)
    } else {
        Some(template.to_string())
    }
}

// 只缓存被使用的原始模板。完整文档按请求组装，避免常驻三份相同运行时。
fn frame_response(template: Option<&str>) -> Response {
    let Some(body) = template.and_then(inject_vendor_vue) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(
            header::CACHE_CONTROL,
            "no-store, no-cache, must-revalidate, max-age=0",
        )
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub(crate) async fn sandbox_document() -> Response {
    static TEMPLATE: OnceLock<Option<String>> = OnceLock::new();
    frame_response(TEMPLATE.get_or_init(|| SANDBOX.read()).as_deref())
}

/// GET /resource-frame.html — 角色卡远程资源界面宿主文档。
///
/// srcdoc/blob iframe 会继承父页面 CSP(script-src 'self'),作者页面(Vite 打包的
/// 内联 module script)无法执行;本独立文档用 src 加载,按自身宽松 CSP
/// (见 security::resource_frame_headers)计算,允许作者页面的脚本/样式/图片/网络,
/// 但不与宿主共享 origin(iframe 无 allow-same-origin),拿不到宿主
/// DOM/localStorage/token。宿主经后端代理抓取作者页面 HTML 后 postMessage 投递,
/// 本页用 DOM 重建(appendChild)触发脚本执行(document.write 会丢失 module script)。
pub(crate) async fn resource_frame_document() -> Response {
    static TEMPLATE: OnceLock<Option<String>> = OnceLock::new();
    frame_response(TEMPLATE.get_or_init(|| RESOURCE.read()).as_deref())
}

/// GET /render-frame.html — 消息渲染面板宿主文档(TH-render 等价物)。
///
/// 消息正文中约定式识别的 HTML 代码块(含 `<html`/`<head`/`<body` 标记)渲染为
/// 面板 iframe,本文档用 src 加载(不继承父页面 CSP,见 security::render_frame_headers),
/// 宿主经 postMessage 投递面板 HTML,本页 appendChild 注入执行。面板脚本运行在
/// 无 same-origin 的沙箱 iframe 里,断掉一切网络出口,与宿主完全隔离;面板内
/// parent.postMessage 上报高度(kd-panel-resize)与事件(kd-panel-event)。
pub(crate) async fn render_frame_document() -> Response {
    static TEMPLATE: OnceLock<Option<String>> = OnceLock::new();
    frame_response(TEMPLATE.get_or_init(|| RENDER.read()).as_deref())
}

/// SPA 回退:先匹配实际静态文件,未命中时 GET 非 /api/ 返回 index.html;否则 404 {"error":"Not Found"}
pub(crate) async fn spa_fallback(
    State(state): State<Arc<AppState>>,
    req: axum::extract::Request,
) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();

    if method == axum::http::Method::GET && !path.starts_with("/api/") {
        // 静态 URL 只接受普通路径段；Windows 前缀与点段不能进入磁盘拼接。
        if !valid_static_relative_path(path.trim_start_matches('/')) {
            return err_with_code(ErrorCode::NotFound, "Not Found", StatusCode::NOT_FOUND);
        }
        let rel: String = path
            .split('/')
            .filter(|seg| !seg.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        let rel = rel.trim_start_matches('/');
        // 根路径或空路径 → 直接 index.html
        let target = if rel.is_empty() { "index.html" } else { rel };
        // 1) 实际静态文件(磁盘优先,回退内嵌)
        if let Some(bytes) = read_file_or_embedded(&state, target).await {
            let mime = guess_mime(target);
            let cache_control = cache_control_for(target);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::CACHE_CONTROL, cache_control)
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
        // 2) SPA 回退:仅对「路由式路径」返回 index.html。
        //    静态资源(assets/*.js|css、*.ico 等)未命中时必须 404 —— 若也回退成
        //    index.html,浏览器会把 HTML 当 JS 解析,前端表现为「面板加载失败」这类
        //    误导性报错,且懒加载重试永远失败。典型触发:前端重建后 chunk hash 变化,
        //    旧页面/旧缓存仍请求已不存在的旧 chunk。
        //    判定:末段含 '.' 视为资源请求(本应用为单页 hash 路由,无带点的路径)。
        let last_seg = rel.rsplit('/').next().unwrap_or("");
        let looks_like_asset = rel.starts_with("assets/") || last_seg.contains('.');
        if !looks_like_asset {
            if let Some(index) = read_file_or_embedded(&state, "index.html").await {
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                    .header(
                        header::CACHE_CONTROL,
                        "no-store, no-cache, must-revalidate, max-age=0",
                    )
                    .body(axum::body::Body::from(index))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }
    // 其余一律 404 {"error":"Not Found","code":"NOT_FOUND"}(批次 1 补 code)
    err_with_code(ErrorCode::NotFound, "Not Found", StatusCode::NOT_FOUND)
}

mod library_index;
use library_index::library_index;

async fn read_file_or_embedded(state: &AppState, rel: &str) -> Option<Vec<u8>> {
    let bytes = read_static_asset(state, rel).await?;
    if rel == "index.html" {
        #[cfg(target_os = "linux")]
        let bytes = library_index::with_illustrations(
            state.config.web_dist.as_deref(),
            &state.config.data_dir,
            bytes,
        );
        return library_index(&state.config.data_dir, bytes);
    }
    Some(bytes)
}

/// 读取前端资源优先级：
/// 1) 显式 KEDAI_WEB_DIST（开发/调试覆盖）；
/// 2) 已校验且与当前主程序基线一致的前端热补丁（`<data_dir>/web-patches/active/`，1.4 MB 双端通用）；
/// 3) 二进制内嵌的网页资源（按需展开单个文件）。
async fn read_static_asset(state: &AppState, rel: &str) -> Option<Vec<u8>> {
    if !valid_static_relative_path(rel) {
        return None;
    }
    if let Some(web_dist) = &state.config.web_dist {
        if let (Ok(root), Ok(disk)) = (
            tokio::fs::canonicalize(web_dist).await,
            tokio::fs::canonicalize(web_dist.join(rel)).await,
        ) {
            if disk.starts_with(&root) {
                if let Ok(bytes) = tokio::fs::read(&disk).await {
                    return Some(bytes);
                }
            }
        }
    }
    if let Some(patch_dir) =
        crate::services::web_patch_service::active_patch_dir_if_valid(&state.config.data_dir)
    {
        if let (Ok(root), Ok(disk)) = (
            tokio::fs::canonicalize(&patch_dir).await,
            tokio::fs::canonicalize(patch_dir.join(rel)).await,
        ) {
            if disk.starts_with(&root) {
                if let Ok(bytes) = tokio::fs::read(&disk).await {
                    return Some(bytes);
                }
            }
        }
    }
    embedded::get(rel)
}

// 同时拒绝 Windows 盘符、UNC/反斜杠和父目录段；在所有平台上保持同一判据。
fn valid_static_relative_path(rel: &str) -> bool {
    !rel.starts_with('/')
        && !rel.contains(['\\', ':'])
        && !rel.split('/').any(|part| matches!(part, "." | ".."))
}

/// 内嵌 web/dist(经依赖反转由顶层入口注册 `mori-assets`,改前端 0 行重编后端)
mod embedded {
    pub fn get(rel: &str) -> Option<Vec<u8>> {
        crate::assets_get_file(rel)
    }
}

/// 静态资源缓存策略(2026-09-16 性能批次 P-2)。
///
/// 此前除 index.html 外一律 `no-cache, must-revalidate`,连带 content hash 的
/// assets chunk 也不例外。实测每次启动要重新取回约 770KB(index 122K + vue-vendor
/// 85K + vendor 187K + content-rendering 103K + modal-settings 188K + CSS 85K),
/// 带宽走 loopback 不是瓶颈,但**JS 解析与编译每次都要重跑**,是真金白银的启动成本。
///
/// 分三档的依据是「URL 是否含内容指纹」:
///   - `index.html`:恒 `no-store`。它是版本指针,引用的是带 hash 的资源名;
///     index 一旦被缓存,前端重建后仍指向旧 hash,表现为「改了代码重启还是旧界面」
///     (原注释记录的既有踩坑)。不做例外。
///   - `assets/*`(Vite 产物,文件名含 content hash):内容变则文件名变、URL 变,
///     因此可以 `immutable` 长缓存一年——浏览器连条件请求都省掉。这是安全性论证的
///     关键:immutable 的前提不是「内容不变」,而是「同一 URL 必然对应同一内容」,
///     Vite 的 hash 命名恰好保证这一点。
///   - 其余固定名资源(favicon/logo 等):同名文件内容可能被替换,故短 max-age
///     (1 小时)折中——仍然省掉大部分重取,过期后正常重新校验,不会长期拿到旧图。
fn cache_control_for(target: &str) -> &'static str {
    if target == "index.html" {
        // 版本指针:必须每次向服务端确认,否则前端重建后拿到旧 hash 资源
        return "no-store, no-cache, must-revalidate, max-age=0";
    }
    if target.starts_with("assets/") {
        // 含 content hash,同 URL 必同内容 → immutable 安全且省掉一切重验证
        return "public, max-age=31536000, immutable";
    }
    // 固定名资源:允许短期缓存,过期重新校验(不 immutable)
    "public, max-age=3600"
}

fn guess_mime(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod resource_frame_tests {
    /// 资源界面宿主文档须为沙箱 iframe(无 allow-same-origin)提供 Cache API 兼容层。
    ///
    /// 背景:角色卡作者页面(Vite 打包 SPA,如「干物吸血鬼少女与夜间工作」v2.1)初始化时
    /// 读取 `globalThis.caches` 做资源缓存与更新检查;沙箱 iframe 是 opaque origin,
    /// Cache Storage 被禁用,读取该属性直接抛 SecurityError,作者页面落入「重试」错误态,
    /// 资源界面(下载/协议/角色选择)无法显示。修复:宿主文档注入内存 `__kdCaches` shim,
    /// 并把注入作者脚本中的 `globalThis.caches` 引用替换为 shim(与 localStorage 同款策略)。
    const TEMPLATE: &str = include_str!("resource_frame_template.html");

    #[test]
    fn template_defines_kd_caches_shim() {
        assert!(
            TEMPLATE.contains("__kdCaches"),
            "宿主文档缺少 __kdCaches 内存 shim(Cache API 兼容),沙箱内作者脚本读取 globalThis.caches 会抛 SecurityError"
        );
        // shim 至少支持作者页面用到的 open(),否则界面仍走错误分支
        assert!(
            TEMPLATE.contains("open:") || TEMPLATE.contains("function open"),
            "__kdCaches shim 应暴露 open() 供作者页面缓存/更新检查使用"
        );
    }

    #[test]
    fn template_rewrites_author_caches_access() {
        // \bcaches\b 一条规则同时覆盖裸 caches / window.caches / self.caches / globalThis.caches
        // (__kdCaches 经 var 提升为全局对象属性,四种写法都解析到 shim)
        assert!(
            TEMPLATE.contains(r"\bcaches\b"),
            "宿主文档应包含把 caches 引用(裸/window./self./globalThis.)重写为 __kdCaches 的脚本重写规则(防沙箱 Cache API SecurityError)"
        );
    }

    #[test]
    fn template_nonce_survives_reload() {
        // 作者页面下载完成后 location.reload() 自举:reload 回来的是空宿主文档,
        // nonce 必须跨 reload 存活(window.name 持有;hash 可能被 SPA 路由改写),
        // 且每次文档加载都要发 ready,父页面才能以缓存 HTML + 存储快照重新 boot。
        assert!(
            TEMPLATE.contains("window.name"),
            "宿主文档应把 nonce 存入 window.name 以在 reload 后恢复,否则作者页面自举后永远停在空白模板"
        );
    }

    #[test]
    fn template_syncs_shim_mutations_to_parent() {
        // shim 持久化桥:localStorage/sessionStorage/Cache 变更须经 postMessage(store-sync)
        // 同步到父页面持久化,否则 reload/重启后下载成果丢失,仍回到下载页。
        assert!(
            TEMPLATE.contains("store-sync"),
            "宿主文档 shim 变更应发送 store-sync 消息供父页面持久化(下载→reload→命中缓存→进游戏界面链路)"
        );
        assert!(
            TEMPLATE.contains("__prime"),
            "宿主文档应支持 boot 快照恢复(__prime),否则重新 boot 后作者脚本读不到已下载的缓存"
        );
    }

    #[test]
    fn template_caches_shim_replayable_body() {
        // 作者页面 put 后再次 match 需能重复 arrayBuffer() 读 body;
        // 直接存/返回原 Response 会因 body 已消费走「Cache Missed」分支反复下载(无限循环)。
        assert!(
            TEMPLATE.contains("arrayBuffer()") && TEMPLATE.contains("bodyPromise"),
            "__kdCaches 应把响应体快照为 ArrayBuffer 并在 match 时重建 Response,保证缓存可重复命中,否则作者页面反复重新下载"
        );
    }

    #[test]
    fn template_keeps_existing_storage_shims() {
        assert!(
            TEMPLATE.contains("__kdMemoryStorage"),
            "localStorage shim 不应被移除"
        );
        assert!(
            TEMPLATE.contains("__kdSessionStorage"),
            "sessionStorage shim 不应被移除"
        );
    }

    #[test]
    fn template_installs_tavern_helper_shim() {
        // 酒馆助手式资源页(吸血鬼卡 v2.1)用 window.TavernHelper.getCharData("current").data
        // 的 creator/character_version/creator_notes 推导资源包 AES 口令;
        // kedai 环境没有 TavernHelper 全局,口令为空 → 解密必抛 OperationError,
        // 96MB 下载完成后必然失败回下载页。宿主文档须在注入作者脚本前装好 shim,
        // 数据源是 boot 消息携带的 charData(当前角色卡元数据)。
        assert!(
            TEMPLATE.contains("window.TavernHelper"),
            "宿主文档应安装 window.TavernHelper 兼容 shim,否则作者页推导资源包口令失败、解密必然 OperationError"
        );
        assert!(
            TEMPLATE.contains("getCharData"),
            "TavernHelper shim 应提供 getCharData(作者页推导口令的入口)"
        );
        assert!(
            TEMPLATE.contains("m.charData"),
            "boot 消息应携带 charData(当前角色卡 creator/character_version/creator_notes)"
        );
        assert!(
            TEMPLATE.contains("getVariables") && TEMPLATE.contains("insertOrAssignVariables"),
            "TavernHelper shim 应提供变量读写(作者页设置/剧情变量持久化,经 storage shim 落地)"
        );
        // 吸血鬼卡 v2.1 完整 API 面:世界书(开场消息/设定来源)+ generate(开场白生成)
        // + 预设/事件安全空值;缺任一项作者页落入「文本为空喵」等错误态
        assert!(
            TEMPLATE.contains("getCharWorldbookNames") && TEMPLATE.contains("getWorldbook"),
            "TavernHelper shim 应提供世界书读接口(作者页开局消息/设定从角色世界书条目读取)"
        );
        assert!(
            TEMPLATE.contains("normalizeEntry") && TEMPLATE.contains("e.comment"),
            "世界书条目应做 name/comment 字段归一化(角色卡原始数据条目名在 comment,作者页按 m.name 查找,缺归一化则开局消息缺失)"
        );
        assert!(
            TEMPLATE.contains("m.worldbook"),
            "boot 消息应携带 worldbook(getCharWorldbookNames 是同步接口,只能随 boot 预发数据)"
        );
        assert!(
            TEMPLATE.contains("tavern-call") && TEMPLATE.contains("tavern-result"),
            "TavernHelper.generate 应经 postMessage RPC 桥(沙箱 iframe 无 token,须宿主转发)"
        );
        assert!(
            TEMPLATE.contains("eventOn"),
            "TavernHelper shim 应提供 eventOn 安全空值(作者页订阅酒馆事件,缺失会崩)"
        );
    }

    #[test]
    fn template_shims_parent_for_wide_mode() {
        // 作者页(吸血鬼卡 v2.1)的宽屏机制读 window.parent.document 往父文档注入
        // 撑满样式(为同源嵌入的酒馆设计);沙箱 iframe 下必抛 SecurityError,作者页
        // alert「宿主不允许访问父页面样式,无法进入宽屏」并停在下载完成页,游戏界面
        // 永不出现。宿主文档须在作者脚本执行前用代理遮蔽 window.parent(document 指向
        // 自身文档,postMessage 转发真实父窗口);消息桥与来源校验改用 REAL_PARENT,
        // 不受遮蔽影响。
        assert!(
            TEMPLATE.contains("var REAL_PARENT = window.parent"),
            "宿主文档应在顶层抓住真实父窗口引用(REAL_PARENT),消息桥不依赖可被替换的 parent"
        );
        assert!(
            TEMPLATE.contains("installParentShim") && TEMPLATE.contains("window.parent = proxy"),
            "宿主文档应安装 window.parent 代理([Replaceable] 属性赋值遮蔽),否则作者页宽屏机制抛 SecurityError 卡在下载完成页"
        );
        assert!(
            TEMPLATE.contains("event.source !== REAL_PARENT"),
            "message 来源校验应使用 REAL_PARENT,否则代理遮蔽后宿主 boot 消息被拒收"
        );
    }

    #[test]
    fn template_shims_raf_for_occluded_oopif() {
        // 沙箱 iframe(无 allow-same-origin)在站点隔离下是独立进程;宿主窗口被
        // 遮挡/最小化或宿主 WebView 面板非激活时,rAF 会被无限期停发(实测窗口前台
        // 但面板非激活时 23 秒才触发一次)。作者页(吸血鬼卡 v2.1)的下载进度、解密
        // 分片、「进入游戏」初始化动画全挂在 rAF 上,表现为点击后撒花定格、游戏界面
        // 永不出现。模板须把 rAF 映射到 setTimeout(遮挡下仅降频不停摆)。
        assert!(
            TEMPLATE.contains("window.requestAnimationFrame = function (cb)"),
            "宿主文档应为作者页安装 rAF→setTimeout 兜底,否则宿主 WebView 不可见时初始化卡死"
        );
        assert!(
            TEMPLATE.contains("window.cancelAnimationFrame = function (id)"),
            "cancelAnimationFrame 应一并映射到 clearTimeout,避免作者页取消动画失效"
        );
        // 宿主宽屏切换改变 iframe 尺寸时,作者页不一定收到 resize(实测切换后舞台
        // 按旧尺寸渲染缩在角落,需额外尺寸扰动才重排)。模板须轮询补发 resize。
        assert!(
            TEMPLATE.contains("__kdLastW")
                && TEMPLATE.contains("dispatchEvent(new Event('resize'))"),
            "宿主文档应轮询 innerWidth/innerHeight 并补发 resize,否则宽屏切换后作者页不重排"
        );
    }

    #[test]
    fn template_provides_real_preset_store() {
        // 吸血鬼卡 v2.1 实测:作者页经 getPreset('in_use') 读流式开关(空值 → 误判流式
        // 未关闭)、经 replacePreset 注入「防掉格式」提示词(空桩 → 注入永远失败,
        // 模型回复不带 JSON 变量块 → 丢格式 + 变量不更新)。模板必须提供真实预设 store
        // (内存 storage 经 store-sync 持久化),并把启用提示词并入 generate 请求。
        assert!(
            TEMPLATE.contains("kedai.tavern-preset.v1"),
            "模板应提供预设持久化键(kedai.tavern-preset.v1)"
        );
        assert!(
            TEMPLATE.contains("window.getPreset = getPresetImpl")
                && TEMPLATE.contains("window.replacePreset = replacePresetImpl"),
            "模板应把 getPreset/replacePreset 装为全局函数(作者页先查全局再查 TavernHelper)"
        );
        assert!(
            TEMPLATE.contains("__preset_prompts"),
            "generate 应并入预设启用的提示词(__preset_prompts),否则注入的提示永不生效"
        );
        assert!(
            TEMPLATE.contains("should_stream: false"),
            "默认预设应声明非流式(should_stream:false),作者页流式检测才不误报"
        );
    }

    #[test]
    fn template_bridges_resize_iframe_and_attaches_body_watchers_after_boot() {
        assert!(
            TEMPLATE.contains("msg.type === 'resizeIframe'"),
            "宿主文档 parent shim 应桥接酒馆标准 resizeIframe 消息到 kdPost(type:'height')"
        );
        assert!(
            TEMPLATE.contains("attachBodyHeightWatchers"),
            "宿主文档应在 boot 重建 document.body 后再挂载 ResizeObserver 与 <details> toggle 捕获监听"
        );
        assert!(
            TEMPLATE.contains("addEventListener('toggle'"),
            "宿主文档应捕获 <details> toggle 事件以便展开/收起立即回弹高度"
        );
    }

    #[test]
    fn templates_isolate_parent_document_and_guard_mutation_observer_storms() {
        // 实卡回归(V1.0.png「大淫淫于世」):状态栏脚本监听 window.parent.document.documentElement
        // 的 data-ag-style 属性并在回调中无条件对自身 document.documentElement.setAttribute。
        // 若 parent.document 直接代理回 iframe 自身 document,两者指向同一 <html> 节点,
        // WHATWG 规范下每次 setAttribute 都会排入微任务导致无限自激死循环、拖死整窗。
        const RENDER_TEMPLATE: &str = include_str!("render_frame_template.html");
        for (name, html) in [
            ("resource_frame_template.html", TEMPLATE),
            ("render_frame_template.html", RENDER_TEMPLATE),
        ] {
            assert!(
                html.contains("createHTMLDocument('kedai-host-mirror')"),
                "{name} 必须使用独立离屏 HTMLDocument 作为 window.parent.document 镜像"
            );
            assert!(
                !html.contains("new Proxy(document,"),
                "{name} 不得再把 window.parent.document 直接代理回 iframe 自身的 document"
            );
            assert!(
                html.contains("__kdInstallMutationGuard")
                    && html.contains("observer.takeRecords()")
                    && html.contains("observer.disconnect()"),
                "{name} 必须内置 MutationObserver 微任务风暴熔断器防角色卡自激卡死"
            );
        }
    }

    #[test]
    fn template_fixes_replace_variables_unifies_store_and_rewrites_min_height_vh() {
        assert!(
            !TEMPLATE.contains("window.replaceVariables = updateVars"),
            "window.replaceVariables 不得再误别名为要求回调函数的 updateVars"
        );
        assert!(
            TEMPLATE.contains("function replaceVars(vars, _opts)")
                && TEMPLATE.contains("window.replaceVariables = replaceVars;")
                && TEMPLATE.contains("window.TavernHelper.replaceVariables = replaceVars;")
                && TEMPLATE.contains("window.TavernHelper.getVariables = getVars;")
                && TEMPLATE
                    .contains("window.TavernHelper.insertOrAssignVariables = insertOrAssignVars;"),
            "window.* 与 TavernHelper.* 必须共享同一变量视图与纯对象 replaceVariables 实现"
        );
        assert!(
            TEMPLATE.contains("function __kdRewriteMinHeightVh(content)")
                && TEMPLATE.contains("calc(var(--TH-viewport-height, 100vh) * ")
                && TEMPLATE.contains("rawHtml = __kdRewriteMinHeightVh(rawHtml);"),
            "mountHtmlDocument 必须改写 min-height: Nvh → calc(var(--TH-viewport-height, 100vh) * N / 100)"
        );
        assert!(
            TEMPLATE.contains("d.type === 'viewport' && typeof d.height === 'number'")
                && TEMPLATE
                    .contains("document.documentElement.style.setProperty('--TH-viewport-height'"),
            "必须监听 viewport 消息并更新 --TH-viewport-height CSS 变量"
        );
    }

    #[test]
    fn offline_documents_match_sources_and_reject_corrupt_data() {
        use super::{
            frame_response, FrameText, JQUERY, LODASH, RENDER, RESOURCE, SANDBOX, VUE, YAML,
        };
        for (file, src) in [
            (JQUERY, include_str!("vendor_jquery.min.js")),
            (LODASH, include_str!("vendor_lodash.min.js")),
            (VUE, include_str!("vendor_vue.global.prod.js")),
            (YAML, include_str!("vendor_yaml.min.js")),
            (SANDBOX, include_str!("sandbox_template.html")),
            (RESOURCE, TEMPLATE),
            (RENDER, include_str!("render_frame_template.html")),
        ] {
            assert_eq!(file.read().as_deref(), Some(src));
        }
        let broken = FrameText {
            len: 100,
            data: b"broken",
        };
        let invalid = broken.read();
        assert!(invalid.is_none());
        assert_eq!(frame_response(invalid.as_deref()).status(), 500);
    }

    #[test]
    fn vendor_injection_adds_vue_flags_and_offline_yaml_across_all_three_templates() {
        use super::inject_vendor_vue;
        const SANDBOX: &str = include_str!("sandbox_template.html");
        const RENDER: &str = include_str!("render_frame_template.html");
        for (name, tpl) in [
            ("sandbox_template.html", SANDBOX),
            ("resource_frame_template.html", TEMPLATE),
            ("render_frame_template.html", RENDER),
        ] {
            let out = inject_vendor_vue(tpl).expect("离线脚本须能还原");
            let flags_pos = out
                .find("globalThis.__VUE_PROD_DEVTOOLS__=false;globalThis.__VUE_OPTIONS_API__=true;globalThis.__VUE_PROD_HYDRATION_MISMATCH_DETAILS__=false;")
                .unwrap_or_else(|| panic!("{name} 缺少 Vue/Pinia 编译期标志注入"));
            let vue_pos = out
                .find("Vue")
                .unwrap_or_else(|| panic!("{name} 缺少 Vue 离线运行时"));
            assert!(
                flags_pos < vue_pos,
                "{name} Vue 编译期标志必须位于 Vue 运行时脚本之前"
            );
            assert!(
                out.contains("e.jsyaml={}") && out.contains("window.YAML="),
                "{name} 必须注入离线 js-yaml 并挂载 JSR 兼容 window.YAML"
            );
            for method in [
                "parse:function",
                "stringify:function",
                "load:__kdYaml.load",
                "dump:__kdYaml.dump",
                "parseDocument:function",
                "toJS:function",
            ] {
                assert!(out.contains(method), "{name} window.YAML 缺少 {method}");
            }
        }
    }

    #[test]
    fn both_templates_wire_compat_script_runtime_snapshot_and_host_push_hooks() {
        const RENDER_TEMPLATE: &str = include_str!("render_frame_template.html");
        for (name, html) in [
            ("resource_frame_template.html", TEMPLATE),
            ("render_frame_template.html", RENDER_TEMPLATE),
        ] {
            assert!(
                html.contains("window.__KD_RUNTIME_SNAPSHOT__ = m.runtimeSnapshot"),
                "{name} 必须在 boot 时写入 window.__KD_RUNTIME_SNAPSHOT__"
            );
            assert!(
                html.contains("typeof m.compatScript === 'string' && m.compatScript"),
                "{name} 必须在 boot 时执行 m.compatScript"
            );
            let snap_pos = html
                .find("window.__KD_RUNTIME_SNAPSHOT__ = m.runtimeSnapshot")
                .unwrap();
            let compat_pos = html
                .find("typeof m.compatScript === 'string' && m.compatScript")
                .unwrap();
            assert!(
                snap_pos < compat_pos,
                "{name} 必须先写入 runtimeSnapshot 再执行 compatScript"
            );
            for hook in [
                "m.type === 'sync-delta'",
                "window.__kdOnHostSyncDelta(m.delta)",
                "m.type === 'cross-event'",
                "window.__kdOnHostCrossEvent(m.name, m.args)",
                "m.type === 'global-init'",
                "window.__kdOnHostGlobalInit(m.name, m.value)",
                "m.type === 'tavern-slash-result'",
                "window.__kdOnSlashResult(m)",
                "m.type === 'viewport' && typeof m.height === 'number'",
                "--TH-viewport-height",
                "function __kdRewriteMinHeightVh(content)",
            ] {
                assert!(html.contains(hook), "{name} 缺少宿主推送/视口钩子: {hook}");
            }
        }
    }

    #[test]
    fn render_frame_preserves_module_scripts_and_has_offline_fallback_css_and_resource_frame_has_auto_deps(
    ) {
        const RENDER_TEMPLATE: &str = include_str!("render_frame_template.html");
        assert!(
            !RENDER_TEMPLATE.contains("toLowerCase() !== 'module'"),
            "render_frame_template.html 不得盲目剥离 inline <script type=\"module\">"
        );
        assert!(
            RENDER_TEMPLATE.contains("s.type = 'module'")
                && RENDER_TEMPLATE.contains("__kdRewritePanelImports")
                && RENDER_TEMPLATE.contains("window.__kdImportShim"),
            "render_frame_template.html 应保留 module 类型并把 import 改写为离线 __kdImportShim"
        );
        assert!(
            RENDER_TEMPLATE.contains("__KD_OFFLINE_FALLBACK_CSS")
                && RENDER_TEMPLATE.contains(".fa,.fas,.far,.fab"),
            "render_frame_template.html 应内置离线 FontAwesome/布局兜底样式"
        );
        assert!(
            !RENDER_TEMPLATE.contains("cdnjs.cloudflare.com")
                && !RENDER_TEMPLATE.contains("cdn.tailwindcss.com"),
            "render_frame_template.html 须保持零外网请求(离线 CSP)"
        );
        assert!(
            TEMPLATE.contains("function __kdAutoInjectStyleDeps")
                && TEMPLATE.contains("font-awesome")
                && TEMPLATE.contains("cdn.tailwindcss.com")
                && TEMPLATE.contains("m.autoInjectDeps"),
            "resource_frame_template.html 应提供按需 opt-in FontAwesome/Tailwind 注入辅助"
        );
    }
}

#[cfg(test)]
mod cache_policy_tests {
    use super::cache_control_for;

    /// index.html 必须恒禁缓存:它是「版本指针」——引用的是带 content hash 的
    /// assets 文件名,index 一旦被缓存,前端重建后仍指向旧 hash,表现为
    /// 「改了代码重启还是旧界面」(原注释记录的既有踩坑)。
    #[test]
    fn index_html_is_never_cached() {
        let v = cache_control_for("index.html");
        assert!(v.contains("no-store"), "index.html 应 no-store,实际: {v}");
    }

    /// 带 content hash 的 assets 长缓存 + immutable(2026-09-16 性能批次 P-2):
    /// 内容变则文件名 hash 变,URL 随之改变,因此「一年不校验」不会拿到旧代码;
    /// 此前一律 no-cache,导致每次启动重下重解析约 770KB(实测),纯属浪费。
    #[test]
    fn hashed_assets_are_immutable_long_cached() {
        for p in [
            "assets/index-BJNFYLP3.js",
            "assets/index-CGsDXxxK.css",
            "assets/modal-settings-CndbXzw-.js",
            "assets/archivo-black-latin-400-normal-BTVu2TQR.woff2",
        ] {
            let v = cache_control_for(p);
            assert!(v.contains("max-age=31536000"), "{p} 应长缓存,实际: {v}");
            assert!(v.contains("immutable"), "{p} 应 immutable,实际: {v}");
        }
    }

    /// 无 hash 的固定名资源(favicon/logo)不能 immutable:同名文件内容可能变,
    /// 故给较短 max-age(仍允许缓存,避免每次启动重取),过期即重新校验。
    #[test]
    fn unhashed_root_assets_use_short_cache() {
        for p in ["favicon.ico", "favicon.png", "logo.png"] {
            let v = cache_control_for(p);
            assert!(v.contains("max-age=3600"), "{p} 应短缓存,实际: {v}");
            assert!(
                !v.contains("immutable"),
                "{p} 无 hash,不可 immutable(内容可能同名更新): {v}"
            );
        }
    }

    /// 未知/无扩展名路径保守处理:不长缓存(默认分支不能误开 immutable)。
    #[test]
    fn unknown_paths_fall_back_to_revalidate() {
        let v = cache_control_for("some-route");
        assert!(!v.contains("immutable"), "未知路径不得 immutable,实际: {v}");
    }

    /// 真实产物对拍:从内嵌 web/dist 里取实际存在的 assets 文件断言策略,
    /// 避免用硬编码 hash 自说自话(Vite 每次重建都会换名,硬编码必然过期)。
    #[test]
    fn real_embedded_assets_hit_immutable_branch() {
        let Some(asset) = mori_assets::first_asset_path() else {
            // web/dist 未构建时(dist 被 .gitignore,全新克隆可能为空)跳过:
            // 这不是策略回归,构建流程本身要求先产 dist(见 build.ps1)。
            return;
        };
        let v = cache_control_for(&asset);
        assert!(
            v.contains("immutable"),
            "真实产物 {asset} 应命中 immutable 分支,实际: {v}"
        );
    }
}

#[cfg(test)]
mod avatar_mime_tests {
    // 嗅探实现在 utils::image_sniff(2026-10-02 视觉能力包 D2 收敛;本测试保留
    // 头像场景的判别性,验证「字节优先于扩展名」这一历史行为)
    use crate::utils::image_sniff::sniff_image_mime;

    #[test]
    fn sniffs_real_format_over_extension() {
        // 历史行为:头像一律存 .png,但字节可能是 JPEG/WebP —— 服务端按魔数纠正
        assert_eq!(
            sniff_image_mime(&[0x89, 0x50, 0x4E, 0x47, 0x0D]),
            Some("image/png")
        );
        assert_eq!(
            sniff_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("image/jpeg")
        );
        assert_eq!(sniff_image_mime(b"GIF89a.."), Some("image/gif"));
        assert_eq!(
            sniff_image_mime(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(sniff_image_mime(b"BMxxxx"), Some("image/bmp"));
        assert_eq!(sniff_image_mime(b"{\"json\":true}"), None);
        assert_eq!(sniff_image_mime(b""), None);
    }
}

#[cfg(test)]
mod audit_regressions {
    use super::*;
    use crate::utils::test_support::TempDataDir;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn audit_static_disk_boundary_and_normal_assets() {
        let data = TempDataDir::new("audit-static-data");
        let root = TempDataDir::new("audit-static-root");
        let mut cfg = crate::config::test_config();
        cfg.data_dir = data.path().to_path_buf();
        cfg.web_dist = Some(root.path().to_path_buf());
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("index.html"), "磁盘首页").unwrap();
        std::fs::write(root.join("assets/app-test.js"), "磁盘脚本").unwrap();
        let state = AppState::new(cfg).unwrap();
        for (path, expected) in [
            ("/", "磁盘首页"),
            ("/tasks", "磁盘首页"),
            ("/assets/app-test.js", "磁盘脚本"),
        ] {
            let req = axum::http::Request::builder()
                .uri(path)
                .body(axum::body::Body::empty())
                .unwrap();
            let response = spa_fallback(State(state.clone()), req).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.into_body().collect().await.unwrap().to_bytes(),
                expected.as_bytes()
            );
        }
        for path in [
            "/C:/private",
            "/C:private",
            "/assets/../private",
            "/assets/./private",
            "/assets/missing.js",
        ] {
            let req = axum::http::Request::builder()
                .uri(path)
                .body(axum::body::Body::empty())
                .unwrap();
            assert_eq!(
                spa_fallback(State(state.clone()), req).await.status(),
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
        for rel in [
            "C:/private",
            "C:private",
            r"C:\private",
            r"\\server\share\private",
            "../private",
            "/private",
        ] {
            assert!(read_file_or_embedded(&state, rel).await.is_none(), "{rel}");
        }
        #[cfg(windows)]
        {
            let secret = data.join("outside.txt");
            std::fs::write(&secret, "根外内容").unwrap();
            let rel = secret.to_string_lossy().replace('\\', "/");
            assert!(read_file_or_embedded(&state, &rel).await.is_none());
        }
        #[cfg(unix)]
        {
            let secret = data.join("outside.txt");
            std::fs::write(&secret, "根外内容").unwrap();
            std::os::unix::fs::symlink(secret, root.join("escaped.txt")).unwrap();
            assert!(read_file_or_embedded(&state, "escaped.txt").await.is_none());
        }
    }
}
