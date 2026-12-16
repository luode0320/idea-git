import { useEffect, useLayoutEffect, useRef, useState } from "react";
import clsx from "clsx";
import { EditorState, Prec, StateEffect, StateField, type Range, type Text } from "@codemirror/state";
import { Decoration, EditorView, keymap, drawSelection, type DecorationSet } from "@codemirror/view";
import { attachDocument, codePreviewExtensions, type DocumentAttachment } from "@/editor/api";
import { editorBaseKeymap } from "@/editor/core/cm/baseKeymap";
import { executeAction } from "@/platform/actions";
import { notifications } from "@/workbench/contributions";
import { releasePreview, takePreview } from "./preview";
import styles from "./CodePreview.module.css";
import { T } from "@/ui";
import { t, tx } from "@/platform/i18n";
import { bookmarkGutter } from "../bookmarks/gutter";

export interface PreviewHighlight {
  line: number;
  /** Columns in the real line. */
  ranges: ReadonlyArray<readonly [number, number]>;
}

const setPreviewMarks = StateEffect.define<DecorationSet>();
const previewMarks = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update: (value, tr) => {
    for (const e of tr.effects) if (e.is(setPreviewMarks)) return e.value;
    return value.map(tr.changes);
  },
  // Above the syntax highlighter (`Prec.high`), so a match nests inside its token span as find
  // matches do in an editor tab.
  provide: (f) => Prec.highest(EditorView.decorations.from(f)),
});
/** IDEA's SEARCH_RESULT_ATTRIBUTES: a background only, so the syntax colours stay (#2858). */
const matchMark = Decoration.mark({ class: "cm-openidea-searchResult" });
const currentLineMark = Decoration.line({ class: "cm-activeLine" });
const readOnly = [EditorState.readOnly.of(true), EditorView.editable.of(false)];

/** Match and current-line decorations for `highlights` (0-based lines, UTF-16 columns). */
export function previewDecorations(doc: Text, line: number, highlights: readonly PreviewHighlight[]): DecorationSet {
  const out: Array<Range<Decoration>> = [];
  if (line >= 0 && line < doc.lines) out.push(currentLineMark.range(doc.line(line + 1).from));
  for (const h of highlights) {
    if (h.line < 0 || h.line >= doc.lines) continue;
    const l = doc.line(h.line + 1);
    for (const [a, b] of h.ranges) {
      const from = l.from + Math.min(a, l.length);
      const to = l.from + Math.min(b, l.length);
      if (to > from) out.push(matchMark.range(from, to));
    }
  }
  return Decoration.set(out, true);
}

/**
 * A secondary editor of `path`, sharing the document and its save pipeline,
 * scrolled to `line`, with the matches of `highlights` marked; the editor's
 * look via `codePreviewExtensions`. Read-only documents stay selectable.
 */
export function CodePreview({
  path,
  line,
  highlights,
  version = 0,
  showBookmarkGutter = false,
}: {
  path: string | null;
  line: number;
  highlights: readonly PreviewHighlight[];
  version?: number;
  showBookmarkGutter?: boolean;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const [loaded, setLoaded] = useState<{ path: string; version: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef({ line, highlights });
  useLayoutEffect(() => {
    latest.current = { line, highlights };
  });

  useEffect(() => {
    if (!path) return;
    let alive = true;
    let view: EditorView | null = null;
    let attachment: DocumentAttachment | null = null;
    const timer = setTimeout(async () => {
      try {
        const held = takePreview(path);
        attachment = held ?? (await attachDocument(path, { sharedHistory: true }));
        if (!alive) {
          attachment.release();
          return;
        }
        const att = attachment;
        const extensions = await codePreviewExtensions(path, !att.readOnly);
        if (!alive) {
          releasePreview(att);
          return;
        }
        const fail = (error: unknown) =>
          notifications().notify({ level: "error", title: t("app.unsaved.saveFailed"), body: String(error) });
        const saved = att.editorState();
        view = new EditorView({
          parent: hostRef.current!,
          state:
            saved ??
            EditorState.create({
              doc: att.text(),
              extensions: [
                extensions,
                ...(showBookmarkGutter
                  ? [
                      bookmarkGutter(
                        path,
                        (bookmarkLine) => void executeAction("navigate.toggleBookmark", { path, line: bookmarkLine }),
                      ),
                    ]
                  : []),
                previewMarks,
                att.extension,
                drawSelection(),
                keymap.of([
                  { key: "Mod-z", run: () => att.undo(), preventDefault: true },
                  { key: "Mod-Shift-z", run: () => att.redo(), preventDefault: true },
                  { key: "Mod-y", run: () => att.redo(), preventDefault: true },
                  {
                    key: "Mod-s",
                    run: () => {
                      void att.save().catch(fail);
                      return true;
                    },
                  },
                  ...editorBaseKeymap.filter((binding) => binding.key !== "Escape"),
                ]),
                att.readOnly ? readOnly : [],
              ],
            }),
          dispatchTransactions: (transactions, editor) => att.dispatchTransactions(transactions, editor),
        });
        viewRef.current = view;
        setLoaded({ path, version });
        setError(null);
      } catch (error) {
        if (attachment) releasePreview(attachment);
        attachment = null;
        if (alive) setError(String((error as Error)?.message ?? error));
      }
    }, 80);
    return () => {
      alive = false;
      clearTimeout(timer);
      viewRef.current = null;
      if (view) {
        view.destroy();
        if (attachment) releasePreview(attachment);
      }
    };
  }, [path, version, showBookmarkGutter]);

  const current = !!path && loaded?.path === path && loaded.version === version;
  // A new file or line scrolls to the line; new highlights alone only repaint.
  useEffect(() => {
    const view = viewRef.current;
    if (!view || !current) return;
    const { line, highlights } = latest.current;
    const doc = view.state.doc;
    const effects: StateEffect<unknown>[] = [setPreviewMarks.of(previewDecorations(doc, line, highlights))];
    if (line >= 0 && line < doc.lines)
      effects.push(EditorView.scrollIntoView(doc.line(line + 1).from, { y: "center" }));
    view.dispatch({ effects });
  }, [current, loaded, line]);
  useEffect(() => {
    const view = viewRef.current;
    if (!view || !current) return;
    view.dispatch({ effects: setPreviewMarks.of(previewDecorations(view.state.doc, latest.current.line, highlights)) });
  }, [current, highlights]);

  const placeholder = !path ? <T>Select a result to preview</T> : error && !current ? error : null;
  return (
    <div
      className={styles.preview}
      role="region"
      aria-label={tx("Preview")}
      onKeyDown={(event) => {
        if (event.key !== "Escape") event.stopPropagation();
      }}
    >
      <div ref={hostRef} className={clsx(styles.previewEditor, (!current || placeholder) && styles.previewHidden)} />
      {placeholder && <div className={styles.previewEmpty}>{placeholder}</div>}
    </div>
  );
}
