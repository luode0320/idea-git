//! Downloading files and folders of a remote project into a local folder over SFTP.

use ide_core::{CancellationToken, IdeError, IdeResult, error::ErrorKind};
use ide_ssh::{RemoteEntry, RemoteFs};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Files and folders downloaded into a local folder, or the ones that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TransferReport {
    pub files: u32,
    /// Files left alone: outside every selected item, or a name that would leave the target folder.
    pub skipped: u32,
    pub errors: Vec<TransferError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TransferError {
    pub path: String,
    pub message: String,
}

impl TransferReport {
    fn fail(&mut self, path: impl Into<String>, e: IdeError) {
        self.errors.push(TransferError { path: path.into(), message: e.message });
    }
}

/// Copies `remotes` (folders recursively) into the local folder `dir`, each under its own name,
/// without the remote path above it. Existing files are replaced only once the new copy is
/// complete, so a cancelled or failed download leaves the previous file untouched. Nothing is
/// written outside `dir`, even through a local symbolic link inside it.
pub async fn download_into(
    fs: &RemoteFs,
    remotes: &[String],
    dir: &Path,
    cancel: &CancellationToken,
    progress: &mut (dyn FnMut(&str, usize, usize) + Send),
) -> IdeResult<TransferReport> {
    if cancel.is_cancelled() {
        return Err(IdeError::cancelled());
    }
    let mut report = TransferReport::default();
    let mut folders = Vec::new();
    let mut jobs = Vec::new();
    for remote in remotes {
        let Some(top) = download_target(dir, remote, remote) else {
            report.skipped += 1;
            continue;
        };
        match fs.stat(remote).await {
            Ok(Some(e)) if e.is_dir => {
                folders.push(top);
                let mut entries = Vec::new();
                if let Err(e) = remote_tree(fs, remote, cancel, &mut entries).await {
                    if e.kind == ErrorKind::Cancelled {
                        return Err(e);
                    }
                    report.fail(remote.clone(), e);
                }
                for entry in entries {
                    match download_target(dir, remote, &entry.path) {
                        Some(local) if entry.is_dir => folders.push(local),
                        Some(local) => jobs.push((entry.path, local)),
                        None => report.skipped += 1,
                    }
                }
            }
            Ok(Some(_)) => jobs.push((remote.clone(), top)),
            Ok(None) => report.fail(remote.clone(), IdeError::not_found(format!("{remote} does not exist"))),
            Err(e) => report.fail(remote.clone(), e),
        }
    }
    let root = tokio::fs::canonicalize(dir).await?;
    for folder in &folders {
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        if !stays_inside(&root, folder).await {
            report.fail(folder.display().to_string(), outside(folder));
        } else if let Err(e) = tokio::fs::create_dir_all(folder).await {
            report.fail(folder.display().to_string(), e.into());
        }
    }
    for (i, (remote, local)) in jobs.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        progress(remote, i, jobs.len());
        if !stays_inside(&root, local).await {
            report.fail(remote.clone(), outside(local));
            continue;
        }
        if let Some(parent) = local.parent()
            && let Err(e) = tokio::fs::create_dir_all(parent).await
        {
            report.fail(remote.clone(), e.into());
            continue;
        }
        match download_file(fs, remote, local, cancel).await {
            Ok(()) => report.files += 1,
            Err(e) if e.kind == ErrorKind::Cancelled => return Err(e),
            Err(e) => report.fail(remote.clone(), e),
        }
    }
    Ok(report)
}

/// Streams `remote` into a temporary file beside `local`, then replaces `local` with it only
/// after the whole file arrived.
async fn download_file(fs: &RemoteFs, remote: &str, local: &Path, cancel: &CancellationToken) -> IdeResult<()> {
    replace_with_download(local, cancel, move |tmp| async move { fs.download_cancellable(remote, &tmp, cancel).await })
        .await
}

