import { useEffect, useLayoutEffect, useMemo, useRef, type MouseEvent } from "react";
import clsx from "clsx";
import { executeAction } from "@/platform/actions";
import { readClipboardPlainText } from "@/platform/clipboard";
import { useTx } from "@/platform/i18n";
import { useProject } from "@/platform/project";
import { toolWindowService } from "@/workbench/contributions";
import { useWorkflowSettings } from "@/platform/workflowSettings";
import { Badge, Button, Tabs, type MenuItem, type TabItem } from "@/ui";
import {
  activeSession,
  getSession,
  newTab,
  publishFocus,
  refitSessions,
  renameTab,
  requestCloseSession,
  requestCloseTab,
  selectTab,
  startDirectory,
  syncTerminalProject,
  tabFullTitle,
  tabTitle,
  useTerminals,
  type TerminalTab,
} from "./store";
import type { TerminalSession } from "./session";
import styles from "./Terminal.module.css";

/** 标签页签的 DOM id 前缀，用于 aria-labelledby / aria-controls。 */
const TAB_PREFIX = "gitidea-terminal";

/** 标签的 tooltip：标题与工作目录（标题被省略时也给出完整标题）。 */
function tabTooltip(tab: TerminalTab, sessions: Parameters<typeof tabTitle>[1]): string | undefined {
  const full = tabFullTitle(tab, sessions);
  const cwd = sessions?.[tab.session]?.cwd;
  if (full === tab.name) return cwd || undefined;
  return cwd ? `${full}\n${cwd}` : full;
}

