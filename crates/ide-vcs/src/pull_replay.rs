//! Read-only preflight for replaying local commits on top of upstream changes.

use crate::Repo;
use crate::cli;
use ide_core::{IdeError, IdeResult};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeSet;

const REPLAY_STATE: &str = "gitidea-pull-replay.json";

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
    cli::run_raw_env(r.root(), args, stdin, &[("GIT_OPTIONAL_LOCKS", std::ffi::OsStr::new("0"))])
}

fn rev_parse(r: &Repo, rev: &str) -> IdeResult<Option<String>> {
    if rev.trim().is_empty() || rev.starts_with('-') {
        return Err(IdeError::invalid(format!("invalid revision `{rev}`")));
    }
    let out = git_output(r, &["rev-parse", "-q", "--verify", rev], None)?;
    Ok((out.code == Some(0)).then(|| out.stdout_str().trim().to_owned()).filter(|id| !id.is_empty()))
}

fn symbolic_ref(r: &Repo, rev: &str) -> IdeResult<Option<String>> {
    let out = git_output(r, &["symbolic-ref", "-q", rev], None)?;
    Ok((out.code == Some(0)).then(|| out.stdout_str().trim().to_owned()).filter(|name| !name.is_empty()))
}

fn configured_upstream(r: &Repo, branch: &str) -> Option<(String, String)> {
    let get = |key: &str| {
        let out = git_output(r, &["config", "--get", key], None).ok()?;
        let value = out.stdout_str().trim().to_owned();
        (out.code == Some(0) && !value.is_empty()).then_some(value)
    };
    let remote = get(&format!("branch.{branch}.remote"))?;
    let merge = get(&format!("branch.{branch}.merge"))?;
    (remote != ".").then_some((remote, merge))
}

fn upstream_tracking_ref(r: &Repo, _custom: &str, remote: &str, merge: &str) -> String {
    let branch = merge.strip_prefix("refs/heads/").unwrap_or(merge);
    let source = format!("refs/heads/{branch}");
    let mapping = git_output(r, &["config", "--get-all", &format!("remote.{remote}.fetch")], None)
        .ok()
        .map(|out| out.stdout_str());
    if let Some(lines) = mapping {
        for spec in lines.lines().filter_map(|line| line.split_once(':')) {
            let (from, to) = spec;
            let from = from.strip_prefix('+').unwrap_or(from);
            let Some(to) = to.strip_prefix("refs/remotes/") else { continue };
            if from == source || from == "refs/heads/*" {
                let destination = if from == source { to.to_owned() } else { to.replace('*', branch) };
                return format!("refs/remotes/{destination}");
            }
        }
    }
    format!("refs/remotes/{remote}/{branch}")
}

fn ahead_behind(r: &Repo, local: &str, upstream: &str) -> IdeResult<(u32, u32)> {
    if local == upstream {
        return Ok((0, 0));
    }
    let upstream = upstream.strip_prefix("refs/remotes/").unwrap_or(upstream);
    let out = git_output(r, &["rev-list", "--left-right", "--count", &format!("{local}...{upstream}")], None)?;
    if out.code != Some(0) {
        return Err(cli::failure(
            &["rev-list", "--left-right", "--count", &format!("{local}...{upstream}")],
            &out.stderr,
            &out.stdout,
            out.code,
        ));
    }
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
    if out.code != Some(0) {
        return Err(cli::failure(
            &["log", "--reverse", "--topo-order", "--format=%H%x00%s%x00", &range],
            &out.stderr,
            &out.stdout,
            out.code,
        ));
    }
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
        &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"],
        None,
    )?;
    let output = out.stdout_str();
    let mut paths = BTreeSet::new();
    let mut entries = output.split('\0').peekable();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        if let Some(path) = entry.strip_prefix("?? ") {
            paths.insert(path.to_owned());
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
    let out = git_output(r, &["diff", "--name-only", "-z", "--no-renames", base, target, "--"], None)?;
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

fn has_replay_state(r: &Repo) -> bool {
    r.git_dir.join(REPLAY_STATE).exists()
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
        let Some(configured) = configured_upstream(self, &branch) else {
            blockers.push(PullReplayBlocker::NoUpstream);
            inspection.blockers = blockers;
            return Ok(inspection);
        };
        let upstream_ref = upstream_tracking_ref(self, &branch, &configured.0, &configured.1);
        let upstream_tip = rev_parse(self, &upstream_ref)?;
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
            let (ahead, behind) = ahead_behind(self, local, upstream_tip)?;
            inspection.ahead = ahead;
            inspection.behind = behind;
            inspection.upstream_commits = behind;
            let commits = local_commits(self, local, upstream_tip)?;
            let mut merges = Vec::new();
            for commit in &commits {
                if is_merge_commit(self, &commit.id)? {
                    merges.push(commit.id.clone());
                }
            }
            if !merges.is_empty() {
                blockers.push(PullReplayBlocker::MergeCommit { commits: merges });
            }
            if behind > 0 {
                let base = self.merge_base(local, upstream_tip)?.unwrap_or_else(|| upstream_tip.to_owned());
                let changed = upstream_changed_paths(self, &base, upstream_tip)?;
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
}
