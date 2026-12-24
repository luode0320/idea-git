//! Git's -x applies to the whole invocation. For mixed batches, resume the
//! queued commits after Git finishes the single pick that needed resolution.

use crate::{ApplyCommitOptions, Repo, cli, ops};
use ide_core::workflow_settings::EmptyCherryPickAction;
use ide_core::{CancellationToken, IdeError, IdeResult};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::fs;
use std::time::SystemTime;

const PLAN: &str = "gitidea-cherry-pick.json";

/// Tracked local changes that block a plain cherry-pick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CherryPickLocalChanges {
    /// Every staged change and every unstaged change on a path the selected commits touch.
    pub files: Vec<String>,
    /// The subset of `files` whose paths the selected commits change.
    pub conflicts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CherryPickOutcome {
    Done { empty: u32 },
    LocalChanges(CherryPickLocalChanges),
    RestoreConflicts { files: Vec<String>, empty: u32 },
}

/// A restore conflict after a smart cherry-pick, with the empty-pick count and policy to accumulate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CherryPickRestoreConflict {
    pub files: Vec<String>,
    pub empty_cherry_picks: u32,
    pub action: EmptyCherryPickAction,
}

#[derive(Clone, Copy, Default)]
pub struct CherryPickOptions<'a> {
    pub record_origin: bool,
    pub record_origin_for: &'a [String],
    pub empty_action: EmptyCherryPickAction,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pick {
    commit: String,
    record_origin: bool,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
struct Pause {
    commit: String,
    head: (Option<String>, Option<String>),
    modified: SystemTime,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    pause: Pause,
    remaining: Vec<Pick>,
}

enum Plan {
    Single { ids: Vec<String>, record_origin: bool },
    Queue(Vec<Pick>),
}

fn prepare(repo: &Repo, commits: &[String], options: CherryPickOptions<'_>) -> IdeResult<Plan> {
    let ids = ops::checked_apply_commits(repo, commits, "cherry-pick")?;
    if options.record_origin_for.is_empty() {
        return Ok(Plan::Single { ids, record_origin: options.record_origin });
    }
    let selected: HashSet<_> = commits.iter().collect();
    let origins: HashSet<_> = options.record_origin_for.iter().collect();
    if !origins.is_subset(&selected) {
        return Err(IdeError::invalid("Cherry-pick origins must be among the selected commits"));
    }
    if selected.len() == origins.len() {
        return Ok(Plan::Single { ids, record_origin: true });
    }
    let picks = commits
        .iter()
        .zip(ids)
        .map(|(original, commit)| Pick { commit, record_origin: origins.contains(original) })
        .collect();
    Ok(Plan::Queue(picks))
}

fn execute(
    repo: &Repo,
    plan: Plan,
    action: EmptyCherryPickAction,
    cancel: &CancellationToken,
    out: &dyn Fn(String),
) -> IdeResult<u32> {
    match plan {
        Plan::Single { ids, record_origin } => ops::apply_cherry_pick(repo, &ids, record_origin, action, cancel, out),
        Plan::Queue(picks) => apply(repo, &picks, action, cancel, out),
    }
}

pub(crate) fn start(
    repo: &Repo,
    commits: &[String],
    options: CherryPickOptions<'_>,
    cancel: &CancellationToken,
    out: &dyn Fn(String),
) -> IdeResult<u32> {
    let plan = prepare(repo, commits, options)?;
    execute(repo, plan, options.empty_action, cancel, out)
}

/// 预检本地改动；smart 时保存、执行并无条件恢复，恢复冲突时返回结构化结果。
pub(crate) fn outcome(
    repo: &Repo,
    commits: &[String],
    options: CherryPickOptions<'_>,
    smart: bool,
    cancel: &CancellationToken,
    out: &dyn Fn(String),
) -> IdeResult<CherryPickOutcome> {
    let local = crate::write::cherry_pick_local_changes(repo, commits, options.record_origin_for)?;
    let action = options.empty_action;
    if !smart {
        if let Some(local) = local {
            return Ok(CherryPickOutcome::LocalChanges(local));
        }
        let plan = prepare(repo, commits, options)?;
        let empty = execute(repo, plan, action, cancel, out)?;
        return Ok(CherryPickOutcome::Done { empty });
    }
    let plan = prepare(repo, commits, options)?;
    // 预检已覆盖以下状态；保存前再核对，避免并发变化下误用保存流程。
    if repo.operation()?.is_some() {
        return Err(IdeError::invalid("Another Git operation is in progress."));
    }
    if !crate::write::unmerged_paths(repo)?.is_empty() {
        return Err(IdeError::invalid("Resolve the unmerged paths before cherry-picking."));
    }
    if repo.git_dir.join(crate::preserve::MARKER).exists() {
        return Err(IdeError::invalid(
            "Local changes from an unfinished Git operation are still put aside. Finish or abort it first.",
        ));
    }
    crate::preserve::save(repo, "Local changes saved before cherry-pick")?;
    let applied = execute(repo, plan, action, cancel, out);
    let restored = crate::preserve::restore(repo);
    match applied {
        Ok(empty) => match restored {
            Ok(()) => {
                let unmerged = crate::write::unmerged_paths(repo)?;
                if !unmerged.is_empty() {
                    return Ok(CherryPickOutcome::RestoreConflicts { files: unmerged, empty });
                }
                if repo.operation()?.is_some() {
                    return Err(IdeError::invalid("Another Git operation is in progress."));
                }
                if repo.git_dir.join(crate::preserve::MARKER).exists() {
                    return Err(IdeError::invalid(
                        "Local changes from an unfinished Git operation are still put aside. Finish or abort it first.",
                    ));
                }
                Ok(CherryPickOutcome::Done { empty })
            }
            Err(restore_error) => {
                let unmerged = crate::write::unmerged_paths(repo)?;
                if !unmerged.is_empty() {
                    return Ok(CherryPickOutcome::RestoreConflicts { files: unmerged, empty });
                }
                Err(restore_error)
            }
        },
        Err(apply_error) => {
            if let Err(restore_error) = restored {
                return Err(IdeError::invalid(format!("{}\n{}", apply_error.message, restore_error.message)));
            }
            Err(apply_error)
        }
    }
}

pub(crate) fn resume(
    repo: &Repo,
    args: &[&str],
    edited: Option<(&str, &ApplyCommitOptions)>,
    action: EmptyCherryPickAction,
    cancel: &CancellationToken,
    out: &dyn Fn(String),
) -> IdeResult<u32> {
    let picking = args.first() == Some(&"cherry-pick");
    let pending = picking.then(|| load(repo)).flatten();
    let mut run_sequence = true;
    if let Some((message, options)) = edited {
        // Capture the pending plan first: committing removes CHERRY_PICK_HEAD.
        ops::commit_apply_message(repo, message, options, cancel, out)?;
        run_sequence = repo.git_dir.join("sequencer/todo").is_file();
    }
    let empty = if !run_sequence {
        0
    } else if picking {
        ops::apply_resolving_empty(repo, "cherry-pick", args, action, cancel, out)?
    } else {
        cli::run_streaming(repo.root(), args, cancel, out)?;
        0
    };
    match pending {
        Some(pending) => apply(repo, &pending.remaining, action, cancel, out).map(|rest| empty + rest),
        None => Ok(empty),
    }
}

fn apply(
    repo: &Repo,
    picks: &[Pick],
    action: EmptyCherryPickAction,
    cancel: &CancellationToken,
    out: &dyn Fn(String),
) -> IdeResult<u32> {
    if repo.operation()?.is_some() {
        return Err(IdeError::invalid("Another Git operation is in progress."));
    }
    clear(repo);
    let mut empty = 0;
    for (index, pick) in picks.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        let head = repo.head()?;
        match ops::apply_cherry_pick(repo, std::slice::from_ref(&pick.commit), pick.record_origin, action, cancel, out)
        {
            Ok(count) => empty += count,
            Err(error) => {
                let remaining = &picks[index + 1..];
                if !remaining.is_empty()
                    && let Some(pause) = current_pause(repo)
                    && pause.commit == pick.commit
                    && pause.head == head
                {
                    save(repo, pause, remaining)?;
                }
                return Err(error);
            }
        }
    }
    Ok(empty)
}

