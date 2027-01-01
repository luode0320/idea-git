import type { Channel } from "@tauri-apps/api/core";
import type { PullReplayOutcome, PullReplaySnapshot, RequestId } from "@/bindings";
import { call, commands, isCancelled } from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { useProject } from "@/platform/project";
import { projectLocation, supportsRemoteCommand, useRemote } from "@/platform/remote";
import { notifications } from "@/workbench/contributions";
import { ask } from "@/workbench/messages";
import { executeAction } from "@/platform/actions";
import { errorMessage, notify, runGitOperationWith, runOp, saveAll } from "./ops";
import { refreshNow, useVcs } from "./store";

async function runReplay<T>(
  title: string,
  invoke: (request: RequestId, output: Channel<string>) => Promise<T>,
  onError?: (message: string) => boolean | Promise<boolean>,
  onCancelled?: () => void,
  alreadySaved = false,
): Promise<T | undefined> {
  let value: T | undefined;
  const completed = await runGitOperationWith(
    null,
    {
      progress: title,
      success: null,
      failure: tx("Pull replay failed"),
      onError,
      reportPause: (cancelled) => {
        if (cancelled) onCancelled?.();
        return false;
      },
    },
    async ({ request, output }) => {
      value = await invoke(request, output());
      return null;
    },
    alreadySaved,
  );
  return completed ? value : undefined;
}

function replaySupported(commands: readonly string[]): boolean {
  if (commands.every(supportsRemoteCommand)) return true;
  notifications().notify({
    group: "vcs",
    level: "warning",
    title: tx("The remote host does not support pull replay. Upgrade the host and reconnect."),
  });
  return false;
}

const START_COMMANDS = [
  "vcs_project_update_plan",
  "vcs_pull_replay_snapshot",
  "vcs_pull_replay_start",
  "vcs_pull_replay_state",
  "vcs_pull_replay_continue",
  "vcs_pull_replay_abort",
  "vcs_pull_replay_recover",
];

async function inspectRestoreConflict(repo: string) {
  let error = "";
  const state = await runOp(tx("Inspecting pull replay"), () => call(commands.vcsPullReplayState(repo)), {
    refresh: false,
    onError: (message) => {
      error = message;
      return true;
    },
  });
  return { paused: state?.phase === "restoreConflicts", error: state === undefined ? error : "" };
}

async function reportRestoreConflict(repo: string, message: string, isCurrent: () => boolean) {
  if (!isCurrent()) return false;
  const status = await inspectRestoreConflict(repo);
  if (!status.paused || !isCurrent()) return false;
  await refreshNow();
  if (!isCurrent()) return true;
  notifications().notify({ group: "vcs", level: "warning", title: tx("Pull replay paused"), body: message });
  void executeAction("vcs.resolveConflicts", { repositories: [repo] });
  return true;
}

async function reportOutcome(outcome: PullReplayOutcome | undefined, repo: string) {
  if (!outcome) return;
  await refreshNow();
  if (outcome.kind === "paused") {
    notifications().notify({
      group: "vcs",
      level: "warning",
      title: tx("Pull replay paused"),
      body: outcome.conflicts.join("\n"),
    });
    void executeAction("vcs.resolveConflicts", { repositories: [repo] });
  } else notifications().notify({ group: "vcs", level: "info", title: tx("Pull replay completed") });
}

