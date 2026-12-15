//! The `paths` argument of the tools: project-relative globs such as `*.rs` or `src/**`, with
//! `!` excludes. A scope only narrows what a tool lists.

use super::tool::{Call, Param, ParamType};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ide_core::{IdeError, IdeResult};
use std::path::{Path, PathBuf};

const PATHS_DESCRIPTION: &str = "Optional list of project-relative glob patterns to filter results (absolute ones for a \
project attached outside it). Supports '!' excludes. Trailing '/' expands to '**'. Patterns without '/' are treated as \
'**/pattern'. Empty strings are ignored.";

/// The `paths` argument every query tool takes.
pub(crate) fn paths_param() -> Param {
    Param::optional("paths", ParamType::StringList, PATHS_DESCRIPTION)
}

/// The `paths` argument: project-relative globs (absolute ones in a project attached outside
/// the project), `!` excludes.
#[derive(Clone)]
pub(crate) struct PathScope {
    root: PathBuf,
    /// `None` when only excludes were given (everything is included).
    include: Option<GlobSet>,
    exclude: GlobSet,
    /// The folders the included globs lie in, `None` when one may match anywhere (`**/a.rs`).
    roots: Option<Vec<PathBuf>>,
}

impl PathScope {
    pub(crate) fn of(call: &Call) -> IdeResult<Self> {
        Self::new(call.root(), &call.project().content_roots(), &call.str_list("paths")?)
    }

    /// `attached`: the content roots, whose files outside `root` the globs name by absolute path.
    fn new(root: &Path, attached: &[PathBuf], patterns: &[String]) -> IdeResult<Self> {
        let (mut include, mut exclude) = (GlobSetBuilder::new(), GlobSetBuilder::new());
        let mut roots = Vec::new();
        let mut has_include = false;
        let mut anywhere = false;
        for raw in patterns {
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            let (negated, pattern) = match raw.strip_prefix('!') {
                Some(rest) if rest.trim().is_empty() => return Err(IdeError::invalid("Exclude pattern is empty")),
                Some(rest) => (true, rest.trim()),
                None => (false, raw),
            };
            let mut glob = normalize_glob(pattern, root, attached)?;
            // A path naming an existing directory covers the files below it.
            if index_of_glob_char(&glob).is_none() && root.join(&glob).is_dir() {
                glob.push_str("/**");
            }
            if !negated {
                match glob_folder(&glob, root) {
                    Some(folder) => roots.push(folder),
                    None => anywhere = true,
                }
            }
            let set = if negated { &mut exclude } else { &mut include };
            set.add(build_glob(&glob)?);
            has_include |= !negated;
        }
        let build =
            |b: GlobSetBuilder| b.build().map_err(|e| IdeError::invalid(format!("Invalid glob pattern: {e}")));
        // A folder inside another one is walked with it.
        roots.sort();
        roots.dedup_by(|inner, outer| inner.starts_with(outer));
        Ok(Self {
            root: root.to_path_buf(),
            include: if has_include { Some(build(include)?) } else { None },
            exclude: build(exclude)?,
            roots: (has_include && !anywhere).then_some(roots),
        })
    }

    pub(crate) fn is_all(&self) -> bool {
        self.include.is_none() && self.exclude.is_empty()
    }

    /// `path` is project-relative with `/` (absolute outside the project).
    pub(crate) fn matches(&self, path: &str) -> bool {
        self.include.as_ref().is_none_or(|s| s.is_match(path)) && !self.exclude.is_match(path)
    }

    pub(crate) fn matches_path(&self, path: &Path) -> bool {
        self.is_all() || self.matches(&shown(&self.root, path))
    }

    /// Whether `dir` or a file in it is in: a directory something runs in.
    pub(crate) fn matches_dir(&self, dir: &Path) -> bool {
        if self.is_all() {
            return true;
        }
        let dir = shown(&self.root, dir);
        self.matches(&dir) || self.matches(&if dir.is_empty() { "x".into() } else { format!("{dir}/x") })
    }

    /// The folders to walk instead of the whole project, `None` when a glob may match anywhere.
    pub(crate) fn roots(&self) -> Option<&[PathBuf]> {
        self.roots.as_deref()
    }
}

/// `path` as the tools give it: relative to `root` with `/`, absolute (with `/`) outside it.
fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// The folder a normalized glob lies in (the whole segments before its first glob character),
/// `None` for one that may match anywhere.
fn glob_folder(glob: &str, root: &Path) -> Option<PathBuf> {
    let end = index_of_glob_char(glob).map_or(glob.len(), |i| glob[..i].rfind('/').unwrap_or(0));
    let prefix = glob[..end].trim_end_matches('/');
    if prefix.is_empty() {
        return None;
    }
    let path = root.join(prefix);
    // A file named by its path lies in its folder.
    Some(if index_of_glob_char(glob).is_none() && !path.is_dir() { path.parent()?.to_path_buf() } else { path })
}