/** 一个终端标签的宿主：只在标签选中时把会话的 DOM 挂进来。 */
function TerminalPane({ sessionKey, active }: { sessionKey: string; active: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const status = useTerminals((s) => s.sessions[sessionKey]?.status);

  // 隐藏的标签不挂载：xterm.open() 在 display:none 下会量出 0 单元格，且 textarea 拿不到输入。
  useLayoutEffect(() => {
    if (!active) return;
    const el = ref.current;
    const session = getSession(sessionKey);
    if (!el || !session) return;
    session.attachTo(el);
    return () => {
      // 会话的宿主由它自己持有，切走时不必摘下来（也不会销毁），保留尺寸供下次 fit。
      session.setVisible(false);
    };
  }, [sessionKey, active]);

  return (
    <div
      ref={ref}
      className={clsx(styles.pane, (status === "exited" || status === "error") && styles.exited)}
      tabIndex={-1}
      data-autofocus={active ? "" : undefined}
      onFocus={(e) => {
        // 工具窗口把焦点给面板时，转交给 xterm 的 textarea。
        if (e.target === e.currentTarget) getSession(sessionKey)?.focus();
      }}
      onMouseDown={(e) => {
        if (e.button === 1) e.preventDefault();
      }}
      onContextMenu={(e) => paneContextMenu(e, sessionKey)}
      onAuxClick={(e) => {
        if (e.button === 1) openPaneMenu(e, sessionKey);
      }}
    />
  );
}

/** 把剪贴板文本粘贴进终端。 */
async function pasteClipboardText(session: TerminalSession) {
  const text = await readClipboardPlainText().catch(() => "");
  if (!text) return;
  session.focus();
  session.pasteText(text);
}

/** 终端菜单：复制、粘贴，以及新建、重启、关闭、全选、清屏。 */
function showPaneMenu(at: { clientX: number; clientY: number }, key: string) {
  const session = getSession(key);
  if (!session) return;
  session.focus();
  const exited = session.snapshotValue.status === "exited";
  const selection = session.term.getSelection();
  const items: MenuItem[] = [
    {
      label: "Copy",
      icon: "copy",
      disabled: !selection,
      run: () => {
        session.copySelection();
      },
    },
    { label: "Paste", icon: "paste", run: () => void pasteClipboardText(session) },
    { kind: "separator" },
    { kind: "action", action: "terminal.new" },
    ...(exited ? [{ label: "Restart Session", icon: "rerun", run: () => session.restart() }] : []),
    {
      label: "Close Session",
      icon: "close",
      run: () =>
        void requestCloseSession(key).then((closed) => {
          if (!closed) return;
          if (useTerminals.getState().tabs.length === 0) toolWindowService().hide("terminal");
          else requestAnimationFrame(() => activeSession()?.focus());
        }),
    },
    { kind: "separator" },
    { label: "Select All", run: () => session.term.selectAll() },
    { kind: "separator" },
    { label: "Clear Buffer", run: () => session.clear() },
  ];
  void import("@/ui").then(({ showContextMenu }) => showContextMenu(at, items));
}

/** 中键打开终端菜单。 */
function openPaneMenu(e: MouseEvent, key: string) {
  e.preventDefault();
  showPaneMenu({ clientX: e.clientX, clientY: e.clientY }, key);
}

/** 右键：剪贴板有文本时直接粘贴，否则打开终端菜单。 */
function paneContextMenu(e: MouseEvent, key: string) {
  e.preventDefault();
  const session = getSession(key);
  if (!session) return;
  session.focus();
  const at = { clientX: e.clientX, clientY: e.clientY };
  void (async () => {
    await session.flushSelectionCopy();
    if (getSession(key) !== session) return;
    const text = await readClipboardPlainText().catch(() => "");
    if (getSession(key) !== session) return;
    if (text) {
      session.focus();
      session.pasteText(text);
    } else {
      showPaneMenu(at, key);
    }
  })();
}

/** 焦点回到活动标签的终端（等面板重新挂载后）。 */
function focusActiveSoon() {
  requestAnimationFrame(() => activeSession()?.focus());
}

export function TerminalView() {
  const root = useProject((s) => s.project?.root);
  const rootRef = useRef<HTMLDivElement>(null);

  // 显示空终端窗口时自动开一个 "Local" 标签，与 IDEA 一致。窗口隐藏时仍然挂载，
  // 所以要等它真正有尺寸再看（而不是刚关掉最后一个标签隐藏时就开）。
  useEffect(() => {
    const el = rootRef.current;
    if (!root || !el) return;
    let alive = true;
    const ensureTab = () => {
      if (!alive || el.clientHeight <= 0) return;
      syncTerminalProject(root);
      if (useTerminals.getState().tabs.length === 0) newTab(startDirectory(root));
      // 窗口隐藏期间创建的会话，等它真有尺寸后再打开。
      refitSessions();
    };
    ensureTab();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(ensureTab);
    ro.observe(el);
    return () => {
      alive = false;
      ro.disconnect();
    };
  }, [root]);

  const activeTab = useTerminals((s) => s.activeTab);
  const tabs = useTerminals((s) => s.tabs);

  return (
    <div
      ref={rootRef}
      className={styles.root}
      onFocusCapture={(e) => publishFocus(!!(e.target as Element).closest?.("[data-terminal-session]"))}
      onBlurCapture={() => publishFocus(false)}
    >
      <div className={styles.group}>
        <div className={styles.output}>
          <div className={styles.panels}>
            {tabs.map((t) => (
              <div
                key={t.id}
                role="tabpanel"
                id={`${TAB_PREFIX}-panel-${t.id}`}
                aria-labelledby={`${TAB_PREFIX}-tab-${t.id}`}
                className={styles.panel}
                hidden={t.id !== activeTab}
              >
                <TerminalPane sessionKey={t.session} active={t.id === activeTab} />
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

/** 工具窗口头部的内容：会话标签条 + 新建按钮（在终端窗口未分屏时显示）。 */
export function TerminalTabs() {
  // tabTitle 也依赖设置：PTY 空闲时也要跟着刷新。
  useWorkflowSettings((s) => s.terminal.appTitleAsTabName);
  const tabs = useTerminals((s) => s.tabs);
  const activeTab = useTerminals((s) => s.activeTab);
  const sessions = useTerminals((s) => s.sessions);
  const tx = useTx();

  const items: TabItem[] = useMemo(
    () =>
      tabs.map((t) => {
        const session = sessions[t.session];
        const status = session?.status;
        const dead = status === "exited" || status === "error";
        return {
          id: t.id,
          label: tabTitle(t, sessions, tx),
          verbatim: true,
          closable: true,
          italic: dead,
          color: dead ? "var(--fg-subtle)" : undefined,
          tooltip: tabTooltip(t, sessions),
          trailing: dead ? (
            <Badge dot tone={status === "error" ? "danger" : "neutral"}>
              {status === "error" ? "Failed" : "Exited"}
            </Badge>
          ) : undefined,
        };
      }),
    [tabs, sessions, tx],
  );

  const close = (id: string) => {
    void requestCloseTab(id).then((closed) => {
      if (!closed) return;
      if (useTerminals.getState().tabs.length === 0) toolWindowService().hide("terminal");
      else focusActiveSoon();
    });
  };

  // 右键标签：重命名 / 关闭。
  const tabMenu = (id: string, e: MouseEvent) => {
    e.preventDefault();
    const tab = tabs.find((t) => t.id === id);
    if (!tab) return;
    void import("@/ui").then(({ showContextMenu }) => {
      showContextMenu(e, [
        {
          label: "Rename Session…",
          icon: "edit",
          run: () => renameTab(id, prompt("Tab name", tabTitle(tab, sessions)) ?? ""),
        },
        { kind: "separator" },
        { label: "Close Tab", icon: "close", run: () => close(id) },
      ]);
    });
  };

  return (
    <div className={styles.tabs}>
      <Tabs
        items={items}
        activeId={activeTab}
        onSelect={selectTab}
        onClose={close}
        onContextMenu={tabMenu}
        variant="compact"
        aria-label="Terminal Sessions"
      />
      <Button
        size="small"
        variant="ghost"
        icon="plus"
        title="New Terminal Tab"
        aria-label="New Terminal Tab"
        onClick={() => void executeAction("terminal.new")}
      />
    </div>
  );
}
