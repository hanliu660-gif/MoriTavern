use super::*;
use crate::models::ownership::WriteOwnership;
use crate::models::types::ExecScope;
use crate::utils::test_support::TempDataDir;

struct Fixture {
    deps: Arc<ToolDeps>,
    ws: PathBuf,
    scope: Arc<ExecScope>,
    _guard: TempDataDir,
    /// 工作区父目录守卫:必须随夹具存活,且排在 deps 之后析构(先释放 SQLite 句柄再删临时目录)
    _ws_dir: TempDataDir,
}

fn fixture(tag: &str) -> Fixture {
    let (guard, deps) = ToolDeps::dummy_for_test();
    // 台账 task_file_changes.task_id 是 tasks(id) 外键:夹具先种一条任务行——
    // 否则记账被 FK 拒绝(record 只 warn 不报错),changes() 恒空、断言无从成立
    {
        let conn = deps.db.write();
        conn.execute(
            "INSERT INTO tasks (id, title, created_at, updated_at) VALUES ('t1', '补丁夹具任务', '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )
        .unwrap();
    }
    let dir = TempDataDir::new(&format!("fspatch-{tag}"));
    let ws = dir.join("ws");
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(
        ws.join("src/main.rs"),
        "fn main() {\n    println!(\"hi\");\n}\n",
    )
    .unwrap();
    std::fs::write(ws.join("README.md"), "hello\nworld\n").unwrap();
    let scope = {
        let ws_str = ws.to_string_lossy().into_owned();
        crate::tools::workspace_guard::scope_for_task(Some(&ws_str))
            .unwrap()
            .unwrap()
    };
    Fixture {
        _guard: guard,
        _ws_dir: dir,
        deps: Arc::new(deps),
        ws,
        scope,
    }
}

impl Fixture {
    fn ctx(&self) -> ToolContext {
        ToolContext {
            session_id: "task:t1".into(),
            character_id: String::new(),
            agent_depth: 0,
            scope: Some(self.scope.clone()),
            budget: None,
        }
    }

    fn ctx_with_scope(&self, scope: Arc<ExecScope>) -> ToolContext {
        ToolContext {
            session_id: "task:t1".into(),
            character_id: String::new(),
            agent_depth: 0,
            scope: Some(scope),
            budget: None,
        }
    }

    fn registry(&self) -> ToolRegistry {
        let reg = ToolRegistry::new();
        super::super::agent_tools_fs::register_fs_tools(&reg, self.deps.clone());
        reg
    }

    async fn call(&self, name: &str, args: serde_json::Value) -> Result<String, String> {
        let decision = crate::tools::permissions::PermissionDecision {
            allowed: true,
            risk: crate::tools::permissions::ToolRisk::Dangerous,
            reason: "测试放行".into(),
            code: None,
        };
        self.registry()
            .execute_with_decision(name, &args.to_string(), self.ctx(), &decision)
            .await
    }

    async fn call_with_scope(
        &self,
        name: &str,
        args: serde_json::Value,
        scope: Arc<ExecScope>,
    ) -> Result<String, String> {
        let decision = crate::tools::permissions::PermissionDecision {
            allowed: true,
            risk: crate::tools::permissions::ToolRisk::Dangerous,
            reason: "测试放行".into(),
            code: None,
        };
        self.registry()
            .execute_with_decision(
                name,
                &args.to_string(),
                self.ctx_with_scope(scope),
                &decision,
            )
            .await
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.ws.join(path)).unwrap()
    }

    fn changes(&self) -> Vec<crate::models::types::TaskFileChangeRecord> {
        crate::services::task_change_service::list(&self.deps.db, "t1")
    }
}

