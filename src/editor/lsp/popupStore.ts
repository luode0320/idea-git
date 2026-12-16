/** State of the React popups the editor features open (rendered by `Popups.tsx`). */
import { create } from "zustand";
import type { EditorView } from "@codemirror/view";
import type { MenuItem } from "@/ui";

export interface PopupPoint {
  x: number;
  y: number;
}

export interface ListPopupItem {
  id: string;
  label: string;
  /** Adjacent actions with the same section id share a caption or divider. */
  section?: { id: string; label?: string };
  /** Muted trailing text (file:line, kind…). */
  detail?: string;
  /** Container beside the symbol name, and the location aligned to the trailing edge. */
  target?: { container: string | null; path: string };
  /** In its own column before the label (for example, a timestamp). */
  leadingDetail?: string;
  /** Second line / muted text after the label (code preview). */
  preview?: string;
  icon?: string;
  /** Inspection fix, independent of the icon chosen for its severity. */
  quickFix?: boolean;
  /** Symbol badge kind (`ui/icons` `SymbolBadge`) shown instead of an icon. */
  symbol?: string;
  emphasis?: boolean;
  /** Disabled reason; disabled rows are shown but not activatable. */
  disabled?: string | null;
  shortcut?: string;
  /** The place the row goes to (`data-path` / `data-line`, 0-based, on the row). */
  location?: { path: string; line: number };
  run: () => void | Promise<void>;
  /** IDEA's right-arrow menu of the row (inspection options of a fix). */
  submenu?: MenuItem[];
  /** Called on selection. May return a cleanup for when the row is no longer active. */
  onActive?: () => void | (() => void);
}

/** Side panel content for the selected row of a list popup (intention preview). */

export type ListPreview =
  | { kind: "diff"; lines: DiffLine[]; /** Other files the change touches. */ note?: string }
  | { kind: "text"; text: string };

export interface DiffLine {
  kind: "context" | "added" | "removed" | "gap";
  text: string;
}


export type LspPopup =
  | {
      /** Read-only file contents shown without creating an editor tab (Project Quick Preview). */
      kind: "filePreview";
      path: string;
      anchor: PopupPoint;
    }
  | {
      kind: "list";
      anchor: PopupPoint | "center";
      title: string;
      items: ListPopupItem[];
      /** The resizable Copy Path/Reference chooser with trailing path previews. */
      layout?: "copyPath";
      /** Rows 1-9 get a number; typing it runs the row (IDEA's numbered popups). */
      numbered?: boolean;
      /** Compact action list, with room for icons only when a row has one. */
      compact?: boolean;
      /** More rows are still being looked for (`aria-busy`). */
      busy?: boolean;
      /** Header pin button (e.g. "Open in Find Tool Window"). */
      pin?: { label: string; run: () => void };
      /** Side panel for the selected row, fetched lazily; `signal` aborts when the selection moves. */
      preview?: (item: ListPopupItem, signal: AbortSignal) => Promise<ListPreview | null>;
      /** Whether `preview` has anything for the row (default: yes); other rows never open the side panel. */
      hasPreview?: (item: ListPopupItem) => boolean;
      /** What previews are computed from, e.g. the document: shown ones are reused until it changes. */
      previewSource?: () => unknown;
      themeClasses?: string;
      /** Runs when the popup goes away (closed, replaced or a row ran). */
      onClose?: () => void;
    };

interface PopupState {
  popup: LspPopup | null;
  /** Bumped per open so React remounts a popup of the same kind. */
  seq: number;
  /** Bumped to move focus into the open popup (F1 on an open documentation popup). */
  focusSeq: number;
}

export const useLspPopup = create<PopupState>(() => ({ popup: null, seq: 0, focusSeq: 0 }));

function disposed(popup: LspPopup | null) {
  if (popup?.kind === "list") popup.onClose?.();
}

export function openPopup(popup: LspPopup) {
  const previous = useLspPopup.getState().popup;
  useLspPopup.setState((s) => ({ popup, seq: s.seq + 1 }));
  if (previous !== popup) disposed(previous);
}

export function closePopup() {
  const previous = useLspPopup.getState().popup;
  useLspPopup.setState({ popup: null });
  disposed(previous);
}

/** Dismiss Project Quick Preview without closing an unrelated editor popup. */
export function closeFilePreview() {
  if (useLspPopup.getState().popup?.kind === "filePreview") closePopup();
}

/** Replaces the open popup's state without remounting it (doc history, definition switching). */
export function updatePopup<K extends LspPopup["kind"]>(kind: K, patch: Partial<Extract<LspPopup, { kind: K }>>): void {
  const current = useLspPopup.getState().popup;
  if (current?.kind !== kind) return;
  useLspPopup.setState({ popup: { ...current, ...patch } as LspPopup });
}

/** Screen point just below `pos` (falls back to the editor's top-left). */
export function caretAnchor(view: EditorView, pos: number, side: "below" | "above" = "below"): PopupPoint {
  const c = view.coordsAtPos(pos) ?? view.coordsAtPos(pos, -1);
  if (c) return { x: c.left, y: side === "below" ? c.bottom : c.top };
  const r = view.dom.getBoundingClientRect();
  return { x: r.left + 40, y: r.top + 40 };
}