/// Runs `download` into an exclusive temporary file beside `local` and renames it over `local`
/// once the download finished, not cancelled. A failed or cancelled download removes the
/// temporary file and leaves `local` as it was.
pub(crate) async fn replace_with_download<F, Fut>(
    local: &Path,
    cancel: &CancellationToken,
    download: F,
) -> IdeResult<()>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: std::future::Future<Output = IdeResult<()>>,
{
    if cancel.is_cancelled() {
        return Err(IdeError::cancelled());
    }
    let tmp = create_part_file(local).await?;
    let result = async {
        download(tmp.clone()).await?;
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        tokio::fs::rename(&tmp, local).await.map_err(IdeError::from)
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    result
}

/// Creates a new, empty temporary file beside `local`, never reusing or following an existing
/// entry (a pre-made symbolic link included).
async fn create_part_file(local: &Path) -> IdeResult<PathBuf> {
    static NEXT_TMP: AtomicU64 = AtomicU64::new(0);
    let name = local
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| IdeError::invalid(format!("invalid destination: {}", local.display())))?;
    let parent =
        local.parent().ok_or_else(|| IdeError::invalid(format!("invalid destination: {}", local.display())))?;
    for _ in 0..64 {
        let tmp = parent.join(format!(
            ".{name}.{}-{}.gitidea-part",
            std::process::id(),
            NEXT_TMP.fetch_add(1, Ordering::Relaxed)
        ));
        match tokio::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).await {
            Ok(file) => {
                drop(file);
                return Ok(tmp);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(IdeError::invalid(format!("cannot create a temporary file beside {}", local.display())))
}

async fn remote_tree(
    fs: &RemoteFs,
    dir: &str,
    cancel: &CancellationToken,
    out: &mut Vec<RemoteEntry>,
) -> IdeResult<()> {
    for e in fs.list(dir).await? {
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        let descend = e.is_dir && !e.is_symlink;
        let path = e.path.clone();
        out.push(e);
        if descend {
            Box::pin(remote_tree(fs, &path, cancel, out)).await?;
        }
    }
    Ok(())
}

/// Where remote `path`, inside the downloaded `selected` file or folder, lands under local `dir`:
/// `dir/<name of selected>/<rest>`. `None` for a name that would leave `dir`.
fn download_target(dir: &Path, selected: &str, path: &str) -> Option<PathBuf> {
    let selected = selected.trim_end_matches('/');
    let name = selected.rsplit('/').next()?;
    let rest = path.trim_end_matches('/').strip_prefix(selected)?;
    if !rest.is_empty() && !rest.starts_with('/') {
        return None;
    }
    let mut local = dir.to_path_buf();
    for part in std::iter::once(name).chain(rest.split('/').filter(|p| !p.is_empty())) {
        if matches!(part, "" | "." | "..") || part.contains('\\') || (cfg!(windows) && part.contains(':')) {
            return None;
        }
        local.push(part);
    }
    Some(local)
}

/// Whether writing `path` stays in the download folder `root` (canonical): its closest existing
/// ancestor resolves inside it, and `path` itself is not a symbolic link, so a link already in the
/// folder can't send a download elsewhere.
async fn stays_inside(root: &Path, path: &Path) -> bool {
    if tokio::fs::symlink_metadata(path).await.is_ok_and(|m| m.file_type().is_symlink()) {
        return false;
    }
    let mut existing = path;
    loop {
        match tokio::fs::canonicalize(existing).await {
            Ok(real) => return real.starts_with(root),
            Err(_) => match existing.parent() {
                Some(parent) => existing = parent,
                None => return false,
            },
        }
    }
}

fn outside(path: &Path) -> IdeError {
    IdeError::invalid(format!("{} leads outside the download folder through a symbolic link", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_keep_only_the_selected_name() {
        let dir = Path::new("/p/project");
        let selected = "/home/u/www/site/current/drush";
        assert_eq!(download_target(dir, selected, selected), Some(dir.join("drush")));
        assert_eq!(download_target(dir, "/home/u/www/site/current/drush/", selected), Some(dir.join("drush")));
        assert_eq!(
            download_target(dir, selected, "/home/u/www/site/current/drush/src/a.php"),
            Some(dir.join("drush").join("src").join("a.php"))
        );
        assert_eq!(download_target(dir, "/srv/app.log", "/srv/app.log"), Some(dir.join("app.log")));
    }

    #[test]
    fn names_that_would_leave_the_folder_are_refused() {
        let dir = Path::new("/p/project");
        assert_eq!(download_target(dir, "/srv/a", "/srv/a/../../etc/passwd"), None);
        assert_eq!(download_target(dir, "/srv/a", "/srv/ab/x"), None, "a sibling with the same prefix");
        assert_eq!(download_target(dir, "/", "/etc"), None, "the root has no name");
        assert_eq!(download_target(dir, "/srv/..", "/srv/.."), None);
    }

    async fn part_files(dir: &Path) -> Vec<String> {
        let mut names = Vec::new();
        let mut entries = tokio::fs::read_dir(dir).await.unwrap();
        while let Some(entry) = entries.next_entry().await.unwrap() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".gitidea-part") {
                names.push(name);
            }
        }
        names
    }

    #[tokio::test]
    async fn successful_download_replaces_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("out.txt");
        std::fs::write(&local, "old").unwrap();
        replace_with_download(&local, &CancellationToken::new(), |part| async move {
            tokio::fs::write(&part, "new").await?;
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(std::fs::read_to_string(&local).unwrap(), "new");
        assert!(part_files(tmp.path()).await.is_empty());
    }

    #[tokio::test]
    async fn failed_download_leaves_existing_file_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("out.txt");
        std::fs::write(&local, "old").unwrap();
        let result = replace_with_download(&local, &CancellationToken::new(), |part| async move {
            tokio::fs::write(&part, "partial").await?;
            Err(IdeError::internal("connection lost"))
        })
        .await;
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&local).unwrap(), "old");
        assert!(part_files(tmp.path()).await.is_empty());
    }

    #[tokio::test]
    async fn cancelled_download_keeps_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("out.txt");
        std::fs::write(&local, "old").unwrap();
        let cancel = CancellationToken::new();
        let during = cancel.clone();
        let err = replace_with_download(&local, &cancel, move |part| async move {
            tokio::fs::write(&part, "partial").await?;
            during.cancel();
            Ok(())
        })
        .await
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Cancelled);
        assert_eq!(std::fs::read_to_string(&local).unwrap(), "old");
        assert!(part_files(tmp.path()).await.is_empty());

        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let err = replace_with_download(&local, &cancelled, |_| async { Ok(()) }).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Cancelled);
    }

    #[tokio::test]
    async fn symlinks_in_the_target_folder_cannot_redirect_a_download() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        std::fs::create_dir_all(&target).unwrap();
        let root = tokio::fs::canonicalize(&target).await.unwrap();
        assert!(stays_inside(&root, &target.join("new/dir/file.txt")).await);
        let outside_file = tmp.path().join("outside.txt");
        std::fs::write(&outside_file, "keep").unwrap();
        let outside_dir = tmp.path().join("outside-dir");
        std::fs::create_dir_all(&outside_dir).unwrap();
        #[cfg(unix)]
        {
            let file_link = target.join("link.txt");
            std::os::unix::fs::symlink(&outside_file, &file_link).unwrap();
            assert!(!stays_inside(&root, &file_link).await);
            let dir_link = target.join("dir-link");
            std::os::unix::fs::symlink(&outside_dir, &dir_link).unwrap();
            assert!(!stays_inside(&root, &dir_link).await);
            assert!(!stays_inside(&root, &dir_link.join("new.txt")).await);
        }
    }
}
