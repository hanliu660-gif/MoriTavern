use super::PendingAuthorizationDecision::{AllowOnce, Deny};
use super::*;

#[test]
fn only_read_only_story_tools_are_implicit() {
    let mgr = ToolPermissionManager::in_memory();
    let ctx = ToolContext::default();
    for tool in [
        "read",
        "get_state",
        "calculator",
        "censor_text",
        "role",
        "memory_read",
        "revise_passage",
    ] {
        assert!(mgr.decide(tool, &ctx).allowed, "{tool}");
    }
    for tool in [
        "generate_image",
        "update_variables",
        "memory_write",
        "apply_patch",
        "worldbook_update",
    ] {
        let result = mgr.decide(tool, &ctx);
        assert!(!result.allowed);
        assert_eq!(result.code.as_deref(), Some("step_confirm"));
    }
    for name in ["unknown", "bash", "fs_write", "screenshot"] {
        assert_eq!(
            mgr.decide(name, &ctx).code.as_deref(),
            Some("tool_policy_denied")
        );
    }
}

#[tokio::test]
async fn bound_to_exact_call_and_never_grants_future_access() {
    let manager = ToolPermissionManager::in_memory();
    let answer = manager.begin_wait("run", "call", "s", "memory_write");
    for params in [
        ("other", "call", "s", "memory_write"),
        ("run", "other", "s", "memory_write"),
        ("run", "call", "elsewhere", "memory_write"),
        ("run", "call", "s", "apply_patch"),
    ] {
        assert!(manager
            .resolve_wait(params.0, params.1, params.2, params.3, AllowOnce)
            .is_err());
    }
    manager
        .resolve_wait("run", "call", "s", "memory_write", AllowOnce)
        .unwrap();
    assert_eq!(answer.await.unwrap(), AllowOnce);
    assert!(manager
        .resolve_wait("run", "call", "s", "memory_write", AllowOnce)
        .is_err());
    assert!(
        !manager
            .decide("memory_write", &ToolContext::default())
            .allowed
    );
}

#[tokio::test]
async fn cancel_disconnect_and_reject_cannot_grant_access() {
    let manager = ToolPermissionManager::in_memory();
    let pending = manager.begin_wait("r", "c", "s", "memory_write");
    let other = manager.begin_wait("q", "c", "t", "memory_write");
    manager.cancel_session("s");
    assert!(pending.await.is_err());
    assert!(manager
        .resolve_wait("r", "c", "s", "memory_write", AllowOnce)
        .is_err());
    manager
        .resolve_wait("q", "c", "t", "memory_write", Deny)
        .unwrap();
    assert_eq!(other.await.unwrap(), Deny);
    let dropped = manager.begin_wait("r", "d", "s", "apply_patch");
    drop(dropped);
    assert!(manager
        .resolve_wait("r", "d", "s", "apply_patch", AllowOnce)
        .is_err());
    let closed = manager.begin_wait("r", "e", "s", "apply_patch");
    manager.cancel_wait("r", "e");
    assert!(closed.await.is_err());
}
