/** Actions of the LSP editor layer (ids from keymaps/intellij-macos.ts). */
import type { EditorView } from "@codemirror/view";
import { registerActions, type Action } from "@/platform/actions";
import { activeEditor, focusedCellEditor } from "@/editor/api";
import { IpcError } from "@/platform/ipc";
import { gotoDiagnostic, showErrorDescription } from "./diagnostics";
import { alsoInDiff, NO_SERVER, reportLspError } from "./lsp";
import { showHint } from "./hint";

/** Editor actions apply to the active text editor unless a tool window or popup owns the keyboard. */
/** The editor tab, or a popup run on it (Find Action); not while a preview has focus (its keys are its own). */
export const EDITOR_WHEN = "textEditorActive && (editorFocus || !toolWindowFocus) && !embeddedEditorFocus";

/**
 * Languages whose keymaps keep the Generate shortcut (⌘N / Alt+Insert) ahead of the New popup.
 * Code generation is not part of this build; the list stays so the keymap resolves as before.
 */
const GENERATE_LANGUAGES = [
  "java",
  "kotlin",
  "scala",
  "groovy",
  "rust",
  "go",
  "typescript",
  "typescriptreact",
  "javascript",
  "javascriptreact",
  "c",
  "cpp",
  "objective-c",
  "objective-cpp",
  "csharp",
  "swift",
  "dart",
  "php",
  "python",
];
export const GENERATE_KEY_WHEN = GENERATE_LANGUAGES.map((id) => `editorLangId == ${id}`).join(" || ");

function withEditor(run: (view: EditorView) => unknown): Action["run"] {
  return () => {
    // While a notebook cell editor has focus it is the editor the action runs in
    // (the notebook publishes the editor context keys for it), never the last text tab.
    const cell = focusedCellEditor();
    if (cell) {
      void run(cell);
      return;
    }
    const ed = activeEditor();
    if (!ed) return;
    void run(ed.view);
  };
}

function editorAction(
  id: string,
  title: string,
  category: string,
  run: (view: EditorView) => unknown,
  extra: Partial<Action> = {},
): Action {
  return { id, title, category, when: EDITOR_WHEN, run: withEditor(run), ...extra };
}

/** Navigation that needs a language server: this build has none, so say so at the caret. */
const noLanguageServer = (view: EditorView) =>
  reportLspError(view, new IpcError({ kind: "unavailable", message: NO_SERVER }), true);

export function registerLspActions(): () => void {
  return registerActions([
    alsoInDiff(
      editorAction("navigate.declaration", "Go to Declaration or Usages", "Navigate", noLanguageServer, {
        keywords: ["definition"],
      }),
      noLanguageServer,
    ),
    editorAction("navigate.nextError", "Next Highlighted Error", "Navigate", (v) => gotoDiagnostic(v, 1)),
    editorAction("navigate.prevError", "Previous Highlighted Error", "Navigate", (v) => gotoDiagnostic(v, -1)),
    editorAction("code.showErrorDescription", "Error Description", "View", showErrorDescription, {
      keywords: ["problem", "warning", "tooltip"],
    }),
    {
      id: "editor.showHint",
      title: "Show Editor Hint",
      hidden: true,
      description: "Shows `{ text, tone? }` as a transient hint at the caret of the active editor.",
      run: ({ arg }) => {
        const view = activeEditor()?.view;
        const a = (arg ?? {}) as { text?: string; tone?: "info" | "warning" | "error"; data?: Record<string, string> };
        if (view && a.text) showHint(view, a.text, { tone: a.tone, data: a.data });
      },
    },
  ]);
}
