use super::*;

#[test]
fn smart_cherry_pick_restore_failure_without_unmerged_returns_error() {
    let fx = Fixture::new();
    fx.write("a.txt", "base\n");
    fx.commit_all("base");
    fx.git(&["checkout", "-q", "-b", "topic"]);
    fx.write("topic.txt", "topic\n");
    let topic = fx.commit_all("topic change");
    fx.git(&["checkout", "-q", "main"]);
    fx.write("local.txt", "local\n");
    fx.git(&["add", "local.txt"]);
    fx.write(".git/hooks/post-commit", "#!/bin/sh\nprintf '{broken' > .git/gitidea-saved-changes\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(fx.path(".git/hooks/post-commit"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let repo = fx.repo();
    let (cancel, out) = quiet();
    let err = repo.cherry_pick_outcome(&[topic], CherryPickOptions::default(), true, &cancel, &out).unwrap_err();
    assert_ne!(err.kind, ide_core::error::ErrorKind::Cancelled);
    assert_eq!(fx.git(&["log", "-1", "--format=%s"]), "topic change");
    assert_eq!(repo.operation().unwrap(), None);
    assert!(fx.git(&["diff", "--name-only", "--diff-filter=U"]).is_empty());
    assert_eq!(fx.read(".git/gitidea-saved-changes"), "{broken");
    assert!(!fx.path("local.txt").exists());
    assert_eq!(repo.stashes().unwrap().len(), 1);
}
