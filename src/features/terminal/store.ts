/**
 * 终端标签与会话：标签元数据放在 zustand 供 React 渲染，
 * xterm 会话本身放在普通 Map 里（它们持有 DOM 与 PTY）。
 * 这是裁剪前 store.ts 的最小版本：只保留内置终端面板需要的单组标签、
 * 会话生命周期与主题/设置刷新；不做分屏、拖拽、持久化与预定义会话。
 */
import { create } from "zustand";
import { setContext } from "@/platform/context";
import { t } from "@/platform/i18n";
import { commands, isTauri, type TerminalSessionInfo } from "@/platform/ipc";
import { basename } from "@/platform/project";
import { workflowSettings } from "@/platform/workflowSettings";
import { confirm } from "@/workbench/messages";
import { toolWindowService } from "@/workbench/contributions";
import { TerminalSession, type Dispose, type SessionOptions, type SessionSnapshot } from "./session";

export interface TerminalTab {
  id: string;
  /** 默认名（"Local"、"Local (2)" 或 "Open in Terminal" 的目录名）。 */
  name: string;
  generatedName: boolean;
  /** 用户重命名；非空时优先于 name。 */
  customName: string | null;
  /** 标签会话的 key。 */
  session: string;
}

interface TerminalState {
  /** 全部标签，按标签条顺序。 */
  tabs: TerminalTab[];
  /** 当前选中的标签。 */
  activeTab: string | null;
  /** 会话快照（按会话 key）。 */
  sessions: Record<string, SessionSnapshot>;
}

export const useTerminals = create<TerminalState>(() => ({
  tabs: [],
  activeTab: null,
  sessions: {},
}));

const sessions = new Map<string, TerminalSession>();
let seq = 0;

export function getSession(key: string): TerminalSession | undefined {
  return sessions.get(key);
}

export function allSessions(): TerminalSession[] {
  return [...sessions.values()];
}

/** 所有存活会话重新测量尺寸；面板获得新尺寸时调用。 */
export function refitSessions() {
  for (const session of sessions.values()) session.fit();
}

export function sessionForTerminalId(id: number): TerminalSession | undefined {
  return allSessions().find((s) => s.terminalId === id);
}

function sessionOwner(): Pick<SessionOptions, "onChange" | "onFocus" | "onExit"> {
  return {
    onChange: (k, snapshot) => useTerminals.setState((s) => ({ sessions: { ...s.sessions, [k]: snapshot } })),
    onFocus: (k) => {
      const tab = tabOfSession(k);
      if (tab) selectTab(tab.id);
    },
    onExit: (k) => {
      const tab = tabOfSession(k);
      if (!tab || !workflowSettings().terminal.closeOnExit) return;
      // 会话自己结束时，只有当终端持有焦点才把焦点收回来：后台 shell 退出不该把焦点从编辑器拉走。
      const focus = document.activeElement;
      const hadFocus = !!focus && [...sessions.values()].some((s) => s.host?.contains(focus));
      closeTab(tab.id);
      if (useTerminals.getState().tabs.length === 0) toolWindowService().hide("terminal");
      else if (hadFocus) requestAnimationFrame(() => activeSession()?.focus());
    },
  };
}

function createSession(
  cwd: string,
  attachTerminalId?: number | null,
  command?: SessionOptions["command"],
): TerminalSession {
  const key = `s${++seq}`;
  const session = new TerminalSession({
    key,
    cwd,
    attachTerminalId,
    command,
    ...sessionOwner(),
  });
  sessions.set(key, session);
  return session;
}

function disposeSession(key: string, kill: Dispose = true) {
  const session = sessions.get(key);
  // 被销毁的宿主拿不到 blur 事件，焦点上下文要手动收回来，否则 terminalFocus 会一直为真。
  const focus = document.activeElement;
  if (session?.host && focus && session.host.contains(focus)) publishFocus(false);
  session?.dispose(kill);
  sessions.delete(key);
}

/** 终端里是否有输入焦点；动作的 when 与键位的 keyWhen 都读这个上下文。 */
export function publishFocus(focused: boolean) {
  setContext("terminalFocus", focused);
}

/** 下一个空闲默认名："Local"、"Local (2)"、… */
export function nextTabName(existing: readonly string[], base = "Local"): string {
  if (!existing.includes(base)) return base;
  for (let i = 2; ; i++) {
    const name = `${base} (${i})`;
    if (!existing.includes(name)) return name;
  }
}

