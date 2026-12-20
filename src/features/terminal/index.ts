/**
 * 内置终端：xterm.js 会话跑在后端 PTY 上，放在底部 Terminal 工具窗口里
 * （标签条、新建 / 清屏 / 关闭会话）。只恢复工具窗口本身，不做 SSH、CLI 编辑器页与插件终端。
 */
import { registerActions } from "@/platform/actions";
import { onIdeEvent } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { onWorkflowSettingsChange } from "@/platform/workflowSettings";
import { useContributedSchemes } from "@/platform/themes";
import { registerToolWindow, toolWindowService } from "@/workbench/contributions";
import { lazyComponent } from "@/ui";
import { loadTerminalRuntime, terminalRuntime } from "./loader";
import type { SessionOptions } from "./session";

const WINDOW = "terminal";

function projectRoot(): string | null {
  return useProject.getState().project?.root ?? null;
}

function focusActiveSoon() {
  // 等工具窗口与面板挂载后再把焦点给 xterm。
  requestAnimationFrame(() => requestAnimationFrame(() => terminalRuntime()?.activeSession()?.focus()));
}

async function openNewTab(dir?: string) {
  const root = projectRoot();
  const cwd = dir || root;
  if (!cwd) return;
  const rt = await loadTerminalRuntime();
  if (dir) rt.newTabAt(dir);
  else rt.newTab(rt.startDirectory(cwd));
  toolWindowService().show(WINDOW, true);
  focusActiveSoon();
}

export function activate(): () => void {
  const disposers: Array<() => void> = [
    registerToolWindow({
      id: WINDOW,
      title: "Terminal",
      icon: "toolwindow-terminal",
      anchor: "bottom",
      order: 10,
      component: lazyComponent(() => loadTerminalRuntime().then((rt) => rt.TerminalView), { prefetch: true }),
      headerContent: lazyComponent(() => loadTerminalRuntime().then((rt) => rt.TerminalTabs)),
      plainTitle: true,
    }),
    registerActions([
      {
        id: "terminal.new",
        title: "New Terminal Tab",
        category: "Terminal",
        icon: "plus",
        when: "projectOpen",
        keywords: ["shell", "console"],
        // ⌘T 在别处是 VCS Update；在终端里开新标签，与 IDEA 一致。
        keyWhen: "terminalFocus",
        run: () => openNewTab(),
      },
      {
        id: "terminal.runCommand",
        title: "Run Command in Terminal",
        description:
          "Opens a terminal tab running `{ program, args, name?, cwd?, keepOpen? }` instead of the shell. " +
          "`keepOpen`: the tab stays when the program ends.",
        category: "Terminal",
        icon: "terminal",
        when: "projectOpen",
        hidden: true,
        run: async ({ arg }) => {
          const a = arg as
            | {
                program?: unknown;
                args?: unknown;
                name?: unknown;
                cwd?: unknown;
                spawn?: unknown;
                keepOpen?: unknown;
                ssh?: unknown;
                desktopPty?: unknown;
              }
            | undefined;
          const spawn =
            typeof a?.spawn === "function" ? (a.spawn as NonNullable<SessionOptions["command"]>["spawn"]) : undefined;
          if (!a || ((typeof a.program !== "string" || !a.program) && !spawn)) return;
          const args = Array.isArray(a.args) ? a.args.filter((x): x is string => typeof x === "string") : [];
          const cwd = (typeof a.cwd === "string" && a.cwd) || projectRoot();
          if (!cwd) return;
          const rt = await loadTerminalRuntime();
          const program = typeof a.program === "string" ? a.program : "";
          rt.newTab(cwd, typeof a.name === "string" && a.name ? a.name : undefined, {
            program,
            args,
            spawn,
            keepOpen: a.keepOpen === true,
            ssh: a.ssh === true,
            desktopPty: !!spawn && a.desktopPty === true,
          });
          toolWindowService().show(WINDOW, true);
          focusActiveSoon();
        },
      },
      {
        id: "terminal.clear",
        title: "Clear Terminal Buffer",
        category: "Terminal",
        when: "terminalFocus",
        run: () => terminalRuntime()?.activeSession()?.clear(),
      },
      {
        id: "terminal.closeSession",
        title: "Close Terminal Session",
        category: "Terminal",
        when: "terminalFocus",
        run: () => {
          const rt = terminalRuntime();
          const s = rt?.activeSession();
          if (!rt || !s) return;
          void rt.requestCloseSession(s.key).then((closed) => {
            if (!closed) return;
            if (rt.useTerminals.getState().tabs.length === 0) toolWindowService().hide(WINDOW);
            else focusActiveSoon();
          });
        },
      },
    ]),
    // 设置变化：字体 / 光标 / 配色重新应用到所有会话。
    onWorkflowSettingsChange(
      (s) => s.terminal,
      () => terminalRuntime()?.applySettingsToAll(),
    ),
    // 字体“同编辑器”跟随 Editor › Font。
    useProject.subscribe((s, prev) => {
      if (s.settings?.editor !== prev.settings?.editor) terminalRuntime()?.applySettingsToAll();
    }),
    // 主题插件带来的编辑器配色到达或离开，不需要设置变化。
    useContributedSchemes.subscribe(() => terminalRuntime()?.applyThemeToAll()),
    // 主题切换靠根元素 data-theme 等属性变化；没有订阅可用时观察属性。
    observeThemeAttributes(() => terminalRuntime()?.applyThemeToAll()),
    onIdeEvent("terminalOpened", (e) => {
      const rt = terminalRuntime();
      if (rt) rt.adoptTerminal(e.terminal, e.title);
      else if (useProject.getState().project) void loadTerminalRuntime();
    }),
    onIdeEvent("terminalExited", (e) => {
      const session = terminalRuntime()?.sessionForTerminalId(e.terminal);
      session?.exited(e.code ?? null);
    }),
    () => {
      void terminalRuntime()?.unbindTerminals();
    },
  ];
  return () => disposers.reverse().forEach((d) => d());
}

/** 观察根元素的主题属性变化，触发终端重新配色。返回停止观察的函数。 */
function observeThemeAttributes(onChange: () => void): () => void {
  if (typeof MutationObserver === "undefined") return () => {};
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme", "data-contrast", "data-color-theme", "data-plugin-theme", "data-red-green"],
  });
  return () => observer.disconnect();
}
