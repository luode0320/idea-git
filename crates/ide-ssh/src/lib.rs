//! SSH configuration and credentials for `ssh` / `git`: `~/.ssh/config` hosts,
//! saved credentials, and askpass for prompts.

pub mod askpass;
pub mod git_creds;
pub mod secrets;
pub mod target;

pub use target::{SshFiles, SshTarget, expand, openssh_args, resolve_ssh_remote_url, resolve_ssh_remote_url_with};