export async function startPullReplay(
  repo: string | null,
  target?: { remote: string; branch: string },
  onConfirmed?: () => Promise<void>,
  expectedBranch?: string,
) {
  if (!replaySupported(START_COMMANDS)) return;
  const project = useProject.getState().project;
  const plan = await runOp(tx("Inspecting pull replay"), () => call(commands.vcsProjectUpdatePlan([repo])), {
    refresh: false,
  });
  if (!plan || useProject.getState().project !== project) return;
  if (plan.length !== 1 || plan[0]?.parent || plan[0]?.detachedSubmodule) {
    notifications().notify({
      group: "vcs",
      level: "warning",
      title: tx("Pull replay supports only one standalone repository"),
    });
    return;
  }
  const root = plan[0]!.root;
  const snapshot = await runOp(tx("Inspecting pull replay"), () => call(commands.vcsPullReplaySnapshot(repo)), {
    refresh: false,
  });
  if (!snapshot || useProject.getState().project !== project) return;
  const inspection = snapshot.inspection;
  if (expectedBranch && inspection.branch !== expectedBranch) {
    notifications().notify({
      group: "vcs",
      level: "warning",
      title: tx("The selected branch is no longer checked out; review it again"),
    });
    return;
  }
  if (target && (snapshot.remote !== target.remote || snapshot.merge !== `refs/heads/${target.branch}`)) {
    notifications().notify({
      group: "vcs",
      level: "warning",
      title: tx("Pull replay requires the current branch upstream"),
    });
    return;
  }
  const body = replayDescription(root, snapshot);
  const result = await ask({
    title: "Confirm Pull Replay",
    body,
    icon: "warning",
    buttons: inspection.blockers.length
      ? [{ id: "cancel", label: "Close" }]
      : [
          { id: "ok", label: "Replay", primary: true },
          { id: "cancel", label: "Cancel" },
        ],
  });
  if (inspection.blockers.length || result.button !== "ok" || useProject.getState().project !== project) return;
  const saved = await runOp(
    tx("Saving editors before pull replay"),
    async () => {
      await saveAll({ strict: true });
      return true;
    },
    { refresh: false },
  );
  if (!saved || useProject.getState().project !== project) return;
  await onConfirmed?.();
  if (useProject.getState().project !== project) return;
  // 确认后的快照原样交给后端，任何变化都必须重新确认。
  const outcome = await runReplay(
    tx("Starting pull replay"),
    (request, output) => call(commands.vcsPullReplayStart(repo, request, snapshot, true, output)),
    async (message) => {
      if (await reportRestoreConflict(root, message, () => useProject.getState().project === project)) return true;
      if (!message.includes("snapshot changed")) return false;
      notifications().notify({
        group: "vcs",
        level: "warning",
        title: tx("Pull replay snapshot changed; review and confirm again"),
      });
      return true;
    },
    undefined,
    true,
  );
  await reportOutcome(outcome, root);
}

function replayDescription(repo: string, snapshot: PullReplaySnapshot, showRepository = false) {
  const inspection = snapshot.inspection;
  const branch = inspection.branch ?? "HEAD";
  const upstream =
    inspection.upstream ??
    (snapshot.remote && snapshot.merge ? `${snapshot.remote}/${snapshot.merge.replace(/^refs\/heads\//, "")}` : null);
  const commits =
    inspection.localCommits.map((commit) => `  ${commit.subject} (${commit.id.slice(0, 8)})`).join("\n") ||
    tx("No local commits");
  const blockers = inspection.blockers
    .map((blocker) => {
      switch (blocker.kind) {
        case "detachedHead":
          return tx("Detached HEAD");
        case "noUpstream":
          return tx("No upstream branch");
        case "operationInProgress":
          return `${tx("Another Git operation is in progress:")} ${blocker.operation}`;
        case "unmergedPaths":
          return `${tx("Unmerged paths:")} ${blocker.paths.join(", ")}`;
        case "mergeCommit":
          return `${tx("Merge commits cannot be replayed:")} ${blocker.commits.join(", ")}`;
        case "untrackedFiles":
          return `${tx("Untracked files would be overwritten:")} ${blocker.paths.join(", ")}`;
        case "savedChangesPending":
          return tx("Saved changes are awaiting restoration");
        case "replayBackupPending":
          return tx("A pull replay backup is awaiting recovery");
        case "submodulesPresent":
          return tx("Pull replay does not support repositories containing submodules");
        case "isSubmodule":
          return tx("Pull replay does not support a repository that is a submodule");
      }
    })
    .join("\n");
  return [
    showRepository ? `${tx("Repository:")} ${repo}` : "",
    tx(
      "Replay first temporarily saves the current branch's unpushed commits, updates the branch to the latest remote commit, then re-applies those saved commits on top one by one.",
    ),
    upstream ? tx`Branch: ${branch} → ${upstream}` : tx`Branch: ${branch}`,
    tx`Remote new commits: ${inspection.behind}`,
    tx`Local commits to replay: ${inspection.ahead}`,
    tx("Commits to replay:"),
    commits,
    tx(
      "Before starting, editor contents are saved; uncommitted changes are set aside and restored after the replay. The remote is checked again at start; if anything changed, you will be asked to confirm again.",
    ),
    blockers ? `${tx("Replay is blocked:")}\n${blockers}` : "",
  ]
    .filter(Boolean)
    .join("\n\n");
}

