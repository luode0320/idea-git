//! SSH connections and credentials: `~/.ssh/config` hosts, saved credentials,
//! authenticated sessions, remote commands and askpass for `ssh` / `git`.

mod algorithms;
pub mod askpass;
pub mod filesystem;
pub mod git_creds;
pub mod manager;
pub mod secrets;
pub mod session;
pub mod sftp;
pub mod shell;
pub mod target;

pub use filesystem::RemoteFs;
pub use manager::SshManager;
pub use russh::Sig;
pub use session::{ConnectError, ExecOutput, Output, RemoteProcess, Session, UnknownHostKey};
pub use sftp::RemoteEntry;
pub use target::{resolve_ssh_remote_url, resolve_ssh_remote_url_with};
