/**
 * 查找使用处：把语言服务器返回的位置按文件分组，并维护 Show Usages 弹窗与 Find Usages 工具窗口的状态。
 *
 * 逻辑从裁剪前的 usages 模块移植：保留分组、预览、多标签与排除语义，去掉对被裁子系统（插件提供者、
 * 语法回退、继承引用、访问过滤与库范围）的依赖。
 */
import { create } from "zustand";
import type { EditorView } from "@codemirror/view";
import { activeEditor, editorsFor, openCodeLocation, whenAllSynced } from "@/editor/api";
import { showHint, showPendingHint } from "@/editor/lsp/hint";
import { docOf, reportLspError } from "@/editor/lsp/lsp";
import { offsetToPos } from "@/editor/lsp/positions";
import { clearLineTokens, readFileText } from "@/editor/lineTokens";
import { call, commands, isCancelled, type Location } from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { toolWindowService } from "@/workbench/contributions";
import type { MenuItem } from "@/ui";

/** 一条使用处：文件、零基行列、行内结束列与所在行预览。 */
export interface Usage {
  path: string;
  line: number;
  col: number;
  /** 行内结束列；跨行位置夹到行尾。 */
  endCol: number;
  /** 所在行文本；文件读不到时为空串。 */
  text: string;
}

/** 同一文件里的使用处。 */
export interface UsageGroup {
  path: string;
  usages: Usage[];
}

/** 按文件分组时读取到的行文本，读不到的文件为 null。 */
type UsageFiles = ReadonlyMap<string, readonly string[] | null>;

function usageLocationKey(l: Location): string {
  return JSON.stringify([l.path, l.range.start.line, l.range.start.col, l.range.end.line, l.range.end.col]);
}

/**
 * 按文件分组使用处位置：文件按路径排序，文件内按位置排序并去重，附带行预览。
 *
 * [参数] locs：语言服务器返回的位置；files：按文件路径索引的行数组。
 * [返回] UsageGroup[]：分组后的使用处。
 */
export function groupUsages(locs: readonly Location[], files: UsageFiles): UsageGroup[] {
  const byPath = new Map<string, Usage[]>();
  const seen = new Set<string>();
  for (const l of locs) {
    const key = usageLocationKey(l);
    if (seen.has(key)) continue;
    seen.add(key);
    const text = files.get(l.path)?.[l.range.start.line] ?? "";
    const endCol = l.range.end.line === l.range.start.line ? l.range.end.col : Math.max(text.length, l.range.start.col);
    let list = byPath.get(l.path);
    if (!list) byPath.set(l.path, (list = []));
    list.push({ path: l.path, line: l.range.start.line, col: l.range.start.col, endCol, text });
  }
  return [...byPath.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([path, usages]) => ({ path, usages: usages.sort((a, b) => a.line - b.line || a.col - b.col) }));
}

/** 统计所有分组里的使用处数量。 */
export function usageCount(groups: readonly UsageGroup[]): number {
  return groups.reduce((n, g) => n + g.usages.length, 0);
}

/**
 * 裁掉预览行前后的空白，并按裁掉的列数平移匹配范围。
 *
 * [参数] u：一条使用处。
 * [返回] 裁剪后的文本、预览列偏移与行内高亮区间。
 */
export function trimPreview(u: Usage): { text: string; textCol: number; from: number; to: number } {
  const lead = u.text.length - u.text.trimStart().length;
  const text = u.text.trim();
  const from = Math.max(0, u.col - lead);
  const to = Math.max(from, Math.min(text.length, u.endCol - lead));
  return { text, textCol: lead, from, to };
}

/** 查找使用处的目标：文档路径、零基行列与光标处符号名。 */
export interface UsageTarget {
  path: string;
  line: number;
  col: number;
  word: string | null;
}