export async function startPullReplayGroup(repos: readonly string[], onConfirmed?: () => Promise<void>) {
  if (!repos.length || !replaySupported(START_COMMANDS)) return;
  const location = projectLocation(useProject.getState().project?.root);
  const session = useRemote.getState().session;
  let switched = false;
  const isCurrent = () =>
    !switched &&
    projectLocation(useProject.getState().project?.root) === location &&
    useRemote.getState().session === session;
  // 一旦离开目标，即使随后切回同一路径，也不能继续旧批次。
  const observeIdentity = () => {
    if (!isCurrent()) switched = true;
  };
  const offProject = useProject.subscribe(observeIdentity);
  const offRemote = useRemote.subscribe(observeIdentity);
  try {
    const plan = await runOp(tx("Inspecting pull replay"), () => call(commands.vcsProjectUpdatePlan([...repos])), {
      refresh: false,
    });
    if (!plan || !isCurrent()) return;
    const roots = new Set(repos);
    const planBlocked =
      roots.size !== repos.length ||
      plan.length !== repos.length ||
      plan.some((item) => !roots.has(item.root) || item.parent || item.detachedSubmodule);
    const readSnapshots = async () => {
      const errors: string[] = [];
      const snapshots = await Promise.all(
        repos.map((repo, index) =>
          runOp(tx("Inspecting pull replay"), () => call(commands.vcsPullReplaySnapshot(repo)), {
            refresh: false,
            onError: (message) => {
              errors[index] = message;
              return true;
            },
          }),
        ),
      );
      if (!isCurrent()) return;
      const failed = repos.flatMap((repo, index) =>
        snapshots[index] ? [] : [`${repo}: ${errors[index] || tx("Pull replay inspection failed")}`],
      );
      if (failed.length) {
        notifications().notify({
          group: "vcs",
          level: "warning",
          title: tx("Pull replay inspection failed"),
          body: failed.join("\n"),
        });
      }
      return { snapshots, errors, failed };
    };
    const initial = await readSnapshots();
    if (!initial) return;
    const blocked =
      planBlocked ||
      initial.failed.length > 0 ||
      initial.snapshots.some((snapshot) => !!snapshot?.inspection.blockers.length);
    const result = await ask({
      title: "Confirm Pull Replay",
      body: [
        ...initial.snapshots.map((snapshot, index) =>
          snapshot
            ? replayDescription(repos[index]!, snapshot, true)
            : `${repos[index]}: ${initial.errors[index] || tx("Pull replay inspection failed")}`,
        ),
        ...(planBlocked
          ? [
              `${tx("Pull replay does not support submodules or incomplete repository plans")}\n${plan.map((item) => item.root).join("\n")}`,
            ]
          : []),
      ].join("\n\n────────\n\n"),
      icon: "warning",
      buttons: blocked
        ? [{ id: "cancel", label: "Close" }]
        : [
            { id: "ok", label: "Replay", primary: true },
            { id: "cancel", label: "Cancel" },
          ],
    });
    if (blocked || result.button !== "ok" || !isCurrent()) return;
    const confirmed = initial.snapshots as PullReplaySnapshot[];
    const saved = await runOp(
      tx("Saving editors before pull replay"),
      async () => {
        await saveAll({ strict: true });
        return true;
      },
      { refresh: false },
    );
    if (!saved) {
      notifications().notify({
        group: "vcs",
        level: "warning",
        title: tx("Pull replay stopped"),
        body: `${tx("Not executed repositories:")} ${repos.join(", ")}`,
      });
      return;
    }
    if (!isCurrent()) return;
    await onConfirmed?.();
    if (!isCurrent()) return;
    const current = await readSnapshots();
    if (!current || current.failed.length) return;
    const changed = repos.filter(
      (_, index) => JSON.stringify(current.snapshots[index]) !== JSON.stringify(confirmed[index]),
    );
    if (changed.length) {
      notifications().notify({
        group: "vcs",
        level: "warning",
        title: tx("Pull replay stopped"),
        body: `${tx("Pull replay snapshot changed; review and confirm again")}\n${changed.join("\n")}\n${tx("Not executed repositories:")} ${repos.join(", ")}`,
      });
      return;
    }
    const completed: string[] = [];
    let stopped: string | undefined;
    let detail = "";
    let paused: string | undefined;
    let notStarted = false;
    let cancelled = false;
    // 整批共用一个任务和请求，避免仓库之间释放互斥锁。
    const ran = await runGitOperationWith(
      null,
      {
        progress: tx("Starting pull replay"),
        success: null,
        failure: tx("Pull replay failed"),
        reportPause: (wasCancelled) => {
          if (wasCancelled) cancelled = true;
          return false;
        },
      },
      async ({ request, output, cancelled: cancellationRequested }) => {
        for (const [index, repo] of repos.entries()) {
          if (cancellationRequested() || !isCurrent()) {
            stopped = repo;
            notStarted = true;
            cancelled = cancellationRequested();
            detail = cancelled
              ? tx("Pull replay cancelled")
              : tx("Project changed; remaining repositories were not executed");
            break;
          }
          let failure = "";
          let outcome: PullReplayOutcome | undefined;
          try {
            // oxlint-disable-next-line no-await-in-loop -- 每个仓库完成后才能决定是否继续。
            outcome = await call(commands.vcsPullReplayStart(repo, request, confirmed[index]!, true, output()));
          } catch (error) {
            cancelled = isCancelled(error);
            failure = errorMessage(error);
          }
          if (!outcome) {
            stopped = repo;
            detail = cancelled
              ? tx("Pull replay cancelled")
              : failure.includes("snapshot changed")
                ? tx("Pull replay snapshot changed; review and confirm again")
                : failure || tx("Pull replay failed");
            // oxlint-disable-next-line no-await-in-loop -- 结束前刷新失败仓库状态。
            if (isCurrent()) await refreshNow();
            if (isCurrent()) {
              // oxlint-disable-next-line no-await-in-loop -- 必须确定该仓库是否停在恢复冲突阶段。
              const state = await inspectRestoreConflict(repo);
              if (state.paused) paused = repo;
              else if (state.error) detail = `${detail}\n${tx("Unable to read pull replay state")}: ${state.error}`;
            }
            break;
          }
          // oxlint-disable-next-line no-await-in-loop -- 后续操作前刷新刚执行的仓库状态。
          if (isCurrent()) await refreshNow();
          if (outcome.kind === "paused") {
            stopped = repo;
            paused = repo;
            detail = outcome.conflicts.join("\n");
            break;
          }
          completed.push(repo);
        }
        return null;
      },
      true,
      isCurrent,
    );
    if (!ran && !stopped) {
      stopped = repos[completed.length];
      notStarted = true;
      detail = !isCurrent()
        ? tx("Project changed; remaining repositories were not executed")
        : cancelled
          ? tx("Pull replay cancelled")
          : tx("Pull replay failed");
    }
    const remaining = stopped ? repos.slice(completed.length + (notStarted ? 0 : 1)) : [];
    const body = [
      `${tx("Completed repositories:")} ${completed.join(", ") || "—"}`,
      notStarted
        ? detail
        : stopped
          ? `${paused ? tx("Paused repository:") : cancelled ? tx("Cancelled repository:") : tx("Failed repository:")} ${stopped}${detail ? ` — ${detail}` : ""}`
          : "",
      `${tx("Not executed repositories:")} ${remaining.join(", ") || "—"}`,
    ]
      .filter(Boolean)
      .join("\n");
    notifications().notify({
      group: "vcs",
      level: stopped ? "warning" : "info",
      title: stopped ? tx("Pull replay stopped") : tx("Pull replay completed"),
      body,
      sticky: !!stopped,
    });
    if (paused && isCurrent()) void executeAction("vcs.resolveConflicts", { repositories: [paused] });
  } finally {
    offProject();
    offRemote();
  }
}

