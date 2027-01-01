#[cfg(test)]
mod tests {
    use ide_vcs::{PullReplayBlocker, Repo};
    use std::path::Path;
    use std::process::Command;
    use tempfile::TempDir;

    struct Fixture {
        dir: TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let fixture = Self { dir };
            fixture.git(&["init", "-q", "-b", "main"]);
            fixture.git(&["config", "user.name", "Test"]);
            fixture.git(&["config", "user.email", "test@example.invalid"]);
            fixture.git(&["config", "commit.gpgsign", "false"]);
            fixture.git(&["config", "branch.main.remote", "origin"]);
            fixture.git(&["config", "branch.main.merge", "refs/heads/main"]);
            fixture.git(&["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
            fixture.write("file.txt", "original\n");
            fixture.write(".gitignore", "ignored.txt\nignored-dir/\n");
            fixture.git(&["add", "."]);
            fixture.git(&["commit", "-qm", "base"]);
            fixture.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
            fixture
        }

        fn git(&self, args: &[&str]) -> String {
            let out = Command::new("git").current_dir(self.dir.path()).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        }

        fn write(&self, path: &str, content: &str) {
            let path = self.dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }

        fn repo(&self) -> Repo {
            let repo = Repo::discover(self.dir.path()).unwrap().unwrap();
            repo.set_execution_allowed(true);
            repo
        }

        fn set_upstream_to(&self, revision: &str) {
            self.git(&["update-ref", "refs/remotes/origin/main", revision]);
        }
    }

    fn assert_overlap(fixture: &Fixture, expected: &str) {
        let result = fixture.repo().inspect_pull_replay().unwrap();
        assert!(
            result.blockers.iter().any(|blocker| matches!(blocker,
                PullReplayBlocker::UntrackedFiles { paths } if paths.iter().any(|path| path == expected)
            )),
            "{result:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn read_only_git_directory_allows_queries_but_not_staging() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = Fixture::new();
        fixture.write("file.txt", "changed\n");
        let repo = fixture.repo();
        let file = fixture.dir.path().join("file.txt");
        let git_dir = fixture.dir.path().join(".git");
        let marker = git_dir.join("gitidea-pull-replay-active");
        std::fs::write(&marker, "").unwrap();
        assert!(repo.status().is_ok());
        assert!(repo.staged_text(&file, 1024, |_| encoding_rs::UTF_8.into()).unwrap().is_some());
        std::fs::remove_file(marker).unwrap();
        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let status = repo.status();
        let staged = repo.staged_text(&file, 1024, |_| encoding_rs::UTF_8.into());
        let probe = git_dir.join("permission-probe");
        let writable = std::fs::write(&probe, "").is_ok();
        if writable {
            std::fs::remove_file(probe).unwrap();
        }
        let staging = repo.stage(std::slice::from_ref(&file));
        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(status.is_ok(), "status failed: {status:?}");
        assert!(staged.unwrap().is_some());
        if !writable {
            assert!(staging.is_err(), "staging unexpectedly succeeded with a read-only Git directory");
        }
    }

    #[test]
    fn ignored_file_and_directory_conflicts_block() {
        let fixture = Fixture::new();
        fixture.git(&["switch", "-qc", "remote"]);
        fixture.write("ignored.txt", "remote\n");
        fixture.write("ignored-dir/item", "remote\n");
        fixture.git(&["add", "-f", "ignored.txt", "ignored-dir/item"]);
        fixture.git(&["commit", "-qm", "remote"]);
        fixture.set_upstream_to("HEAD");
        fixture.git(&["switch", "-q", "main"]);
        fixture.write("ignored.txt", "local\n");
        fixture.write("ignored-dir/item", "local\n");
        assert_overlap(&fixture, "ignored.txt");
        assert_overlap(&fixture, "ignored-dir");
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("ignored.txt")).unwrap(), "local\n");
    }