/** 读取编辑器里光标所在的目标；没有关联后端文档时返回空。 */
export function usageTargetAt(view: EditorView): UsageTarget | null {
  const doc = docOf(view);
  if (!doc) return null;
  const head = view.state.selection.main.head;
  const pos = offsetToPos(view.state.doc, head);
  const word = view.state.wordAt(head);
  return {
    path: doc.path,
    line: pos.line,
    col: pos.col,
    word: word ? view.state.sliceDoc(word.from, word.to) : null,
  };
}

/** 光标下方附近的屏幕坐标：优先光标可见时的位置，不可见时取滚动区中部。 */
function caretPoint(view: EditorView): { x: number; y: number } {
  const rect = view.coordsAtPos(view.state.selection.main.head);
  const visible = view.scrollDOM.getBoundingClientRect();
  if (
    rect &&
    rect.left >= visible.left &&
    rect.left <= visible.right &&
    rect.bottom >= visible.top &&
    rect.top <= visible.bottom
  )
    return { x: rect.left, y: rect.bottom };
  return { x: visible.left + visible.width / 3, y: visible.top + visible.height / 2 };
}

/**
 * 读取文件的行文本：已打开的编辑器取缓冲区文本，否则读磁盘或虚拟文档。
 *
 * [参数] path：文件路径。
 * [返回] Promise<string[] | null>：行数组；读取失败时为 null。
 * 最近修改时间：2026-12-26 10:00:00 从旧预览读取逻辑移植。
 */
export async function readFileLines(path: string): Promise<string[] | null> {
  const open = editorsFor(path)[0];
  if (open) return open.view.state.doc.toJSON();
  try {
    return (await readFileText(path)).split(/\r\n?|\n/);
  } catch {
    return null;
  }
}

/**
 * 工具窗口预览窗格的文件文本：优先打开中的缓冲区，否则读磁盘。
 *
 * [参数] path：文件路径。
 * [返回] Promise<string>：文件文本；读不到时抛出错误。
 * 最近修改时间：2026-12-26 10:00:00 从旧预览读取逻辑移植。
 */
export async function previewText(path: string): Promise<string> {
  const lines = await readFileLines(path);
  if (!lines) throw new Error(tx("Cannot read the file"));
  return lines.join("\n");
}

/** 读取使用处涉及文件的行文本：已打开的编辑器取缓冲区文本，否则读磁盘。 */
async function readUsageLines(paths: readonly string[]): Promise<UsageFiles> {
  const unique = [...new Set(paths)];
  const entries = await Promise.all(unique.map(async (path) => [path, await readFileLines(path)] as const));
  return new Map(entries);
}

/**
 * 询问语言服务器目标位置的使用处并分组。
 *
 * 请求前先等待文档同步完成；使用处行文本优先取打开的编辑器内容，否则读磁盘。
 *
 * [参数] target：查找目标。
 * [返回] Promise<UsageGroup[]>：分组后的使用处。
 */
export async function fetchUsages(target: UsageTarget): Promise<UsageGroup[]> {
  clearLineTokens();
  await whenAllSynced();
  const locations = await call(commands.lspReferences(target.path, { line: target.line, col: target.col }, false));
  const files = await readUsageLines(locations.map((l) => l.path));
  return groupUsages(locations, files);
}

/** Find Usages 工具窗口里的一次检索结果。 */
export interface UsageSearch {
  id: number;
  symbol: string | null;
  loading: boolean;
  groups: UsageGroup[];
  error: string | null;
  rerun: (() => void) | null;
  /** 固定后新检索不替换这个标签页（Pin Tab）。 */
  pinned?: boolean;
}

/** 工具窗口状态：每次检索一个标签页，新检索替换未固定的当前标签页。 */
interface UsagesState {
  tabs: UsageSearch[];
  active: number | null;
}

export const useUsages = create<UsagesState>(() => ({ tabs: [], active: null }));

/** 当前选中标签页的检索结果。 */
export const activeUsageSearch = (s: UsagesState): UsageSearch | null =>
  s.tabs.find((t) => t.id === s.active) ?? s.tabs.at(-1) ?? null;