/// TMR-4:fs_patch 在落盘前统一认领整批目标;跨主补丁整条拒绝、文件保持原样。
#[tokio::test]
async fn patch_respects_write_ownership_before_any_write() {
    let f = fixture("ownership");
    let ownership = Arc::new(WriteOwnership::new(vec![
        ("主 Agent-1".to_string(), "parts/a.js".to_string()),
        ("主 Agent-2".to_string(), "parts/b.js".to_string()),
    ]));
    let s1 = f.scope.with_write_ownership(
        ownership.clone(),
        "主 Agent-1".into(),
        vec!["parts/a.js".into()],
    );
    let s2 = f.scope.with_write_ownership(
        ownership.clone(),
        "主 Agent-2".into(),
        vec!["parts/b.js".into()],
    );

    // 主 2 写自己的文件 → 成功
    f.call_with_scope(
        "fs_patch",
        json!({ "patch": "*** Add File: parts/b.js\n+export const b = 1;\n" }),
        s2.clone(),
    )
    .await
    .unwrap();

    // 主 2 写主 1 声明的文件 → 整条拒绝,文件不落盘
    let err = f
        .call_with_scope(
            "fs_patch",
            json!({ "patch": "*** Add File: parts/a.js\n+export const a = 1;\n" }),
            s2.clone(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("文件所有权冲突"), "{err}");
    assert!(
        !f.ws.join("parts/a.js").exists(),
        "被拒绝的补丁不得创建任何文件"
    );

    // 未声明文件由主 2 首写认领;主 1 先读后改仍被所有权拒绝
    f.call_with_scope(
        "fs_patch",
        json!({ "patch": "*** Add File: shared.js\n+export const s = 1;\n" }),
        s2,
    )
    .await
    .unwrap();
    f.call_with_scope("fs_read", json!({ "path": "shared.js" }), s1.clone())
        .await
        .unwrap();
    let err = f
        .call_with_scope(
            "fs_patch",
            json!({ "patch": "*** Update File: shared.js\n@@\n-export const s = 1;\n+export const s = 2;\n" }),
            s1,
        )
        .await
        .unwrap_err();
    assert!(
        err.contains("文件所有权冲突") && err.contains("主 Agent-2"),
        "首写者认领后另一主不得改动: {err}"
    );
    assert_eq!(f.read("shared.js"), "export const s = 1;\n");
}

/// 一条补丁同时覆盖 新增 / 修改(多 hunk)/ 删除 / 移动,顺序落盘并全部记账。
#[tokio::test]
async fn applies_add_update_delete_move_in_one_patch() {
    let f = fixture("multi");
    // 修改前先读(先读后写纪律)
    f.call("fs_read", json!({ "path": "src/main.rs" }))
        .await
        .unwrap();
    f.call("fs_read", json!({ "path": "README.md" }))
        .await
        .unwrap();

    let patch = "\
*** Begin Patch
*** Add File: src/new.rs
+pub fn a() -> i32 { 1 }
*** Update File: src/main.rs
@@
 fn main() {
-    println!(\"hi\");
+    println!(\"hello\");
 }
*** Update File: README.md
*** Move to: docs/README.md
@@
-hello
+hello, kedai
 world
*** Delete File: src/main.rs
*** End Patch";
    let out = f
        .call("fs_patch", json!({ "patch": patch }))
        .await
        .expect("补丁应成功");
    assert!(out.contains("新增 src/new.rs"), "{out}");
    assert!(out.contains("修改 src/main.rs(1 处)"), "{out}");
    assert!(
        out.contains("移动 README.md → docs/README.md(1 处修改)"),
        "{out}"
    );
    assert!(out.contains("删除 src/main.rs"), "{out}");

    // 盘上状态:新增存在、main.rs 已删、README 已搬并改
    assert_eq!(f.read("src/new.rs"), "pub fn a() -> i32 { 1 }\n");
    assert!(!f.ws.join("src/main.rs").exists(), "move 后应删除旧路径");
    assert!(!f.ws.join("README.md").exists());
    assert_eq!(f.read("docs/README.md"), "hello, kedai\nworld\n");

    // 台账:全部记账(source=tool),回滚有源
    let ops: Vec<(String, String)> = f
        .changes()
        .into_iter()
        .map(|c| (c.path.clone(), c.op.clone()))
        .collect();
    for want in [
        ("src/new.rs", "create"),
        ("src/main.rs", "modify"),
        ("README.md", "delete"),
        ("docs/README.md", "create"),
        ("src/main.rs", "delete"),
    ] {
        assert!(
            ops.iter().any(|(p, o)| p == want.0 && o == want.1),
            "台账应含 {want:?};实际:{ops:?}"
        );
    }
}

/// 任一修改块不唯一/未匹配 → **整条补丁不落盘**,问题一次报全。
#[tokio::test]
async fn any_problem_rejects_whole_patch() {
    let f = fixture("reject");
    f.call("fs_read", json!({ "path": "src/main.rs" }))
        .await
        .unwrap();
    let before = f.read("src/main.rs");

    let patch = "\
*** Add File: ok.txt
+fine
*** Update File: src/main.rs
@@
-不存在的旧内容
+替换
";
    let err = f
        .call("fs_patch", json!({ "patch": patch }))
        .await
        .unwrap_err();
    assert!(err.contains("补丁未应用"), "{err}");
    assert!(err.contains("修改 src/main.rs"), "{err}");
    // 整条拒绝:新增文件也不得出现
    assert!(!f.ws.join("ok.txt").exists(), "整条拒绝时不得落盘任何文件");
    assert_eq!(f.read("src/main.rs"), before);
    assert!(f.changes().is_empty(), "拒绝路径不应产生台账");
}

/// 先读后写:未读过的文件不许改/删;读过之后放行。
#[tokio::test]
async fn update_requires_read_first() {
    let f = fixture("read");
    let patch = "\
*** Update File: src/main.rs
@@
 fn main() {
-    println!(\"hi\");
+    println!(\"hi2\");
 }
";
    let err = f
        .call("fs_patch", json!({ "patch": patch }))
        .await
        .unwrap_err();
    assert!(err.contains("防盲写"), "应提示先读后写:{err}");

    f.call("fs_read", json!({ "path": "src/main.rs" }))
        .await
        .unwrap();
    let ok = f
        .call("fs_patch", json!({ "patch": patch }))
        .await
        .expect("读过之后应成功");
    assert!(ok.contains("修改 src/main.rs"), "{ok}");
}

/// 越界路径(../)、二进制、不唯一上下文:都按问题清单拒绝,不落盘。
#[tokio::test]
async fn rejects_escape_binary_and_ambiguous() {
    let f = fixture("guard");
    let escape = "\
*** Add File: ../evil.txt
+x
";
    let err = f
        .call("fs_patch", json!({ "patch": escape }))
        .await
        .unwrap_err();
    assert!(err.contains("补丁未应用"), "{err}");

    std::fs::write(f.ws.join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
    f.call("fs_read", json!({ "path": "src/main.rs" }))
        .await
        .unwrap();
    let binary = "\
*** Delete File: bin.dat
";
    let err = f
        .call("fs_patch", json!({ "patch": binary }))
        .await
        .unwrap_err();
    assert!(err.contains("二进制"), "{err}");

    // 不唯一:同一段出现两次
    std::fs::write(f.ws.join("dup.txt"), "x\ny\nx\ny\n").unwrap();
    f.call("fs_read", json!({ "path": "dup.txt" }))
        .await
        .unwrap();
    let ambiguous = "\
*** Update File: dup.txt
@@
-x
+y
";
    let err = f
        .call("fs_patch", json!({ "patch": ambiguous }))
        .await
        .unwrap_err();
    assert!(err.contains("不唯一"), "{err}");
    assert_eq!(f.read("dup.txt"), "x\ny\nx\ny\n", "拒绝后原文不动");
}

/// CRLF 文件:匹配归一、重写保持 CRLF;新增文件用 LF。
#[tokio::test]
async fn preserves_crlf_of_existing_file() {
    let f = fixture("crlf");
    std::fs::write(f.ws.join("win.txt"), "a\r\nb\r\n").unwrap();
    f.call("fs_read", json!({ "path": "win.txt" }))
        .await
        .unwrap();
    let patch = "\
*** Update File: win.txt
@@
-a
+A
";
    f.call("fs_patch", json!({ "patch": patch })).await.unwrap();
    assert_eq!(f.read("win.txt"), "A\r\nb\r\n", "CRLF 应保持");

    let add = "\
*** Add File: lf.txt
+n
";
    f.call("fs_patch", json!({ "patch": add })).await.unwrap();
    assert_eq!(f.read("lf.txt"), "n\n");
}

/// 解析器:错误行号与提示;Move 位置约束;End 之后有内容报错。
#[test]
fn parser_reports_line_level_errors() {
    let e = parse_patch("*** Unknown: x\n").unwrap_err();
    assert!(e.contains("第 1 行"), "{e}");

    let e = parse_patch("*** Update File: a\n*** Move to: b\n@@\n-x\n+y\n*** Move to: c\n")
        .unwrap_err();
    assert!(e.contains("Move to"), "{e}");

    let e = parse_patch("*** Add File: a\n+x\n*** End Patch\nnope\n").unwrap_err();
    assert!(e.contains("End Patch"), "{e}");

    let e = parse_patch("*** Update File: a\n\n").unwrap_err();
    assert!(e.contains("空行"), "{e}");
}

/// 上限:操作数超限与空补丁都明确报错。
#[tokio::test]
async fn caps_and_empty_patch() {
    let f = fixture("caps");
    let err = f
        .call("fs_patch", json!({ "patch": "   " }))
        .await
        .unwrap_err();
    assert!(err.contains("不能为空"), "{err}");

    let mut big = String::new();
    for i in 0..40 {
        big.push_str(&format!("*** Add File: f{i}.txt\n+x\n"));
    }
    let err = f
        .call("fs_patch", json!({ "patch": big }))
        .await
        .unwrap_err();
    assert!(err.contains("操作数过多"), "{err}");
}

/// 锚点:取补丁目标路径(至多 3 个、去重);非 fs_patch 返回 None。
#[test]
fn anchor_extracts_target_paths() {
    let args = json!({ "patch": "*** Begin Patch\n*** Add File: src/a.rs\n+x\n*** Update File: src/b.rs\n*** Move to: src/c.rs\n@@\n-a\n+b\n*** Update File: src/b.rs\n@@\n-x\n+y\n*** Delete File: src/d.rs\n*** End Patch" }).to_string();
    let a = patch_anchor("fs_patch", &args).expect("应取到锚点");
    assert_eq!(a, "src/a.rs, src/b.rs, src/c.rs");
    assert!(patch_anchor("fs_edit", &args).is_none());
    assert!(patch_anchor("fs_patch", "not json").is_none());
}
