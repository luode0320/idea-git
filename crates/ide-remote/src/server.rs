//! Installing and locating `gitidea-server` on an SSH host.

use ide_core::{IdeError, IdeResult};
use parking_lot::Mutex;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Under the remote home: where server builds are kept, one folder per version.
pub const SERVER_DIR: &str = ".gitidea/server";
/// File name of the server binary on every host.
pub const SERVER_BIN: &str = "gitidea-server";

/// Where the server is installed on the remote host (per version).
pub fn install_dir(version: &str) -> String {
    format!("~/{SERVER_DIR}/{version}")
}

/// The absolute remote path of one installed server build.
pub fn server_path(remote_dir: &str, build: &str) -> String {
    format!("{}/{build}/{SERVER_BIN}", remote_dir.trim_end_matches('/'))
}

/// `uname -sm` → (`linux` | `macos`, `x86_64` | `aarch64`), as Rust names them.
pub fn platform(uname: &str) -> (String, String) {
    let mut parts = uname.split_whitespace();
    let os = match parts.next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "darwin" => "macos".to_owned(),
        other => other.to_owned(),
    };
    let arch = match parts.next().unwrap_or_default() {
        "arm64" => "aarch64".to_owned(),
        "amd64" => "x86_64".to_owned(),
        other => other.to_owned(),
    };
    (os, arch)
}

/// A local copy of the server binary to install on a host.
pub enum LocalServer {
    /// An uncompressed file on this machine.
    Path(PathBuf),
    /// The decompressed bytes of a bundled resource.
    Bytes(Vec<u8>),
}

/// The bundled server for remote platform `os`/`arch`, from the app's resource directory:
/// `resources/server/<os>-<arch>/gitidea-server.gz` (or the plain binary in development).
pub fn bundled_server(resource_dir: &Path, os: &str, arch: &str) -> Option<IdeResult<Vec<u8>>> {
    let platform = format!("{os}-{arch}");
    for base in [resource_dir.join("resources").join("server"), resource_dir.join("server")] {
        let dir = base.join(&platform);
        let packed = dir.join(format!("{SERVER_BIN}.gz"));
        if packed.is_file() {
            return Some(unpack(&packed));
        }
        let name = if os == "windows" { format!("{SERVER_BIN}.exe") } else { SERVER_BIN.to_owned() };
        let plain = dir.join(name);
        if plain.is_file() {
            return Some(std::fs::read(&plain).map_err(IdeError::from));
        }
    }
    None
}

fn unpack(path: &Path) -> IdeResult<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(file)
        .read_to_end(&mut bytes)
        .map_err(|e| IdeError::invalid(format!("cannot decompress {}: {e}", path.display())))?;
    Ok(bytes)
}

/// The local server binary for remote platform `os`/`arch`: `GITIDEA_SERVER_BINARY`
/// (or `OPENIDEA_SERVER_BINARY`), then one next to this app when the platforms match, then
/// the copy bundled with the app for every platform.
pub fn local_binary(os: &str, arch: &str, resource_dir: Option<&Path>) -> Option<IdeResult<LocalServer>> {
    for key in ["GITIDEA_SERVER_BINARY", "OPENIDEA_SERVER_BINARY"] {
        if let Some(p) = std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_file()) {
            return Some(Ok(LocalServer::Path(p)));
        }
    }
    if os == std::env::consts::OS && arch == std::env::consts::ARCH {
        let name = if cfg!(windows) { format!("{SERVER_BIN}.exe") } else { SERVER_BIN.to_owned() };
        if let Some(sibling) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
            && sibling.is_file()
        {
            return Some(Ok(LocalServer::Path(sibling)));
        }
    }
    resource_dir.and_then(|dir| bundled_server(dir, os, arch)).map(|bytes| bytes.map(LocalServer::Bytes))
}

/// The content hash of the server binary (cached per path, size and time).
pub(crate) fn binary_hash(path: &Path) -> IdeResult<blake3::Hash> {
    static CACHE: Mutex<Option<(PathBuf, u64, std::time::SystemTime, blake3::Hash)>> = Mutex::new(None);
    let meta = std::fs::metadata(path)?;
    let modified = meta.modified()?;
    if let Some((p, len, time, hash)) = &*CACHE.lock()
        && p == path
        && *len == meta.len()
        && *time == modified
    {
        return Ok(*hash);
    }
    let hash = blake3::Hasher::new().update_reader(std::fs::File::open(path)?)?.finalize();
    *CACHE.lock() = Some((path.to_path_buf(), meta.len(), modified, hash));
    Ok(hash)
}

fn hash_bytes(bytes: &[u8]) -> blake3::Hash {
    blake3::hash(bytes)
}

