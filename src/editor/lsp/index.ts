/**
 * Editor-side modules that remain after trimming to Git operations: the
 * diagnostics pipeline, hints, editor actions and the list / file-preview popups. Everything is contributed
 * through `editor/api` as CodeMirror extensions plus actions; editor/core is
 * never imported.
 */
import type { Extension } from "@codemirror/state";
import { registerEditorContribution, type EditorDocContext } from "@/editor/api";
import { registerOverlay } from "@/workbench/contributions";
import { lspDoc } from "./lsp";
import { hintExtension } from "./hint";
import { diagnosticsExtension, installDiagnosticsEvents } from "./diagnostics";
import { registerLspActions } from "./actions";
import { activateUsages } from "@/editor/usages";
import { usagesHighlightExtension } from "@/editor/usages/highlight";
import { definitionExtension } from "./definition";
import { lspTheme } from "./theme";
import { LspPopups } from "./Popups";

export function lspExtensions(ctx: EditorDocContext): Extension[] {
  return [
    lspDoc.of(ctx),
    lspTheme,
    hintExtension(),
    diagnosticsExtension(),
    definitionExtension(),
    usagesHighlightExtension(),
  ];
}

/**
 * A window that shows diffs without editor tabs (Show Diff in New Window, comparisons): the
 * same document diagnostics, hints and popups as an editor tab.
 */
export function diffLspExtensions(ctx: EditorDocContext): Extension[] {
  return [
    lspDoc.of(ctx),
    lspTheme,
    hintExtension(),
    diagnosticsExtension(),
    definitionExtension(),
    usagesHighlightExtension(),
  ];
}

export function activateDiffLsp(): () => void {
  const disposers = [
    // These windows have no editor tabs, so only the diff panes get extensions.
    registerEditorContribution({
      id: "lsp",
      order: 50,
      extensions: () => [],
      diffExtensions: diffLspExtensions,
    }),
    registerOverlay({ id: "editor-lsp.popups", component: LspPopups }),
  ];
  return () => disposers.reverse().forEach((d) => d());
}

export function activate(): () => void {
  const disposers = [
    installDiagnosticsEvents(),
    registerEditorContribution({ id: "lsp", order: 50, extensions: lspExtensions }),
    registerOverlay({ id: "editor-lsp.popups", component: LspPopups }),
    registerLspActions(),
    activateUsages(),
  ];
  return () => disposers.reverse().forEach((d) => d());
}
