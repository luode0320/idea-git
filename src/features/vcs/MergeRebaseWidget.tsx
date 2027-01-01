/**
 * Title bar buttons for a merge, rebase, cherry-pick or revert that stopped, and for conflicts
 * left by anything else (IntelliJ's GitMergeRebaseWidget): Resolve and Continue green, Abort red.
 */
import { useEffect, useState } from "react";
import type { PullReplayState } from "@/bindings";
import { call, commands } from "@/platform/ipc";
import { executeAction } from "@/platform/actions";
import { tx } from "@/platform/i18n";
import { useRemote } from "@/platform/remote";
import { Icon } from "@/ui";
import type { IconName } from "@/ui/icons";
import { controlLabel, controlOperation, inProgress } from "./operations";
import { currentRepoRoot, useVcs } from "./store";
import { controlPullReplay } from "./pullReplay";
import styles from "./MergeRebaseWidget.module.css";

function Button(props: { label: string; icon: IconName; tone: "go" | "abort"; disabled: boolean; run: () => void }) {
  return (
    <button
      type="button"
      className={styles[props.tone]}
      title={props.label}
      aria-label={props.label}
      disabled={props.disabled}
      onClick={props.run}
    >
      <Icon name={props.icon} size={16} />
    </button>
  );
}

export function MergeRebaseWidget() {
  const op = useVcs((s) => inProgress(s.branch?.operation));
  const conflicts = useVcs((s) => s.status.some((f) => f.unstaged === "conflicted"));
  const resolved = useVcs((s) => s.resolvedConflicts.size > 0);
  const busy = useVcs((s) => !!s.remoteBusy);
  const repo = useVcs(() => currentRepoRoot());
  const session = useRemote((s) => s.session);
  const supported = !session || session.commands.includes("vcs_pull_replay_state");
  const [loaded, setLoaded] = useState<{ repo: string; session: typeof session; state: PullReplayState | null } | null>(
    null,
  );
  const replay = supported && loaded?.repo === repo && loaded.session === session ? loaded.state : null;
  const paused =
    replay?.phase === "picking" &&
    op === "cherry-pick" &&
    !!replay.pauseCommit &&
    !!replay.pauseHead &&
    !!replay.pauseIndexHash;
  const unstartedPicking =
    replay?.phase === "picking" && !replay.pauseCommit && !replay.pauseHead && !replay.pauseIndexHash;
  useEffect(() => {
    let active = true;
    if (!repo || !supported) return;
    const read = () =>
      void call(commands.vcsPullReplayState(repo))
        .then((state) => {
          if (active) setLoaded({ repo, session, state });
        })
        .catch(() => {
          if (active) setLoaded({ repo, session, state: null });
        });
    read();
    const timer = window.setInterval(read, 3000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [repo, op, conflicts, busy, session, supported]);
  if (!op && !conflicts && !resolved && !replay) return null;
  return (
    <div className={styles.widget} role="group" aria-label={tx("Merge conflicts")}>
      {(conflicts || resolved) && (
        <Button
          label={conflicts ? tx("Resolve Conflicts…") : tx("Review Resolved Conflicts…")}
          icon={conflicts ? "resolve-continue" : "check"}
          tone="go"
          disabled={busy}
          run={() => void executeAction("vcs.resolveConflicts")}
        />
      )}
      {replay &&
        (replay.phase === "saving" ||
          replay.phase === "restoring" ||
          (replay.phase === "picking" && !unstartedPicking && !paused)) && (
          <span title={`${replay.phase}: ${replay.backupRef}`}>{tx("Pull replay requires manual recovery")}</span>
        )}
      {replay &&
        repo &&
        replay.phase !== "saving" &&
        replay.phase !== "restoring" &&
        (replay.phase !== "picking" || unstartedPicking) && (
          <Button
            label={tx("Recover Pull Replay")}
            icon="resolve-continue"
            tone="go"
            disabled={busy || conflicts}
            run={() => void controlPullReplay(repo, "recover")}
          />
        )}
      {replay && repo && paused && !conflicts && (
        <Button
          label={tx("Continue Pull Replay")}
          icon="resolve-continue"
          tone="go"
          disabled={busy}
          run={() => void controlPullReplay(repo, "continue")}
        />
      )}
      {replay && repo && paused && (
        <Button
          label={tx("Abort Pull Replay")}
          icon="vcs-abort"
          tone="abort"
          disabled={busy}
          run={() => void controlPullReplay(repo, "abort")}
        />
      )}
      {!replay && op && op !== "merge" && !conflicts && (
        <Button
          label={tx(controlLabel(op, "continue"))}
          icon="resolve-continue"
          tone="go"
          disabled={busy}
          run={() => void controlOperation("continue", op)}
        />
      )}
      {!replay && op && (
        <Button
          label={tx(controlLabel(op, "abort"))}
          icon="vcs-abort"
          tone="abort"
          disabled={busy}
          run={() => void controlOperation("abort", op)}
        />
      )}
    </div>
  );
}
