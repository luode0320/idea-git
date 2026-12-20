/**
 * 终端运行时按需加载：工具窗口第一次显示或需要操作会话时才加载 xterm 与 store，
 * 避免应用启动就拉起整个终端栈。
 */
import { useProject } from "@/platform/project";
import { syncTerminalProject } from "./store";

export type TerminalRuntime = typeof import("./runtime");

let runtime: TerminalRuntime | null = null;
let loading: Promise<TerminalRuntime> | null = null;

/** 已加载的终端运行时；尚未加载时为 null。 */
export function terminalRuntime(): TerminalRuntime | null {
  return runtime;
}

/** 加载终端运行时，并把终端指向当前打开的项目。 */
export function loadTerminalRuntime(): Promise<TerminalRuntime> {
  if (runtime) return Promise.resolve(runtime);
  loading ??= import("./runtime")
    .then((rt) => {
      runtime = rt;
      syncTerminalProject(useProject.getState().project?.root ?? null);
      return rt;
    })
    .finally(() => {
      loading = null;
    });
  return loading;
}
