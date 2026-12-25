/**
 * The tab width a file's text is drawn with outside its editor tab (previews, diff panes), so
 * its tabs line up as they do in its editor: the open document's (an indent chosen in the status
 * bar, `.editorconfig`, detected indents), else Code Style's for the language of the file's name.
 */
import { Compartment, EditorState, type Extension } from "@codemirror/state";
import { ViewPlugin } from "@codemirror/view";
import type { EditorSettings } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { languagesForPath } from "./cm/languages";
import { effectiveIndent } from "./cm/setup";
import { useDocMeta } from "./model/document";

const codeStyleTabSize = (path: string, settings: EditorSettings | undefined) =>
  effectiveIndent(settings, languagesForPath(path)?.[0]).tabSize;

const currentTabSize = (path: string) =>
  useDocMeta.getState()[path]?.indent.tabSize ?? codeStyleTabSize(path, useProject.getState().settings?.editor);

/** `EditorState.tabSize` for a view of `path`, following settings and the open document. */
export function fileTabSizeExtension(path: string): Extension {
  const slot = new Compartment();
  const initial = currentTabSize(path);
  return [
    slot.of(EditorState.tabSize.of(initial)),
    ViewPlugin.define((view) => {
      let shown = initial;
      const sync = () => {
        const size = currentTabSize(path);
        if (size === shown) return;
        shown = size;
        view.dispatch({ effects: slot.reconfigure(EditorState.tabSize.of(size)) });
      };
      const stop = [
        useDocMeta.subscribe((s, prev) => s[path] !== prev[path] && sync()),
        useProject.subscribe((s, prev) => s.settings !== prev.settings && sync()),
      ];
      return { destroy: () => stop.forEach((unsubscribe) => unsubscribe()) };
    }),
  ];
}

/**
 * 订阅文件在编辑器里的制表符宽度，供源码预览等非编辑器视图对齐缩进。
 *
 * 优先取打开文档里设置的缩进宽度，否则按代码风格与文件语言判定；没有路径时返回 4。
 *
 * [参数] path：文件路径，可为空。
 * [返回] number：制表符占用的列数。
 * 最近修改时间：2026-12-26 10:00:00 从旧 fileTabSize 恢复预览用 Hook。
 */
export function useFileTabSize(path: string | null): number {
  const fromDoc = useDocMeta((s) => (path ? s[path]?.indent.tabSize : undefined));
  const settings = useProject((s) => s.settings?.editor);
  if (path && fromDoc !== undefined) return fromDoc;
  return path ? codeStyleTabSize(path, settings) : 4;
}
