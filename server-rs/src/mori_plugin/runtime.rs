//! 每次独立的 QuickJS。没有模块加载、原生函数、文件系统、浏览器或旧卡桥。
//! 只把 JSON 快照交给桥，再将一次性结果交回 Rust 验证。
use super::*;
use rquickjs::{Context, Ctx, Function, Runtime, Value as JsValue};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

static SLOTS: Semaphore = Semaphore::const_new(2);
const BUDGET: Duration = Duration::from_millis(200);
const ASYNC: &str = "main.js 含异步操作，插件只接受同步返回。";
const TIMEOUT: &str = "main.js 执行超过 200 毫秒，已中止。";
const BRIDGE: &str = include_str!("bridge.js");

fn fault(ctx: &Ctx<'_>, syntax: bool) -> Failure {
    // 异常可能包含私人内容。只映射固定错误标识，绝不复制脚本的 message 或 stack。
    let exception = ctx.catch();
    if syntax {
        // 此处的错误来自函数构造器，尚未执行插件。仅取 QuickJS 生成的行号，
        // 省去函数构造器的两行包装和入口前的一行严格模式指令。
        let line = exception.as_object().and_then(|e| {
            e.get::<_, u32>("lineNumber").ok().or_else(|| {
                let locations = e.get::<_, String>("stack").ok()?;
                locations.lines().find_map(|s| {
                    let frame = s.trim().strip_prefix("at ")?;
                    frame.split(':').nth(1)?.parse::<u32>().ok()
                })
            })
        });
        return if let Some(n) = line {
            bad(format!(
                "main.js 约第 {} 行语法无效，请检查函数体。",
                n.saturating_sub(3).max(1)
            ))
        } else {
            bad("main.js 语法无效或超出编译限制。")
        };
    }
    let code = exception
        .as_object()
        .and_then(|e| e.get::<_, String>("code").ok());
    match code.as_deref() {
        Some("PERMISSION") => forbid("main.js 尝试调用未获准的插件能力。"),
        Some("LIMIT") => bad("main.js 操作超出插件限额。"),
        Some("CONTEXT") => bad("main.js 请求的上下文不可用。"),
        Some("ASYNC") => bad(ASYNC),
        Some("UNSUPPORTED") => bad("main.js 使用了不支持的操作。"),
        Some("INVALID") => bad("main.js 调用参数无效。"),
        _ => bad("main.js 执行失败，请检查代码、内存和调用深度。"),
    }
}

fn evaluate(main: &str, input: Option<&[u8]>) -> Result<Value> {
    let _slot = SLOTS.try_acquire().map_err(|_| busy())?;
    let started = Instant::now();
    let runtime = Runtime::new().map_err(|_| bad("无法初始化插件运行时。"))?;
    runtime.set_memory_limit(32 * MIB);
    runtime.set_max_stack_size(512 * KIB);
    runtime.set_interrupt_handler(Some(Box::new(move || started.elapsed() >= BUDGET)));
    let used_promise = Arc::new(AtomicBool::new(false));
    let observed = used_promise.clone();
    runtime.set_promise_hook(Some(Box::new(move |_, _, _, _| {
        observed.store(true, Ordering::Relaxed);
    })));
    let context = Context::full(&runtime).map_err(|_| bad("无法创建插件沙箱。"))?;
    let result = context.with(|ctx| -> Result<Value> {
        let constructor: Function = ctx
            .globals()
            .get("Function")
            .map_err(|_| bad("无法取得函数构造器。"))?;
        // 构造器单独接收参数名和函数正文。禁止把源码拼入桥或把输入拼入 JS。
        let body = ["\"use strict\";\n", main].concat();
        let install: Function = constructor
            .call(("mori", body))
            .map_err(|_| fault(&ctx, true))?;
        let Some(bytes) = input else {
            return Ok(Value::Null);
        };
        let factory: Function = ctx.eval(BRIDGE).map_err(|_| bad("插件接口未能加载。"))?;
        let value = ctx
            .json_parse(bytes)
            .map_err(|_| bad("插件输入无法转换为普通 JSON。"))?;
        let reply: JsValue = factory
            .call((value, install))
            .map_err(|_| fault(&ctx, false))?;
        require(!reply.is_promise(), ASYNC)?;
        require(
            reply.is_object() && !reply.is_function() && !reply.is_array(),
            "插件必须返回普通 JSON 对象。",
        )?;
        let encoded = ctx
            .json_stringify(reply)
            .ok()
            .flatten()
            .and_then(|s| s.to_string().ok())
            .ok_or_else(|| bad("插件结果无法序列化为 JSON。"))?;
        if encoded.len() > 256 * KIB {
            return Err(quota("插件结果超过 256 KiB。"));
        }
        parse_unique(encoded.as_bytes()).map_err(|_| bad("插件结果无法读取。"))
    });
    if started.elapsed() >= BUDGET {
        return Err(bad(TIMEOUT));
    }
    if used_promise.load(Ordering::Relaxed) || runtime.is_job_pending() {
        return Err(bad(ASYNC));
    }
    result
}
pub(super) fn check_syntax(main: &str) -> Result<()> {
    evaluate(main, None).map(|_| ())
}

pub(super) struct Input {
    bytes: Vec<u8>,
    event: String,
}
pub(super) fn prepare(
    pkg: &package::Package,
    request: &Value,
    settings: &Value,
    storage: &Value,
    preview: bool,
) -> Result<Input> {
    let mf = &pkg.mf;
    let context = policy::context(mf, &request["context"])?;
    let event = policy::event(mf, &request["event"])?.to_owned();
    // 即使本版本没有相应权限，也不能接受错误形态、超量或保留键。
    object(settings)?;
    policy::storage(storage)?;
    let empty = json!({});
    let storage = if capability(mf, "storage") {
        storage
    } else {
        &empty
    };
    let settings = if capability(mf, "settings") {
        settings
    } else {
        &empty
    };
    manifest::check_settings(mf, settings)?;
    let input = json!({"manifest":mf,"hostVersion":HOST,"preview":preview,"event":request["event"],
        "context":context,"storage":storage,"settings":settings});
    let bytes = serde_json::to_vec(&input).map_err(|_| bad("插件输入无效。"))?;
    Ok(Input { bytes, event })
}

pub(super) fn execute(pkg: &package::Package, input: Input, revision: &str) -> Result<Value> {
    let started = Instant::now();
    let mut reply = evaluate(pkg.main()?, Some(&input.bytes))?;
    policy::reply(&pkg.mf, &input.event, &reply)?;
    reply["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
    reply["revision"] = json!(revision);
    Ok(reply)
}
pub(super) fn run(
    pkg: &package::Package,
    request: &Value,
    settings: &Value,
    storage: &Value,
    revision: &str,
    preview: bool,
) -> Result<Value> {
    let input = prepare(pkg, request, settings, storage, preview)?;
    execute(pkg, input, revision)
}
