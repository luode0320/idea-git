/** Writing Version Control settings in place (tool window menus), as the Settings page would. */
import type { SettingsScope } from "@/bindings";
import { call, commands } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { mappingKey, workflowSettings } from "@/platform/workflowSettings";

/**
 * Writes one setting, defaulting to the open project's settings when available,
 * and rejects if persisting fails.
 */
export async function saveVcsSettingOrThrow(
  key: string,
  value: unknown,
  scope: SettingsScope = useProject.getState().project ? "project" : "global",
) {
  const settings = await call(commands.settingsSet(scope, key, JSON.stringify(value)));
  useProject.setState({ settings });
}

/**
 * Writes one setting, defaulting to the open project's settings when available.
 * A failure keeps the previous value.
 */
export async function saveVcsSetting(
  key: string,
  value: unknown,
  scope: SettingsScope = useProject.getState().project ? "project" : "global",
) {
  await saveVcsSettingOrThrow(key, value, scope).catch(() => null);
}

/** 关闭仓库：将该仓库写入项目的目录映射排除列表，不删除磁盘文件。 */
export async function closeRepository(root: string): Promise<void> {
  const project = useProject.getState().project;
  if (!project) return;
  const key = mappingKey(project.root, root);
  const excluded = workflowSettings().vcs.mappings.excluded;
  if (excluded.includes(key)) return;
  await saveVcsSettingOrThrow("vcs.mappings.excluded", [...excluded, key], "project");
}
