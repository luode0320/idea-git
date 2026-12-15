#[path = "../common/mod.rs"]
mod common;

#[cfg(unix)]
mod android_problems;
mod attached_excludes;
mod binary_args;
#[cfg(unix)]
mod close_project;
mod data_dirs;
mod distribution;
mod ij_svn_roots;
#[cfg(windows)]
mod network_images;
mod open_project;
mod properties;
mod rpc;
mod settings_sync;
mod ssh_terminal;
mod svn;
// Runs the machine's commands with `sh`.
#[cfg(unix)]
mod swarm_machines;
#[cfg(any(unix, windows))]
mod terminal_images;
mod trust;
#[cfg(unix)]
mod trust_git_binary;
mod trust_vcs_sweep;
mod vcs_backends;
mod vcs_blame_watch;
mod vcs_delete_added;
mod vcs_documents;
mod vcs_encoding;
mod vcs_flow;
mod vcs_mailmap_watch;
mod vcs_move;
mod vcs_roots;
mod vcs_shelf_roots;
mod vcs_watcher_moved_repository;
mod vcs_worktrees;