const MAX_TABS = 8;

// ---------------------------------------------------------------------------
// 视图选项（工具窗口标题菜单里持久化的开关）。

const OPTIONS_KEY = "openidea.usages.view.v1";

/** 工具窗口选项：是否显示源码预览、新检索是否总开新标签页。 */
export const useUsagesOptions = create<{ preview: boolean; openInNewTab: boolean }>(() => {
  try {
    return {
      preview: true,
      openInNewTab: false,
      ...JSON.parse(globalThis.localStorage?.getItem(OPTIONS_KEY) ?? "{}"),
    };
  } catch {
    return { preview: true, openInNewTab: false };
  }
});

useUsagesOptions.subscribe((s) => {
  try {
    globalThis.localStorage?.setItem(OPTIONS_KEY, JSON.stringify(s));
  } catch {
    /* 存储不可用：选项只在本次会话有效 */
  }
});

/**
 * Find Usages 工具窗口的标题菜单条目：源码预览开关与“总在新标签页打开”开关。
 *
 * [返回] MenuItem[]：菜单条目。
 * 最近修改时间：2026-12-26 10:00:00 从旧 UsagesView 移植。
 */
export function useUsagesHeaderMenu(): MenuItem[] {
  const preview = useUsagesOptions((s) => s.preview);
  const openInNewTab = useUsagesOptions((s) => s.openInNewTab);
  return [
    {
      id: "preview",
      label: "Preview Source",
      checked: preview,
      run: () => useUsagesOptions.setState({ preview: !preview }),
    },
    {
      id: "openInNewTab",
      label: "Open Results in New Tab",
      checked: openInNewTab,
      run: () => useUsagesOptions.setState({ openInNewTab: !openInNewTab }),
    },
  ];
}

/**
 * 把一次检索放进新标签页，或替换当前选中且未固定的标签页。
 *
 * [参数] search：要显示的检索结果。
 * [返回] 无。
 * 最近修改时间：2026-12-26 10:00:00 移植多标签行为。
 */
export function openUsageTab(search: UsageSearch) {
  const alwaysNew = useUsagesOptions.getState().openInNewTab;
  useUsages.setState((s) => {
    const reused = alwaysNew ? undefined : s.tabs.find((t) => t.id === s.active && !t.pinned);
    const tabs = reused ? s.tabs.map((t) => (t === reused ? search : t)) : [...s.tabs, search];
    return { tabs: tabs.slice(-MAX_TABS), active: search.id };
  });
}

/**
 * 原地替换标签页 `id`（重跑或检索完成），保留固定状态与选中状态。
 *
 * [参数] id：被替换的标签页标识；search：新的检索状态。
 * [返回] boolean：找到该标签页并替换时为真。
 * 最近修改时间：2026-12-26 10:00:00 移植多标签行为。
 */
export function replaceUsageTab(id: number, search: UsageSearch): boolean {
  const s = useUsages.getState();
  const old = s.tabs.find((t) => t.id === id);
  if (!old) return false;
  useUsages.setState({
    tabs: s.tabs.map((t) => (t === old ? { ...search, pinned: old.pinned } : t)),
    active: s.active === id ? search.id : s.active,
  });
  return true;
}

/**
 * 固定或取消固定标签页。
 *
 * [参数] id：标签页标识；pinned：是否固定。
 * [返回] 无。
 * 最近修改时间：2026-12-26 10:00:00 移植多标签行为。
 */
export function pinUsageTab(id: number, pinned: boolean) {
  useUsages.setState((s) => ({ tabs: s.tabs.map((t) => (t.id === id ? { ...t, pinned } : t)) }));
}

/**
 * 关闭标签页；关闭最后一个时工具窗口和它的侧边按钮一起隐藏。
 *
 * [参数] id：标签页标识。
 * [返回] 无。
 * 最近修改时间：2026-12-26 10:00:00 移植多标签行为。
 */
