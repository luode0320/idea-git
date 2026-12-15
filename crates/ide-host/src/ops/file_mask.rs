//! What a project leaves out of its listings: `files.exclude` masks and the ignored names of
//! a content walk.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ide_core::{IdeError, IdeResult};
use ignore::WalkBuilder;
use std::path::Path;

/// Masks without a `/` match the file name; masks with one match the path relative to the
/// project root (`src/**/*.ts`).
#[derive(Debug)]
pub(crate) struct FileMask {
    include_name: GlobSet,
    include_path: GlobSet,
    exclude_name: GlobSet,
    exclude_path: GlobSet,
    has_include: bool,
}

impl FileMask {
    /// Every entry may hold several comma-separated masks; a leading `!` moves a mask to the
    /// opposite list.
    pub(crate) fn new(include: &[String], exclude: &[String]) -> IdeResult<Self> {
        let mut inc = Lists::default();
        let mut exc = Lists::default();
        for (entries, is_include_list) in [(include, true), (exclude, false)] {
            for mask in entries.iter().flat_map(|e| e.split(',')) {
                let mask = mask.trim();
                let (negated, mask) = match mask.strip_prefix('!') {
                    Some(rest) => (true, rest.trim()),
                    None => (false, mask),
                };
                if mask.is_empty() {
                    continue;
                }
                let target = if is_include_list != negated { &mut inc } else { &mut exc };
                target.push(mask)?;
            }
        }
        Ok(Self {
            has_include: inc.count > 0,
            include_name: inc.name.build().map_err(glob_error)?,
            include_path: inc.path.build().map_err(glob_error)?,
            exclude_name: exc.name.build().map_err(glob_error)?,
            exclude_path: exc.path.build().map_err(glob_error)?,
        })
    }

    /// `rel_path` uses `/` separators.
    pub(crate) fn matches(&self, rel_path: &str) -> bool {
        let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
        if self.has_include && !self.include_name.is_match(name) && !self.include_path.is_match(rel_path) {
            return false;
        }
        !(self.exclude_name.is_match(name) || self.exclude_path.is_match(rel_path))
    }
}

struct Lists {
    name: GlobSetBuilder,
    path: GlobSetBuilder,
    count: usize,
}

impl Default for Lists {
    fn default() -> Self {
        Self { name: GlobSetBuilder::new(), path: GlobSetBuilder::new(), count: 0 }
    }
}

impl Lists {
    fn push(&mut self, mask: &str) -> IdeResult<()> {
        let mask = mask.trim_start_matches("./");
        let (set, mask) =
            if mask.contains('/') { (&mut self.path, mask.trim_start_matches('/')) } else { (&mut self.name, mask) };
        let glob = GlobBuilder::new(mask)
            .literal_separator(true)
            .backslash_escape(true)
            .case_insensitive(cfg!(any(target_os = "macos", target_os = "windows")))
            .build()
            .map_err(|e| IdeError::invalid(format!("Invalid file mask `{mask}`: {}", e.kind())))?;
        set.add(glob);
        self.count += 1;
        Ok(())
    }
}

fn glob_error(e: globset::Error) -> IdeError {
    IdeError::invalid(format!("Invalid file mask: {e}"))
}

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