export async function controlPullReplay(repo: string, control: "continue" | "abort" | "recover") {
  if (!replaySupported([`vcs_pull_replay_${control}`, "vcs_pull_replay_state"])) return;
  const project = useProject.getState().project;
  if (control === "abort") {
    const result = await ask({
      title: "Abort Pull Replay",
      body: tx("Abort replay? New edits made during conflicts will be discarded."),
      icon: "warning",
      buttons: [
        { id: "abort", label: "Abort" },
        { id: "cancel", label: "Cancel", primary: true },
      ],
    });
    if (result.button !== "abort" || useProject.getState().project !== project) return;
  }
  if (control === "recover") {
    if (useVcs.getState().remoteBusy) {
      notify({ level: "warning", title: "Another Git operation is in progress" });
      return;
    }
    // 恢复命令不可取消，但必须与其他 Git 写操作共用互斥状态。
    const progress = tx("Recovering pull replay");
    useVcs.setState({ remoteBusy: progress });
    let ownsLock = true;
    const unsubscribe = useVcs.subscribe((state) => {
      if (state.remoteBusy !== progress) ownsLock = false;
    });
    try {
      await runOp(progress, () => call(commands.vcsPullReplayRecover(repo)));
    } finally {
      unsubscribe();
      if (ownsLock) useVcs.setState({ remoteBusy: null });
    }
  } else if (control === "abort") {
    await runReplay(
      tx("Aborting pull replay"),
      (request, output) => call(commands.vcsPullReplayAbort(repo, request, true, output)),
      undefined,
      undefined,
      true,
    );
  } else {
    const outcome = await runReplay(
      tx("Continuing pull replay"),
      (request, output) => call(commands.vcsPullReplayContinue(repo, request, output)),
      (message) => reportRestoreConflict(repo, message, () => useProject.getState().project === project),
    );
    await reportOutcome(outcome, repo);
  }
  await refreshNow();
}
