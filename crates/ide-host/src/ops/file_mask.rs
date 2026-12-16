//! What a content walk of a project leaves out: the ignored names of a walk.

use ignore::WalkBuilder;
use std::path::Path;

/// Whether an ignore-aware content walk of `root` leaves out `dir` or an ancestor. An ignored
/// folder can be an explicit content root with its own ignore rules, promoting its files from
/// filename-only entries to listed content.
pub(crate) fn walk_skips(root: &Path, dir: &Path) -> bool {
    if dir == root || !dir.starts_with(root) || !dir.is_dir() {
        return false;
    }
    let target = dir.to_path_buf();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(ide_core::ignored::inside_git_repo(root))
        .follow_links(false)
        // Only the folders on the way down to `dir`.
        .filter_entry(move |e| target.starts_with(e.path()))
        .build();
    !walker.flatten().any(|e| e.path() == dir)
}