/** 本地化默认标签名；"(2)" 计数不属于词条内容。 */
export function localizeTabName(name: string, translate: (text: string) => string): string {
  const numbered = /^(.*) \((\d+)\)$/.exec(name);
  return numbered ? `${translate(numbered[1]!)} (${numbered[2]})` : translate(name);
}

/** 中间省略，保留首尾：标签标题太长时使用。 */
export function trimMiddle(text: string, max: number): string {
  if (text.length <= max) return text;
  const head = Math.ceil((max - 1) / 2);
  return `${text.slice(0, head)}…${text.slice(text.length - (max - 1 - head))}`;
}

const APP_TITLE_MAX = 30;

/**
 * 程序通过 OSC 0/2 设置的标题：按 Settings › Terminal，默认只在命令运行时
 * 用作标签名（停在提示符时用 shell 自己的名字），与 IDEA 一致。
 */
function appTitle(tab: TerminalTab, sessionsMap?: Record<string, SessionSnapshot>): string | null {
  const s = sessionsMap?.[tab.session];
  const { appTitleAsTabName: when } = workflowSettings().terminal;
  if (!s?.appTitle || when === "off") return null;
  return when === "always" || s.commandRunning ? s.appTitle : null;
}

/** 标签标题：用户自定义名 → 运行中程序设置的标题（中间省略）→ 默认名。 */
export function tabTitle(
  tab: TerminalTab,
  sessionsMap?: Record<string, SessionSnapshot>,
  translate?: (text: string) => string,
): string {
  if (tab.customName) return tab.customName;
  const app = appTitle(tab, sessionsMap);
  if (app) return trimMiddle(app, APP_TITLE_MAX);
  return translate && tab.generatedName ? localizeTabName(tab.name, translate) : tab.name;
}

/** 未省略的完整标题，用于标签 tooltip。 */
export function tabFullTitle(tab: TerminalTab, sessionsMap?: Record<string, SessionSnapshot>): string {
  return tab.customName ?? appTitle(tab, sessionsMap) ?? tab.name;
}

/** Settings › Terminal › Start directory，相对项目根解析。 */
export function startDirectory(root: string): string {
  const dir = workflowSettings().terminal.startDirectory.replace(/\/+$/, "");
  if (!dir) return root;
  if (dir.startsWith("/") || /^[A-Za-z]:[\\/]/.test(dir)) return dir;
  if (dir.startsWith("~/")) return dir;
  return `${root.replace(/\/+$/, "")}/${dir.replace(/^\.\//, "")}`;
}

function tabOfSession(key: string): TerminalTab | undefined {
  return useTerminals.getState().tabs.find((t) => t.session === key);
}

function defaultTabName(base?: string): Pick<TerminalTab, "name" | "generatedName"> {
  const configured = workflowSettings().terminal.tabName;
  return {
    name: nextTabName(
      useTerminals.getState().tabs.map((t) => t.name),
      base ?? configured,
    ),
    generatedName: base === undefined && configured === "Local",
  };
}

/** 新开一个 shell 标签；可指定目录名作为标签名，或用 `command` 跑外部程序 / SSH。 */
export function newTab(cwd: string, name?: string, command?: SessionOptions["command"]): TerminalTab {
  const session = createSession(cwd, null, command);
  const tab: TerminalTab = {
    id: `t${seq}`,
    ...defaultTabName(name),
    customName: null,
    session: session.key,
  };
  useTerminals.setState((s) => ({
    tabs: [...s.tabs, tab],
    sessions: { ...s.sessions, [session.key]: session.snapshotValue },
    activeTab: tab.id,
  }));
  return tab;
}

/** 在目录 cwd 打开 shell 标签，标签名取目录名。 */
export function newTabAt(dir: string): TerminalTab {
  return newTab(dir, basename(dir) || undefined);
}

/** 关闭标签并结束其 PTY。 */
export function closeTab(id: string) {
  const tab = useTerminals.getState().tabs.find((t) => t.id === id);
  if (!tab) return;
  disposeSession(tab.session);
  useTerminals.setState((s) => {
    const next = { ...s.sessions };
    delete next[tab.session];
    const tabs = s.tabs.filter((t) => t.id !== id);
    const index = s.tabs.findIndex((t) => t.id === id);
    const heir = tabs[Math.min(index, tabs.length - 1)]?.id ?? null;
    return { tabs, sessions: next, activeTab: s.activeTab === id ? heir : s.activeTab };
  });
}

