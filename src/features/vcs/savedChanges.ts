/** Git 操作前保存、尚未恢复的本地改动：启动提示与独立恢复入口共用。 */
import type { SavedChangeReason } from "@/bindings";
import { tx } from "@/platform/i18n";
import { call, commands } from "@/platform/ipc";
import { showConflictsDialog } from "./conflictsUi";
import { notify, runOp, saveAll } from "./ops";
import { currentRepoRoot, refreshNow, useVcs, vcsKindOf } from "./store";

/** 提示正文按保存来源说明。 */
export function savedChangesBody(reason: SavedChangeReason): string {
  return reason === "cherryPick"
    ? tx("Your local changes were saved before cherry-picking and have not been restored yet.")
    : tx("Your local changes were saved before a Git operation and have not been restored yet.");
}

/** 恢复指定仓库（默认当前仓库）保存的本地改动。 */
export async function restoreSavedChanges(repo?: string | null): Promise<void> {
  const root =
    repo ?? currentRepoRoot() ?? useVcs.getState().roots.find((candidate) => vcsKindOf(candidate) === "git") ?? null;
  if (!root) {
    notify({ level: "info", title: tx("No saved local changes to restore") });
    return;
  }
  try {
    await saveAll();
  } catch {
    return;
  }
  const restored = await runOp(tx("Restore Saved Local Changes"), () => call(commands.vcsRestoreSavedChanges(root)), {
    quiet: true,
    success: (value) => (value ? tx("Local changes restored") : undefined),
    onError: async (message) => {
      await refreshNow();
      notify({
        level: "error",
        title: tx("Could not restore local changes"),
        body: tx(message),
        actions: message.toLowerCase().includes("conflict")
          ? [{ label: tx("Resolve Conflicts…"), run: () => showConflictsDialog({ mergeRepo: root }) }]
          : [],
      });
      return true;
    },
  });
  if (restored === false) notify({ level: "info", title: tx("No saved local changes to restore") });
}
