/**
 * 标题栏的「更新项目」与「推送」快捷入口：仅在当前活动仓库有可更新内容或待推送提交时显示。
 */
import { useTx } from "@/platform/i18n";
import { IconButton } from "@/ui";
import { keepFocusOnPress } from "@/workbench/focus";
import { useActiveRepository, useWidgetBranch } from "./activeRepository";
import { outgoingCount } from "./syncCommits";
import { unfetchedBranch, useVcs, useVcsKind } from "./store";
import styles from "./SyncButtons.module.css";

/** 当前活动仓库的分支状态与尚未获取的远程更新。 */
function useActiveSync() {
  const current = useActiveRepository();
  const branch = useWidgetBranch(current);
  const pending = useVcs((s) => unfetchedBranch(s.unfetched, current, branch?.head, branch?.trackedTip));
  return { current, branch, pending };
}

export function UpdateProjectButton() {
  const tx = useTx();
  const { branch, pending } = useActiveSync();
  const behind = branch?.behind ?? 0;
  if (behind <= 0 && !pending) return null;
  const label = [
    tx("Update Project"),
    behind > 0 ? tx`${behind} incoming commits` : "",
    pending ? tx("Remote changes available to fetch") : "",
  ]
    .filter(Boolean)
    .join("\n");
  return (
    <IconButton
      icon="vcs-incoming"
      action="vcs.update"
      title={label}
      className={styles.tool}
      onMouseDown={keepFocusOnPress}
    />
  );
}

export function PushButton() {
  const tx = useTx();
  const { current, branch } = useActiveSync();
  const kind = useVcsKind(current);
  if (kind !== "git") return null;
  const ahead = branch ? outgoingCount(branch) : 0;
  if (ahead <= 0) return null;
  return (
    <IconButton
      icon="vcs-outgoing"
      action="vcs.push"
      title={`${tx("Push")}\n${tx`${ahead} outgoing commits`}`}
      className={styles.tool}
      onMouseDown={keepFocusOnPress}
    />
  );
}
