//! Read-only preflight for replaying local commits on top of upstream changes.

use crate::Repo;
use crate::cli;
use ide_core::{IdeError, IdeResult};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::process::Stdio;

pub(crate) const REPLAY_STATE: &str = "gitidea-pull-replay.json";
#[cfg(target_os = "linux")]
const HEAD_LOCK_OWNER: &str = "gitidea-pull-replay-head-lock.json";

type IndexEntry = (Vec<u8>, u8, Vec<u8>);

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct HeadLockOwner {
    pid: u32,
    process_start: u64,
    device: u64,
    inode: u64,
    marker: String,
}

thread_local! {
    static RESTORE_ALLOWED: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    static STAGING_LOCKS: std::cell::RefCell<BTreeSet<std::path::PathBuf>> = const { std::cell::RefCell::new(BTreeSet::new()) };
}

fn restore_allowed(r: &Repo) -> bool {
    RESTORE_ALLOWED.with(|allowed| allowed.borrow().as_ref() == Some(&r.git_dir))
}

pub(crate) fn blocks_restore(r: &Repo) -> bool {
    has_replay_state(r) && !restore_allowed(r)
}

pub(crate) fn guard_restore(r: &Repo) -> IdeResult<Option<StagingLock>> {
    if restore_allowed(r) {
        return Ok(None);
    }
    reject_pending(r).map(Some)
}

pub(crate) fn reject_pending(r: &Repo) -> IdeResult<StagingLock> {
    let guard = mutation_lock(r)?;
    if has_replay_state(r) {
        return Err(IdeError::invalid("Complete or recover pull replay first"));
    }
    Ok(guard)
}

