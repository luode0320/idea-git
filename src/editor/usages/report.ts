/**
 * Find Usages 标签页标题与导出文本文件：把当前工具窗口结果按 IDEA 的缩进格式保存为 txt。
 */
import { save } from "@/platform/dialog";
import { writeDesktopText } from "@/platform/desktopFiles";
import { formatMessage, tx } from "@/platform/i18n";
import { basename, relativeDir, useProject } from "@/platform/project";
import { notifications } from "@/workbench/contributions";
import {
  NONE,
  activeUsageSearch,
  excludedFor,
  usageCount,
  usageKey,
  useUsages,
  type UsageGroup,
  type UsageSearch,
} from "./usages";

/** 把英文源文案翻成当前界面语言的函数。 */
export type TranslateText = (text: string) => string;

/**
 * 标签页标题：`Usages of 'foo'`，没有符号名时为 `Usages`。
 *
 * [参数] search：检索结果；translate：当前语言的翻译函数。
 * [返回] string：标签页标题。
 * 最近修改时间：2026-12-26 10:00:00 从旧 UsagesView 移植。
 */
export function usageTabLabel(search: UsageSearch, translate: TranslateText): string {
  if (!search.symbol) return translate("Usages");
  return formatMessage(translate("Usages of '{symbol}'"), { symbol: search.symbol });
}

/**
 * 过滤掉被排除的使用处，并丢掉没有剩余使用处的文件分组。
 *
 * [参数] groups：原始分组；excluded：被排除的使用处键集合。
 * [返回] UsageGroup[]：导出或统计用的分组。
 * 最近修改时间：2026-12-26 10:00:00 新增导出分组过滤。
 */
function exportedGroups(groups: readonly UsageGroup[], excluded: ReadonlySet<string>): UsageGroup[] {
  return groups
    .map((g) => ({ ...g, usages: g.usages.filter((u) => !excluded.has(usageKey(u))) }))
    .filter((g) => g.usages.length > 0);
}

/**
 * 导出文本：按树里显示的层级缩进四格，不含被排除的使用处。
 *
 * [参数] search：检索结果；root：项目根目录（用于显示相对目录）；excluded：被排除的键集合。
 * [返回] string：待写入文件的完整文本。
 * 最近修改时间：2026-12-26 10:00:00 从旧 UsagesView 移植并去掉访问过滤。
 */
export function usagesReportText(search: UsageSearch, root: string, excluded: ReadonlySet<string> = NONE): string {
  const files = exportedGroups(search.groups, excluded);
  const total = usageCount(files);
  const lines = [
    usageTabLabel(search, (text) => tx(text)),
    `${tx("Found usages")}  (${total} ${tx(total === 1 ? "result" : "results")})`,
  ];
  for (const g of files) {
    const dir = relativeDir(root, g.path);
    const n = g.usages.length;
    lines.push(`    ${basename(g.path)}${dir ? `  ${dir}` : ""}  (${n} ${tx(n === 1 ? "usage" : "usages")})`);
    for (const u of g.usages) lines.push(`        ${u.line + 1}  ${u.text.trim()}`);
  }
  return `${lines.join("\n")}\n`;
}

/** 当前标签页是否有可导出的使用处（未在载入中且还有未排除项）。 */
export function canExportUsages(): boolean {
  const search = activeUsageSearch(useUsages.getState());
  return !!search && !search.loading && exportedGroups(search.groups, excludedFor(search.id)).length > 0;
}

/**
 * 把当前 Find Usages 标签页结果导出为文本文件，路径由保存对话框选择。
 *
 * [返回] Promise<void>：保存完成或失败提示结束。
 * 最近修改时间：2026-12-26 10:00:00 从旧 UsagesView 移植。
 */
export async function exportUsagesToTextFile(): Promise<void> {
  const search = activeUsageSearch(useUsages.getState());
  if (!search || !canExportUsages()) return;
  const text = usagesReportText(search, useProject.getState().project?.root ?? "", excludedFor(search.id));
  const path = await save({
    title: tx("Export to Text File"),
    defaultPath: `${usageTabLabel(search, (t) => tx(t)).replace(/[/\\:*?"<>|]/g, "_")}.txt`,
    filters: [{ name: tx("Text file"), extensions: ["txt"] }],
  });
  if (!path) return;
  try {
    await writeDesktopText(path, text);
  } catch (e) {
    notifications().notify({
      level: "error",
      title: tx("Cannot export the usages"),
      body: e instanceof Error ? e.message : String(e),
      key: "usages.export",
    });
  }
}
