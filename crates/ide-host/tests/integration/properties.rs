use crate::common;

use ide_core::{ChangeSet, TextChange};
use ide_host::{
    Host,
    ops::{doc, vcs},
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git").current_dir(root).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn host(base: &Path) -> Host {
    Host::new(common::host_config(base))
}

// Changing the conversion setting leaves an unsaved document on the codec it was opened with, and
// saving keeps it; staging hunks must read the working file that way too, like the index side.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn staging_hunks_reads_the_working_file_with_a_pinned_conversion() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let root = base.join("project");
    std::fs::create_dir(&root).unwrap();
    git(&root, &["init", "-b", "main"]);
    git(&root, &["config", "user.name", "Test"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    git(&root, &["config", "commit.gpgsign", "false"]);
    git(&root, &["config", "core.autocrlf", "false"]);
    let path = root.join("messages.properties");
    std::fs::write(&path, "hello=\\u4F60\na=1\nb=1\nc=1\nd=1\nlast=1\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "Properties"]);
    let host = host(&base);
    host.trust.decide(&root, true, false).unwrap();
    let project = host.open_project("main", &root).unwrap();
    project.refresh_repositories();
    assert_eq!(project.repos().roots(), vec![root.clone()]);
    let opened = doc::doc_open(&host, "main", path.clone()).await.unwrap();
    // "last=1" -> "last=2", left unsaved while the setting changes.
    doc::doc_edit(
        &host,
        "main",
        opened.id,
        opened.version,
        ChangeSet { changes: vec![TextChange { from: 34, to: 35, insert: "2".into() }] },
    )
    .await
    .unwrap();
    let mut defaults = (*project.documents.file_defaults()).clone();
    defaults.native_to_ascii = true;
    project.documents.set_file_defaults(defaults);
    project.documents.reload_properties();
    // The diff editor saves before staging.
    doc::doc_save(&host, "main", opened.id).await.unwrap();
    assert!(!project.documents.native_to_ascii_for(&path));
    let saved = "hello=\\u4F60\na=1\nb=1\nc=1\nd=1\nlast=2\n";
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    vcs::vcs_stage_hunks(&host, "main", path.clone(), vec![0]).await.unwrap();
    let repo = ide_vcs::Repo::discover(&root).unwrap().unwrap();
    assert_eq!(String::from_utf8(repo.file_bytes_at(&path, Some(":0")).unwrap().unwrap()).unwrap(), saved);
    host.close_project("main");
}