/** 请求关闭会话：有命令在跑时先确认，与 IDEA 一致（Terminate / Cancel）。 */
export async function confirmEndSessions(keys: readonly string[], name: string): Promise<boolean> {
  const busy = await Promise.all(keys.map((k) => sessions.get(k)?.isBusy() ?? false));
  if (!busy.some(Boolean)) return true;
  return confirm({
    title: t("terminal.close.title", { name }),
    message: t("terminal.close.message", { name }),
    ok: t("terminal.close.terminate"),
  });
}

/** 用户主动关闭标签：命令运行时先确认。返回是否已关闭。 */
export async function requestCloseTab(id: string): Promise<boolean> {
  const tab = useTerminals.getState().tabs.find((x) => x.id === id);
  if (!tab || !(await confirmEndSessions([tab.session], tabTitle(tab, useTerminals.getState().sessions)))) return false;
  closeTab(id);
  return true;
}

/** 用户主动关闭会话：关闭其所在标签，命令运行时先确认。 */
export function requestCloseSession(key: string): Promise<boolean> {
  const tab = tabOfSession(key);
  return tab ? requestCloseTab(tab.id) : Promise.resolve(false);
}

/** 关闭全部标签。 */
export function closeAll(kill: Dispose = true) {
  for (const tab of useTerminals.getState().tabs) disposeSession(tab.session, kill);
  useTerminals.setState({ tabs: [], activeTab: null, sessions: {} });
}

/** 选中标签并使其成为活动标签。 */
export function selectTab(id: string) {
  useTerminals.setState((s) => (s.tabs.some((t) => t.id === id) ? { activeTab: id } : s));
}

export function renameTab(id: string, name: string) {
  const trimmed = name.trim();
  useTerminals.setState((s) => ({
    tabs: s.tabs.map((t) => (t.id === id ? { ...t, customName: trimmed || null } : t)),
  }));
}

export function activeSession(): TerminalSession | undefined {
  const { tabs, activeTab } = useTerminals.getState();
  const tab = tabs.find((t) => t.id === activeTab);
  return tab ? sessions.get(tab.session) : undefined;
}

/** 设置变化后把字体、光标等重新应用到全部会话。 */
export function applySettingsToAll() {
  sessions.forEach((s) => s.applySettings());
}

/** 主题变化后重新应用全部会话的配色。 */
export function applyThemeToAll() {
  sessions.forEach((s) => s.applyTheme());
}

/** 当前绑定项目根目录；null 表示尚未绑定。 */
let boundProject: string | null = null;

/** 接管一个已经在后端存活的 PTY：在终端面板里新建标签并接入它。 */
function adopt(info: TerminalSessionInfo, root: string): void {
  const session = createSession(info.cwd || root, info.id);
  const tab: TerminalTab = {
    id: `t${seq}`,
    ...defaultTabName(info.title || undefined),
    customName: null,
    session: session.key,
  };
  useTerminals.setState((s) => ({
    tabs: [...s.tabs, tab],
    sessions: { ...s.sessions, [session.key]: session.snapshotValue },
    activeTab: s.activeTab ?? tab.id,
  }));
  void session.start();
}

/** 本窗口已经显示的 PTY id。 */
function claimedTerminals(): Set<number> {
  const claimed = new Set<number>();
  for (const s of sessions.values()) {
    const id = s.terminalId;
    if (id !== null) claimed.add(id);
  }
  return claimed;
}

/** 接管项目里还没有窗口显示的存活 PTY（例如同项目其他窗口打开的）。 */
async function reconcileLiveTerminals(root: string) {
  if (!isTauri()) return;
  let live: TerminalSessionInfo[];
  try {
    live = await commands.termList();
  } catch {
    return;
  }
  if (boundProject !== root || !live.length) return;
  const claimed = claimedTerminals();
  for (const info of live) if (!claimed.has(info.id) && !info.shown) adopt(info, root);
}

/** 同项目的另一个窗口打开了终端 id：这里也显示它。 */
export function adoptTerminal(id: number, title: string) {
  if (!boundProject || claimedTerminals().has(id)) return;
  adopt({ id, title, pid: 0, cwd: boundProject, appTitle: null, commandRunning: false }, boundProject);
}

/**
 * 把终端指向项目 root，并记住绑定的项目。
 * 同一个项目再次调用是空操作，避免工具窗口重渲染时重复打开标签。
 */
export function syncTerminalProject(root: string | null) {
  if (root === boundProject) return;
  boundProject = root;
  closeAll(false);
  if (!root) return;
  void reconcileLiveTerminals(root);
}

/** 丢弃内存里的会话，但不改写绑定项目的布局。 */
export function unbindTerminals() {
  boundProject = null;
  closeAll(false);
}
