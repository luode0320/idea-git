/** 查找使用处的激活入口：Show Usages 弹窗、Find Usages 工具窗口与相关动作。 */
import { lazyComponent } from "@/ui";
import { registerOverlay, registerStatusItem, registerToolWindow } from "@/workbench/contributions";
import { useProject } from "@/platform/project";
import { UsagesStatus } from "@/editor/lsp/Popups";
import { registerUsagesActions } from "./actions";
import { resetUsages, useUsagesHeaderMenu } from "./usages";
import { UsagesPopup } from "./UsagesPopup";

// 单个组件复用：再次检索只换内容，不重建工具窗口内容。
const usagesView = lazyComponent<{ id: string }>(() => import("./UsagesView").then((m) => m.UsagesView), {
  prefetch: true,
});
const usagesTabs = lazyComponent<{ id: string }>(() => import("./UsagesView").then((m) => m.UsagesTabs), {
  prefetch: true,
});

/** 激活查找使用处相关界面与动作，返回注销函数。 */
export function activateUsages(): () => void {
  let root = useProject.getState().project?.root ?? null;
  const unsubscribeProject = useProject.subscribe((s) => {
    const next = s.project?.root ?? null;
    if (next === root) return;
    root = next;
    resetUsages();
  });
  const disposers = [
    unsubscribeProject,
    registerOverlay({ id: "editor-lsp.usagesPopup", component: UsagesPopup }),
    registerToolWindow({
      id: "usages",
      title: "Find Usages",
      icon: "toolwindow-usages",
      anchor: "bottom",
      stripe: "onUse",
      sessionContent: true,
      order: 35,
      component: usagesView,
      headerContent: usagesTabs,
      headerMenu: useUsagesHeaderMenu,
    }),
    registerStatusItem({ id: "editor-lsp.usagesStatus", align: "left", priority: 10, component: UsagesStatus }),
    registerUsagesActions(),
  ];
  return () => disposers.reverse().forEach((dispose) => dispose());
}