fn current_pause(repo: &Repo) -> Option<Pause> {
    let path = repo.git_dir.join("CHERRY_PICK_HEAD");
    let modified = fs::metadata(&path).ok()?.modified().ok()?;
    let commit = fs::read_to_string(&path).ok()?.trim().to_owned();
    Some(Pause { commit, head: repo.head().ok()?, modified })
}

fn load(repo: &Repo) -> Option<Pending> {
    let pending: Pending = serde_json::from_slice(&fs::read(repo.git_dir.join(PLAN)).ok()?).ok()?;
    // The same commit can be cherry-picked later outside the IDE. Its Git
    // checkpoint must match before any previously queued picks are replayed.
    (current_pause(repo)? == pending.pause
        && pending.remaining.iter().all(|pick| gix::ObjectId::from_hex(pick.commit.as_bytes()).is_ok()))
    .then_some(pending)
}

fn save(repo: &Repo, pause: Pause, remaining: &[Pick]) -> IdeResult<()> {
    let mut file = tempfile::NamedTempFile::new_in(&repo.git_dir)?;
    serde_json::to_writer(&mut file, &(Pending { pause, remaining: remaining.to_vec() }))
        .map_err(|err| IdeError::internal(err.to_string()))?;
    file.persist(repo.git_dir.join(PLAN)).map_err(|err| err.error)?;
    Ok(())
}

pub(crate) fn clear(repo: &Repo) {
    let _ = fs::remove_file(repo.git_dir.join(PLAN));
}
