/** 查找使用处动作：Find Usages（Alt+F7）与 Show Usages（Ctrl+Alt+F7）。 */
import type { EditorView } from "@codemirror/view";
import { executeAction, registerActions, type Action } from "@/platform/actions";
import { activeEditor } from "@/editor/api";
import { EDITOR_WHEN } from "@/editor/lsp/actions";
import { findUsages, rerunActiveUsages, showUsagesPopup } from "./usages";
import { canExportUsages, exportUsagesToTextFile } from "./report";
import { gotoHighlightedUsage, highlightUsages } from "./highlight";

function runOnEditor(run: (view: EditorView) => unknown): Action["run"] {
  return () => {
    const view = activeEditor()?.view;
    if (view) void run(view);
  };
}

/** 注册查找使用处动作；快捷键由平台键位表提供。 */
export function registerUsagesActions(): () => void {
  return registerActions([
    {
      id: "find.usages",
      title: "Find Usages",
      category: "Find",
      when: EDITOR_WHEN,
      run: runOnEditor((view) => findUsages(view)),
    },
    {
      id: "find.showUsages",
      title: "Show Usages",
      category: "Find",
      when: EDITOR_WHEN,
      run: runOnEditor((view) => showUsagesPopup(view)),
    },
    {
      id: "find.highlightUsages",
      title: "Highlight Usages in File",
      category: "Find",
      when: EDITOR_WHEN,
      run: runOnEditor((view) => highlightUsages(view)),
    },
    // Windows 上与 Next / Previous Occurrence 共用按键，没有高亮时交给出现处导航。
    {
      id: "navigate.nextHighlightedUsage",
      title: "Next Highlighted Usage",
      category: "Navigate",
      when: EDITOR_WHEN,
      keyWhen: "editorTextFocus",
      run: runOnEditor((view) => {
        if (!gotoHighlightedUsage(view, 1)) void executeAction("navigate.nextOccurrence");
      }),
    },
    {
      id: "navigate.prevHighlightedUsage",
      title: "Previous Highlighted Usage",
      category: "Navigate",
      when: EDITOR_WHEN,
      keyWhen: "editorTextFocus",
      run: runOnEditor((view) => {
        if (!gotoHighlightedUsage(view, -1)) void executeAction("navigate.prevOccurrence");
      }),
    },
    {
      id: "usages.rerun",
      title: "Rerun Find Usages",
      category: "Find",
      icon: "refresh",
      when: "projectOpen && activeToolWindow == 'usages'",
      run: () => rerunActiveUsages(),
    },
    {
      id: "usages.exportToTextFile",
      title: "Export to Text File…",
      category: "Find",
      icon: "export",
      when: "projectOpen && activeToolWindow == 'usages'",
      keywords: ["usages", "results", "save", "report", "txt"],
      enabled: canExportUsages,
      run: () => void exportUsagesToTextFile(),
    },
  ]);
}
