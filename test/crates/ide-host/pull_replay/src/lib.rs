#[cfg(test)]
mod tests {
    use ide_core::RequestId;
    use ide_host::{
        Host, HostConfig,
        ops::{Channel, vcs},
    };
    use ide_workspace::settings::SettingsScope;
    use std::{path::Path, process::Command, sync::Arc, time::Duration};

    fn git(root: &Path, args: &[&str]) -> String {
        let output = Command::new("git").current_dir(root).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn ordinary_file_creation_does_not_require_writable_git_directory() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let host = Host::new(HostConfig {
            config_dir: temp.path().join("config"),
            data_dir: temp.path().join("data"),
            local_data_dir: temp.path().join("data"),
            languages: Arc::new(ide_host::language::LanguageRegistry::load(None).unwrap()),
            sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
            owner: |window| window,
            runtime: tokio::runtime::Handle::current(),
            project_environment: false,
        });
        host.trust.decide(&root, true, false).unwrap();
        let project = host.open_project("main", &root).unwrap();
        for _ in 0..500 {
            if project.repos().primary().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(project.repos().primary().is_some());
        let git_dir = root.join(".git");
        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let file = root.join("new.txt");
        let result = ide_host::ops::fs::fs_create_file(&host, "main", file.clone());
        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_ok(), "ordinary file creation failed with read-only .git: {result:?}");
        assert!(file.exists());
    }

    #[tokio::test]
    async fn unrelated_nested_repository_is_not_blocked_by_parent_replay() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&nested, &["init", "-q", "-b", "main"]);
        let host = Host::new(HostConfig {
            config_dir: temp.path().join("config"),
            data_dir: temp.path().join("data"),
            local_data_dir: temp.path().join("data"),
            languages: Arc::new(ide_host::language::LanguageRegistry::load(None).unwrap()),
            sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
            owner: |window| window,
            runtime: tokio::runtime::Handle::current(),
            project_environment: false,
        });
        host.trust.decide(&root, true, false).unwrap();
        let project = host.open_project("main", &root).unwrap();
        for _ in 0..500 {
            if project.repos().at_root(&nested).is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(project.repos().at_root(&nested).is_some());
        std::fs::write(root.join(".git/gitidea-pull-replay-active"), "").unwrap();
        let file = nested.join("new.txt");
        let result = ide_host::ops::fs::fs_create_file(&host, "main", file.clone());
        assert!(result.is_ok(), "unrelated nested repository was blocked: {result:?}");
        assert!(file.exists());
    }

    #[tokio::test]
    async fn moving_a_repository_must_not_strand_replay_marker() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let nested = root.join("nested");
        let destination = root.join("moved");
        std::fs::create_dir_all(&nested).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&nested, &["init", "-q", "-b", "main"]);
        let host = Host::new(HostConfig {
            config_dir: temp.path().join("config"),
            data_dir: temp.path().join("data"),
            local_data_dir: temp.path().join("data"),
            languages: Arc::new(ide_host::language::LanguageRegistry::load(None).unwrap()),
            sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
            owner: |window| window,
            runtime: tokio::runtime::Handle::current(),
            project_environment: false,
        });
        host.trust.decide(&root, true, false).unwrap();
        let project = host.open_project("main", &root).unwrap();
        for _ in 0..500 {
            if project.repos().at_root(&nested).is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(project.repos().at_root(&nested).is_some(), "nested repository was not discovered");
        ide_host::ops::fs::fs_rename(&host, "main", nested, destination.clone()).await.unwrap();
        assert!(!destination.join(".git/gitidea-pull-replay-active").exists(), "normal move stranded an active marker");
    }

    #[tokio::test]
    async fn pull_replay_uses_global_create_empty_setting() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["config", "user.name", "Test"]);
        git(&root, &["config", "user.email", "test@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("file.txt"), "original\n").unwrap();
        git(&root, &["add", "file.txt"]);
        git(&root, &["commit", "-qm", "base"]);
        let remote = temp.path().join("remote.git");
        git(&root, &["init", "--bare", "-q", remote.to_str().unwrap()]);
        git(&root, &["remote", "add", "origin", remote.to_str().unwrap()]);
        git(&root, &["push", "-qu", "origin", "main"]);
        git(&root, &["switch", "-qc", "remote-work"]);
        std::fs::write(root.join("file.txt"), "same change\n").unwrap();
        git(&root, &["commit", "-qam", "remote change"]);
        git(&root, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
        git(&root, &["fetch", "-q", "origin"]);
        git(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("file.txt"), "same change\n").unwrap();
        git(&root, &["commit", "-qam", "equivalent local change"]);
        std::fs::write(root.join("later.txt"), "later\n").unwrap();
        git(&root, &["add", "later.txt"]);
        git(&root, &["commit", "-qm", "later local change"]);

        let host = Host::new(HostConfig {
            config_dir: temp.path().join("config"),
            data_dir: temp.path().join("data"),
            local_data_dir: temp.path().join("data"),
            languages: Arc::new(ide_host::language::LanguageRegistry::load(None).unwrap()),
            sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
            owner: |window| window,
            runtime: tokio::runtime::Handle::current(),
            project_environment: false,
        });
        host.global_settings
            .set(SettingsScope::Global, "vcs.git.emptyCherryPick", serde_json::json!("createEmpty"))
            .unwrap();
        host.trust.decide(&root, true, false).unwrap();
        let project = host.open_project("main", &root).unwrap();
        for _ in 0..500 {
            if project.repos().primary().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(project.repos().primary().is_some());
        let snapshot = vcs::vcs_pull_replay_snapshot(&host, "main", None).await.unwrap();
        let result =
            vcs::vcs_pull_replay_start(&host, "main", None, RequestId::next(), snapshot, true, Channel::new(|_| {}))
                .await
                .unwrap();
        assert!(matches!(result, ide_vcs::PullReplayOutcome::Completed));
        assert_eq!(git(&root, &["rev-list", "--count", "origin/main..HEAD"]), "2");
        assert_eq!(git(&root, &["show", "-s", "--format=%s", "HEAD^"]), "equivalent local change");
        assert_eq!(git(&root, &["rev-parse", "HEAD~1^{tree}"]), git(&root, &["rev-parse", "HEAD~2^{tree}"]));
    }
}