export function closeUsageTab(id: number) {
  useUsages.setState((s) => {
    const i = s.tabs.findIndex((t) => t.id === id);
    const tabs = s.tabs.filter((t) => t.id !== id);
    const active = s.active === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? null) : s.active;
    return { tabs, active };
  });
  // 与 IDEA 一致：最后一个标签页关闭时，工具窗口和侧边按钮一起消失。
  if (!useUsages.getState().tabs.length) {
    try {
      toolWindowService().hide("usages", { removeFromStripe: true });
    } catch {
      // 工作台尚未就绪（测试环境）。
    }
  }
}

/** 重跑当前选中的检索标签页。 */
export function rerunActiveUsages() {
  activeUsageSearch(useUsages.getState())?.rerun?.();
}

/** 清空工具窗口标签页与弹窗状态（项目切换时调用）。 */
export function resetUsages() {
  useUsages.setState({ tabs: [], active: null });
  useUsagesPopup.setState({ open: false, loading: false, symbol: null, groups: [] });
}

// ---------------------------------------------------------------------------
// 排除（Backspace）使用处，按检索标签页记录。

const useExcluded = create<{ byTab: Record<number, ReadonlySet<string>> }>(() => ({ byTab: {} }));

export const NONE: ReadonlySet<string> = new Set();

/** 一条使用处在一组结果里的稳定键。 */
export const usageKey = (u: Usage) => `${u.path}:${u.line}:${u.col}:${u.endCol}`;

/**
 * 某次检索里被排除的使用处键集合。
 *
 * [参数] id：检索标识；为空时返回空集合。
 * [返回] ReadonlySet<string>：被排除的键。
 * 最近修改时间：2026-12-26 10:00:00 新增排除状态读取。
 */
export function excludedFor(id: number | null | undefined): ReadonlySet<string> {
  return id == null ? NONE : (useExcluded.getState().byTab[id] ?? NONE);
}

/** 订阅某次检索里被排除的使用处键集合。 */
export function useExcludedFor(id: number | null | undefined): ReadonlySet<string> {
  return useExcluded((s) => (id == null ? undefined : s.byTab[id])) ?? NONE;
}

/**
 * 切换一组使用处的排除状态：已全排除就全部恢复，否则全部排除。
 *
 * [参数] excluded：当前排除集合；usages：要切换的使用处。
 * [返回] Set<string>：切换后的排除集合。
 * 最近修改时间：2026-12-26 10:00:00 从旧 UsagesView 移植。
 */
export function toggleExcludedUsages(excluded: ReadonlySet<string>, usages: readonly Usage[]): Set<string> {
  const keys = usages.map(usageKey);
  const next = new Set(excluded);
  if (keys.every((k) => excluded.has(k))) keys.forEach((k) => next.delete(k));
  else keys.forEach((k) => next.add(k));
  return next;
}

/**
 * 记录某次检索的排除集合。
 *
 * [参数] id：检索标识；next：新的排除集合。
 * [返回] 无。
 * 最近修改时间：2026-12-26 10:00:00 新增排除状态写入。
 */
export function setExcludedUsages(id: number, next: ReadonlySet<string>) {
  useExcluded.setState((s) => ({ byTab: { ...s.byTab, [id]: next } }));
}

// ---------------------------------------------------------------------------
// Show Usages 弹窗状态。

/** Show Usages 弹窗的状态：打开标记、弹出点、符号与分组结果。 */
export interface UsagesPopupState {
  open: boolean;
  anchor: { x: number; y: number };
  symbol: string | null;
  groups: UsageGroup[];
  loading: boolean;
}

/** Show Usages 弹窗状态。 */
export const useUsagesPopup = create<UsagesPopupState>(() => ({
  open: false,
  anchor: { x: 0, y: 0 },
  symbol: null,
  groups: [],
  loading: false,
}));

