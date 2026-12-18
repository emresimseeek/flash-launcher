use std::collections::BTreeMap;

use crate::model::{
    AgentApproval, AgentThread, ApprovalDecision, ApprovalPolicy, ApprovalRisk, DriverKind,
    ThreadStatus, ToolSource, WorktreeMode,
};
use crate::presence::{PresenceAttention, compute_presence};

fn sample_thread(
    id: &str,
    status: ThreadStatus,
    unread: bool,
    archived: bool,
    updated_at_ms: i64,
) -> AgentThread {
    AgentThread {
        id: id.to_owned(),
        project_id: "proj-1".to_owned(),
        parent_thread_id: None,
        environment_id: "local".to_owned(),
        remote_thread_id: None,
        remote_run_id: None,
        wake_parent: false,
        role: String::new(),
        title: format!("SECRET_TITLE_{id}_/Users/private/path"),
        status,
        driver: DriverKind::Native,
        model: "model-x".to_owned(),
        interaction_mode: crate::sparks_types::InteractionMode::Default,
        reasoning_effort: crate::sparks_types::ReasoningEffort::Medium,
        worktree_mode: WorktreeMode::Isolated,
        approval_policy: ApprovalPolicy::WorkspaceAuto,
        worktree_path: Some("/Users/private/worktree".to_owned()),
        branch_name: Some("flash-agent/test".to_owned()),
        base_commit: None,
        driver_sessions: BTreeMap::new(),
        linked_pr_url: None,
        pr_watch_enabled: false,
        pr_last_state_json: None,
        unread,
        pinned: false,
        archived,
        created_at_ms: 1,
        updated_at_ms,
    }
}

fn sample_approval(
    id: &str,
    thread_id: &str,
    decision: ApprovalDecision,
    created_at_ms: i64,
) -> AgentApproval {
    AgentApproval {
        id: id.to_owned(),
        run_id: "run-1".to_owned(),
        thread_id: thread_id.to_owned(),
        call_id: "call-1".to_owned(),
        tool_name: "shell_exec".to_owned(),
        source: ToolSource::Builtin,
        risk: ApprovalRisk::ShellExec,
        summary: "SECRET_COMMAND /Users/private/file".to_owned(),
        arguments_json: "{\"secret\":\"abc\"}".to_owned(),
        can_allow_thread: true,
        decision,
        created_at_ms,
        resolved_at_ms: None,
    }
}

#[test]
fn idle_when_empty_or_only_read_and_archived() {
    let empty = compute_presence(&[], &[]);
    assert_eq!(empty.attention, PresenceAttention::Idle);
    assert_eq!(empty.primary_thread_id, None);
    assert_eq!(empty.pill_title, "Agents idle");

    let threads = vec![
        sample_thread("t1", ThreadStatus::Completed, false, false, 10),
        sample_thread("t2", ThreadStatus::Failed, true, true, 20), // archived
        sample_thread("t3", ThreadStatus::Running, false, true, 30), // archived
    ];
    let summary = compute_presence(&threads, &[]);
    assert_eq!(summary.attention, PresenceAttention::Idle);
    assert_eq!(summary.running_count, 0);
    assert_eq!(summary.failed_unread_count, 0);
    assert_eq!(summary.completed_unread_count, 0);
}

#[test]
fn priority_order_is_needs_approval_failed_running_completed_idle() {
    assert!(PresenceAttention::NeedsApproval > PresenceAttention::FailedUnread);
    assert!(PresenceAttention::FailedUnread > PresenceAttention::Running);
    assert!(PresenceAttention::Running > PresenceAttention::CompletedUnread);
    assert!(PresenceAttention::CompletedUnread > PresenceAttention::Idle);

    let completed = sample_thread("t-done", ThreadStatus::Completed, true, false, 100);
    let running = sample_thread("t-run", ThreadStatus::Running, false, false, 200);
    let failed = sample_thread("t-fail", ThreadStatus::Failed, true, false, 300);
    let waiting = sample_thread("t-wait", ThreadStatus::WaitingApproval, false, false, 400);
    let approval_old = sample_approval("ap-1", "t-wait", ApprovalDecision::Pending, 50);
    let approval_new = sample_approval("ap-2", "t-run", ApprovalDecision::Pending, 60);
    let approval_resolved = sample_approval("ap-3", "t-done", ApprovalDecision::AllowOnce, 10);

    // 1. CompletedUnread only
    let s1 = compute_presence(std::slice::from_ref(&completed), &[]);
    assert_eq!(s1.attention, PresenceAttention::CompletedUnread);
    assert_eq!(s1.completed_unread_count, 1);
    assert_eq!(s1.primary_thread_id.as_deref(), Some("t-done"));

    // 2. Running beats CompletedUnread
    let s2 = compute_presence(&[completed.clone(), running.clone()], &[]);
    assert_eq!(s2.attention, PresenceAttention::Running);
    assert_eq!(s2.running_count, 1);
    assert_eq!(s2.completed_unread_count, 1);
    assert_eq!(s2.primary_thread_id.as_deref(), Some("t-run"));

    // 3. FailedUnread beats Running
    let s3 = compute_presence(&[completed.clone(), running.clone(), failed.clone()], &[]);
    assert_eq!(s3.attention, PresenceAttention::FailedUnread);
    assert_eq!(s3.failed_unread_count, 1);
    assert_eq!(s3.running_count, 1);
    assert_eq!(s3.primary_thread_id.as_deref(), Some("t-fail"));

    // 4. NeedsApproval beats FailedUnread, FIFO oldest pending surfaced first
    let s4 = compute_presence(
        &[completed, running, failed, waiting],
        &[approval_new, approval_resolved, approval_old],
    );
    assert_eq!(s4.attention, PresenceAttention::NeedsApproval);
    assert_eq!(s4.pending_approval_count, 2);
    assert_eq!(s4.primary_thread_id.as_deref(), Some("t-wait"));
    assert_eq!(
        s4.pending_approval.as_ref().map(|p| p.approval_id.as_str()),
        Some("ap-1")
    );

    // Pill strings never leak thread titles, paths, or secret arguments
    for summary in [&s1, &s2, &s3, &s4] {
        assert!(!summary.pill_title.contains("SECRET"));
        assert!(!summary.pill_subtitle.contains("SECRET"));
        assert!(!summary.pill_title.contains("/Users/"));
        assert!(!summary.pill_subtitle.contains("/Users/"));
    }
}
