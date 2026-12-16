/**
 * Formatting facets still shared with the editor core and the merge editor:
 * the file a view without a document of its own stands for (a merge result),
 * and the LSP FormattingOptions derived from the editor state.
 */
import { Facet, type EditorState } from "@codemirror/state";
import { indentUnit } from "@codemirror/language";
import { formatIndentFacet } from "../core/cm/setup";

/**
 * The file an editable view without a document of its own shows (a merge result).
 */
export const formatAsFile = Facet.define<string, string | null>({ combine: (paths) => paths[0] ?? null });

/**
 * LSP `FormattingOptions`: with spaces the indent width is the indent unit, not the tab size.
 * An explicit Code Style override replaces the editor's indent.
 */
export function formatOptionsOf(state: EditorState): { tabSize: number; insertSpaces: boolean } {
  const style = state.facet(formatIndentFacet)[0];
  if (style)
    return style.insertSpaces
      ? { tabSize: style.indentSize ?? style.tabSize, insertSpaces: true }
      : { tabSize: style.tabSize, insertSpaces: false };
  const unit = state.facet(indentUnit);
  return unit.includes("\t")
    ? { tabSize: state.tabSize, insertSpaces: false }
    : { tabSize: unit.length || state.tabSize, insertSpaces: true };
}
