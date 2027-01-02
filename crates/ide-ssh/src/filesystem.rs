//! SFTP filesystem operations shared by remote development.
use crate::sftp::{RemoteEntry, SftpFs};
use ide_core::{CancellationToken, IdeError, IdeResult};
use russh_sftp::client::SftpSession;
use std::path::Path;

/// A connection to files on a remote host (SFTP).
pub enum RemoteFs {
    Sftp(SftpFs),
}

impl RemoteFs {
    pub fn new(sftp: SftpSession) -> Self {
        Self::Sftp(SftpFs::new(sftp))
    }

    /// Lets [`RemoteFs::tree`] list a whole folder tree with one command over `shell`.
    pub fn with_shell(self, shell: std::sync::Arc<crate::Session>) -> Self {
        match self {
            Self::Sftp(fs) => Self::Sftp(fs.with_shell(shell)),
        }
    }

    /// See [`SftpFs::tree`]; `None` means list folder by folder.
    pub async fn tree(&self, dir: &str, prune: &[String]) -> Option<Vec<RemoteEntry>> {
        match self {
            Self::Sftp(fs) => fs.tree(dir, prune).await,
        }
    }

    pub async fn home(&self) -> IdeResult<String> {
        match self {
            Self::Sftp(fs) => fs.home().await,
        }
    }

    pub async fn resolve(&self, path: &str) -> IdeResult<String> {
        match self {
            Self::Sftp(fs) => fs.resolve(path).await,
        }
    }

    pub async fn stat(&self, path: &str) -> IdeResult<Option<RemoteEntry>> {
        match self {
            Self::Sftp(fs) => fs.stat(path).await,
        }
    }

    pub async fn list(&self, dir: &str) -> IdeResult<Vec<RemoteEntry>> {
        match self {
            Self::Sftp(fs) => fs.list(dir).await,
        }
    }

    pub async fn read(&self, path: &str) -> IdeResult<Vec<u8>> {
        match self {
            Self::Sftp(fs) => fs.read(path).await,
        }
    }

    pub async fn write(&self, path: &str, data: &[u8], mtime: Option<u32>) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.write(path, data, mtime).await,
        }
    }

    pub async fn upload(&self, local: &Path, remote: &str, preserve_time: bool) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.upload(local, remote, preserve_time).await,
        }
    }

    /// Exclusive creation keeps remote installs from overwriting a concurrent copy.
    pub async fn upload_new(&self, local: &Path, remote: &str, cancel: &CancellationToken) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.upload_new(local, remote, cancel).await,
        }
    }

    pub async fn create_dir(&self, path: &str) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.create_dir(path).await,
        }
    }

    pub async fn download(&self, remote: &str, local: &Path) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.download(remote, local).await,
        }
    }

    /// Streams `remote` into `local`, stopping promptly when `cancel` is cancelled.
    pub async fn download_cancellable(&self, remote: &str, local: &Path, cancel: &CancellationToken) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.download_cancellable(remote, local, cancel).await,
        }
    }

    pub async fn mkdir_all(&self, path: &str) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.mkdir_all(path).await,
        }
    }

    pub async fn remove(&self, path: &str) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.remove(path).await,
        }
    }

    pub async fn rename(&self, from: &str, to: &str) -> IdeResult<()> {
        match self {
            Self::Sftp(fs) => fs.rename(from, to).await,
        }
    }

    pub async fn close(&self) {
        match self {
            Self::Sftp(fs) => fs.close().await,
        }
    }
}

pub(crate) async fn copy_stream(
    input: &mut (impl tokio::io::AsyncRead + Unpin),
    output: &mut (impl tokio::io::AsyncWrite + Unpin),
    cancel: &CancellationToken,
) -> IdeResult<()> {
    copy_stream_bounded(input, output, cancel, None).await
}

pub(crate) async fn copy_stream_bounded(
    input: &mut (impl tokio::io::AsyncRead + Unpin),
    output: &mut (impl tokio::io::AsyncWrite + Unpin),
    cancel: &CancellationToken,
    max_bytes: Option<u64>,
) -> IdeResult<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(IdeError::cancelled()),
        result = async {
            let mut buf = vec![0; 64 * 1024];
            let mut total: u64 = 0;
            loop {
                let len = input.read(&mut buf).await?;
                if len == 0 {
                    break;
                }
                total = total.saturating_add(len as u64);
                if max_bytes.is_some_and(|limit| total > limit) {
                    return Err(IdeError::invalid(format!(
                        "File exceeds maximum size of {} bytes",
                        max_bytes.unwrap_or_default()
                    )));
                }
                output.write_all(&buf[..len]).await?;
            }
            output.flush().await?;
            Ok(())
        } => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn copy_stream_bounded_stops_immediately_once_limit_is_exceeded() {
        let cancel = CancellationToken::new();
        let mut exact_in = std::io::Cursor::new(vec![b'a'; 128]);
        let mut exact_out = Vec::new();
        copy_stream_bounded(&mut exact_in, &mut exact_out, &cancel, Some(128)).await.unwrap();
        assert_eq!(exact_out.len(), 128);

        let mut big_in = std::io::Cursor::new(vec![b'b'; 512 * 1024]);
        let mut big_out = Vec::new();
        let err = copy_stream_bounded(&mut big_in, &mut big_out, &cancel, Some(128 * 1024)).await.unwrap_err();
        assert_eq!(err.kind, ide_core::error::ErrorKind::InvalidInput);
        assert!(big_out.len() <= 128 * 1024);
        assert!(big_in.position() < 512 * 1024);
    }
}