/// A glob as a project-relative pattern: `\\` to `/`, leading `./` dropped, `dir/` to `dir/**`,
/// `name` to `**/name`, and its leading directories (`..`, absolute paths) resolved against
/// `root`; absolute in a project of `attached` outside it. Errors when that points outside the
/// project.
fn normalize_glob(raw: &str, root: &Path, attached: &[PathBuf]) -> IdeResult<String> {
    let mut value = raw.trim().replace('\\', "/");
    if value.is_empty() {
        return Err(IdeError::invalid("Glob pattern is empty"));
    }
    while let Some(rest) = value.strip_prefix("./") {
        value = rest.to_owned();
    }
    if value.ends_with('/') {
        let dir = value.trim_end_matches('/');
        value = if dir.is_empty() { "**".into() } else { format!("{dir}/**") };
    }
    if !value.contains('/') {
        value = format!("**/{value}");
    }
    let value = normalize_path_pattern(&value, root, attached)?;
    if value.is_empty() {
        return Err(IdeError::invalid(format!("Invalid glob pattern: {raw}")));
    }
    Ok(value)
}

/// Resolves the whole directory segments before the first glob character against `root`.
fn normalize_path_pattern(pattern: &str, root: &Path, attached: &[PathBuf]) -> IdeResult<String> {
    let outside = || {
        IdeError::invalid(format!("Specified path '{pattern}' points to the location outside of the project directory"))
    };
    let prefix_len = match index_of_glob_char(pattern) {
        None => pattern.len(),
        Some(i) => pattern[..i].rfind('/').map_or(0, |slash| slash + 1),
    };
    let prefix = pattern[..prefix_len].trim_end_matches('/');
    if prefix.is_empty() {
        if is_absolute_pattern(pattern) {
            return Err(outside());
        }
        return Ok(pattern.to_owned());
    }
    let prefix_path = Path::new(prefix);
    let absolute = super::tool::normalize(&if prefix_path.is_absolute() {
        prefix_path.to_path_buf()
    } else {
        root.join(prefix_path)
    });
    let suffix = pattern[prefix_len..].trim_start_matches('/');
    let Some(relative) = relative_to_root(root, &absolute) else {
        // A project attached outside the project goes by its absolute path, as its files do.
        let absolute = dunce::canonicalize(&absolute).unwrap_or(absolute);
        if !attached.iter().any(|r| absolute.starts_with(r)) {
            return Err(outside());
        }
        let absolute = absolute.to_string_lossy().replace('\\', "/");
        return Ok(if suffix.is_empty() { absolute } else { format!("{absolute}/{suffix}") });
    };
    Ok(match (relative.is_empty(), suffix.is_empty()) {
        (true, _) => suffix.to_owned(),
        (false, true) => relative,
        (false, false) => format!("{relative}/{suffix}"),
    })
}

/// `path` relative to `root` with `/`, also when one of them is spelled through a symlink
/// (`/var` and `/private/var`); `None` outside `root`.
fn relative_to_root(root: &Path, path: &Path) -> Option<String> {
    let rel = match path.strip_prefix(root) {
        Ok(rel) => rel.to_path_buf(),
        Err(_) => {
            let canon_root = dunce::canonicalize(root).ok()?;
            let existing = path.ancestors().find(|a| a.exists())?;
            let real = dunce::canonicalize(existing).ok()?.join(path.strip_prefix(existing).ok()?);
            real.strip_prefix(&canon_root).ok()?.to_path_buf()
        }
    };
    Some(rel.to_string_lossy().replace('\\', "/"))
}

fn is_absolute_pattern(pattern: &str) -> bool {
    let b = pattern.as_bytes();
    pattern.starts_with('/') || (b.len() >= 3 && b[1] == b':' && b[2] == b'/')
}

fn index_of_glob_char(pattern: &str) -> Option<usize> {
    pattern.find(['*', '?', '[', ']', '{', '}'])
}

/// `**/` matches zero or more directories; case follows the file system (insensitive on
/// macOS and Windows).
fn build_glob(glob: &str) -> IdeResult<globset::Glob> {
    GlobBuilder::new(glob)
        .literal_separator(true)
        .backslash_escape(false)
        .case_insensitive(cfg!(any(target_os = "macos", target_os = "windows")))
        .build()
        .map_err(|_| IdeError::invalid(format!("Invalid glob pattern: {glob}")))
}
