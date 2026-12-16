/**
 * Completion lookup helpers kept for the remaining features: case matching for
 * the "match case" preference and moving the open lookup's selection (Vim).
 */
import { completionStatus, moveCompletionSelection } from "@codemirror/autocomplete";
import type { EditorView } from "@codemirror/view";

/** Code Completion › Match case: first letter only, or every typed letter (as a subsequence). */
export function matchesCase(label: string, typed: string, mode: string): boolean {
  if (!typed) return true;
  if (mode !== "all") {
    const first = typed[0]!;
    const head = label[0] ?? "";
    return head.toLowerCase() !== first.toLowerCase() || head === first;
  }
  let i = 0;
  for (const ch of label) if (ch === typed[i]) i++;
  return i >= typed.length;
}

/** Moves the open lookup's selection down or up; false when no lookup is open. */
export function moveLookup(view: EditorView, forward: boolean): boolean {
  if (completionStatus(view.state) !== "active") return false;
  return moveCompletionSelection(forward)(view);
}