pub(crate) struct StagingLock {
    path: std::path::PathBuf,
    lock: Option<ReplayLock>,
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for StagingLock {
    fn drop(&mut self) {
        if self.lock.is_some() {
            STAGING_LOCKS.with(|locks| {
                locks.borrow_mut().remove(&self.path);
            });
        }
    }
}

pub(crate) fn mutation_lock(r: &Repo) -> IdeResult<StagingLock> {
    let nested = STAGING_LOCKS.with(|locks| locks.borrow().contains(&r.git_dir));
    let lock = if nested { None } else { Some(ReplayLock::acquire(r)?) };
    let guard = StagingLock { path: r.git_dir.clone(), lock, _thread_bound: std::marker::PhantomData };
    if !nested {
        STAGING_LOCKS.with(|locks| {
            locks.borrow_mut().insert(r.git_dir.clone());
        });
    }
    Ok(guard)
}

pub(crate) fn allow_conflict_staging(r: &Repo) -> IdeResult<StagingLock> {
    let guard = mutation_lock(r)?;
    if !has_replay_state(r) {
        return Ok(guard);
    }
    match r.pull_replay_state()? {
        Some(state) if state.phase == PullReplayPhase::RestoreConflicts => Ok(guard),
        Some(state)
            if state.phase == PullReplayPhase::Picking
                && state.pause_index_hash.is_some()
                && state.pause_commit.is_some()
                && std::fs::read_to_string(r.git_dir.join("CHERRY_PICK_HEAD")).ok().as_deref().map(str::trim)
                    == state.pause_commit.as_deref() =>
        {
            Ok(guard)
        }
        _ => Err(IdeError::invalid("Complete or recover pull replay first")),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PullReplaySnapshot {
    pub inspection: PullReplayInspection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub merge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub tracking_ref: Option<String>,
    pub worktree_fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PullReplayPhase {
    Preparing,
    Saving,
    Saved,
    Moving,
    MovingBack,
    Picking,
    Restoring,
    RestoreConflicts,
    Finalizing,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PullReplayState {
    pub snapshot: PullReplaySnapshot,
    pub backup_ref: String,
    pub saved_marker: Option<String>,
    #[serde(default)]
    pub restore_tip: Option<String>,
    #[serde(default)]
    pub pause_commit: Option<String>,
    #[serde(default)]
    pub pause_head: Option<String>,
    #[serde(default)]
    pub pause_index_hash: Option<String>,
    #[serde(default)]
    pub pause_conflicts: Vec<Vec<u8>>,
    #[serde(default)]
    pub empty_action: ide_core::workflow_settings::EmptyCherryPickAction,
    pub phase: PullReplayPhase,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PullReplayOutcome {
    Completed,
    Paused { state: Box<PullReplayState>, conflicts: Vec<String> },
}

/// One local commit that a replay would apply on top of the updated upstream tip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplayCommit {
    pub id: String,
    pub subject: String,
}

/// A condition that prevents the replay before any reference or file is changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PullReplayBlocker {
    DetachedHead,
    NoUpstream,
    OperationInProgress { operation: String },
    UnmergedPaths { paths: Vec<String> },
    MergeCommit { commits: Vec<String> },
    UntrackedFiles { paths: Vec<String> },
    SavedChangesPending,
    ReplayBackupPending,
    SubmodulesPresent,
    IsSubmodule,
}

/// What a pull replay preflight found; it never runs fetch or writes repository state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PullReplayInspection {
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub local_tip: Option<String>,
    pub upstream_tip: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub local_commits: Vec<ReplayCommit>,
    pub upstream_commits: u32,
    pub blockers: Vec<PullReplayBlocker>,
}

fn git_output(r: &Repo, args: &[&str], stdin: Option<&[u8]>) -> IdeResult<cli::Output> {
    let out = cli::run_raw_env(r.root(), args, stdin, &[("GIT_OPTIONAL_LOCKS", std::ffi::OsStr::new("0"))])?;
    if out.code != Some(0) {
        return Err(cli::failure(args, &out.stderr, &out.stdout, out.code));
    }
    Ok(out)
}

fn optional_git_output(r: &Repo, args: &[&str]) -> IdeResult<Option<cli::Output>> {
    let out = cli::run_raw_env(r.root(), args, None, &[("GIT_OPTIONAL_LOCKS", std::ffi::OsStr::new("0"))])?;
    match out.code {
        Some(0) => Ok(Some(out)),
        Some(1) => Ok(None),
        _ => Err(cli::failure(args, &out.stderr, &out.stdout, out.code)),
    }
}

fn rev_parse(r: &Repo, rev: &str) -> IdeResult<Option<String>> {
    if rev.trim().is_empty() || rev.starts_with('-') {
        return Err(IdeError::invalid(format!("invalid revision `{rev}`")));
    }
    let out = optional_git_output(r, &["rev-parse", "-q", "--verify", rev])?;
    Ok(out.map(|out| out.stdout_str().trim().to_owned()).filter(|id| !id.is_empty()))
}

fn symbolic_ref(r: &Repo, rev: &str) -> IdeResult<Option<String>> {
    let out = optional_git_output(r, &["symbolic-ref", "-q", rev])?;
    Ok(out.map(|out| out.stdout_str().trim().to_owned()).filter(|name| !name.is_empty()))
}

fn configured_upstream(r: &Repo, branch: &str) -> IdeResult<Option<(String, String)>> {
    let get = |key: &str| -> IdeResult<Option<String>> {
        Ok(optional_git_output(r, &["config", "--get", key])?
            .map(|out| out.stdout_str().trim().to_owned())
            .filter(|value| !value.is_empty()))
    };
    let Some(remote) = get(&format!("branch.{branch}.remote"))? else { return Ok(None) };
    let Some(merge) = get(&format!("branch.{branch}.merge"))? else { return Ok(None) };
    Ok((remote != ".").then_some((remote, merge)))
}

fn upstream_tracking_ref(r: &Repo, _custom: &str, remote: &str, merge: &str) -> IdeResult<String> {
    let branch = merge.strip_prefix("refs/heads/").unwrap_or(merge);
    let source = format!("refs/heads/{branch}");
    let mapping = optional_git_output(r, &["config", "--get-all", &format!("remote.{remote}.fetch")])?
        .map(|out| out.stdout_str());
    if let Some(lines) = mapping {
        for spec in lines.lines().filter_map(|line| line.split_once(':')) {
            let (from, to) = spec;
            let from = from.strip_prefix('+').unwrap_or(from);
            let Some(to) = to.strip_prefix("refs/remotes/") else { continue };
            if from == source || from == "refs/heads/*" {
                let destination = if from == source { to.to_owned() } else { to.replace('*', branch) };
                return Ok(format!("refs/remotes/{destination}"));
            }
        }
    }
    Ok(format!("refs/remotes/{remote}/{branch}"))
}

fn ahead_behind(r: &Repo, local: &str, upstream: &str) -> IdeResult<(u32, u32)> {
    if local == upstream {
        return Ok((0, 0));
    }
    let upstream = upstream.strip_prefix("refs/remotes/").unwrap_or(upstream);
    let out = git_output(r, &["rev-list", "--left-right", "--count", &format!("{local}...{upstream}")], None)?;
    let stdout = out.stdout_str();
    let mut values = stdout.split_whitespace().filter_map(|value| value.parse::<u32>().ok());
    Ok((values.next().unwrap_or(0), values.next().unwrap_or(0)))
}

fn local_commits(r: &Repo, local: &str, upstream: &str) -> IdeResult<Vec<ReplayCommit>> {
    let local = local.strip_prefix("refs/remotes/").unwrap_or(local);
    if local == upstream {
        return Ok(Vec::new());
    }
    let upstream = upstream.strip_prefix("refs/remotes/").unwrap_or(upstream);
    let range = format!("{upstream}..{local}");
    let out = git_output(r, &["log", "--reverse", "--topo-order", "--format=%H%x00%s%x00", &range], None)?;
    let output = out.stdout_str();
    let mut fields = output.split('\0');
    let mut commits = Vec::new();
    while let (Some(id), Some(subject)) = (fields.next(), fields.next()) {
        let id = id.trim();
        if id.is_empty() {
            continue;
        }
        commits.push(ReplayCommit { id: id.to_owned(), subject: subject.to_owned() });
    }
    Ok(commits)
}

fn unmerged_paths(r: &Repo) -> IdeResult<Vec<String>> {
    let out = git_output(
        r,
        &[
            "--no-optional-locks",
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--name-only",
            "--diff-filter=U",
            "-z",
        ],
        None,
    )?;
    Ok(out.stdout_str().split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

fn untracked_paths(r: &Repo) -> IdeResult<Vec<String>> {
    let out = git_output(
        r,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignored=matching",
            "--no-renames",
        ],
        None,
    )?;
    let output = out.stdout_str();
    let mut paths = BTreeSet::new();
    let mut entries = output.split('\0').peekable();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        if let Some(path) = entry.strip_prefix("?? ").or_else(|| entry.strip_prefix("!! ")) {
            paths.insert(path.trim_end_matches('/').to_owned());
        }
        // Renames have a second NUL-separated path; consume it so it is not parsed as a new entry.
        if entry.get(2..3).is_some_and(|kind| kind == "R" || kind == "C") && entries.peek().is_some() {
            entries.next();
        }
    }
    Ok(paths.into_iter().collect())
}

fn upstream_changed_paths(r: &Repo, base: &str, target: &str) -> IdeResult<BTreeSet<String>> {
    let base = base.strip_prefix("refs/remotes/").unwrap_or(base);
    let target = target.strip_prefix("refs/remotes/").unwrap_or(target);
    let out = git_output(
        r,
        &["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", base, target, "--"],
        None,
    )?;
    Ok(out.stdout_str().split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

fn untracked_overlaps(untracked: &[String], changed: &BTreeSet<String>) -> Vec<String> {
    let mut overlaps = BTreeSet::new();
    for path in untracked {
        let prefix = format!("{path}/");
        let hit = changed.contains(path)
            || path.match_indices('/').any(|(index, _)| changed.contains(&path[..index]))
            || changed.iter().any(|changed_path| changed_path.starts_with(&prefix));
        if hit {
            overlaps.insert(path.clone());
        }
    }
    overlaps.into_iter().collect()
}

fn current_branch(r: &Repo) -> IdeResult<Option<String>> {
    if !r.has_head()? {
        return Ok(None);
    }
    let head = symbolic_ref(r, "HEAD")?;
    Ok(head.and_then(|name| name.strip_prefix("refs/heads/").map(str::to_owned)))
}

fn ref_tip(r: &Repo, branch: &str) -> IdeResult<Option<String>> {
    rev_parse(r, &format!("refs/heads/{branch}"))
}

pub(crate) fn has_replay_state(r: &Repo) -> bool {
    !matches!(std::fs::symlink_metadata(r.git_dir.join(REPLAY_STATE)), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

fn has_gitlinks(r: &Repo, tree: Option<&str>, path: Option<&str>) -> IdeResult<bool> {
    let mut args = vec!["--literal-pathspecs"];
    match tree {
        Some(tree) => args.extend(["ls-tree", "-r", "-z", tree]),
        None => args.extend(["ls-files", "--stage", "-z"]),
    }
    if let Some(path) = path {
        args.extend(["--", path]);
    }
    let output = git_output(r, &args, None)?;
    Ok(output.stdout.split(|byte| *byte == 0).any(|entry| {
        entry.starts_with(b"160000 ")
            && path.is_none_or(|path| {
                entry.iter().position(|byte| *byte == b'\t').is_some_and(|tab| &entry[tab + 1..] == path.as_bytes())
            })
    }))
}

fn is_submodule(r: &Repo) -> IdeResult<bool> {
    if !git_output(r, &["rev-parse", "--show-superproject-working-tree"], None)?.stdout.is_empty() {
        return Ok(true);
    }
    let root = dunce::canonicalize(r.root())?;
    let mut directory = root.parent().map(std::path::Path::to_path_buf);
    while let Some(path) = directory {
        let Some(parent) = Repo::discover(&path)? else { break };
        let parent_root = dunce::canonicalize(parent.root())?;
        let relative =
            root.strip_prefix(&parent_root).map_err(|_| IdeError::invalid("Cannot inspect parent repository"))?;
        relative.to_str().ok_or_else(|| IdeError::invalid("Cannot inspect non-UTF-8 submodule path"))?;
        let relative = ide_core::ipc_path::to_ipc(relative);
        let git = parent.gix()?;
        let modules = git.common_dir().join("modules");
        let in_modules = match std::fs::symlink_metadata(&modules) {
            Ok(_) => dunce::canonicalize(&r.git_dir)?.starts_with(dunce::canonicalize(&modules)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if in_modules
            || has_gitlinks(&parent, None, Some(&relative))?
            || (rev_parse(&parent, "HEAD")?.is_some() && has_gitlinks(&parent, Some("HEAD"), Some(&relative))?)
        {
            return Ok(true);
        }
        directory = parent_root.parent().map(std::path::Path::to_path_buf);
    }
    Ok(false)
}

fn is_merge_commit(r: &Repo, id: &str) -> IdeResult<bool> {
    let out = git_output(r, &["rev-list", "--parents", "-n", "1", id], None)?;
    Ok(out.stdout_str().split_whitespace().count() > 2)
}

impl Repo {
    /// Read-only preflight for a pull replay; it never fetches or changes refs/worktree.
    pub fn inspect_pull_replay(&self) -> IdeResult<PullReplayInspection> {
        let branch = current_branch(self)?;
        let mut blockers = Vec::new();
        if is_submodule(self)? {
            blockers.push(PullReplayBlocker::IsSubmodule);
        }
        let modules_file = match std::fs::symlink_metadata(self.root().join(".gitmodules")) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if modules_file
            || has_gitlinks(self, None, None)?
            || (rev_parse(self, "HEAD")?.is_some() && has_gitlinks(self, Some("HEAD"), None)?)
        {
            blockers.push(PullReplayBlocker::SubmodulesPresent);
        }
        let local_tip = branch.as_deref().map(|name| ref_tip(self, name)).transpose()?.flatten();
        if let Some(operation) = self.operation()? {
            blockers.push(PullReplayBlocker::OperationInProgress { operation });
        }
        let mut inspection = PullReplayInspection {
            branch: branch.clone(),
            upstream: None,
            local_tip: local_tip.clone(),
            upstream_tip: None,
            ahead: 0,
            behind: 0,
            local_commits: Vec::new(),
            upstream_commits: 0,
            blockers: Vec::new(),
        };
        let Some(branch) = branch else {
            blockers.push(PullReplayBlocker::DetachedHead);
            inspection.blockers = blockers;
            return Ok(inspection);
        };
        let Some(configured) = configured_upstream(self, &branch)? else {
            blockers.push(PullReplayBlocker::NoUpstream);
            inspection.blockers = blockers;
            return Ok(inspection);
        };
        let upstream_ref = upstream_tracking_ref(self, &branch, &configured.0, &configured.1)?;
        let upstream_tip = rev_parse(self, &upstream_ref)?;
        if upstream_tip.is_none() {
            blockers.push(PullReplayBlocker::NoUpstream);
        } else if !blockers.contains(&PullReplayBlocker::SubmodulesPresent)
            && has_gitlinks(self, upstream_tip.as_deref(), None)?
        {
            blockers.push(PullReplayBlocker::SubmodulesPresent);
        }
        let upstream_display = upstream_ref.strip_prefix("refs/remotes/").unwrap_or(&upstream_ref).to_owned();
        inspection.upstream = Some(upstream_display);
        inspection.upstream_tip = upstream_tip.clone();
        let unmerged = unmerged_paths(self)?;
        if !unmerged.is_empty() {
            blockers.push(PullReplayBlocker::UnmergedPaths { paths: unmerged });
        }
        if self.git_dir.join(crate::preserve::MARKER).exists() {
            blockers.push(PullReplayBlocker::SavedChangesPending);
        }
        if has_replay_state(self) {
            blockers.push(PullReplayBlocker::ReplayBackupPending);
        }
        if let (Some(local), Some(upstream_tip)) = (local_tip.as_deref(), upstream_tip.as_deref()) {
            if optional_git_output(self, &["merge-base", local, upstream_tip])?.is_none() {
                return Err(IdeError::invalid("local and upstream have unrelated histories"));
            }
            let (ahead, behind) = ahead_behind(self, local, upstream_tip)?;
            inspection.ahead = ahead;
            inspection.behind = behind;
            inspection.upstream_commits = behind;
            let commits = local_commits(self, local, upstream_tip)?;
            let mut merges = Vec::new();
            for commit in &commits {
                if !blockers.contains(&PullReplayBlocker::SubmodulesPresent)
                    && has_gitlinks(self, Some(&commit.id), None)?
                {
                    blockers.push(PullReplayBlocker::SubmodulesPresent);
                }
                if is_merge_commit(self, &commit.id)? {
                    merges.push(commit.id.clone());
                }
            }
            if !merges.is_empty() {
                blockers.push(PullReplayBlocker::MergeCommit { commits: merges });
            }
            if local != upstream_tip {
                let mut changed = upstream_changed_paths(self, local, upstream_tip)?;
                for commit in &commits {
                    changed.extend(upstream_changed_paths(self, &format!("{}^", commit.id), &commit.id)?);
                }
                let overlapping = untracked_overlaps(&untracked_paths(self)?, &changed);
                if !overlapping.is_empty() {
                    blockers.push(PullReplayBlocker::UntrackedFiles { paths: overlapping });
                }
            }
            inspection.local_commits = commits;
        }
        inspection.blockers = blockers;
        Ok(inspection)
    }

    /// 捕获需要用户确认的预检及上游配置。
    pub fn pull_replay_snapshot(&self) -> IdeResult<PullReplaySnapshot> {
        let inspection = self.inspect_pull_replay()?;
        let (remote, merge, tracking_ref) = match inspection.branch.as_deref() {
            Some(branch) => match configured_upstream(self, branch)? {
                Some((remote, merge)) => {
                    let tracking_ref = upstream_tracking_ref(self, branch, &remote, &merge)?;
                    (Some(remote), Some(merge), Some(tracking_ref))
                }
                None => (None, None, None),
            },
            None => (None, None, None),
        };
        let mut hash = blake3::Hasher::new();
        for args in [
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
                "--ignore-submodules=none",
            ][..],
            &["diff", "--binary", "--no-ext-diff", "--no-textconv", "--ignore-submodules=none"][..],
            &["diff", "--cached", "--binary", "--no-ext-diff", "--no-textconv", "--ignore-submodules=none"][..],
        ] {
            let output = git_output(self, args, None)?;
            hash.update(&(output.stdout.len() as u64).to_le_bytes());
            hash.update(&output.stdout);
        }
        let worktree_fingerprint = hash.finalize().to_hex().to_string();
        Ok(PullReplaySnapshot { inspection, remote, merge, tracking_ref, worktree_fingerprint })
    }

    /// 读取中断后仍保留的重放状态。
    pub fn pull_replay_state(&self) -> IdeResult<Option<PullReplayState>> {
        match std::fs::read(self.git_dir.join(REPLAY_STATE)) {
            Ok(data) => serde_json::from_slice(&data).map(Some).map_err(|e| IdeError::invalid(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// 执行确认的重放，并保存空提交处理策略以供继续使用。
    pub fn start_pull_replay_with_action(
        &self,
        snapshot: &PullReplaySnapshot,
        confirmed: bool,
        empty_action: ide_core::workflow_settings::EmptyCherryPickAction,
        cancel: &ide_core::CancellationToken,
        out: &dyn Fn(String),
    ) -> IdeResult<PullReplayOutcome> {
        let _scope = self.execution_scope();
        let _lock = ReplayLock::acquire(self)?;
        if !confirmed {
            return Err(IdeError::invalid("pull replay was not confirmed"));
        }
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        if !snapshot.inspection.blockers.is_empty() || self.pull_replay_snapshot()? != *snapshot {
            return Err(IdeError::invalid("pull replay snapshot changed; confirm again"));
        }
        let (Some(remote), Some(merge)) = (snapshot.remote.as_deref(), snapshot.merge.as_deref()) else {
            return Err(IdeError::invalid("missing upstream configuration"));
        };
        if remote.starts_with('-') || !merge.starts_with("refs/heads/") {
            return Err(IdeError::invalid("invalid upstream configuration"));
        }
        cli::run_streaming(self.root(), &["fetch", "--no-tags", "--", remote], cancel, out)?;
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        if self.pull_replay_snapshot()? != *snapshot {
            return Err(IdeError::invalid("pull replay snapshot changed after fetch; confirm again"));
        }
        if snapshot.inspection.behind == 0 {
            return Ok(PullReplayOutcome::Completed);
        }
        let branch = snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
        let original =
            snapshot.inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing local tip"))?;
        let target =
            snapshot.inspection.upstream_tip.as_deref().ok_or_else(|| IdeError::invalid("missing upstream tip"))?;
        let backup_ref =
            format!("refs/gitidea/pull-replay/{}", blake3::hash(self.git_dir.to_string_lossy().as_bytes()).to_hex());
        let mut state = PullReplayState {
            snapshot: snapshot.clone(),
            backup_ref,
            saved_marker: None,
            restore_tip: None,
            pause_commit: None,
            pause_head: None,
            pause_index_hash: None,
            pause_conflicts: Vec::new(),
            empty_action,
            phase: PullReplayPhase::Preparing,
        };
        create_state(self, &state)?;
        git_output(self, &["update-ref", &state.backup_ref, original, ""], None)?;
        set_phase(self, &mut state, PullReplayPhase::Saving)?;
        let dirty =
            !git_output(self, &["status", "--porcelain=v1", "--untracked-files=no", "--ignore-submodules=none"], None)?
                .stdout
                .is_empty();
        crate::preserve::save(self, "Local changes saved before update")?;
        state.saved_marker = match std::fs::read_to_string(self.git_dir.join(crate::preserve::MARKER)) {
            Ok(marker) => Some(marker),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        set_phase(self, &mut state, PullReplayPhase::Saved)?;
        if dirty && state.saved_marker.is_none() {
            return Err(IdeError::invalid("saved changes marker missing; backup retained"));
        }
        let remaining =
            git_output(self, &["status", "--porcelain=v1", "--untracked-files=no", "--ignore-submodules=none"], None)?;
        if !remaining.stdout.is_empty() {
            return Err(IdeError::invalid("tracked changes could not all be preserved; saved state retained"));
        }
        if cancel.is_cancelled() {
            return Err(IdeError::new(
                ide_core::error::ErrorKind::Cancelled,
                "pull replay cancelled; saved state retained",
            ));
        }
        if current_branch(self)?.as_deref() != Some(branch) || ref_tip(self, branch)?.as_deref() != Some(original) {
            return Err(IdeError::invalid("branch changed; saved state retained"));
        }
        set_phase(self, &mut state, PullReplayPhase::Moving)?;
        move_tree_and_ref(self, branch, original, target, original, target)?;
        if cancel.is_cancelled() {
            return Err(rollback_unpicked_failure(self, &mut state, IdeError::cancelled()));
        }
        set_phase(self, &mut state, PullReplayPhase::Picking)?;
        let commits: Vec<&str> = snapshot.inspection.local_commits.iter().map(|commit| commit.id.as_str()).collect();
        if !commits.is_empty() {
            let mut args = vec!["cherry-pick", "--allow-empty"];
            args.extend(commits);
            let result = match run_replay_sequence(self, &mut state, &args, false, cancel, out) {
                Ok(result) => result,
                Err(error) => return Err(rollback_unpicked_failure(self, &mut state, error)),
            };
            if let Err(error) = result {
                if self.git_dir.join("CHERRY_PICK_HEAD").exists() {
                    return pause_replay(self, &mut state);
                }
                if error.kind == ide_core::error::ErrorKind::Cancelled {
                    return Err(rollback_unpicked_failure(self, &mut state, error));
                }
                return Err(error);
            }
        }
        finish_replay(self, &mut state)
    }

    /// 恢复保存成功但尚未移动分支时中断的操作。
    pub fn recover_saved_pull_replay(&self) -> IdeResult<()> {
        let _scope = self.execution_scope();
        let _lock = ReplayLock::acquire(self)?;
        let mut state = self.pull_replay_state()?.ok_or_else(|| IdeError::invalid("no pull replay state"))?;
        if state.phase == PullReplayPhase::Preparing {
            let branch =
                state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
            let original = state
                .snapshot
                .inspection
                .local_tip
                .as_deref()
                .ok_or_else(|| IdeError::invalid("missing original tip"))?;
            if current_branch(self)?.as_deref() != Some(branch)
                || ref_tip(self, branch)?.as_deref() != Some(original)
                || self.git_dir.join(crate::preserve::MARKER).exists()
                || crate::refs::operation(&self.gix()?).is_some()
            {
                return Err(IdeError::invalid(
                    "Preparing: branch or saved changes changed; inspect state and backup before manual recovery",
                ));
            }
            if let Some(backup) = rev_parse(self, &state.backup_ref)? {
                if backup != original {
                    return Err(IdeError::invalid("Preparing: backup changed; inspect it before manual recovery"));
                }
                git_output(self, &["update-ref", "-d", &state.backup_ref, original], None)?;
            }
            std::fs::remove_file(self.git_dir.join(REPLAY_STATE))?;
            return Ok(());
        }
        if state.phase == PullReplayPhase::Finalizing {
            return finalize_replay(self, &state);
        }
        if state.phase == PullReplayPhase::RestoreConflicts {
            let branch =
                state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
            let original = state
                .snapshot
                .inspection
                .local_tip
                .as_deref()
                .ok_or_else(|| IdeError::invalid("missing original tip"))?;
            if current_branch(self)?.as_deref() != Some(branch)
                || ref_tip(self, branch)? != state.restore_tip
                || rev_parse(self, &state.backup_ref)?.as_deref() != Some(original)
                || !unmerged_paths(self)?.is_empty()
                || self.git_dir.join(crate::preserve::MARKER).exists()
            {
                return Err(IdeError::invalid("restore conflicts unresolved or pull replay changed; backup retained"));
            }
            set_phase(self, &mut state, PullReplayPhase::Finalizing)?;
            return finalize_replay(self, &state);
        }
        if state.phase == PullReplayPhase::Picking
            && state.pause_commit.is_none()
            && state.pause_head.is_none()
            && state.pause_index_hash.is_none()
            && state.pause_conflicts.is_empty()
        {
            let rollback = rollback_unpicked_replay(self, &mut state);
            if rollback.is_ok() {
                return Ok(());
            }
            if state.phase != PullReplayPhase::Picking {
                return rollback;
            }
        }
        if matches!(state.phase, PullReplayPhase::Moving | PullReplayPhase::MovingBack) {
            recover_owned_head_lock(self)?;
            recover_move(self, &state)?;
            set_phase(self, &mut state, PullReplayPhase::Saved)?;
        }
        if state.phase != PullReplayPhase::Saved {
            let guidance = match state.phase {
                PullReplayPhase::Saving => {
                    "Inspect git status, .git/gitidea-saved-changes, git stash list and the configured Shelf; copy any saved changes before restoring them."
                }
                PullReplayPhase::Picking => {
                    "Inspect git status and git log against the backup ref; determine whether the native cherry-pick finished before choosing a recovery."
                }
                PullReplayPhase::Restoring => {
                    "Inspect git status, unmerged files, .git/gitidea-saved-changes, git stash list and the configured Shelf; copy the worktree and index before resolving or restoring anything."
                }
                _ => "Inspect HEAD, Git operation, index, worktree and stash/Shelf before any reset or restore.",
            };
            return Err(IdeError::invalid(format!(
                "Pull replay {:?} is ambiguous. Keep backup ref {}. {guidance}",
                state.phase, state.backup_ref
            )));
        }
        let branch = state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
        let original =
            state.snapshot.inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing original tip"))?;
        if current_branch(self)?.as_deref() != Some(branch)
            || ref_tip(self, branch)?.as_deref() != Some(original)
            || !git_output(
                self,
                &["status", "--porcelain=v1", "--untracked-files=no", "--ignore-submodules=none"],
                None,
            )?
            .stdout
            .is_empty()
        {
            return Err(IdeError::invalid("worktree or branch changed; backup retained"));
        }
        finish_replay(self, &mut state).map(|_| ())
    }

    /// 仅继续由此功能启动且仍匹配的原生 cherry-pick。
    pub fn continue_pull_replay(
        &self,
        cancel: &ide_core::CancellationToken,
        out: &dyn Fn(String),
    ) -> IdeResult<PullReplayOutcome> {
        let _scope = self.execution_scope();
        let _lock = ReplayLock::acquire(self)?;
        let mut state = self.pull_replay_state()?.ok_or_else(|| IdeError::invalid("no pull replay state"))?;
        verify_paused(self, &state)?;
        if !unmerged_paths(self)?.is_empty() {
            return Err(IdeError::invalid("resolve conflicts before continuing"));
        }
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        let result = run_replay_sequence(self, &mut state, &["cherry-pick", "--continue"], true, cancel, out)?;
        if let Err(error) = result {
            if self.git_dir.join("CHERRY_PICK_HEAD").exists() {
                return pause_replay(self, &mut state);
            }
            return Err(error);
        }
        finish_replay(self, &mut state)
    }

    /// 明确确认丢弃冲突期间编辑后中止，并恢复原提交及保存的改动。
    pub fn abort_pull_replay_confirmed(
        &self,
        discard_conflict_edits: bool,
        cancel: &ide_core::CancellationToken,
        out: &dyn Fn(String),
    ) -> IdeResult<()> {
        let _scope = self.execution_scope();
        let _lock = ReplayLock::acquire(self)?;
        if !discard_conflict_edits {
            return Err(IdeError::invalid("discarding conflict edits was not confirmed"));
        }
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        let mut state = self.pull_replay_state()?.ok_or_else(|| IdeError::invalid("no pull replay state"))?;
        verify_paused(self, &state)?;
        cli::run_streaming(self.root(), &["cherry-pick", "--abort"], cancel, out)?;
        let branch = state.snapshot.inspection.branch.clone().ok_or_else(|| IdeError::invalid("missing branch"))?;
        let original =
            state.snapshot.inspection.local_tip.clone().ok_or_else(|| IdeError::invalid("missing original tip"))?;
        let target =
            state.snapshot.inspection.upstream_tip.clone().ok_or_else(|| IdeError::invalid("missing target tip"))?;
        if current_branch(self)?.as_deref() != Some(&branch) || ref_tip(self, &branch)?.as_deref() != Some(&target) {
            return Err(IdeError::invalid("branch changed during abort; backup retained"));
        }
        set_phase(self, &mut state, PullReplayPhase::MovingBack)?;
        move_tree_and_ref(self, &branch, &target, &original, &target, &original)?;
        finish_replay(self, &mut state).map(|_| ())
    }
}

fn recover_move(repo: &Repo, state: &PullReplayState) -> IdeResult<()> {
    let inspection = &state.snapshot.inspection;
    let branch = inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
    let original = inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing original tip"))?;
    let target = inspection.upstream_tip.as_deref().ok_or_else(|| IdeError::invalid("missing target tip"))?;
    if current_branch(repo)?.as_deref() != Some(branch)
        || rev_parse(repo, &state.backup_ref)?.as_deref() != Some(original)
        || crate::refs::operation(&repo.gix()?).is_some()
        || optional_git_output(repo, &["diff", "--quiet", "--no-ext-diff", "--ignore-submodules=none"])?.is_none()
    {
        return Err(IdeError::invalid("worktree or branch changed; backup retained"));
    }
    let head = ref_tip(repo, branch)?.ok_or_else(|| IdeError::invalid("branch missing"))?;
    let index_tree = git_output(repo, &["write-tree"], None)?.stdout_str().trim().to_owned();
    let original_tree =
        git_output(repo, &["rev-parse", &format!("{original}^{{tree}}")], None)?.stdout_str().trim().to_owned();
    let target_tree =
        git_output(repo, &["rev-parse", &format!("{target}^{{tree}}")], None)?.stdout_str().trim().to_owned();
    match (head.as_str(), index_tree.as_str()) {
        (head, index) if head == original && index == original_tree => Ok(()),
        (head, index) if head == original && index == target_tree => {
            move_tree_and_ref(repo, branch, original, original, target, original)
        }
        (head, index) if head == target && index == target_tree => {
            move_tree_and_ref(repo, branch, target, original, target, original)
        }
        (head, index) if state.phase == PullReplayPhase::MovingBack && head == target && index == original_tree => {
            move_tree_and_ref(repo, branch, target, original, original, original)
        }
        _ => Err(IdeError::invalid("worktree, index or branch changed; backup retained")),
    }
}

fn rollback_unpicked_failure(repo: &Repo, state: &mut PullReplayState, error: IdeError) -> IdeError {
    match rollback_unpicked_replay(repo, state) {
        Ok(()) => error,
        Err(rollback) => IdeError::new(error.kind, format!("{}; rollback failed: {}", error.message, rollback.message)),
    }
}

/// 将已移动到远端提交但尚未开始 cherry-pick 的重放退回原提交并恢复保存的改动。
fn rollback_unpicked_replay(repo: &Repo, state: &mut PullReplayState) -> IdeResult<()> {
    let inspection = &state.snapshot.inspection;
    let branch = inspection.branch.clone().ok_or_else(|| IdeError::invalid("missing branch"))?;
    let original = inspection.local_tip.clone().ok_or_else(|| IdeError::invalid("missing original tip"))?;
    let target = inspection.upstream_tip.clone().ok_or_else(|| IdeError::invalid("missing target tip"))?;
    let unstarted = state.pause_commit.is_none()
        && state.pause_head.is_none()
        && state.pause_index_hash.is_none()
        && state.pause_conflicts.is_empty();
    if !unstarted
        || repo.git_dir.join("CHERRY_PICK_HEAD").exists()
        || crate::refs::operation(&repo.gix()?).is_some()
        || current_branch(repo)?.as_deref() != Some(branch.as_str())
        || ref_tip(repo, &branch)?.as_deref() != Some(target.as_str())
        || rev_parse(repo, &state.backup_ref)?.as_deref() != Some(original.as_str())
        || !unmerged_paths(repo)?.is_empty()
        || !git_output(repo, &["status", "--porcelain=v1", "--untracked-files=no", "--ignore-submodules=none"], None)?
            .stdout
            .is_empty()
    {
        return Err(IdeError::invalid("pull replay activity may have started; manual recovery required"));
    }
    set_phase(repo, state, PullReplayPhase::MovingBack)?;
    move_tree_and_ref(repo, &branch, &target, &original, &target, &original)?;
    finish_replay(repo, state).map(|_| ())
}

struct HeadLock {
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
    #[cfg(target_os = "linux")]
    owner: Option<HeadLockOwner>,
}

impl HeadLock {
    fn acquire(repo: &Repo) -> IdeResult<Self> {
        let path = repo.git_dir.join("HEAD.lock");
        let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path).map_err(|error| {
            IdeError::invalid(format!("Cannot lock HEAD ({error}); verify no Git operation is running and inspect {} before manual recovery", path.display()))
        })?;
        let mut lock = Self {
            path,
            file: Some(file),
            #[cfg(target_os = "linux")]
            owner: None,
        };
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let file = lock.file.as_mut().ok_or_else(|| IdeError::internal("missing HEAD lock file"))?;
            file.try_lock().map_err(|error| IdeError::invalid(format!("Cannot reserve HEAD.lock: {error}")))?;
            let pid = std::process::id();
            let (process_start, _) =
                process_identity(pid)?.ok_or_else(|| IdeError::invalid("Cannot identify HEAD lock owner process"))?;
            let metadata = file.metadata()?;
            let marker = format!("gitidea-pull-replay:{pid}:{process_start}:{}:{}\n", metadata.dev(), metadata.ino());
            file.write_all(marker.as_bytes())?;
            file.sync_all()?;
            let owner = HeadLockOwner { pid, process_start, device: metadata.dev(), inode: metadata.ino(), marker };
            lock.owner = Some(owner.clone());
            let mut record = tempfile::NamedTempFile::new_in(&repo.git_dir)?;
            serde_json::to_writer(&mut record, &owner).map_err(|error| IdeError::internal(error.to_string()))?;
            record.flush()?;
            record.as_file().sync_all()?;
            record.persist_noclobber(repo.git_dir.join(HEAD_LOCK_OWNER)).map_err(|error| error.error)?;
        }
        Ok(lock)
    }
}

impl Drop for HeadLock {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let Some(file) = self.file.as_ref() else { return };
            let matches = file
                .metadata()
                .ok()
                .zip(std::fs::symlink_metadata(&self.path).ok())
                .is_some_and(|(open, path)| path.is_file() && open.dev() == path.dev() && open.ino() == path.ino());
            let matches = matches
                && match &self.owner {
                    Some(owner) => head_lock_matches(file, &self.path, owner).unwrap_or(false),
                    None => file.metadata().is_ok_and(|metadata| metadata.len() == 0),
                };
            if matches
                && std::fs::remove_file(&self.path).is_ok()
                && let Some(owner) = &self.owner
            {
                let record = self.path.with_file_name(HEAD_LOCK_OWNER);
                if std::fs::read(&record)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<HeadLockOwner>(&bytes).ok())
                    .as_ref()
                    == Some(owner)
                {
                    let _ = std::fs::remove_file(record);
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            drop(self.file.take());
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(target_os = "linux")]
fn process_identity(pid: u32) -> IdeResult<Option<(u64, bool)>> {
    std::fs::metadata("/proc/self/stat")
        .map_err(|_| IdeError::invalid("Cannot verify HEAD.lock owner: /proc is unavailable"))?;
    let stat = match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let tail = stat
        .rsplit_once(')')
        .map(|(_, tail)| tail)
        .ok_or_else(|| IdeError::invalid("Cannot parse HEAD.lock owner process"))?;
    let fields: Vec<_> = tail.split_whitespace().collect();
    let start = fields
        .get(19)
        .and_then(|field| field.parse().ok())
        .ok_or_else(|| IdeError::invalid("Cannot identify HEAD.lock owner process"))?;
    Ok(Some((start, matches!(fields.first(), Some(&"Z" | &"X")))))
}

#[cfg(target_os = "linux")]
fn head_lock_matches(file: &std::fs::File, path: &std::path::Path, owner: &HeadLockOwner) -> IdeResult<bool> {
    use std::os::unix::fs::MetadataExt;
    let open = file.metadata()?;
    let disk = std::fs::symlink_metadata(path)?;
    if !disk.is_file()
        || open.dev() != owner.device
        || open.ino() != owner.inode
        || disk.dev() != owner.device
        || disk.ino() != owner.inode
        || open.len() != owner.marker.len() as u64
    {
        return Ok(false);
    }
    let mut copy = file.try_clone()?;
    copy.seek(SeekFrom::Start(0))?;
    let mut marker = String::new();
    copy.read_to_string(&mut marker)?;
    let latest = std::fs::symlink_metadata(path)?;
    Ok(marker == owner.marker && latest.is_file() && latest.dev() == owner.device && latest.ino() == owner.inode)
}

#[cfg(target_os = "linux")]
fn recover_owned_head_lock(repo: &Repo) -> IdeResult<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = repo.git_dir.join("HEAD.lock");
    let record = repo.git_dir.join(HEAD_LOCK_OWNER);
    let bytes = match std::fs::read(&record) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !path.exists() => return Ok(()),
        Err(_) => {
            return Err(IdeError::invalid(
                "Cannot verify HEAD.lock ownership; ensure no Git process is running and inspect it manually",
            ));
        }
    };
    let owner: HeadLockOwner = serde_json::from_slice(&bytes)
        .map_err(|_| IdeError::invalid("Invalid HEAD.lock owner record; inspect it manually"))?;
    if process_identity(owner.pid)?.is_some_and(|(start, zombie)| start == owner.process_start && !zombie) {
        return Err(IdeError::invalid("HEAD.lock owner process is still running"));
    }
    match std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(&path) {
        Ok(file) => {
            file.try_lock().map_err(|_| IdeError::invalid("HEAD.lock is still in use; inspect it manually"))?;
            if !head_lock_matches(&file, &path, &owner)? {
                return Err(IdeError::invalid("HEAD.lock changed or is not owned by pull replay; inspect it manually"));
            }
            std::fs::remove_file(&path)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(IdeError::invalid("Cannot inspect HEAD.lock safely; inspect it manually")),
    }
    if std::fs::read(&record)? != bytes {
        return Err(IdeError::invalid("HEAD.lock owner record changed; inspect it manually"));
    }
    std::fs::remove_file(record)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn recover_owned_head_lock(repo: &Repo) -> IdeResult<()> {
    if repo.git_dir.join("HEAD.lock").exists() {
        return Err(IdeError::invalid(
            "Cannot verify HEAD.lock ownership on this platform; ensure no Git process is running and inspect it manually",
        ));
    }
    Ok(())
}

fn move_tree_and_ref(repo: &Repo, branch: &str, old: &str, new: &str, tree_old: &str, tree_new: &str) -> IdeResult<()> {
    let _head_lock = HeadLock::acquire(repo)?;
    let alternate = tempfile::Builder::new().prefix("gitidea-refs-").tempdir_in(&repo.git_dir)?;
    let common = std::fs::canonicalize(repo.gix()?.common_dir())?;
    let common = common
        .to_str()
        .filter(|path| !path.contains(['\n', '\r']))
        .ok_or_else(|| IdeError::invalid("Git common directory cannot be represented safely"))?;
    std::fs::write(alternate.path().join("HEAD"), format!("ref: refs/heads/{branch}\n"))?;
    std::fs::write(alternate.path().join("commondir"), format!("{common}\n"))?;
    let head_log = repo.git_dir.join("logs/HEAD");
    let metadata = std::fs::symlink_metadata(&head_log)
        .map_err(|error| IdeError::invalid(format!("Cannot preserve HEAD reflog: {error}")))?;
    if !metadata.is_file() {
        return Err(IdeError::invalid("Cannot safely preserve HEAD reflog"));
    }
    std::fs::create_dir(alternate.path().join("logs"))?;
    std::fs::hard_link(&head_log, alternate.path().join("logs/HEAD"))
        .map_err(|error| IdeError::invalid(format!("Cannot safely link HEAD reflog: {error}")))?;
    let mut errors = tempfile::tempfile_in(&repo.git_dir)?;
    let mut child = cli::command(repo.root())?
        .arg("--git-dir")
        .arg(alternate.path())
        .args(["update-ref", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(errors.try_clone()?))
        .spawn()?;
    let mut input = child.stdin.take().ok_or_else(|| IdeError::internal("missing update-ref stdin"))?;
    let mut output =
        BufReader::new(child.stdout.take().ok_or_else(|| IdeError::internal("missing update-ref stdout"))?);
    let transaction = (|| -> IdeResult<()> {
        write!(input, "start\nupdate HEAD {new} {old}\nprepare\n")?;
        input.flush()?;
        for expected in ["start: ok", "prepare: ok"] {
            let mut line = String::new();
            output.read_line(&mut line)?;
            if line.trim() != expected {
                return Err(IdeError::invalid("could not lock pull replay reference"));
            }
        }
        if current_branch(repo)?.as_deref() != Some(branch) || !repo.git_dir.join("HEAD.lock").is_file() {
            return Err(IdeError::invalid("HEAD changed or is not locked before pull replay; backup retained"));
        }
        git_output(repo, &["read-tree", "-m", "-u", tree_old, tree_new], None)?;
        if current_branch(repo)?.as_deref() != Some(branch) {
            return Err(IdeError::invalid(
                "HEAD changed during tree move; preserve the index and worktree before manual recovery",
            ));
        }
        input.write_all(b"commit\n")?;
        input.flush()?;
        let mut line = String::new();
        output.read_line(&mut line)?;
        if line.trim() != "commit: ok" {
            return Err(IdeError::invalid("pull replay reference transaction failed; recovery required"));
        }
        Ok(())
    })();
    drop(input);
    let status = child.wait()?;
    if let Err(error) = transaction {
        let mut stderr = String::new();
        let _ = errors.seek(SeekFrom::Start(0));
        let _ = errors.read_to_string(&mut stderr);
        return Err(IdeError::invalid(format!("{} {}", error.message, stderr.trim())));
    }
    if !status.success() {
        return Err(IdeError::invalid("pull replay reference transaction failed; recovery required"));
    }
    Ok(())
}

struct ReplayLock {
    file: std::fs::File,
    active: std::path::PathBuf,
    state: std::path::PathBuf,
    fence: std::path::PathBuf,
}
impl ReplayLock {
    fn acquire(repo: &Repo) -> IdeResult<Self> {
        let path = repo.git_dir.join("gitidea-pull-replay.lock");
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        file.try_lock().map_err(|error| IdeError::invalid(format!("pull replay lock unavailable: {error}")))?;
        let active = repo.git_dir.join("gitidea-pull-replay-active");
        std::fs::OpenOptions::new().write(true).create_new(true).open(&active).map_err(|error| {
            if let Err(unlock_error) = file.unlock() {
                tracing::warn!(%unlock_error, "could not unlock pull replay lock after rejected acquisition");
            }
            IdeError::invalid(format!(
                "Cannot verify previous pull replay processes ({error}). Close GitIDEA and stop all repository writers. \
                 Restart the operating system without restarting Git jobs, then back up the entire worktree and Git directory. \
                 Only after confirming no Git, hook, helper, or other repository writer is running, remove {} and reopen GitIDEA. \
                 Keep the replay state, backup ref, saved changes and all other locks; if unsure, do not remove the marker and seek help.",
                active.display()
            ))
        })?;
        let fence = repo.git_dir.join("gitidea-pull-replay-fence");
        let lock = Self { file, active, state: repo.git_dir.join(REPLAY_STATE), fence };
        if has_replay_state(repo) && !lock.fence.is_file() {
            return Err(IdeError::invalid(
                "Cannot verify processes from an older pull replay; preserve state and inspect manually",
            ));
        }
        if !has_replay_state(repo) {
            std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&lock.fence)?;
        }
        Ok(lock)
    }
}
impl Drop for ReplayLock {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        if matches!(std::fs::symlink_metadata(&self.state), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
            && let Err(error) = std::fs::remove_file(&self.fence)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "could not clear pull replay fence");
            return;
        }
        if let Err(error) = std::fs::remove_file(&self.active) {
            tracing::warn!(%error, "could not clear pull replay active marker");
        }
        if let Err(error) = self.file.unlock() {
            tracing::warn!(%error, "could not unlock pull replay lock");
        }
    }
}

fn create_state(repo: &Repo, state: &PullReplayState) -> IdeResult<()> {
    let mut file = tempfile::NamedTempFile::new_in(&repo.git_dir)?;
    serde_json::to_writer(&mut file, state).map_err(|e| IdeError::internal(e.to_string()))?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist_noclobber(repo.git_dir.join(REPLAY_STATE)).map_err(|error| error.error)?;
    Ok(())
}

fn set_phase(repo: &Repo, state: &mut PullReplayState, phase: PullReplayPhase) -> IdeResult<()> {
    state.phase = phase;
    let mut file = tempfile::NamedTempFile::new_in(&repo.git_dir)?;
    serde_json::to_writer(&mut file, state).map_err(|e| IdeError::internal(e.to_string()))?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(repo.git_dir.join(REPLAY_STATE)).map_err(|e| e.error)?;
    Ok(())
}

fn run_replay_sequence(
    repo: &Repo,
    state: &mut PullReplayState,
    args: &[&str],
    continuing: bool,
    cancel: &ide_core::CancellationToken,
    out: &dyn Fn(String),
) -> IdeResult<IdeResult<u32>> {
    let git = repo.gix()?;
    let index_path = git.index_path();
    let mut lock =
        gix::lock::File::acquire_to_update_resource(&index_path, gix::lock::acquire::Fail::Immediately, None, 0)
            .map_err(crate::repo::gx)?;
    if continuing {
        verify_paused(repo, state)?;
        if !unmerged_paths(repo)?.is_empty() {
            return Err(IdeError::invalid("resolve conflicts before continuing"));
        }
        verify_pause_index(repo, state)?;
    } else {
        let branch = state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
        let target =
            state.snapshot.inspection.upstream_tip.as_deref().ok_or_else(|| IdeError::invalid("missing target"))?;
        if current_branch(repo)?.as_deref() != Some(branch)
            || ref_tip(repo, branch)?.as_deref() != Some(target)
            || !git_output(
                repo,
                &["status", "--porcelain=v1", "--untracked-files=no", "--ignore-submodules=none"],
                None,
            )?
            .stdout
            .is_empty()
        {
            return Err(IdeError::invalid("branch or index changed before pull replay; backup retained"));
        }
    }
    let original = std::fs::read(&index_path)?;
    let permissions = std::fs::metadata(&index_path)?.permissions();
    let scratch = tempfile::NamedTempFile::new_in(&repo.git_dir)?.into_temp_path();
    std::fs::copy(&index_path, &scratch)?;
    if continuing {
        state.pause_index_hash = None;
        state.pause_commit = None;
        state.pause_head = None;
        state.pause_conflicts.clear();
        set_phase(repo, state, PullReplayPhase::Picking)?;
    }
    let untracked_before = untracked_paths(repo)?;
    let env = [("GIT_INDEX_FILE", scratch.as_os_str())];
    let result =
        crate::ops::apply_resolving_empty_env(repo, "cherry-pick", args, state.empty_action, cancel, out, &env);
    if std::fs::read(&index_path)? != original {
        let saved = scratch.keep().map_err(|error| error.error)?;
        return Err(IdeError::invalid(format!(
            "The index changed outside Git's lock; replay index retained at {} and backup retained",
            saved.display()
        )));
    }
    let mut source = std::fs::File::open(&scratch)?;
    lock.with_mut(|destination| {
        std::io::copy(&mut source, destination)?;
        destination.set_permissions(permissions)?;
        destination.sync_all()
    })?;
    lock.commit().map_err(crate::repo::gx)?;
    verify_replay_result(repo, state)?;
    if untracked_paths(repo)?.iter().any(|path| !untracked_before.contains(path)) {
        return Err(IdeError::invalid("untracked files appeared during pull replay; backup retained"));
    }
    if result.is_ok()
        && !git_output(repo, &["status", "--porcelain=v1", "--untracked-files=no", "--ignore-submodules=none"], None)?
            .stdout
            .is_empty()
    {
        return Err(IdeError::invalid("worktree or index changed during pull replay; backup retained"));
    }
    Ok(result)
}

fn verify_replay_result(repo: &Repo, state: &PullReplayState) -> IdeResult<()> {
    let target =
        state.snapshot.inspection.upstream_tip.as_deref().ok_or_else(|| IdeError::invalid("missing target"))?;
    let branch = state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
    let original =
        state.snapshot.inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing original tip"))?;
    if current_branch(repo)?.as_deref() != Some(branch)
        || rev_parse(repo, &state.backup_ref)?.as_deref() != Some(original)
        || optional_git_output(repo, &["merge-base", "--is-ancestor", target, "HEAD"])?.is_none()
    {
        return Err(IdeError::invalid("pull replay branch or backup changed; backup retained"));
    }
    let history = git_output(repo, &["rev-list", "--first-parent", &format!("{target}..HEAD")], None)?;
    let history_text = history.stdout_str();
    let commits: Vec<_> = history_text.lines().collect();
    if commits.len() > state.snapshot.inspection.local_commits.len() {
        return Err(IdeError::invalid("unexpected commits during pull replay; backup retained"));
    }
    let mut allowed = BTreeSet::new();
    for commit in &state.snapshot.inspection.local_commits {
        allowed.extend(upstream_changed_paths(repo, &format!("{}^", commit.id), &commit.id)?);
    }
    for commit in commits {
        if !upstream_changed_paths(repo, &format!("{commit}^"), commit)?.is_subset(&allowed) {
            return Err(IdeError::invalid("unexpected paths changed during pull replay; backup retained"));
        }
    }
    for args in [
        &["diff", "--name-only", "-z", "--no-ext-diff", "--no-textconv", "--"][..],
        &["diff", "--cached", "--name-only", "-z", "--no-ext-diff", "--no-textconv", "--"][..],
    ] {
        let paths = git_output(repo, args, None)?;
        if paths.stdout_str().split('\0').filter(|path| !path.is_empty()).any(|path| !allowed.contains(path)) {
            return Err(IdeError::invalid("unexpected paths changed during pull replay; backup retained"));
        }
    }
    Ok(())
}

fn pause_replay(repo: &Repo, state: &mut PullReplayState) -> IdeResult<PullReplayOutcome> {
    verify_paused(repo, state)?;
    let expected_head = paused_head(repo, state)?;
    let commit = std::fs::read_to_string(repo.git_dir.join("CHERRY_PICK_HEAD"))?.trim().to_owned();
    let entries = index_entries(repo)?;
    let conflicts: BTreeSet<Vec<u8>> =
        entries.iter().filter(|(_, stage, _)| *stage != b'0').map(|(path, _, _)| path.clone()).collect();
    state.pause_commit = Some(commit);
    state.pause_head = Some(expected_head);
    state.pause_index_hash = Some(index_hash(&entries, &conflicts));
    state.pause_conflicts = conflicts.into_iter().collect();
    set_phase(repo, state, PullReplayPhase::Picking)?;
    Ok(PullReplayOutcome::Paused { state: Box::new(state.clone()), conflicts: unmerged_paths(repo)? })
}

fn index_entries(repo: &Repo) -> IdeResult<Vec<IndexEntry>> {
    let output = git_output(repo, &["ls-files", "--stage", "-z"], None)?;
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let tab =
                entry.iter().position(|byte| *byte == b'\t').ok_or_else(|| IdeError::invalid("invalid index entry"))?;
            let stage = entry[..tab]
                .rsplit(|byte| *byte == b' ')
                .next()
                .filter(|stage| stage.len() == 1 && matches!(stage[0], b'0'..=b'3'))
                .ok_or_else(|| IdeError::invalid("invalid index stage"))?[0];
            let path = &entry[tab + 1..];
            if path.is_empty() {
                return Err(IdeError::invalid("invalid index path"));
            }
            Ok((path.to_vec(), stage, entry.to_vec()))
        })
        .collect()
}

fn index_hash(entries: &[IndexEntry], conflicts: &BTreeSet<Vec<u8>>) -> String {
    let mut hash = blake3::Hasher::new();
    for (_, _, entry) in entries.iter().filter(|(path, _, _)| !conflicts.contains(path)) {
        hash.update(&(entry.len() as u64).to_le_bytes());
        hash.update(entry);
    }
    hash.finalize().to_hex().to_string()
}

fn verify_pause_index(repo: &Repo, state: &PullReplayState) -> IdeResult<()> {
    let actual_commit = std::fs::read_to_string(repo.git_dir.join("CHERRY_PICK_HEAD"))?;
    if state.pause_commit.as_deref() != Some(actual_commit.trim()) {
        return Err(IdeError::invalid("pull replay conflict checkpoint changed; backup retained"));
    }
    let expected = state
        .pause_index_hash
        .as_deref()
        .ok_or_else(|| IdeError::invalid("pull replay index checkpoint missing; manual recovery required"))?;
    let conflicts: BTreeSet<Vec<u8>> = state.pause_conflicts.iter().cloned().collect();
    if index_hash(&index_entries(repo)?, &conflicts) != expected {
        return Err(IdeError::invalid(
            "staged files outside the conflict resolution changed; restore the index or abort pull replay",
        ));
    }
    Ok(())
}

fn paused_head(repo: &Repo, state: &PullReplayState) -> IdeResult<String> {
    match std::fs::read_to_string(repo.git_dir.join("sequencer/abort-safety")) {
        Ok(value) => Ok(value.trim().to_owned()),
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound && state.snapshot.inspection.local_commits.len() == 1 =>
        {
            state.snapshot.inspection.upstream_tip.clone().ok_or_else(|| IdeError::invalid("missing target"))
        }
        Err(error) => Err(error.into()),
    }
}

fn verify_paused(repo: &Repo, state: &PullReplayState) -> IdeResult<()> {
    if state.phase != PullReplayPhase::Picking {
        return Err(IdeError::invalid("pull replay is not safely resumable"));
    }
    let branch = state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
    let original =
        state.snapshot.inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing original tip"))?;
    if current_branch(repo)?.as_deref() != Some(branch)
        || rev_parse(repo, &state.backup_ref)?.as_deref() != Some(original)
    {
        return Err(IdeError::invalid("pull replay branch or backup changed"));
    }
    let pick = std::fs::read_to_string(repo.git_dir.join("CHERRY_PICK_HEAD"))?;
    if !state.snapshot.inspection.local_commits.iter().any(|commit| commit.id == pick.trim()) {
        return Err(IdeError::invalid("cherry-pick does not match pull replay"));
    }
    let expected = paused_head(repo, state)?;
    if state.pause_head.as_deref().is_some_and(|head| head != expected)
        || ref_tip(repo, branch)?.as_deref() != Some(expected.as_str())
    {
        return Err(IdeError::invalid("HEAD changed during pull replay"));
    }
    let target =
        state.snapshot.inspection.upstream_tip.as_deref().ok_or_else(|| IdeError::invalid("missing target"))?;
    let mut changed = upstream_changed_paths(repo, original, target)?;
    for commit in &state.snapshot.inspection.local_commits {
        changed.extend(upstream_changed_paths(repo, &format!("{}^", commit.id), &commit.id)?);
    }
    if !untracked_overlaps(&untracked_paths(repo)?, &changed).is_empty() {
        return Err(IdeError::invalid("untracked files overlap pull replay; move them before continuing or aborting"));
    }
    Ok(())
}

fn finish_replay(repo: &Repo, state: &mut PullReplayState) -> IdeResult<PullReplayOutcome> {
    let branch = state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
    let original =
        state.snapshot.inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing original tip"))?;
    if current_branch(repo)?.as_deref() != Some(branch)
        || rev_parse(repo, &state.backup_ref)?.as_deref() != Some(original)
        || crate::refs::operation(&repo.gix()?).is_some()
        || !unmerged_paths(repo)?.is_empty()
    {
        return Err(IdeError::invalid("pull replay changed before restoration; backup retained"));
    }
    let marker = match std::fs::read_to_string(repo.git_dir.join(crate::preserve::MARKER)) {
        Ok(marker) => Some(marker),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if marker != state.saved_marker {
        return Err(IdeError::invalid("saved changes marker changed; backup retained"));
    }
    if let Some(marker) = marker {
        if let Ok(stash) = serde_json::from_str::<crate::Stash>(&marker) {
            if !repo.stashes()?.iter().any(|entry| entry.same_entry(&stash)) {
                return Err(IdeError::invalid("saved stash changed or disappeared; backup retained"));
            }
        } else {
            let shelves: crate::shelf::SavedShelves = serde_json::from_str(&marker)
                .map_err(|_| IdeError::invalid("saved changes require manual recovery"))?;
            let pending = shelves.pending()?;
            if pending.is_empty() || pending.len() != shelves.entries.len() || pending.iter().any(|entry| !entry.intact)
            {
                return Err(IdeError::invalid("saved shelf changed or disappeared; backup retained"));
            }
            shelves.unpack(repo)?;
        }
    }
    state.restore_tip = ref_tip(repo, branch)?;
    set_phase(repo, state, PullReplayPhase::Restoring)?;
    struct RestorePermission(Option<std::path::PathBuf>);
    impl Drop for RestorePermission {
        fn drop(&mut self) {
            RESTORE_ALLOWED.with(|allowed| *allowed.borrow_mut() = self.0.take());
        }
    }
    let previous = RESTORE_ALLOWED.with(|allowed| allowed.borrow_mut().replace(repo.git_dir.clone()));
    let permission = RestorePermission(previous);
    let restored = crate::preserve::restore(repo);
    drop(permission);
    if let Err(error) = restored {
        if !unmerged_paths(repo)?.is_empty() && !repo.git_dir.join(crate::preserve::MARKER).exists() {
            set_phase(repo, state, PullReplayPhase::RestoreConflicts)?;
        }
        return Err(error);
    }
    if repo.git_dir.join(crate::preserve::MARKER).exists() {
        return Err(IdeError::invalid("saved changes were not restored; backup retained"));
    }
    set_phase(repo, state, PullReplayPhase::Finalizing)?;
    finalize_replay(repo, state)?;
    Ok(PullReplayOutcome::Completed)
}

fn finalize_replay(repo: &Repo, state: &PullReplayState) -> IdeResult<()> {
    let branch = state.snapshot.inspection.branch.as_deref().ok_or_else(|| IdeError::invalid("missing branch"))?;
    let original =
        state.snapshot.inspection.local_tip.as_deref().ok_or_else(|| IdeError::invalid("missing original tip"))?;
    if state.restore_tip.is_none()
        || current_branch(repo)?.as_deref() != Some(branch)
        || ref_tip(repo, branch)? != state.restore_tip
        || crate::refs::operation(&repo.gix()?).is_some()
        || !unmerged_paths(repo)?.is_empty()
        || repo.git_dir.join(crate::preserve::MARKER).exists()
    {
        return Err(IdeError::invalid(
            "Finalizing: branch or saved changes changed; inspect state before manual recovery",
        ));
    }
    if let Some(backup) = rev_parse(repo, &state.backup_ref)? {
        if backup != original {
            return Err(IdeError::invalid("Finalizing: backup changed; inspect it before manual recovery"));
        }
        git_output(repo, &["update-ref", "-d", &state.backup_ref, original], None)?;
    }
    std::fs::remove_file(repo.git_dir.join(REPLAY_STATE))?;
    Ok(())
}