    #[test]
    fn committed_deletion_followed_by_untracked_recreation_blocks() {
        let fixture = Fixture::new();
        fixture.git(&["rm", "-q", "file.txt"]);
        fixture.git(&["commit", "-qm", "local deletion"]);
        fixture.write("file.txt", "local untracked\n");
        assert_overlap(&fixture, "file.txt");
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "local untracked\n");
    }

    #[test]
    fn committed_deletion_with_upstream_advance_blocks() {
        let fixture = Fixture::new();
        fixture.git(&["switch", "-qc", "remote"]);
        fixture.write("remote.txt", "remote\n");
        fixture.git(&["add", "remote.txt"]);
        fixture.git(&["commit", "-qm", "remote change"]);
        fixture.set_upstream_to("HEAD");
        fixture.git(&["switch", "-q", "main"]);
        fixture.git(&["rm", "-q", "file.txt"]);
        fixture.git(&["commit", "-qm", "local deletion"]);
        fixture.write("file.txt", "local untracked\n");
        assert_overlap(&fixture, "file.txt");
    }

    #[test]
    fn missing_tracking_reference_blocks() {
        let fixture = Fixture::new();
        fixture.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
        let result = fixture.repo().inspect_pull_replay().unwrap();
        assert!(result.blockers.contains(&PullReplayBlocker::NoUpstream), "{result:?}");
        assert!(result.upstream_tip.is_none());
    }

    #[test]
    fn snapshot_keeps_detached_head_and_missing_upstream_blockers() {
        let fixture = Fixture::new();
        fixture.git(&["switch", "-q", "--detach", "HEAD"]);
        let detached = fixture.repo().pull_replay_snapshot().unwrap();
        assert!(detached.inspection.blockers.contains(&PullReplayBlocker::DetachedHead));
        assert!(detached.remote.is_none() && detached.merge.is_none() && detached.tracking_ref.is_none());
        let cancel = ide_core::CancellationToken::new();
        assert!(
            fixture
                .repo()
                .start_pull_replay_with_action(
                    &detached,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {}
                )
                .is_err()
        );

        fixture.git(&["switch", "-q", "main"]);
        fixture.git(&["branch", "--unset-upstream"]);
        let no_upstream = fixture.repo().pull_replay_snapshot().unwrap();
        assert!(no_upstream.inspection.blockers.contains(&PullReplayBlocker::NoUpstream));
        assert!(no_upstream.remote.is_none() && no_upstream.merge.is_none() && no_upstream.tracking_ref.is_none());
    }

    #[test]
    fn unrelated_histories_fail_closed() {
        let fixture = Fixture::new();
        let tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
        let unrelated = fixture.git(&["commit-tree", &tree, "-m", "unrelated"]);
        fixture.set_upstream_to(&unrelated);
        assert!(fixture.repo().inspect_pull_replay().is_err());
    }

    fn divergent(conflict: bool) -> Fixture {
        let fixture = Fixture::new();
        let remote = fixture.dir.path().join(".git/remote.git");
        fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
        fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
        fixture.git(&["switch", "-qc", "remote-work"]);
        fixture.write(if conflict { "file.txt" } else { "remote.txt" }, "remote\n");
        fixture.git(&["add", "."]);
        fixture.git(&["commit", "-qm", "remote change"]);
        fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
        fixture.git(&["fetch", "-q", "origin"]);
        fixture.git(&["switch", "-q", "main"]);
        fixture.write(if conflict { "file.txt" } else { "local.txt" }, "local\n");
        fixture.git(&["add", "."]);
        fixture.git(&["commit", "-qm", "local one"]);
        fixture.write("second.txt", "second\n");
        fixture.git(&["add", "second.txt"]);
        fixture.git(&["commit", "-qm", "local two"]);
        fixture
    }

    #[test]
    fn replay_success_and_preserves_dirty_changes() {
        let fixture = divergent(false);
        fixture.write("file.txt", "dirty\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let result = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            )
            .unwrap();
        assert!(matches!(result, ide_vcs::PullReplayOutcome::Completed));
        assert_eq!(fixture.git(&["rev-list", "--count", "origin/main..HEAD"]), "2");
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "dirty\n");
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert!(fixture.git(&["for-each-ref", "refs/gitidea/pull-replay/"]).is_empty());
    }

    #[test]
    fn conflict_continue_and_confirmed_abort() {
        for abort in [false, true] {
            let fixture = divergent(true);
            fixture.write("second.txt", "dirty\n");
            let original = fixture.git(&["rev-parse", "HEAD"]);
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let cancel = ide_core::CancellationToken::new();
            let result = repo
                .start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {},
                )
                .unwrap();
            let ide_vcs::PullReplayOutcome::Paused { state, .. } = result else { panic!("expected conflict") };
            assert!(fixture.repo().pull_replay_state().unwrap().is_some());
            assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), original);
            assert!(repo.abort_operation(&cancel, &|_| {}).is_err());
            assert!(repo.abort_pull_replay_confirmed(false, &cancel, &|_| {}).is_err());
            if abort {
                fixture.write("file.txt", "conflict edit\n");
                repo.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
                assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
            } else {
                fixture.write("file.txt", "resolved\n");
                fixture.git(&["add", "file.txt"]);
                assert!(matches!(
                    repo.continue_pull_replay(&cancel, &|_| {}).unwrap(),
                    ide_vcs::PullReplayOutcome::Completed
                ));
                assert_eq!(fixture.git(&["rev-list", "--count", "origin/main..HEAD"]), "2");
            }
            assert_eq!(std::fs::read_to_string(fixture.dir.path().join("second.txt")).unwrap(), "dirty\n");
        }
    }

    #[test]
    fn changed_snapshot_and_cancel_fail_before_mutation() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        fixture.write("extra.txt", "x\n");
        fixture.git(&["add", "extra.txt"]);
        fixture.git(&["commit", "-qm", "extra"]);
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        cancel.cancel();
        let error = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap_err();
        assert_eq!(error.kind, ide_core::error::ErrorKind::Cancelled);
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[test]
    fn cancelled_continue_and_abort_preserve_paused_replay() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let active = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &active,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        fixture.write("file.txt", "resolved\n");
        repo.stage(&[fixture.dir.path().join("file.txt")]).unwrap();
        let before_head = fixture.git(&["rev-parse", "HEAD"]);
        let before_index = std::fs::read(fixture.dir.path().join(".git/index")).unwrap();
        let cancelled = ide_core::CancellationToken::new();
        cancelled.cancel();
        assert_eq!(
            repo.continue_pull_replay(&cancelled, &|_| {}).unwrap_err().kind,
            ide_core::error::ErrorKind::Cancelled
        );
        assert_eq!(
            repo.abort_pull_replay_confirmed(true, &cancelled, &|_| {}).unwrap_err().kind,
            ide_core::error::ErrorKind::Cancelled
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), before_head);
        assert_eq!(std::fs::read(fixture.dir.path().join(".git/index")).unwrap(), before_index);
        assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), snapshot.inspection.local_tip.unwrap());
        assert!(repo.pull_replay_state().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_after_saving_retains_recoverable_changes() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let fixture = divergent(false);
        fixture.write("file.txt", "dirty before cancellation\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let original = snapshot.inspection.local_tip.clone().unwrap();
        let wrapper = fixture.dir.path().join(".git/block-saved-status");
        let entered = fixture.dir.path().join(".git/saved-status-entered");
        let release = fixture.dir.path().join(".git/saved-status-release");
        let state_path = fixture.dir.path().join(".git/gitidea-pull-replay.json");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = status ] && grep -q '\"phase\":\"saved\"' '{0}' 2>/dev/null; then\n touch '{1}'\n while [ ! -f '{2}' ]; do sleep 0.05; done\nfi\nexec git \"$@\"\n", state_path.display(), entered.display(), release.display())).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cancel = ide_core::CancellationToken::new();
        let thread_cancel = cancel.clone();
        let root = fixture.dir.path().to_path_buf();
        let thread = std::thread::spawn(move || {
            let repo = Repo::discover(&root).unwrap().unwrap();
            repo.set_execution_allowed(true);
            repo.set_git_executable(Some(&root.join(".git/block-saved-status")));
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &thread_cancel,
                &|_| {},
            )
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        while !entered.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        let reached = entered.exists();
        cancel.cancel();
        std::fs::write(&release, "go").unwrap();
        let result = thread.join().unwrap();
        assert!(reached, "saved checkpoint was not reached");
        let error = result.unwrap_err();
        assert_eq!(error.kind, ide_core::error::ErrorKind::Cancelled);
        assert!(error.message.contains("saved state retained"));
        let state = repo.pull_replay_state().unwrap().unwrap();
        assert!(matches!(state.phase, ide_vcs::PullReplayPhase::Saved));
        assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), original);
        assert!(fixture.dir.path().join(".git/gitidea-saved-changes").exists());
        repo.recover_saved_pull_replay().unwrap();
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
        assert_eq!(
            std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(),
            "dirty before cancellation\n"
        );
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_during_tree_move_rolls_back_before_picking() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let fixture = divergent(false);
        fixture.write("file.txt", "dirty before move\n");
        let repo = fixture.repo();
        let original = fixture.git(&["rev-parse", "HEAD"]);
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/block-read-tree");
        let entered = fixture.dir.path().join(".git/read-tree-entered");
        let release = fixture.dir.path().join(".git/read-tree-release");
        let state_path = fixture.dir.path().join(".git/gitidea-pull-replay.json");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nif [ \"$5\" = read-tree ] && grep -q '\"phase\":\"moving\"' '{0}' 2>/dev/null; then\n touch '{1}'\n while [ ! -f '{2}' ]; do sleep 0.05; done\nfi\nexec git \"$@\"\n",
                state_path.display(),
                entered.display(),
                release.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cancel = ide_core::CancellationToken::new();
        let thread_cancel = cancel.clone();
        let root = fixture.dir.path().to_path_buf();
        let thread = std::thread::spawn(move || {
            let repo = Repo::discover(&root).unwrap().unwrap();
            repo.set_execution_allowed(true);
            repo.set_git_executable(Some(&root.join(".git/block-read-tree")));
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &thread_cancel,
                &|_| {},
            )
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        while !entered.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        let reached = entered.exists();
        cancel.cancel();
        std::fs::write(&release, "go").unwrap();
        let result = thread.join().unwrap();
        assert!(reached, "tree move checkpoint was not reached");
        assert_eq!(result.unwrap_err().kind, ide_core::error::ErrorKind::Cancelled);
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "dirty before move\n");
        assert!(fixture.git(&["for-each-ref", "refs/gitidea/pull-replay/"]).is_empty());
    }

    #[test]
    fn fetch_change_requires_new_confirmation() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let old_head = fixture.git(&["rev-parse", "HEAD"]);
        let target = fixture.git(&["rev-parse", "origin/main"]);
        let tree = fixture.git(&["rev-parse", "origin/main^{tree}"]);
        let advance = fixture.git(&["commit-tree", &tree, "-p", &target, "-m", "remote advance"]);
        fixture.git(&["push", "-q", "origin", &format!("{advance}:refs/heads/main")]);
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), old_head);
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert_eq!(fixture.git(&["rev-parse", "origin/main"]), advance);
    }

    #[test]
    fn external_head_change_blocks_abort_and_keeps_backup() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        let original = state.snapshot.inspection.local_tip.unwrap();
        fixture.git(&["update-ref", "refs/heads/main", &original]);
        assert!(fixture.repo().abort_pull_replay_confirmed(true, &cancel, &|_| {}).is_err());
        assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), original);
        assert!(fixture.repo().pull_replay_state().unwrap().is_some());
    }

    #[test]
    fn changed_dirty_content_invalidates_snapshot() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        fixture.write("file.txt", "first\n");
        let snapshot = repo.pull_replay_snapshot().unwrap();
        fixture.write("file.txt", "second\n");
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "second\n");
    }

    #[test]
    fn ignored_path_touched_by_intermediate_commit_blocks() {
        let fixture = Fixture::new();
        fixture.git(&["switch", "-qc", "remote"]);
        fixture.write("remote.txt", "remote\n");
        fixture.git(&["add", "remote.txt"]);
        fixture.git(&["commit", "-qm", "remote"]);
        fixture.set_upstream_to("HEAD");
        fixture.git(&["switch", "-q", "main"]);
        fixture.write("ignored.txt", "tracked temporarily\n");
        fixture.git(&["add", "-f", "ignored.txt"]);
        fixture.git(&["commit", "-qm", "add ignored"]);
        fixture.git(&["rm", "-q", "ignored.txt"]);
        fixture.git(&["commit", "-qm", "delete ignored"]);
        fixture.write("ignored.txt", "keep me\n");
        assert_overlap(&fixture, "ignored.txt");
    }

    #[test]
    fn missing_saved_stash_never_reports_completion() {
        let fixture = divergent(true);
        fixture.write("second.txt", "dirty\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        fixture.git(&["stash", "drop", "-q"]);
        fixture.write("file.txt", "resolved\n");
        fixture.git(&["add", "file.txt"]);
        assert!(repo.continue_pull_replay(&cancel, &|_| {}).is_err());
        assert!(fixture.repo().pull_replay_state().unwrap().is_some());
        assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
    }

    #[test]
    fn linked_worktrees_use_distinct_shared_backup_refs() {
        let fixture = divergent(true);
        fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
        fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
        let first = fixture.repo();
        let other_path = fixture.dir.path().join("other");
        let second = Repo::discover(&other_path).unwrap().unwrap();
        second.set_execution_allowed(true);
        let cancel = ide_core::CancellationToken::new();
        let start = |repo: &Repo| {
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
                .start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {},
                )
                .unwrap()
            else {
                panic!("expected conflict")
            };
            state
        };
        let first_state = start(&first);
        let second_state = start(&second);
        let log_path = std::path::PathBuf::from(fixture.git(&[
            "-C",
            other_path.to_str().unwrap(),
            "rev-parse",
            "--git-path",
            "logs/HEAD",
        ]));
        let log_path = if log_path.is_absolute() { log_path } else { other_path.join(log_path) };
        let head_log = std::fs::read_to_string(log_path).unwrap();
        let transition = format!(
            "{} {} ",
            second_state.snapshot.inspection.local_tip.as_deref().unwrap(),
            second_state.snapshot.inspection.upstream_tip.as_deref().unwrap()
        );
        assert!(head_log.lines().any(|line| line.starts_with(&transition)));
        assert_ne!(first_state.backup_ref, second_state.backup_ref);
        assert!(!fixture.git(&["rev-parse", &first_state.backup_ref]).is_empty());
        assert!(!fixture.git(&["rev-parse", &second_state.backup_ref]).is_empty());
        first.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
        assert!(!fixture.git(&["rev-parse", &second_state.backup_ref]).is_empty());
        second.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
    }

    #[test]
    fn already_up_to_date_does_not_rewrite_local_commits() {
        let fixture = Fixture::new();
        let remote = fixture.dir.path().join(".git/remote.git");
        fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
        fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
        fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
        fixture.write("local.txt", "local\n");
        fixture.git(&["add", "local.txt"]);
        fixture.git(&["commit", "-qm", "local"]);
        let head = fixture.git(&["rev-parse", "HEAD"]);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Completed
        ));
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    }

    #[test]
    fn saved_restore_conflict_can_be_completed_after_resolution() {
        let fixture = divergent(true);
        fixture.write("file.txt", "dirty before replay\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        fixture.write("file.txt", "replayed resolution\n");
        fixture.git(&["add", "file.txt"]);
        assert!(repo.continue_pull_replay(&cancel, &|_| {}).is_err());
        assert!(!fixture.git(&["diff", "--name-only", "--diff-filter=U"]).is_empty());
        assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
        fixture.write("file.txt", "final resolution\n");
        repo.stage(&[fixture.dir.path().join("file.txt")]).unwrap();
        repo.recover_saved_pull_replay().unwrap();
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "final resolution\n");
    }

    #[test]
    fn conflict_side_operations_reject_unverified_writer() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let file = fixture.dir.path().join("file.txt");
        let marker = fixture.dir.path().join(".git/gitidea-pull-replay-active");
        let index = fixture.dir.path().join(".git/index");
        let before_index = std::fs::read(&index).unwrap();
        let before_file = std::fs::read(&file).unwrap();
        std::fs::write(&marker, "").unwrap();
        assert!(repo.accept_conflict_side(std::slice::from_ref(&file), ide_vcs::ConflictSide::Ours).is_err());
        assert_eq!(std::fs::read(&index).unwrap(), before_index);
        assert_eq!(std::fs::read(&file).unwrap(), before_file);
        std::fs::remove_file(&marker).unwrap();
        repo.accept_conflict_side(std::slice::from_ref(&file), ide_vcs::ConflictSide::Ours).unwrap();
        let resolved_index = std::fs::read(&index).unwrap();
        let resolved_file = std::fs::read(&file).unwrap();
        std::fs::write(&marker, "").unwrap();
        assert!(repo.revert_resolved_conflicts(std::slice::from_ref(&file)).is_err());
        assert_eq!(std::fs::read(&index).unwrap(), resolved_index);
        assert_eq!(std::fs::read(&file).unwrap(), resolved_file);
        std::fs::remove_file(marker).unwrap();
        repo.revert_resolved_conflicts(std::slice::from_ref(&file)).unwrap();
        assert!(fixture.git(&["ls-files", "--unmerged", "--", "file.txt"]).contains("file.txt"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rejected_writer_does_not_leave_lock_in_unrelated_child() {
        use std::os::unix::process::CommandExt;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        unsafe extern "C" {
            fn usleep(microseconds: u32) -> i32;
        }
        let fixture = Fixture::new();
        let repo = fixture.repo();
        let file = fixture.dir.path().join("file.txt");
        std::fs::write(fixture.dir.path().join(".git/gitidea-pull-replay-active"), "").unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let done = Arc::clone(&done);
                std::thread::spawn(move || {
                    while !done.load(Ordering::Relaxed) {
                        let mut command = Command::new("/bin/true");
                        unsafe {
                            command.pre_exec(|| {
                                usleep(5_000);
                                Ok(())
                            });
                        }
                        assert!(command.status().unwrap().success());
                    }
                })
            })
            .collect();
        let mut unexpected = None;
        for _ in 0..20_000 {
            let error = repo.stage(std::slice::from_ref(&file)).unwrap_err();
            if !error.message.contains("Cannot verify previous pull replay processes") {
                unexpected = Some(error);
                break;
            }
        }
        done.store(true, Ordering::Relaxed);
        for worker in workers {
            worker.join().unwrap();
        }
        assert!(unexpected.is_none(), "rejected lock survived in another child: {unexpected:?}");
    }

    #[test]
    fn discard_and_deleted_index_cleanup_reject_unverified_writer() {
        let fixture = divergent(false);
        fixture.write("file.txt", "keep dirty\n");
        fixture.write("new.txt", "new\n");
        fixture.git(&["add", "new.txt"]);
        std::fs::remove_file(fixture.dir.path().join("new.txt")).unwrap();
        let repo = fixture.repo();
        let index = fixture.dir.path().join(".git/index");
        let before_index = std::fs::read(&index).unwrap();
        let before_head = fixture.git(&["rev-parse", "HEAD"]);
        let marker = fixture.dir.path().join(".git/gitidea-pull-replay-active");
        std::fs::write(&marker, "").unwrap();
        assert!(repo.commit("blocked", false, false).is_err());
        assert!(repo.restore_saved_changes().is_err());
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), before_head);
        let discard = repo.discard(&[fixture.dir.path().join("file.txt")]);
        let cleanup = ide_vcs::Backend::files_deleted(&repo, &[fixture.dir.path().join("new.txt")]);
        let file = std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap();
        let after_index = std::fs::read(&index).unwrap();
        assert!(cleanup.is_err(), "deleted-index cleanup bypassed the replay marker");
        assert!(discard.is_err(), "discard bypassed the replay marker");
        assert_eq!(file, "keep dirty\n");
        assert_eq!(after_index, before_index);
        std::fs::remove_file(marker).unwrap();
        repo.discard(&[fixture.dir.path().join("file.txt")]).unwrap();
        ide_vcs::Backend::files_deleted(&repo, &[fixture.dir.path().join("new.txt")]).unwrap();
        assert_eq!(fixture.git(&["ls-files", "--", "new.txt"]), "");
    }

    #[test]
    fn moved_index_entries_reject_unverified_writer() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let source = fixture.dir.path().join("file.txt");
        let destination = fixture.dir.path().join("renamed.txt");
        std::fs::rename(&source, &destination).unwrap();
        let index = fixture.dir.path().join(".git/index");
        let before = std::fs::read(&index).unwrap();
        let marker = fixture.dir.path().join(".git/gitidea-pull-replay-active");
        std::fs::write(&marker, "").unwrap();
        assert!(repo.move_index_entries(&source, &destination, None).is_err());
        assert_eq!(std::fs::read(&index).unwrap(), before);
        std::fs::remove_file(marker).unwrap();
        assert_eq!(repo.move_index_entries(&source, &destination, None).unwrap(), [destination]);
    }

    #[test]
    fn lfs_patch_and_submodules_reject_unverified_writer_without_replay_state() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let marker = fixture.dir.path().join(".git/gitidea-pull-replay-active");
        std::fs::write(marker, "").unwrap();
        let before = std::fs::read(fixture.dir.path().join(".git/index")).unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(repo.pull_lfs(&cancel, &|_| {}).unwrap_err().message.contains("Cannot verify previous"));
        assert!(repo.sync_submodules(&cancel, &|_| {}).unwrap_err().message.contains("Cannot verify previous"));
        assert!(repo.init_submodules(&cancel, &|_| {}).unwrap_err().message.contains("Cannot verify previous"));
        assert!(repo.apply_patch("not a patch").unwrap_err().message.contains("Cannot verify previous"));
        assert!(repo.continue_operation(&cancel, &|_| {}).unwrap_err().message.contains("Cannot verify previous"));
        assert!(repo.abort_operation(&cancel, &|_| {}).unwrap_err().message.contains("Cannot verify previous"));
        assert!(repo.skip_operation(&cancel, &|_| {}).unwrap_err().message.contains("Cannot verify previous"));
        assert_eq!(std::fs::read(fixture.dir.path().join(".git/index")).unwrap(), before);
    }

    #[test]
    fn conflict_staging_rejects_unverified_writer_marker() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let outcome = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            )
            .unwrap();
        assert!(matches!(outcome, ide_vcs::PullReplayOutcome::Paused { .. }));
        fixture.write("file.txt", "resolution\n");
        let before = std::fs::read(fixture.dir.path().join(".git/index")).unwrap();
        std::fs::write(fixture.dir.path().join(".git/gitidea-pull-replay-active"), "").unwrap();
        let result = repo.stage(&[fixture.dir.path().join("file.txt")]);
        assert!(result.is_err(), "staging accepted while a previous writer is unverified");
        assert_eq!(std::fs::read(fixture.dir.path().join(".git/index")).unwrap(), before);
    }

    #[test]
    fn staged_text_edit_holds_replay_lock_until_index_published() {
        let fixture = divergent(false);
        fixture.write("file.txt", "staged before edit\n");
        fixture.git(&["add", "file.txt"]);
        let repo = fixture.repo();
        let file = fixture.dir.path().join("file.txt");
        let version = repo.staged_text(&file, 1024, |_| encoding_rs::UTF_8.into()).unwrap().unwrap().version;
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let root = fixture.dir.path().to_path_buf();
        let thread = std::thread::spawn(move || {
            let repo = Repo::discover(&root).unwrap().unwrap();
            repo.set_execution_allowed(true);
            repo.save_staged_text(&root.join("file.txt"), &version, "edited index\n", |_| {
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                encoding_rs::UTF_8.into()
            })
        });
        let reached = entered_rx.recv_timeout(std::time::Duration::from_secs(15)).is_ok();
        let replay = if reached {
            Some(repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            ))
        } else {
            None
        };
        release_tx.send(()).ok();
        let edited = thread.join().unwrap();
        assert!(reached, "staged text edit did not reach checkpoint");
        assert!(replay.unwrap().unwrap_err().message.contains("pull replay lock unavailable"));
        edited.unwrap();
        assert_eq!(fixture.git(&["show", ":file.txt"]), "edited index");
    }

    #[cfg(unix)]
    #[test]
    fn staging_child_process() {
        let Some(root) = std::env::var_os("GITIDEA_STAGE_TEST_ROOT") else { return };
        let root = std::path::PathBuf::from(root);
        let repo = Repo::discover(&root).unwrap().unwrap();
        repo.set_execution_allowed(true);
        repo.set_git_executable(Some(&root.join(".git/block-stage")));
        repo.stage(&[root.join("file.txt")]).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn staging_holds_replay_lock_through_index_write() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let fixture = divergent(false);
        fixture.write("file.txt", "change to stage\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/block-stage");
        let entered = fixture.dir.path().join(".git/stage-entered");
        let release = fixture.dir.path().join(".git/stage-release");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$6\" = add ]; then\n touch '{0}'\n while [ ! -f '{1}' ]; do sleep 0.05; done\nfi\nexec git \"$@\"\n", entered.display(), release.display())).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::staging_child_process", "--nocapture"])
            .env("GITIDEA_STAGE_TEST_ROOT", fixture.dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !entered.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        let reached = entered.exists();
        let replay = if reached {
            Some(repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            ))
        } else {
            None
        };
        std::fs::write(&release, "go").unwrap();
        let staged = child.wait().unwrap();
        assert!(reached, "stage did not reach git add");
        assert!(replay.unwrap().unwrap_err().message.contains("pull replay lock unavailable"));
        assert!(staged.success(), "staging child failed: {staged}");
        assert_eq!(fixture.git(&["show", ":file.txt"]), "change to stage");
    }

    #[test]
    fn legacy_replay_without_fence_is_not_automatically_recovered() {
        let fixture = divergent(true);
        fixture.write("second.txt", "dirty before replay\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        let before = std::fs::read(fixture.dir.path().join(".git/gitidea-pull-replay.json")).unwrap();
        let backup = fixture.git(&["rev-parse", &state.backup_ref]);
        std::fs::remove_file(fixture.dir.path().join(".git/gitidea-pull-replay-fence")).unwrap();
        fixture.write("file.txt", "resolution\n");
        let index = std::fs::read(fixture.dir.path().join(".git/index")).unwrap();
        assert!(repo.stage(&[fixture.dir.path().join("file.txt")]).unwrap_err().message.contains("older pull replay"));
        assert_eq!(std::fs::read(fixture.dir.path().join(".git/index")).unwrap(), index);
        let error = repo.recover_saved_pull_replay().unwrap_err();
        assert!(error.message.contains("older pull replay"), "{error:?}");
        assert_eq!(std::fs::read(fixture.dir.path().join(".git/gitidea-pull-replay.json")).unwrap(), before);
        assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), backup);
    }

    #[test]
    fn automatic_shelf_restores_dirty_changes() {
        let fixture = divergent(false);
        fixture.write("file.txt", "shelf change\n");
        let repo = fixture.repo();
        repo.set_automatic_shelf(Some(fixture.dir.path().join(".git/shelves")), None);
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let result = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
        assert!(matches!(result.unwrap(), ide_vcs::PullReplayOutcome::Completed));
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "shelf change\n");
    }

    #[test]
    fn automatic_shelf_restore_conflict_can_be_completed() {
        let fixture = divergent(true);
        fixture.write("file.txt", "dirty shelf\n");
        let repo = fixture.repo();
        repo.set_automatic_shelf(Some(fixture.dir.path().join(".git/shelves")), None);
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        fixture.write("file.txt", "replayed resolution\n");
        fixture.git(&["add", "file.txt"]);
        assert!(repo.continue_pull_replay(&cancel, &|_| {}).is_err());
        assert!(!fixture.git(&["diff", "--name-only", "--diff-filter=U"]).is_empty());
        assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
        fixture.write("file.txt", "final shelf resolution\n");
        fixture.git(&["add", "file.txt"]);
        repo.recover_saved_pull_replay().unwrap();
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "final shelf resolution\n");
    }

    #[test]
    fn saved_state_blocks_checkout_and_can_restore() {
        let fixture = divergent(true);
        fixture.write("second.txt", "dirty before replay\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        fixture.git(&["cherry-pick", "--abort"]);
        fixture.git(&["reset", "--hard", state.snapshot.inspection.local_tip.as_deref().unwrap()]);
        let state_path = fixture.dir.path().join(".git/gitidea-pull-replay.json");
        let json = std::fs::read_to_string(&state_path).unwrap();
        assert!(json.contains("\"picking\""));
        std::fs::write(&state_path, json.replace("\"picking\"", "\"saved\"")).unwrap();
        assert!(repo.checkout("remote-work", false).is_err());
        assert!(repo.reset("origin/main", ide_vcs::ResetMode::Hard, &cancel, &|_| {}).is_err());
        assert!(repo.merge("remote-work").is_err());
        assert!(repo.rebase("origin/main").is_err());
        let options = ide_vcs::MergeOptions::default();
        assert!(repo.merge_with(&["main".to_string()], &options).unwrap_err().message.contains("pull replay"));
        assert!(
            repo.pull_from("origin", &["main".to_string()], Some(false), &options, &cancel, &|_| {})
                .unwrap_err()
                .message
                .contains("pull replay")
        );
        assert!(repo.rebase_with(Some("origin/main"), &ide_vcs::RebaseOptions::default()).is_err());
        assert!(repo.stash_push(None, false, false, &[]).is_err());
        assert!(repo.push(false, false, &cancel, &|_| {}).unwrap_err().message.contains("pull replay"));
        let options = ide_vcs::PushOptions::default();
        assert!(repo.push_with(options, &cancel, &|_| {}).unwrap_err().message.contains("pull replay"));
        let selection = ide_vcs::PushSelection {
            branch: Some("main".to_string()),
            revision: None,
            remote: "origin".to_string(),
            target: "main".to_string(),
            special_ref: false,
        };
        assert!(
            repo.push_selected(&selection, None, options, &cancel, &|_| {})
                .unwrap_err()
                .message
                .contains("pull replay")
        );
        let divergence = ide_core::error::PushDivergence {
            source: "main".to_string(),
            remote: "origin".to_string(),
            target: "main".to_string(),
            local_tip: "0".repeat(40),
            remote_tip: "0".repeat(40),
            remote_commits: 0,
        };
        assert!(
            repo.force_push_rejected(&divergence, None, false, &cancel, &|_| {})
                .unwrap_err()
                .message
                .contains("pull replay")
        );
        assert!(repo.push_branch("main", None, false, &cancel, &|_| {}).unwrap_err().message.contains("pull replay"));
        assert!(
            repo.push_branch_to("main", ide_vcs::PushBranchOptions::default(), &cancel, &|_| {})
                .unwrap_err()
                .message
                .contains("pull replay")
        );
        assert!(repo.discard(&[fixture.dir.path().join("file.txt")]).is_err());
        assert!(repo.stage(&[fixture.dir.path().join("file.txt")]).is_err());
        let staged = repo
            .staged_text(&fixture.dir.path().join("file.txt"), 1024, |_| encoding_rs::UTF_8.into())
            .unwrap()
            .unwrap();
        assert!(
            repo.save_staged_text(&fixture.dir.path().join("file.txt"), &staged.version, "index change\n", |_| {
                encoding_rs::UTF_8.into()
            })
            .is_err()
        );
        repo.create_branch("unrelated", None, false).unwrap();
        assert_eq!(fixture.git(&["branch", "--show-current"]), "main");
        repo.recover_saved_pull_replay().unwrap();
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("second.txt")).unwrap(), "dirty before replay\n");
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_ref_change_does_not_leave_worktree_mismatched() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        let original = fixture.git(&["rev-parse", "HEAD"]);
        let tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
        let external = fixture.git(&["commit-tree", &tree, "-p", &original, "-m", "external"]);
        let wrapper = fixture.dir.path().join(".git/git-wrapper");
        let attempted = fixture.dir.path().join(".git/race-attempt");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = read-tree ] && [ ! -f '{0}' ]; then\n  git \"$@\" || exit $?\n  if git update-ref refs/heads/main {1} {2}; then echo changed > '{0}'; else echo locked > '{0}'; fi\n  exit 0\nfi\nexec git \"$@\"\n", attempted.display(), external, original)).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let repo = fixture.repo();
        repo.set_git_executable(Some(&wrapper));
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let result = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
        let race = std::fs::read_to_string(&attempted)
            .unwrap_or_else(|error| panic!("race was not injected: {error}; result: {result:?}"));
        if race.trim() == "changed" {
            assert!(result.is_err());
            assert_eq!(fixture.git(&["rev-parse", "HEAD"]), external);
            assert!(fixture.git(&["status", "--porcelain", "--untracked-files=no"]).is_empty());
        } else {
            assert_eq!(race.trim(), "locked");
            assert!(matches!(result.unwrap(), ide_vcs::PullReplayOutcome::Completed));
        }
    }

    #[cfg(unix)]
    #[test]
    fn interrupted_tree_move_is_recoverable_without_overwriting_new_edits() {
        use std::os::unix::fs::PermissionsExt;
        for edit_after_failure in [false, true] {
            let fixture = divergent(false);
            fixture.write("file.txt", "saved change\n");
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let original = fixture.git(&["rev-parse", "HEAD"]);
            let wrapper = fixture.dir.path().join(".git/fail-after-read-tree");
            std::fs::write(
                &wrapper,
                "#!/bin/sh\nif [ \"$5\" = read-tree ]; then git \"$@\" || exit $?; exit 1; fi\nexec git \"$@\"\n",
            )
            .unwrap();
            std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
            repo.set_git_executable(Some(&wrapper));
            assert!(
                repo.start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &ide_core::CancellationToken::new(),
                    &|_| {}
                )
                .is_err()
            );
            assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
            repo.set_git_executable(None);
            if edit_after_failure {
                fixture.write("file.txt", "new external edit\n");
                assert!(repo.recover_saved_pull_replay().is_err());
                assert_eq!(
                    std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(),
                    "new external edit\n"
                );
                assert!(repo.pull_replay_state().unwrap().is_some());
            } else {
                repo.recover_saved_pull_replay().unwrap();
                assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "saved change\n");
                assert!(repo.pull_replay_state().unwrap().is_none());
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn interrupted_abort_tree_move_can_be_recovered() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(true);
        fixture.write("second.txt", "saved change\n");
        let original = fixture.git(&["rev-parse", "HEAD"]);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let wrapper = fixture.dir.path().join(".git/fail-abort-read-tree");
        std::fs::write(
            &wrapper,
            "#!/bin/sh\nif [ \"$5\" = read-tree ]; then git \"$@\" || exit $?; exit 1; fi\nexec git \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        assert!(repo.abort_pull_replay_confirmed(true, &cancel, &|_| {}).is_err());
        repo.set_git_executable(None);
        repo.recover_saved_pull_replay().unwrap();
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("second.txt")).unwrap(), "saved change\n");
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[test]
    fn public_shelf_and_mapped_patch_reject_replay_but_work_normally() {
        for mode in 0..3 {
            let fixture = divergent(true);
            let repo = fixture.repo();
            let shelf = fixture.dir.path().join(".git/manual-shelf");
            fixture.write(".gitignore", "ignored.txt\nignored-dir/\n# shelf\n");
            let entry = repo.shelve(&shelf, "manual", &[fixture.dir.path().join(".gitignore")]).unwrap();
            let patch = ide_vcs::shelf::patch_of(&shelf, &entry.id).unwrap();
            let selections = ide_vcs::shelf::selections(&shelf, &entry.id, None).unwrap();
            let repos = ide_vcs::Repos::discover_roots(&[fixture.dir.path().to_path_buf()], &|_| false).unwrap();
            let mapped = ide_vcs::MappedPatch::new(&repos, Some(fixture.dir.path()), None, &patch, None, &[]).unwrap();
            mapped.require_destinations().unwrap();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let cancel = ide_core::CancellationToken::new();
            assert!(matches!(
                repo.start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {}
                )
                .unwrap(),
                ide_vcs::PullReplayOutcome::Paused { .. }
            ));
            let apply = || match mode {
                0 => ide_vcs::shelf::unshelve_path(&repo, &shelf, &entry.id, false, None),
                1 => selections[0].apply(&repo),
                _ => mapped.groups[0].apply(&repo),
            };
            assert!(apply().is_err(), "mode {mode} must reject pending replay");
            assert_eq!(
                std::fs::read_to_string(fixture.dir.path().join(".gitignore")).unwrap(),
                "ignored.txt\nignored-dir/\n"
            );
            repo.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
            let outcome = apply().unwrap();
            assert!(outcome.conflicts.is_empty());
            assert_eq!(
                std::fs::read_to_string(fixture.dir.path().join(".gitignore")).unwrap(),
                "ignored.txt\nignored-dir/\n# shelf\n"
            );
        }
    }

    #[test]
    fn captured_shelf_cannot_revert_new_edits_during_replay() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let file = fixture.dir.path().join(".gitignore");
        let modified = "ignored.txt\nignored-dir/\n# selected\n";
        fixture.write(".gitignore", modified);
        let capture = ide_vcs::shelf::ShelfCapture::capture(&repo, fixture.dir.path(), &[file.clone()]).unwrap();
        fixture.git(&["restore", ".gitignore"]);
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        fixture.write(".gitignore", modified);
        assert!(capture.revert(&repo).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), modified);
        fixture.git(&["restore", ".gitignore"]);
        repo.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
        fixture.write(".gitignore", modified);
        capture.revert(&repo).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ignored.txt\nignored-dir/\n");
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_head_switch_during_tree_move_is_blocked_or_recovered() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        fixture.git(&["branch", "alternate", "main"]);
        let wrapper = fixture.dir.path().join(".git/head-switch-wrapper");
        let attempted = fixture.dir.path().join(".git/head-switch-attempt");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = read-tree ] && [ ! -f '{0}' ]; then\n  git \"$@\" || exit $?\n  if git symbolic-ref HEAD refs/heads/alternate; then echo changed > '{0}'; else echo locked > '{0}'; fi\n  exit 0\nfi\nexec git \"$@\"\n", attempted.display())).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let repo = fixture.repo();
        repo.set_git_executable(Some(&wrapper));
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let result = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
        let race = std::fs::read_to_string(&attempted).unwrap();
        if race.trim() == "changed" {
            assert!(result.is_err());
            assert!(fixture.git(&["status", "--porcelain", "--untracked-files=no"]).is_empty());
        } else {
            assert_eq!(race.trim(), "locked");
            assert!(matches!(result.unwrap(), ide_vcs::PullReplayOutcome::Completed));
        }
    }

    #[cfg(unix)]
    #[test]
    fn preparing_failure_can_recover_without_touching_local_changes() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        fixture.write("file.txt", "uncommitted\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/fail-backup");
        std::fs::write(
            &wrapper,
            "#!/bin/sh\ncase \"$5:$6\" in update-ref:refs/gitidea/pull-replay/*) exit 1;; esac\nexec git \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        repo.set_git_executable(None);
        assert!(matches!(repo.pull_replay_state().unwrap().unwrap().phase, ide_vcs::PullReplayPhase::Preparing));
        repo.recover_saved_pull_replay().unwrap();
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "uncommitted\n");
    }

    #[cfg(unix)]
    #[test]
    fn preparing_recovers_when_backup_was_already_created() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        fixture.write("file.txt", "uncommitted\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/fail-after-backup");
        std::fs::write(&wrapper, "#!/bin/sh\ncase \"$5:$6\" in update-ref:refs/gitidea/pull-replay/*) git \"$@\" || exit $?; exit 1;; esac\nexec git \"$@\"\n").unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        repo.set_git_executable(None);
        let state = repo.pull_replay_state().unwrap().unwrap();
        assert!(matches!(state.phase, ide_vcs::PullReplayPhase::Preparing));
        assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
        repo.recover_saved_pull_replay().unwrap();
        assert!(fixture.git(&["for-each-ref", &state.backup_ref]).is_empty());
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "uncommitted\n");
    }

    #[cfg(unix)]
    #[test]
    fn finalization_is_idempotent_before_and_after_backup_removal() {
        use std::os::unix::fs::PermissionsExt;
        for delete_first in [false, true] {
            let fixture = divergent(false);
            fixture.write("file.txt", "uncommitted\n");
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let wrapper = fixture.dir.path().join(".git/fail-backup-deletion");
            let action = if delete_first { "git \"$@\" || exit $?; exit 1" } else { "exit 1" };
            std::fs::write(&wrapper, format!("#!/bin/sh\ncase \"$5:$6:$7\" in update-ref:-d:refs/gitidea/pull-replay/*) {action};; esac\nexec git \"$@\"\n")).unwrap();
            std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
            repo.set_git_executable(Some(&wrapper));
            assert!(
                repo.start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &ide_core::CancellationToken::new(),
                    &|_| {}
                )
                .is_err()
            );
            repo.set_git_executable(None);
            assert!(repo.pull_replay_state().unwrap().is_some());
            repo.recover_saved_pull_replay().unwrap();
            assert!(repo.pull_replay_state().unwrap().is_none());
            assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "uncommitted\n");
        }
    }

    #[cfg(unix)]
    #[test]
    fn ambiguous_saving_failure_preserves_backup_and_gives_recovery_guidance() {
        use std::os::unix::fs::PermissionsExt;
        for save_first in [false, true] {
            let fixture = divergent(false);
            fixture.write("file.txt", "saved original\n");
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let wrapper = fixture.dir.path().join(".git/fail-stash");
            let action = if save_first { "git \"$@\" || exit $?; exit 1" } else { "exit 1" };
            std::fs::write(
                &wrapper,
                format!("#!/bin/sh\ncase \"$5:$6\" in stash:push) {action};; esac\nexec git \"$@\"\n"),
            )
            .unwrap();
            std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
            repo.set_git_executable(Some(&wrapper));
            assert!(
                repo.start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &ide_core::CancellationToken::new(),
                    &|_| {}
                )
                .is_err()
            );
            repo.set_git_executable(None);
            let state = repo.pull_replay_state().unwrap().unwrap();
            assert!(matches!(state.phase, ide_vcs::PullReplayPhase::Saving));
            assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
            let error = repo.recover_saved_pull_replay().unwrap_err();
            assert!(
                error.message.contains("Saving")
                    && error.message.contains("git stash list")
                    && error.message.contains("Shelf")
            );
            if save_first {
                assert!(!fixture.git(&["stash", "list"]).is_empty());
            } else {
                assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "saved original\n");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn completed_pick_without_checkpoint_requires_manual_recovery() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/fail-after-pick");
        std::fs::write(
            &wrapper,
            "#!/bin/sh\nif [ \"$5\" = cherry-pick ]; then git \"$@\" || exit $?; exit 1; fi\nexec git \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        repo.set_git_executable(None);
        let state = repo.pull_replay_state().unwrap().unwrap();
        assert!(matches!(state.phase, ide_vcs::PullReplayPhase::Picking));
        assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
        assert!(repo.recover_saved_pull_replay().unwrap_err().message.contains("Picking"));
    }

    #[test]
    fn linked_worktree_with_pending_replay_cannot_be_moved_or_removed() {
        for remove in [false, true] {
            let fixture = divergent(true);
            fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
            fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
            let primary = fixture.repo();
            let other = fixture.dir.path().join("other");
            let linked = Repo::discover(&other).unwrap().unwrap();
            linked.set_execution_allowed(true);
            let snapshot = linked.pull_replay_snapshot().unwrap();
            let cancel = ide_core::CancellationToken::new();
            assert!(matches!(
                linked
                    .start_pull_replay_with_action(
                        &snapshot,
                        true,
                        ide_core::workflow_settings::EmptyCherryPickAction::default(),
                        &cancel,
                        &|_| {}
                    )
                    .unwrap(),
                ide_vcs::PullReplayOutcome::Paused { .. }
            ));
            let result = if remove {
                primary.remove_worktree(&other, true)
            } else {
                primary.move_worktree(&other, &fixture.dir.path().join("moved"))
            };
            assert!(result.is_err());
            assert!(other.exists());
            assert!(linked.pull_replay_state().unwrap().is_some());
        }
    }

    #[test]
    fn ambiguous_restoring_checkpoint_keeps_conflicts_and_backup() {
        let fixture = divergent(true);
        fixture.write("file.txt", "dirty before replay\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        let ide_vcs::PullReplayOutcome::Paused { state, .. } = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {},
            )
            .unwrap()
        else {
            panic!("expected conflict")
        };
        fixture.write("file.txt", "replayed resolution\n");
        fixture.git(&["add", "file.txt"]);
        assert!(repo.continue_pull_replay(&cancel, &|_| {}).is_err());
        let state_path = fixture.dir.path().join(".git/gitidea-pull-replay.json");
        let json = std::fs::read_to_string(&state_path).unwrap();
        assert!(json.contains("\"restoreConflicts\""));
        std::fs::write(&state_path, json.replace("\"restoreConflicts\"", "\"restoring\"")).unwrap();
        let error = repo.recover_saved_pull_replay().unwrap_err();
        assert!(error.message.contains("Restoring") && error.message.contains("unmerged"));
        assert!(!fixture.git(&["diff", "--name-only", "--diff-filter=U"]).is_empty());
        assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
    }

    #[test]
    fn clean_worktree_can_still_be_moved_and_removed() {
        let fixture = Fixture::new();
        fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
        let repo = fixture.repo();
        let other = fixture.dir.path().join("other");
        let moved = fixture.dir.path().join("moved");
        repo.move_worktree(&other, &moved).unwrap();
        assert!(moved.exists());
        repo.remove_worktree(&moved, false).unwrap();
        assert!(!moved.exists());
    }

    #[test]
    fn manage_operations_remain_available_without_replay_state() {
        let fixture = Fixture::new();
        let remote = fixture.dir.path().join(".git/remote.git");
        fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
        fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
        fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
        let repo = fixture.repo();
        let before = fixture.git(&["rev-parse", "HEAD"]);
        let options = ide_vcs::MergeOptions::default();
        repo.merge_with(&["main".to_string()], &options).unwrap();
        repo.rebase_with(Some("HEAD"), &ide_vcs::RebaseOptions::default()).unwrap();
        repo.pull_from(
            "origin",
            &["main".to_string()],
            Some(false),
            &options,
            &ide_core::CancellationToken::new(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), before);
        let file = fixture.dir.path().join("file.txt");
        let staged = repo.staged_text(&file, 1024, |_| encoding_rs::UTF_8.into()).unwrap().unwrap();
        repo.save_staged_text(&file, &staged.version, "new index\n", |_| encoding_rs::UTF_8.into()).unwrap();
        assert_eq!(fixture.git(&["show", ":file.txt"]), "new index");
    }

    #[test]
    fn continuing_replay_rejects_changed_auto_merge_and_unrelated_staging() {
        for mode in 0..4 {
            let fixture = divergent(true);
            fixture.git(&["reset", "--hard", "HEAD^"]);
            fixture.write(".gitignore", "ignored.txt\nignored-dir/\n# local commit\n");
            fixture.git(&["add", ".gitignore"]);
            fixture.git(&["commit", "--amend", "--no-edit", "-q"]);
            fixture.write("second.txt", "second\n");
            fixture.git(&["add", "second.txt"]);
            fixture.git(&["commit", "-qm", "local two"]);
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let cancel = ide_core::CancellationToken::new();
            assert!(matches!(
                repo.start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {}
                )
                .unwrap(),
                ide_vcs::PullReplayOutcome::Paused { .. }
            ));
            let before = fixture.git(&["rev-parse", "HEAD"]);
            fixture.write("file.txt", "resolved\n");
            fixture.git(&["add", "file.txt"]);
            let ignore = fixture.dir.path().join(".gitignore");
            let old = "ignored.txt\nignored-dir/\n# local commit\n";
            let new = "ignored.txt\nignored-dir/\n# extra staged edit\n";
            match mode {
                0 => repo.unstage(&[ignore]).unwrap(),
                1 => {
                    fixture.write("unrelated.txt", "extra change\n");
                    repo.stage(&[fixture.dir.path().join("unrelated.txt")]).unwrap();
                }
                2 => repo.stage_hunks(&ignore, new, &[0], encoding_rs::UTF_8).unwrap(),
                _ => {
                    let patch = ide_vcs::build_partial_patch(".gitignore", old, new, &[0]);
                    repo.stage_patch(&patch, &|_| Ok::<_, ide_core::IdeError>(encoding_rs::UTF_8)).unwrap();
                }
            }
            assert!(fixture.repo().continue_pull_replay(&cancel, &|_| {}).is_err());
            assert_eq!(fixture.git(&["rev-parse", "HEAD"]), before);
        }
    }

    #[cfg(unix)]
    #[test]
    fn external_index_race_after_checkpoint_is_not_committed() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        fixture.write("file.txt", "resolved\n");
        fixture.git(&["add", "file.txt"]);
        fixture.write("external.txt", "external\n");
        let before = fixture.git(&["rev-parse", "HEAD"]);
        let wrapper = fixture.dir.path().join(".git/stage-before-continue");
        std::fs::write(&wrapper, "#!/bin/sh\nif [ \"$5\" = cherry-pick ] && [ \"$6\" = --continue ]; then env -u GIT_INDEX_FILE git add external.txt || exit $?; fi\nexec git \"$@\"\n").unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        let result = repo.continue_pull_replay(&cancel, &|_| {});
        assert!(
            !matches!(result, Ok(ide_vcs::PullReplayOutcome::Completed)),
            "a concurrent index change must not be committed"
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), before);
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("external.txt")).unwrap(), "external\n");
    }

    #[cfg(unix)]
    #[test]
    fn external_head_change_before_initial_pick_is_detected() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let target = snapshot.inspection.upstream_tip.clone().unwrap();
        let tree = fixture.git(&["rev-parse", "origin/main^{tree}"]);
        let external = fixture.git(&["commit-tree", &tree, "-p", &target, "-m", "external concurrent commit"]);
        let wrapper = fixture.dir.path().join(".git/change-head-before-pick");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = cherry-pick ] && [ \"$6\" = --allow-empty ]; then git update-ref refs/heads/main {external} {target} || exit $?; fi\nexec git \"$@\"\n")).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        let result = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
        assert!(
            !matches!(result, Ok(ide_vcs::PullReplayOutcome::Completed)),
            "external HEAD changes must not be reported as successful replay"
        );
        assert!(repo.pull_replay_state().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn external_index_race_before_initial_pick_is_blocked() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        fixture.write("external.txt", "external\n");
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/stage-before-pick");
        std::fs::write(&wrapper, "#!/bin/sh\nif [ \"$5\" = cherry-pick ] && [ \"$6\" = --allow-empty ]; then env -u GIT_INDEX_FILE git add external.txt || exit $?; fi\nexec git \"$@\"\n").unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(fixture.git(&["rev-list", "--count", "origin/main..HEAD"]), "0");
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("external.txt")).unwrap(), "external\n");
        assert!(repo.pull_replay_state().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn commit_hook_cannot_add_unrelated_index_changes_to_replay() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        fixture.write("file.txt", "resolved\n");
        fixture.git(&["add", "file.txt"]);
        fixture.write("external.txt", "hook injected\n");
        let hook = fixture.dir.path().join(".git/hooks/prepare-commit-msg");
        std::fs::write(&hook, "#!/bin/sh\ngit add external.txt\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let result = repo.continue_pull_replay(&cancel, &|_| {});
        assert!(result.unwrap_err().message.contains("unexpected paths"));
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("external.txt")).unwrap(), "hook injected\n");
        let state = repo.pull_replay_state().unwrap().unwrap();
        assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), snapshot.inspection.local_tip.unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn hook_created_untracked_file_retains_backup() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        let hook = fixture.dir.path().join(".git/hooks/post-commit");
        std::fs::write(&hook, "#!/bin/sh\nprintf hook > hook-created.txt\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let error = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            )
            .unwrap_err();
        assert!(error.message.contains("untracked files appeared"));
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("hook-created.txt")).unwrap(), "hook");
        let state = repo.pull_replay_state().unwrap().unwrap();
        assert_eq!(fixture.git(&["rev-parse", &state.backup_ref]), snapshot.inspection.local_tip.unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn custom_git_hooks_path_runs_during_replay() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = divergent(false);
        let directory = fixture.dir.path().join(".git/custom hooks");
        std::fs::create_dir(&directory).unwrap();
        let hook = directory.join("prepare-commit-msg");
        std::fs::write(&hook, "#!/bin/sh\nprintf hook-ran > .git/hook-ran\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        fixture.git(&["config", "core.hooksPath", directory.to_str().unwrap()]);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let result = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            )
            .unwrap();
        assert!(matches!(result, ide_vcs::PullReplayOutcome::Completed));
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join(".git/hook-ran")).unwrap(), "hook-ran");
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[test]
    fn replay_handles_equivalent_commit_with_configured_empty_policy() {
        use ide_core::workflow_settings::EmptyCherryPickAction;
        for (action, expected) in [(EmptyCherryPickAction::Skip, "1"), (EmptyCherryPickAction::CreateEmpty, "2")] {
            let fixture = Fixture::new();
            let remote = fixture.dir.path().join(".git/remote.git");
            fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
            fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
            fixture.git(&["switch", "-qc", "remote-work"]);
            fixture.write("file.txt", "same change\n");
            fixture.git(&["add", "file.txt"]);
            fixture.git(&["commit", "-qm", "remote change"]);
            fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
            fixture.git(&["fetch", "-q", "origin"]);
            fixture.git(&["switch", "-q", "main"]);
            fixture.write("file.txt", "same change\n");
            fixture.git(&["add", "file.txt"]);
            fixture.git(&["commit", "-qm", "equivalent local change"]);
            fixture.write("later.txt", "later\n");
            fixture.git(&["add", "later.txt"]);
            fixture.git(&["commit", "-qm", "later local change"]);
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            assert!(matches!(
                repo.start_pull_replay_with_action(
                    &snapshot,
                    true,
                    action,
                    &ide_core::CancellationToken::new(),
                    &|_| {}
                )
                .unwrap(),
                ide_vcs::PullReplayOutcome::Completed
            ));
            assert_eq!(fixture.git(&["rev-list", "--count", "origin/main..HEAD"]), expected);
            assert_eq!(std::fs::read_to_string(fixture.dir.path().join("later.txt")).unwrap(), "later\n");
        }
    }

    #[test]
    fn empty_policy_survives_restart_and_applies_after_conflict() {
        use ide_core::workflow_settings::EmptyCherryPickAction;
        for (action, expected) in [(EmptyCherryPickAction::Skip, "1"), (EmptyCherryPickAction::CreateEmpty, "2")] {
            let fixture = Fixture::new();
            let remote = fixture.dir.path().join(".git/remote.git");
            fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
            fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
            fixture.git(&["switch", "-qc", "remote-work"]);
            fixture.write("file.txt", "remote\n");
            fixture.write(".gitignore", "ignored.txt\nignored-dir/\n# shared\n");
            fixture.git(&["add", "."]);
            fixture.git(&["commit", "-qm", "remote"]);
            fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
            fixture.git(&["fetch", "-q", "origin"]);
            fixture.git(&["switch", "-q", "main"]);
            fixture.write("file.txt", "local\n");
            fixture.git(&["add", "file.txt"]);
            fixture.git(&["commit", "-qm", "conflict"]);
            fixture.write(".gitignore", "ignored.txt\nignored-dir/\n# shared\n");
            fixture.git(&["add", ".gitignore"]);
            fixture.git(&["commit", "-qm", "equivalent"]);
            let repo = fixture.repo();
            let snapshot = repo.pull_replay_snapshot().unwrap();
            let cancel = ide_core::CancellationToken::new();
            assert!(matches!(
                repo.start_pull_replay_with_action(&snapshot, true, action, &cancel, &|_| {}).unwrap(),
                ide_vcs::PullReplayOutcome::Paused { .. }
            ));
            fixture.write("file.txt", "resolved\n");
            repo.stage(&[fixture.dir.path().join("file.txt")]).unwrap();
            assert!(matches!(
                fixture.repo().continue_pull_replay(&cancel, &|_| {}).unwrap(),
                ide_vcs::PullReplayOutcome::Completed
            ));
            assert_eq!(fixture.git(&["rev-list", "--count", "origin/main..HEAD"]), expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn empty_pick_does_not_overwrite_edits_made_while_paused() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = Fixture::new();
        let remote = fixture.dir.path().join(".git/remote.git");
        fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
        fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
        fixture.git(&["switch", "-qc", "remote-work"]);
        fixture.write("file.txt", "same change\n");
        fixture.git(&["add", "file.txt"]);
        fixture.git(&["commit", "-qm", "remote"]);
        fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
        fixture.git(&["fetch", "-q", "origin"]);
        fixture.git(&["switch", "-q", "main"]);
        fixture.write("file.txt", "same change\n");
        fixture.git(&["add", "file.txt"]);
        fixture.git(&["commit", "-qm", "equivalent"]);
        fixture.write("later.txt", "later\n");
        fixture.git(&["add", "later.txt"]);
        fixture.git(&["commit", "-qm", "later"]);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let wrapper = fixture.dir.path().join(".git/edit-on-empty");
        std::fs::write(&wrapper, "#!/bin/sh\nif [ \"$5\" = cherry-pick ] && [ \"$6\" = --allow-empty ]; then\n git \"$@\"; status=$?\n if [ \"$status\" -ne 0 ] && [ -f .git/CHERRY_PICK_HEAD ]; then printf 'new external edit\\n' > file.txt; fi\n exit \"$status\"\nfi\nexec git \"$@\"\n").unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.set_git_executable(Some(&wrapper));
        let _ = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(), "new external edit\n");
    }

    fn divergent_with_submodule() -> (Fixture, String, String) {
        let fixture = Fixture::new();
        let source = fixture.dir.path().join(".git/submodule-source");
        std::fs::create_dir_all(&source).unwrap();
        fixture.git(&["-C", source.to_str().unwrap(), "init", "-q", "-b", "main"]);
        fixture.git(&["-C", source.to_str().unwrap(), "config", "user.name", "Test"]);
        fixture.git(&["-C", source.to_str().unwrap(), "config", "user.email", "test@example.invalid"]);
        std::fs::write(source.join("child.txt"), "first\n").unwrap();
        fixture.git(&["-C", source.to_str().unwrap(), "add", "child.txt"]);
        fixture.git(&["-C", source.to_str().unwrap(), "commit", "-qm", "first"]);
        let first = fixture.git(&["-C", source.to_str().unwrap(), "rev-parse", "HEAD"]);
        fixture.git(&["config", "protocol.file.allow", "always"]);
        fixture.git(&[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            source.to_str().unwrap(),
            "module",
        ]);
        fixture.git(&["commit", "-qm", "add submodule"]);
        std::fs::write(source.join("child.txt"), "second\n").unwrap();
        fixture.git(&["-C", source.to_str().unwrap(), "add", "child.txt"]);
        fixture.git(&["-C", source.to_str().unwrap(), "commit", "-qm", "second"]);
        let second = fixture.git(&["-C", source.to_str().unwrap(), "rev-parse", "HEAD"]);
        let remote = fixture.dir.path().join(".git/remote.git");
        fixture.git(&["init", "--bare", "-q", remote.to_str().unwrap()]);
        fixture.git(&["remote", "set-url", "origin", remote.to_str().unwrap()]);
        fixture.git(&["switch", "-qc", "remote-work"]);
        fixture.write("file.txt", "remote\n");
        fixture.git(&["add", "file.txt"]);
        fixture.git(&["commit", "-qm", "remote"]);
        fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
        fixture.git(&["fetch", "-q", "origin"]);
        fixture.git(&["switch", "-q", "main"]);
        fixture.write("file.txt", "local\n");
        fixture.git(&["add", "file.txt"]);
        fixture.git(&["commit", "-qm", "local"]);
        (fixture, first, second)
    }

    fn install_legacy_replay_state(git_dir: &Path) {
        let source = divergent(true);
        let repo = source.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        std::fs::copy(
            source.dir.path().join(".git/gitidea-pull-replay.json"),
            git_dir.join("gitidea-pull-replay.json"),
        )
        .unwrap();
    }

    #[test]
    fn attached_submodule_omitted_from_update_plan_still_blocks_parent_replay() {
        let (fixture, _, _) = divergent_with_submodule();
        let child_path = fixture.dir.path().join("module");
        fixture.git(&["-C", child_path.to_str().unwrap(), "switch", "-qc", "attached"]);
        let repos = ide_vcs::Repos::discover(fixture.dir.path(), &|_| false).unwrap();
        let plan = repos.project_update_plan(&[Some(fixture.dir.path().to_path_buf())]).unwrap();
        assert_eq!(plan.len(), 1, "attached child is omitted by the update plan");
        let repo = fixture.repo();
        let before = fixture.git(&["rev-parse", "HEAD"]);
        let inspection = repo.inspect_pull_replay().unwrap();
        assert!(inspection.blockers.contains(&PullReplayBlocker::SubmodulesPresent), "{inspection:?}");
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), before);
    }

    #[test]
    fn submodule_itself_blocks_replay() {
        let (fixture, _, _) = divergent_with_submodule();
        let child_path = fixture.dir.path().join("module");
        fixture.git(&["-C", child_path.to_str().unwrap(), "switch", "-qc", "attached"]);
        fixture.git(&["-C", child_path.to_str().unwrap(), "branch", "--set-upstream-to=origin/main"]);
        let child = Repo::discover(&child_path).unwrap().unwrap();
        let inspection = child.inspect_pull_replay().unwrap();
        assert!(inspection.blockers.contains(&PullReplayBlocker::IsSubmodule), "{inspection:?}");
    }

    #[test]
    fn uninitialized_and_detached_submodules_block_preflight() {
        let (fixture, _, _) = divergent_with_submodule();
        let child_path = fixture.dir.path().join("module");
        fixture.git(&["-C", child_path.to_str().unwrap(), "switch", "--detach", "-q"]);
        let child = Repo::discover(&child_path).unwrap().unwrap();
        assert!(child.inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::IsSubmodule));
        fixture.git(&["submodule", "deinit", "-f", "--", "module"]);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        assert!(snapshot.inspection.blockers.contains(&PullReplayBlocker::SubmodulesPresent));
        let head = fixture.git(&["rev-parse", "HEAD"]);
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[test]
    fn submodule_remains_detectable_after_parent_stages_gitlink_removal() {
        let (fixture, _, _) = divergent_with_submodule();
        let child_path = fixture.dir.path().join("module");
        fixture.git(&["rm", "--cached", "-q", "--", "module"]);
        let child = Repo::discover(&child_path).unwrap().unwrap();
        assert!(child.inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::IsSubmodule));
    }

    #[test]
    fn removed_parent_gitlink_does_not_hide_submodule_gitdir() {
        let (fixture, _, _) = divergent_with_submodule();
        let child_path = fixture.dir.path().join("module");
        fixture.git(&["rm", "--cached", "--quiet", "--", "module"]);
        fixture.git(&["commit", "-qm", "remove gitlink"]);
        let child = Repo::discover(&child_path).unwrap().unwrap();
        assert!(child.inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::IsSubmodule));
    }

    #[test]
    fn corrupt_parent_index_does_not_hide_submodule_relationship() {
        let (fixture, _, _) = divergent_with_submodule();
        let child_path = fixture.dir.path().join("module");
        let child = Repo::discover(&child_path).unwrap().unwrap();
        std::fs::write(fixture.dir.path().join(".git/index"), b"invalid index").unwrap();
        let result = child.inspect_pull_replay();
        assert!(result.is_err() || result.unwrap().blockers.contains(&PullReplayBlocker::IsSubmodule));
    }

    #[test]
    fn newly_added_gitlink_invalidates_snapshot_before_fetch() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let head = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["update-index", "--add", "--cacheinfo", "160000", &head, "added-module"]);
        assert!(repo.inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::SubmodulesPresent));
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[test]
    fn intermediate_local_gitlink_blocks_replay() {
        let fixture = divergent(false);
        let head = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["update-index", "--add", "--cacheinfo", "160000", &head, "transient-module"]);
        fixture.git(&["commit", "-qm", "add transient module"]);
        fixture.git(&["rm", "--cached", "-q", "transient-module"]);
        fixture.git(&["commit", "-qm", "remove transient module"]);
        assert!(fixture.repo().inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::SubmodulesPresent));
    }

    #[test]
    fn newly_fetched_gitlink_invalidates_confirmed_snapshot() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let head = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["switch", "-q", "remote-work"]);
        let remote_head = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["update-index", "--add", "--cacheinfo", "160000", &remote_head, "new-module"]);
        fixture.git(&["commit", "-qm", "add gitlink"]);
        fixture.git(&["push", "-q", "origin", "HEAD:refs/heads/main"]);
        fixture.git(&["switch", "-q", "main"]);
        assert!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
        assert!(repo.pull_replay_state().unwrap().is_none());
        assert!(repo.inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::SubmodulesPresent));
    }

    #[test]
    fn nested_submodule_is_blocked() {
        let (fixture, _, _) = divergent_with_submodule();
        let child = fixture.dir.path().join("module");
        let source = fixture.dir.path().join(".git/submodule-source");
        fixture.git(&[
            "-C",
            child.to_str().unwrap(),
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            source.to_str().unwrap(),
            "nested",
        ]);
        let nested = Repo::discover(&child.join("nested")).unwrap().unwrap();
        assert!(nested.inspect_pull_replay().unwrap().blockers.contains(&PullReplayBlocker::IsSubmodule));
        assert!(
            Repo::discover(&child)
                .unwrap()
                .unwrap()
                .inspect_pull_replay()
                .unwrap()
                .blockers
                .contains(&PullReplayBlocker::SubmodulesPresent)
        );
    }

    #[test]
    fn replay_blocks_real_submodule_init_and_sync_until_state_cleared() {
        let (fixture, _, _) = divergent_with_submodule();
        fixture.git(&["submodule", "deinit", "-f", "--", "module"]);
        let repo = fixture.repo();
        let cancel = ide_core::CancellationToken::new();
        install_legacy_replay_state(&fixture.dir.path().join(".git"));
        let init_error = repo.init_submodules(&cancel, &|_| {}).unwrap_err();
        assert!(init_error.message.contains("pull replay"), "{init_error:?}");
        let sync_error = repo.sync_submodules(&cancel, &|_| {}).unwrap_err();
        assert!(sync_error.message.contains("pull replay"), "{sync_error:?}");
        assert!(!fixture.dir.path().join("module/.git").exists());
        std::fs::remove_file(fixture.dir.path().join(".git/gitidea-pull-replay.json")).unwrap();
        repo.sync_submodules(&cancel, &|_| {}).unwrap();
        repo.init_submodules(&cancel, &|_| {}).unwrap();
        assert_eq!(std::fs::read_to_string(fixture.dir.path().join("module/child.txt")).unwrap(), "first\n");
    }

    #[test]
    fn replay_blocks_submodule_index_rollback_and_preserves_staged_gitlink() {
        let (fixture, first, second) = divergent_with_submodule();
        let repo = fixture.repo();
        install_legacy_replay_state(&fixture.dir.path().join(".git"));
        let path = fixture.dir.path().join("module");
        fixture.git(&["update-index", "--cacheinfo", "160000", &second, "module"]);
        let error = repo.rollback_submodule(&path, ide_vcs::SubmoduleRollbackSource::Head, false).unwrap_err();
        assert!(error.message.contains("pull replay"), "{error:?}");
        assert_eq!(fixture.git(&["rev-parse", ":module"]), second);
        std::fs::remove_file(fixture.dir.path().join(".git/gitidea-pull-replay.json")).unwrap();
        fixture.git(&["update-index", "--cacheinfo", "160000", &second, "module"]);
        repo.rollback_submodule(&path, ide_vcs::SubmoduleRollbackSource::Head, false).unwrap();
        assert_eq!(fixture.git(&["rev-parse", ":module"]), first);
    }

    #[test]
    fn recursive_submodule_sync_blocks_child_replay_before_config_writes() {
        let (fixture, _, _) = divergent_with_submodule();
        let path = fixture.dir.path().join("module");
        let module = path.to_str().unwrap();
        fixture.git(&["-C", module, "config", "user.name", "Test"]);
        fixture.git(&["-C", module, "config", "user.email", "test@example.invalid"]);
        fixture.git(&["-C", module, "config", "protocol.file.allow", "always"]);
        fixture.git(&["-C", module, "fetch", "-q", "origin"]);
        std::fs::write(path.join("child.txt"), "local\n").unwrap();
        fixture.git(&["-C", module, "add", "child.txt"]);
        fixture.git(&["-C", module, "commit", "-qm", "local"]);
        let child = Repo::discover(&path).unwrap().unwrap();
        child.set_execution_allowed(true);
        let cancel = ide_core::CancellationToken::new();
        let child_git_dir = fixture.git(&["-C", module, "rev-parse", "--absolute-git-dir"]);
        install_legacy_replay_state(Path::new(&child_git_dir));
        let old = fixture.git(&["config", "--get", "submodule.module.url"]);
        let replacement = fixture.dir.path().join(".git/other-source");
        fixture.git(&["config", "-f", ".gitmodules", "submodule.module.url", replacement.to_str().unwrap()]);
        let parent = fixture.repo();
        let error = parent.sync_submodules(&cancel, &|_| {}).unwrap_err();
        assert!(error.message.contains("pull replay"), "{error:?}");
        assert_eq!(fixture.git(&["config", "--get", "submodule.module.url"]), old);
        std::fs::remove_file(Path::new(&child_git_dir).join("gitidea-pull-replay.json")).unwrap();
        parent.sync_submodules(&cancel, &|_| {}).unwrap();
        assert_eq!(fixture.git(&["config", "--get", "submodule.module.url"]), replacement.to_str().unwrap());
    }

    #[test]
    fn replay_blocks_lfs_before_git_lfs_is_invoked() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let error = repo.pull_lfs(&cancel, &|_| {}).unwrap_err();
        assert!(error.message.contains("pull replay"), "{error:?}");
        repo.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
        if Command::new("git").args(["lfs", "version"]).output().unwrap().status.success() {
            repo.pull_lfs(&cancel, &|_| {}).unwrap();
        } else {
            let normal = repo.pull_lfs(&cancel, &|_| {}).unwrap_err();
            assert!(!normal.message.contains("pull replay"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn forced_replay_child_process() {
        let Some(root) = std::env::var_os("GITIDEA_REPLAY_CRASH_TEST_ROOT") else { return };
        let root = std::path::PathBuf::from(root);
        let repo = Repo::discover(&root).unwrap().unwrap();
        repo.set_execution_allowed(true);
        let snapshot = repo.pull_replay_snapshot().unwrap();
        repo.set_git_executable(Some(&root.join(".git/block-after-read-tree")));
        let _ = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
    }

    #[cfg(unix)]
    #[test]
    fn replay_fetch_blocks_concurrent_discard_before_state_exists() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let fixture = divergent(false);
        fixture.write("file.txt", "dirty while fetching\n");
        let wrapper = fixture.dir.path().join(".git/block-after-read-tree");
        let entered = fixture.dir.path().join(".git/fetch-lock-entered");
        let release = fixture.dir.path().join(".git/fetch-lock-release");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = fetch ]; then\n touch '{0}'\n while [ ! -f '{1}' ]; do sleep 0.05; done\n exit 1\nfi\nexec git \"$@\"\n", entered.display(), release.display())).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::forced_replay_child_process", "--nocapture"])
            .env("GITIDEA_REPLAY_CRASH_TEST_ROOT", fixture.dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !entered.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        let reached = entered.exists();
        let repo = fixture.repo();
        let no_state = repo.pull_replay_state().unwrap().is_none();
        let result = repo.discard(&[fixture.dir.path().join("file.txt")]);
        let content = std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap();
        std::fs::write(&release, "go").unwrap();
        let status = child.wait().unwrap();
        assert!(reached, "fetch checkpoint not reached");
        assert!(status.success());
        assert!(no_state);
        assert!(result.unwrap_err().message.contains("pull replay lock unavailable"));
        assert_eq!(content, "dirty while fetching\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn killed_before_state_reports_manual_recovery_guidance() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let fixture = divergent(false);
        let wrapper = fixture.dir.path().join(".git/block-after-read-tree");
        let entered = fixture.dir.path().join(".git/fetch-entered");
        let release = fixture.dir.path().join(".git/fetch-release");
        let exited = fixture.dir.path().join(".git/fetch-exited");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = fetch ]; then\n touch '{0}'\n while [ ! -f '{1}' ]; do sleep 0.05; done\n touch '{2}'\n exit 1\nfi\nexec git \"$@\"\n", entered.display(), release.display(), exited.display())).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::forced_replay_child_process", "--nocapture"])
            .env("GITIDEA_REPLAY_CRASH_TEST_ROOT", fixture.dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !entered.exists() && Instant::now() < deadline {
            assert!(child.try_wait().unwrap().is_none(), "replay exited before fetch checkpoint");
            std::thread::sleep(Duration::from_millis(25));
        }
        if !entered.exists() {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("fetch checkpoint timed out");
        }
        child.kill().unwrap();
        child.wait().unwrap();
        let repo = fixture.repo();
        let no_state = repo.pull_replay_state().unwrap().is_none();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let result = repo.start_pull_replay_with_action(
            &snapshot,
            true,
            ide_core::workflow_settings::EmptyCherryPickAction::default(),
            &ide_core::CancellationToken::new(),
            &|_| {},
        );
        std::fs::write(&release, "go").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !exited.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(exited.exists(), "fetch wrapper did not exit");
        assert!(no_state);
        let error = result.unwrap_err();
        assert!(error.message.contains("Restart the operating system"), "{error:?}");
        assert!(error.message.contains("back up the entire worktree and Git directory"), "{error:?}");
        assert!(error.message.contains("gitidea-pull-replay-active"), "{error:?}");
        assert!(fixture.dir.path().join(".git/gitidea-pull-replay-active").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn killed_parent_does_not_recover_while_old_tree_writer_runs() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let fixture = divergent(false);
        fixture.write("file.txt", "dirty before crash\n");
        let wrapper = fixture.dir.path().join(".git/block-after-read-tree");
        let entered = fixture.dir.path().join(".git/writer-entered");
        let release = fixture.dir.path().join(".git/writer-release");
        let exited = fixture.dir.path().join(".git/writer-exited");
        std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = read-tree ]; then\n touch '{0}'\n while [ ! -f '{1}' ]; do sleep 0.05; done\n git \"$@\"\n touch '{2}'\n exit 0\nfi\nexec git \"$@\"\n", entered.display(), release.display(), exited.display())).unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::forced_replay_child_process", "--nocapture"])
            .env("GITIDEA_REPLAY_CRASH_TEST_ROOT", fixture.dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !entered.exists() && Instant::now() < deadline {
            assert!(child.try_wait().unwrap().is_none(), "replay exited before writer checkpoint");
            std::thread::sleep(Duration::from_millis(25));
        }
        if !entered.exists() {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("writer checkpoint timed out");
        }
        child.kill().unwrap();
        child.wait().unwrap();
        let branch_lock = fixture.dir.path().join(".git/refs/heads/main.lock");
        let deadline = Instant::now() + Duration::from_secs(5);
        while branch_lock.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        let branch_lock_released = !branch_lock.exists();
        let repo = fixture.repo();
        let result = repo.recover_saved_pull_replay();
        let state = repo.pull_replay_state().unwrap();
        let backup_retained =
            state.as_ref().is_some_and(|state| !fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
        let saved_changes_retained = fixture.dir.path().join(".git/gitidea-saved-changes").exists();
        std::fs::write(&release, "go").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !exited.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(exited.exists(), "writer did not exit");
        assert!(branch_lock_released, "reference transaction did not release its lock");
        assert!(result.is_err(), "recovery succeeded while old writer was alive");
        assert!(state.is_some(), "recovery discarded state while old writer was alive");
        assert!(backup_retained, "recovery discarded backup while old writer was alive");
        assert!(saved_changes_retained, "recovery discarded saved changes while old writer was alive");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn killed_tree_move_recovers_only_unchanged_owned_head_lock() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        for mode in 0..3 {
            let fixture = divergent(false);
            fixture.write("file.txt", "dirty before crash\n");
            let wrapper = fixture.dir.path().join(".git/block-after-read-tree");
            let entered = fixture.dir.path().join(".git/replay-kill-entered");
            let exited = fixture.dir.path().join(".git/replay-kill-wrapper-exited");
            std::fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$5\" = read-tree ]; then\n git \"$@\" || exit $?\n touch '{0}'\n parent=$PPID\n while kill -0 \"$parent\" 2>/dev/null; do sleep 0.05; done\n touch '{1}'\n exit 1\nfi\nexec git \"$@\"\n", entered.display(), exited.display())).unwrap();
            std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tests::forced_replay_child_process", "--nocapture"])
                .env("GITIDEA_REPLAY_CRASH_TEST_ROOT", fixture.dir.path())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let until = Instant::now() + Duration::from_secs(15);
            while !entered.exists() && Instant::now() < until {
                if let Some(status) = child.try_wait().unwrap() {
                    panic!("child exited before checkpoint: {status}");
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            if !entered.exists() {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("child did not reach tree move");
            }
            let live_repo = fixture.repo();
            let error = live_repo.recover_saved_pull_replay().unwrap_err();
            assert!(error.message.contains("pull replay lock unavailable"), "{error:?}");
            assert!(fixture.dir.path().join(".git/HEAD.lock").exists());
            child.kill().unwrap();
            child.wait().unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while !exited.exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(25));
            }
            assert!(exited.exists(), "wrapper did not stop after its parent died");
            let repo = fixture.repo();
            assert!(repo.recover_saved_pull_replay().is_err());
            assert!(repo.pull_replay_state().unwrap().is_some());
            std::fs::remove_file(fixture.dir.path().join(".git/gitidea-pull-replay-active")).unwrap();
            let state = repo.pull_replay_state().unwrap().unwrap();
            assert!(matches!(state.phase, ide_vcs::PullReplayPhase::Moving));
            assert!(!fixture.git(&["rev-parse", &state.backup_ref]).is_empty());
            let lock = fixture.dir.path().join(".git/HEAD.lock");
            assert!(lock.exists());
            if mode != 0 {
                let expected = if mode == 1 {
                    std::fs::write(&lock, "foreign modification").unwrap();
                    b"foreign modification".to_vec()
                } else {
                    let bytes = std::fs::read(&lock).unwrap();
                    std::fs::rename(&lock, fixture.dir.path().join(".git/original-head-lock")).unwrap();
                    std::fs::write(&lock, &bytes).unwrap();
                    bytes
                };
                let error = repo.recover_saved_pull_replay().unwrap_err();
                assert!(error.message.contains("HEAD.lock"), "{error:?}");
                assert_eq!(std::fs::read(&lock).unwrap(), expected);
                assert!(repo.pull_replay_state().unwrap().is_some());
            } else {
                repo.recover_saved_pull_replay().unwrap();
                assert!(!lock.exists());
                assert!(repo.pull_replay_state().unwrap().is_none());
                assert_eq!(
                    std::fs::read_to_string(fixture.dir.path().join("file.txt")).unwrap(),
                    "dirty before crash\n"
                );
            }
        }
    }

    #[test]
    fn aborted_replay_records_reverse_transition_in_head_reflog() {
        let fixture = divergent(true);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let original = snapshot.inspection.local_tip.clone().unwrap();
        let target = snapshot.inspection.upstream_tip.clone().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &cancel,
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        repo.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
        let log = std::fs::read_to_string(fixture.dir.path().join(".git/logs/HEAD")).unwrap();
        assert!(log.lines().any(|line| line.starts_with(&format!("{original} {target} "))));
        assert!(log.lines().any(|line| line.starts_with(&format!("{target} {original} "))));
    }

    #[test]
    fn missing_head_reflog_stops_before_tree_move_and_can_recover() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let original = fixture.git(&["rev-parse", "HEAD"]);
        std::fs::remove_file(fixture.dir.path().join(".git/logs/HEAD")).unwrap();
        let error = repo
            .start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {},
            )
            .unwrap_err();
        assert!(error.message.contains("HEAD reflog"));
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
        repo.recover_saved_pull_replay().unwrap();
        assert!(repo.pull_replay_state().unwrap().is_none());
    }

    #[test]
    fn head_reflog_move_is_compared_with_branch_reflog() {
        let fixture = divergent(false);
        let repo = fixture.repo();
        let snapshot = repo.pull_replay_snapshot().unwrap();
        let original = snapshot.inspection.local_tip.clone().unwrap();
        let target = snapshot.inspection.upstream_tip.clone().unwrap();
        assert!(matches!(
            repo.start_pull_replay_with_action(
                &snapshot,
                true,
                ide_core::workflow_settings::EmptyCherryPickAction::default(),
                &ide_core::CancellationToken::new(),
                &|_| {}
            )
            .unwrap(),
            ide_vcs::PullReplayOutcome::Completed
        ));
        let transition = format!("{original} {target} ");
        let branch_log = std::fs::read_to_string(fixture.dir.path().join(".git/logs/refs/heads/main")).unwrap();
        let head_log = std::fs::read_to_string(fixture.dir.path().join(".git/logs/HEAD")).unwrap();
        assert!(branch_log.lines().any(|line| line.starts_with(&transition)));
        assert!(
            head_log.lines().any(|line| line.starts_with(&transition)),
            "HEAD reflog is missing the branch transition"
        );
    }

    #[test]
    fn pending_replay_branch_cannot_be_renamed_from_any_worktree() {
        for linked in [false, true] {
            let fixture = divergent(true);
            if linked {
                fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
                fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
            }
            let primary = fixture.repo();
            let holder = if linked {
                let repo = Repo::discover(&fixture.dir.path().join("other")).unwrap().unwrap();
                repo.set_execution_allowed(true);
                repo
            } else {
                fixture.repo()
            };
            let snapshot = holder.pull_replay_snapshot().unwrap();
            let cancel = ide_core::CancellationToken::new();
            assert!(matches!(
                holder
                    .start_pull_replay_with_action(
                        &snapshot,
                        true,
                        ide_core::workflow_settings::EmptyCherryPickAction::default(),
                        &cancel,
                        &|_| {}
                    )
                    .unwrap(),
                ide_vcs::PullReplayOutcome::Paused { .. }
            ));
            let branch = if linked { "secondary" } else { "main" };
            let before = fixture.git(&["rev-parse", branch]);
            primary.rename_branch("remote-work", "unrelated-renamed", false).unwrap();
            assert!(primary.rename_branch(branch, "renamed", false).is_err());
            assert_eq!(fixture.git(&["rev-parse", branch]), before);
            assert!(holder.pull_replay_state().unwrap().is_some());
            holder.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
        }
    }

    #[test]
    fn pending_replay_branch_cannot_be_overwritten_even_when_ignoring_worktrees() {
        let fixture = divergent(true);
        fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
        fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
        let primary = fixture.repo();
        let holder = Repo::discover(&fixture.dir.path().join("other")).unwrap().unwrap();
        holder.set_execution_allowed(true);
        let snapshot = holder.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            holder
                .start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {}
                )
                .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let before = fixture.git(&["rev-parse", "secondary"]);
        let options = ide_vcs::CheckoutOptions { ignore_other_worktrees: true, ..Default::default() };
        assert!(primary.create_branch_with("secondary", Some("main"), Some(&options), true, None).is_err());
        assert_eq!(fixture.git(&["rev-parse", "secondary"]), before);
        assert!(holder.pull_replay_state().unwrap().is_some());
        assert!(holder.create_branch_with("secondary", Some("main"), Some(&options), true, None).is_err());
        holder.abort_pull_replay_confirmed(true, &cancel, &|_| {}).unwrap();
        let result = primary.create_branch_with("secondary", Some("origin/main"), Some(&options), true, None).unwrap();
        assert!(matches!(result.checkout, ide_vcs::CheckoutOutcome::Done));
        assert_eq!(fixture.git(&["rev-parse", "secondary"]), fixture.git(&["rev-parse", "origin/main"]));
    }

    #[test]
    fn missing_worktree_without_replay_does_not_block_branch_rename() {
        for native in [true, false] {
            let fixture = Fixture::new();
            fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
            std::fs::rename(fixture.dir.path().join("other"), fixture.dir.path().join("moved")).unwrap();
            assert!(fixture.git(&["worktree", "list", "--porcelain"]).contains("prunable"));
            if native {
                fixture.git(&["branch", "-m", "secondary", "renamed"]);
            } else {
                fixture.repo().rename_branch("secondary", "renamed", false).unwrap();
            }
            assert!(!fixture.git(&["rev-parse", "refs/heads/renamed"]).is_empty());
        }
    }

    #[test]
    fn missing_worktree_with_pending_replay_keeps_its_branch() {
        let fixture = divergent(true);
        fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
        fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
        let holder = Repo::discover(&fixture.dir.path().join("other")).unwrap().unwrap();
        holder.set_execution_allowed(true);
        let snapshot = holder.pull_replay_snapshot().unwrap();
        let cancel = ide_core::CancellationToken::new();
        assert!(matches!(
            holder
                .start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &cancel,
                    &|_| {}
                )
                .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let before = fixture.git(&["rev-parse", "secondary"]);
        std::fs::rename(fixture.dir.path().join("other"), fixture.dir.path().join("moved")).unwrap();
        let error = fixture.repo().rename_branch("secondary", "renamed", false).unwrap_err();
        assert!(error.message.contains("pull replay"), "{error}");
        assert_eq!(fixture.git(&["rev-parse", "secondary"]), before);
    }

    #[test]
    fn recreated_worktree_directory_checks_registered_replay_state() {
        for pending in [false, true] {
            let fixture = if pending { divergent(true) } else { Fixture::new() };
            fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
            if pending {
                fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
                let holder = Repo::discover(&fixture.dir.path().join("other")).unwrap().unwrap();
                holder.set_execution_allowed(true);
                let snapshot = holder.pull_replay_snapshot().unwrap();
                assert!(matches!(
                    holder
                        .start_pull_replay_with_action(
                            &snapshot,
                            true,
                            ide_core::workflow_settings::EmptyCherryPickAction::default(),
                            &ide_core::CancellationToken::new(),
                            &|_| {}
                        )
                        .unwrap(),
                    ide_vcs::PullReplayOutcome::Paused { .. }
                ));
            }
            let before = fixture.git(&["rev-parse", "secondary"]);
            std::fs::rename(fixture.dir.path().join("other"), fixture.dir.path().join("moved")).unwrap();
            std::fs::create_dir(fixture.dir.path().join("other")).unwrap();
            let result = fixture.repo().rename_branch("secondary", "renamed", false);
            if pending {
                assert!(result.unwrap_err().message.contains("pull replay"));
                assert_eq!(fixture.git(&["rev-parse", "secondary"]), before);
            } else {
                result.unwrap();
                assert_eq!(fixture.git(&["rev-parse", "renamed"]), before);
            }
        }
    }

    #[test]
    fn relative_worktree_gitdir_supports_branch_rename() {
        for native in [true, false] {
            let fixture = Fixture::new();
            fixture.git(&["worktree", "add", "--relative-paths", "-q", "-b", "secondary", "other", "main"]);
            let gitdir = std::fs::read_to_string(fixture.dir.path().join(".git/worktrees/other/gitdir")).unwrap();
            assert!(!Path::new(gitdir.trim()).is_absolute());
            if native {
                fixture.git(&["branch", "-m", "secondary", "renamed"]);
            } else {
                fixture.repo().rename_branch("secondary", "renamed", false).unwrap();
            }
            assert!(!fixture.git(&["rev-parse", "renamed"]).is_empty());
        }
    }

    #[test]
    fn unrelated_broken_worktree_gitdir_does_not_block_rename() {
        for native in [true, false] {
            let fixture = Fixture::new();
            fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
            fixture.git(&["worktree", "add", "-q", "-b", "unrelated", "broken", "main"]);
            let broken = fixture.dir.path().join(".git/worktrees/broken/gitdir");
            std::fs::rename(&broken, broken.with_extension("saved")).unwrap();
            if native {
                fixture.git(&["branch", "-m", "secondary", "renamed"]);
            } else {
                fixture.repo().rename_branch("secondary", "renamed", false).unwrap();
            }
            assert!(!fixture.git(&["rev-parse", "renamed"]).is_empty());
        }
    }

    #[test]
    fn relative_worktree_with_pending_replay_blocks_branch_rename() {
        let fixture = divergent(true);
        fixture.git(&["worktree", "add", "--relative-paths", "-q", "-b", "secondary", "other", "main"]);
        fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
        let holder = Repo::discover(&fixture.dir.path().join("other")).unwrap().unwrap();
        holder.set_execution_allowed(true);
        let snapshot = holder.pull_replay_snapshot().unwrap();
        assert!(matches!(
            holder
                .start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &ide_core::CancellationToken::new(),
                    &|_| {}
                )
                .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let before = fixture.git(&["rev-parse", "secondary"]);
        assert!(
            fixture.repo().rename_branch("secondary", "renamed", false).unwrap_err().message.contains("pull replay")
        );
        assert_eq!(fixture.git(&["rev-parse", "secondary"]), before);
    }

    #[test]
    fn target_broken_gitdir_with_pending_replay_blocks_branch_rename() {
        let fixture = divergent(true);
        fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
        fixture.git(&["branch", "--set-upstream-to=origin/main", "secondary"]);
        let holder = Repo::discover(&fixture.dir.path().join("other")).unwrap().unwrap();
        holder.set_execution_allowed(true);
        let snapshot = holder.pull_replay_snapshot().unwrap();
        assert!(matches!(
            holder
                .start_pull_replay_with_action(
                    &snapshot,
                    true,
                    ide_core::workflow_settings::EmptyCherryPickAction::default(),
                    &ide_core::CancellationToken::new(),
                    &|_| {}
                )
                .unwrap(),
            ide_vcs::PullReplayOutcome::Paused { .. }
        ));
        let before = fixture.git(&["rev-parse", "secondary"]);
        let gitdir = fixture.dir.path().join(".git/worktrees/other/gitdir");
        std::fs::rename(&gitdir, gitdir.with_extension("saved")).unwrap();
        assert!(fixture.repo().rename_branch("secondary", "renamed", false).is_err());
        assert_eq!(fixture.git(&["rev-parse", "secondary"]), before);
    }

    #[test]
    fn ordinary_file_in_worktree_registry_does_not_block_rename() {
        for native in [true, false] {
            let fixture = Fixture::new();
            fixture.git(&["worktree", "add", "-q", "-b", "secondary", "other", "main"]);
            std::fs::write(fixture.dir.path().join(".git/worktrees/ordinary-file"), "not a worktree\n").unwrap();
            if native {
                fixture.git(&["branch", "-m", "secondary", "renamed"]);
            } else {
                fixture.repo().rename_branch("secondary", "renamed", false).unwrap();
            }
            assert!(!fixture.git(&["rev-parse", "renamed"]).is_empty());
        }
    }

    #[test]
    fn invalid_index_fails_closed() {
        let fixture = Fixture::new();
        let repo = fixture.repo();
        std::fs::write(Path::new(fixture.dir.path()).join(".git/index"), b"invalid index").unwrap();
        assert!(repo.inspect_pull_replay().is_err());
    }
}
