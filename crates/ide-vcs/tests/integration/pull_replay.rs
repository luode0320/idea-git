use crate::git_workflows::Fixture;
use ide_vcs::PullReplayBlocker;

fn snapshot(fx: &Fixture) -> (String, String, String) {
    (
        fx.git(&["rev-parse", "HEAD"]),
        fx.git(&["for-each-ref", "--format=%(refname) %(objectname)", "refs/"]),
        fx.git(&["status", "--porcelain"]),
    )
}

#[test]
fn pull_replay_preflight_reports_divergence_without_writing() {
    let (fx, bare) = Fixture::with_origin();
    fx.write("local-a.txt", "a\n");
    fx.commit_all("local a");
    fx.write("local-b.txt", "b\n");
    fx.commit_all("local b");
    fx.push_from_other(&bare, "remote.txt", "remote\n");
    fx.git(&["fetch", "-q", "origin"]);
    let before = snapshot(&fx);
    let inspection = fx.repo().inspect_pull_replay().unwrap();
    assert_eq!(inspection.branch.as_deref(), Some("main"));
    assert_eq!(inspection.upstream.as_deref(), Some("origin/main"));
    assert_eq!(inspection.ahead, 2);
    assert_eq!(inspection.behind, 1);
    assert_eq!(inspection.local_commits.len(), 2);
    assert_eq!(
        inspection.local_commits.iter().map(|commit| commit.subject.as_str()).collect::<Vec<_>>(),
        ["local a", "local b"]
    );
    assert!(inspection.blockers.is_empty(), "{:?}", inspection.blockers);
    assert_eq!(snapshot(&fx), before);
}

#[test]
fn pull_replay_preflight_handles_up_to_date_and_fast_forward() {
    let (fx, bare) = Fixture::with_origin();
    let up_to_date = fx.repo().inspect_pull_replay().unwrap();
    assert_eq!((up_to_date.ahead, up_to_date.behind), (0, 0));
    assert!(up_to_date.local_commits.is_empty());

    fx.push_from_other(&bare, "remote.txt", "remote\n");
    fx.git(&["fetch", "-q", "origin"]);
    let fast_forward = fx.repo().inspect_pull_replay().unwrap();
    assert_eq!((fast_forward.ahead, fast_forward.behind), (0, 1));
    assert_eq!(fast_forward.upstream_commits, 1);
    assert!(fast_forward.local_commits.is_empty());
    assert!(fast_forward.blockers.is_empty(), "{:?}", fast_forward.blockers);
}

#[test]
fn pull_replay_preflight_blocks_detached_head_and_missing_upstream() {
    let (fx, _bare) = Fixture::with_origin();
    fx.write("detached.txt", "d\n");
    let detached = fx.commit_all("detached commit");
    fx.git(&["switch", "-q", "--detach", &detached]);
    let inspection = fx.repo().inspect_pull_replay().unwrap();
    assert!(inspection.blockers.contains(&PullReplayBlocker::DetachedHead));
    assert!(inspection.branch.is_none());

    fx.git(&["switch", "-q", "main"]);
    fx.git(&["branch", "--unset-upstream"]);
    let no_upstream = fx.repo().inspect_pull_replay().unwrap();
    assert_eq!(no_upstream.blockers, [PullReplayBlocker::NoUpstream]);
    assert!(no_upstream.upstream.is_none());
}

#[test]
fn pull_replay_preflight_blocks_merge_commit_in_local_range() {
    let (fx, bare) = Fixture::with_origin();
    fx.git(&["switch", "-q", "-c", "topic"]);
    fx.write("topic.txt", "t\n");
    fx.commit_all("topic");
    fx.git(&["switch", "-q", "main"]);
    fx.write("main.txt", "m\n");
    fx.commit_all("main");
    fx.git(&["merge", "-q", "--no-edit", "topic"]);
    fx.push_from_other(&bare, "remote.txt", "remote\n");
    let inspection = fx.repo().inspect_pull_replay().unwrap();
    let merge = fx.git(&["rev-parse", "HEAD"]);
    assert!(inspection.blockers.contains(&PullReplayBlocker::MergeCommit { commits: vec![merge] }));
    assert_eq!(inspection.local_commits.len(), 3);
}

#[test]
fn pull_replay_preflight_blocks_untracked_files_overwritten_by_upstream() {
    let (fx, bare) = Fixture::with_origin();
    fx.write("local.txt", "l\n");
    fx.commit_all("local");
    fx.push_from_other(&bare, "remote.txt", "remote\n");
    fx.git(&["fetch", "-q", "origin"]);
    fx.write("remote.txt", "untracked local copy\n");
    let inspection = fx.repo().inspect_pull_replay().unwrap();
    assert_eq!(inspection.blockers, [PullReplayBlocker::UntrackedFiles { paths: vec!["remote.txt".to_owned()] }]);
}

#[test]
fn pull_replay_preflight_blocks_pending_operations_and_saved_state() {
    let (fx, bare) = Fixture::with_origin();
    fx.write("local.txt", "l\n");
    fx.commit_all("local");
    fx.push_from_other(&bare, "remote.txt", "remote\n");
    std::fs::write(fx.path(".git/gitidea-pull-replay.json"), "{}").unwrap();
    let inspection = fx.repo().inspect_pull_replay().unwrap();
    assert!(inspection.blockers.contains(&PullReplayBlocker::ReplayBackupPending));
    std::fs::remove_file(fx.path(".git/gitidea-pull-replay.json")).unwrap();

    fx.write("a.txt", "conflict local\n");
    fx.git(&["commit", "-am", "conflict local"]);
    fx.git(&["checkout", "-q", "HEAD~1"]);
    fx.write("a.txt", "conflict other\n");
    fx.commit_all("conflict other");
    let merged = std::process::Command::new("git")
        .current_dir(fx.path(""))
        .args(["merge", "--no-edit", "main"])
        .status()
        .unwrap();
    assert!(!merged.success(), "merge must stop on a conflict");
    let operation = fx.repo().inspect_pull_replay().unwrap();
    assert!(
        operation.blockers.iter().any(|blocker| matches!(blocker, PullReplayBlocker::OperationInProgress { .. })),
        "{operation:?}"
    );
}

#[test]
fn pull_replay_preflight_ignores_ignored_and_unrelated_untracked_files() {
    let (fx, bare) = Fixture::with_origin();
    fx.write("local.txt", "l\n");
    fx.commit_all("local");
    fx.write(".gitignore", "ignored.txt\n");
    fx.commit_all("ignore rule");
    fx.push_from_other(&bare, "remote.txt", "remote\n");
    fx.write("ignored.txt", "i\n");
    fx.write("unrelated.txt", "u\n");
    let inspection = fx.repo().inspect_pull_replay().unwrap();
    assert!(inspection.blockers.is_empty(), "{:?}", inspection.blockers);
}