let searchSeq = 0;

/** 关闭 Show Usages 弹窗。 */
export function dismissUsagesPopup(): void {
  useUsagesPopup.setState({ open: false, loading: false });
}

/**
 * 在工具窗口里执行一次检索：新开或替换标签页，完成后写回结果。
 *
 * [参数] target：查找目标；prev：被替换的标签页标识（重跑时给出）；
 * view：发起请求的编辑器，用于错误提示。
 * [返回] Promise<void>：检索结束并更新标签页状态。
 * 最近修改时间：2026-12-26 10:00:00 改为多标签替换语义。
 */
async function runSearch(target: UsageTarget, prev: number | null, view: EditorView | null): Promise<void> {
  const id = ++searchSeq;
  const base = { id, symbol: target.word, rerun: () => void runSearch(target, id, view) };
  const loading: UsageSearch = { ...base, loading: true, groups: [], error: null };
  if (prev === null || !replaceUsageTab(prev, loading)) openUsageTab(loading);
  toolWindowService().show("usages");
  try {
    const groups = await fetchUsages(target);
    replaceUsageTab(id, { ...base, loading: false, groups, error: null });
  } catch (e) {
    if (isCancelled(e)) return;
    const message = e instanceof Error ? e.message : String(e);
    if (!replaceUsageTab(id, { ...base, loading: false, groups: [], error: message })) return;
    reportLspError(view?.dom.isConnected ? view : null, e, true);
  }
}

/**
 * Find Usages：在工具窗口里列出光标处符号的使用处。
 *
 * [参数] view：发起检索的编辑器；缺省取当前活动编辑器。
 * [返回] Promise<void>：检索结束并更新工具窗口状态。
 */
export async function findUsages(view: EditorView | null = activeEditor()?.view ?? null): Promise<void> {
  if (!view) return;
  const target = usageTargetAt(view);
  if (!target) {
    showHint(view, "Open a file to find usages");
    return;
  }
  await runSearch(target, null, view);
}

/**
 * Show Usages：弹出光标处符号的使用处列表弹窗。
 *
 * 没有使用处时在编辑器给出提示；只有一条时直接跳过去；多于一条时打开弹窗。
 *
 * [参数] view：发起请求的编辑器；缺省取当前活动编辑器。
 * [返回] Promise<void>：检索结束并打开弹窗或提示。
 */
export async function showUsagesPopup(view: EditorView | null = activeEditor()?.view ?? null): Promise<void> {
  const target = view ? usageTargetAt(view) : null;
  if (!view || !target) {
    if (view) showHint(view, "Open a file to show usages");
    return;
  }
  const pending = showPendingHint(view, "Searching for usages…");
  let groups: UsageGroup[];
  try {
    groups = await fetchUsages(target);
  } catch (e) {
    pending();
    if (!isCancelled(e)) reportLspError(view, e, true);
    return;
  }
  pending();
  const total = usageCount(groups);
  if (!total) {
    showHint(view, target.word ? `No usages of '${target.word}' found` : "No usages found", { tone: "info" });
    return;
  }
  if (total === 1) {
    const usage = groups[0]!.usages[0]!;
    await openCodeLocation(usage.path, { line: usage.line, col: usage.col });
    showHint(view, "Only one usage in Project Files", { tone: "info" });
    return;
  }
  useUsagesPopup.setState({ open: true, anchor: caretPoint(view), symbol: target.word, groups, loading: false });
}

/** Show Usages 弹窗里的「Open in Find Tool Window」：把当前结果转到 Find Usages 工具窗口显示。 */
export function openInFindUsagesToolWindow(): void {
  const popup = useUsagesPopup.getState();
  if (!popup.groups.length) return;
  const id = ++searchSeq;
  openUsageTab({ id, symbol: popup.symbol, loading: false, groups: popup.groups, error: null, rerun: null });
  dismissUsagesPopup();
  toolWindowService().show("usages");
}