/// Makes sure this build of the server is installed on `session`'s host; returns its path.
/// `progress` receives the upload fraction (0..1).
pub async fn ensure_server(
    session: &ide_ssh::Session,
    version: &str,
    progress: &(dyn Fn(f64) + Send + Sync),
    resource_dir: Option<&Path>,
) -> IdeResult<String> {
    const PROBE_MARK: &str = "---gitidea-probe---";
    let dir = install_dir(version);
    let q = ide_ssh::shell::tilde_quote;
    let probe = session
        .exec(&format!("echo {PROBE_MARK}; uname -sm; ls -d {}/*/{} 2>/dev/null", q(&dir), SERVER_BIN), None)
        .await?
        .stdout_str();
    let probe = probe.split_once(PROBE_MARK).map_or(probe.as_str(), |(_, rest)| rest);
    let mut lines = probe.lines().map(str::trim).filter(|l| !l.is_empty());
    let (os, arch) = platform(lines.next().unwrap_or_default());
    let installed: Vec<String> = lines.map(str::to_owned).collect();
    let local = local_binary(&os, &arch, resource_dir)
        .ok_or_else(|| {
            IdeError::unavailable(format!(
                "no {SERVER_BIN} {version} for {os}-{arch}; it is missing from the app's bundled resources \
                 (resources/server/{os}-{arch}/{SERVER_BIN}.gz), and GITIDEA_SERVER_BINARY is not set"
            ))
        })?
        .map_err(|e| IdeError::unavailable(format!("cannot read {SERVER_BIN} for {os}-{arch}: {}", e.message)))?;
    let (hash, data) = match local {
        LocalServer::Path(path) => {
            let for_hash = path.clone();
            let hash = tokio::task::spawn_blocking(move || binary_hash(&for_hash))
                .await
                .map_err(|e| IdeError::internal(e.to_string()))??;
            (hash, tokio::fs::read(&path).await?)
        }
        LocalServer::Bytes(bytes) => {
            let for_hash = bytes.clone();
            let hash = tokio::task::spawn_blocking(move || hash_bytes(&for_hash))
                .await
                .map_err(|e| IdeError::internal(e.to_string()))?;
            (hash, bytes)
        }
    };
    let build = hash.to_hex()[..16].to_owned();
    if let Some(bin) = installed.iter().find(|b| b.ends_with(&format!("/{build}/{SERVER_BIN}"))) {
        return Ok(bin.to_string());
    }
    let fs = ide_ssh::RemoteFs::new(session.sftp().await?);
    let remote_dir = fs.resolve(&dir).await;
    fs.close().await;
    let remote_dir = remote_dir?;
    let remote_bin = server_path(&remote_dir, &build);
    // Per install: another window may be installing the same build right now.
    let tmp = format!(
        "{remote_bin}.{}-{}.part",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()
    );
    session.put_with_progress(&tmp, &data, progress).await?;
    let q = ide_ssh::shell::quote;
    session
        .exec(
            &format!(
                "chmod 755 {tmp} && mv -f {tmp} {bin} && find {dir} -mindepth 1 -maxdepth 1 ! -name {build} -exec rm -rf {{}} +",
                tmp = q(&tmp),
                bin = q(&remote_bin),
                dir = q(&remote_dir),
                build = q(&build),
            ),
            None,
        )
        .await?
        .into_stdout("installing gitidea-server")?;
    Ok(remote_bin)
}

/// Lists a remote folder over SFTP.
pub async fn list_dir(session: &ide_ssh::Session, path: &str) -> IdeResult<Vec<ide_ssh::RemoteEntry>> {
    let fs = ide_ssh::RemoteFs::new(session.sftp().await?);
    let resolved = fs.resolve(path).await;
    let listed = match resolved {
        Ok(dir) => fs.list(&dir).await,
        Err(e) => Err(e),
    };
    fs.close().await;
    listed
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteServer {
    pub path: String,
    pub version: String,
    pub build: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn bundled_server_decompresses_the_platform_resource() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("resources/server/linux-x86_64");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("gitidea-server.gz"), gzip(b"server-bytes")).unwrap();
        let bytes = bundled_server(tmp.path(), "linux", "x86_64").unwrap().unwrap();
        assert_eq!(bytes, b"server-bytes");
        assert!(bundled_server(tmp.path(), "linux", "aarch64").is_none());
    }

    #[test]
    fn bundled_server_reports_a_corrupt_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("resources/server/macos-aarch64");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("gitidea-server.gz"), b"not gzip").unwrap();
        let error = bundled_server(tmp.path(), "macos", "aarch64").unwrap().unwrap_err();
        assert!(error.message.contains("cannot decompress"), "{}", error.message);
    }

    #[test]
    fn uname_platform_names_match_bundled_directories() {
        assert_eq!(platform("Linux x86_64"), ("linux".into(), "x86_64".into()));
        assert_eq!(platform("Darwin arm64"), ("macos".into(), "aarch64".into()));
    }
}
