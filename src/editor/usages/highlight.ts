/**
 * 文档内高亮：光标处符号的出现处（普通文本/读/写），以及 Ctrl+Shift+F7 的粘滞高亮、
 * 上下跳转与状态栏计数。从裁剪前的 navigation.ts 移植，去掉语法与结构分析回退。
 */
import {
  countColumn,
  EditorSelection,
  Prec,
  StateEffect,
  StateField,
  type Extension,
  type Range,
  type Text,
} from "@codemirror/state";
import { foldedRanges, foldState } from "@codemirror/language";
import { Decoration, EditorView, ViewPlugin, keymap, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { create } from "zustand";
import { LINE_INSET } from "@/editor/core/cm/lineInset";
import { whenSynced, scrollbarMarks, type ScrollbarMark } from "@/editor/api";
import { call, commands, isCancelled, type Highlight } from "@/platform/ipc";
import { editorPrefs } from "@/platform/editorSettings";
import { formatMessage, tx } from "@/platform/i18n";
import { shortcutLabel } from "@/platform/keymap";
import { showHint } from "@/editor/lsp/hint";
import { docOf, reportLspError } from "@/editor/lsp/lsp";
import { offsetToPos, rangeToOffsets } from "@/editor/lsp/positions";

/** 一条高亮：文档偏移区间与读写类别。 */
type HighlightItem = { from: number; to: number; kind: Highlight["kind"] };

/** 文档高亮状态：装饰集合、排序后的区间与粘滞标记。 */
interface HighlightState {
  deco: DecorationSet;
  /** 高亮的使用处区间（装饰里还包含整行背景）。 */
  ranges: readonly { from: number; to: number; kind: Highlight["kind"] }[];
  sticky: boolean;
}

/** 设置高亮区间的状态效果。 */
const setHighlights = StateEffect.define<{ items: HighlightItem[]; sticky: boolean }>();

const OCCURRENCE = "cm-lsp-occurrence";
const KIND_CLASS = {
  text: OCCURRENCE,
  read: `${OCCURRENCE} ${OCCURRENCE}-read`,
  write: `${OCCURRENCE} ${OCCURRENCE}-write`,
};
const marks = {
  text: Decoration.mark({ class: KIND_CLASS.text }),
  read: Decoration.mark({ class: KIND_CLASS.read }),
  write: Decoration.mark({ class: KIND_CLASS.write }),
};
/** 跨行高亮用行内文本类画背景：行类会把行首缩进也染上颜色。 */
const lineText = {
  text: Decoration.mark({ class: "cm-lsp-occurrence-text" }),
  read: Decoration.mark({ class: "cm-lsp-occurrence-text" }),
  write: Decoration.mark({ class: "cm-lsp-occurrence-text cm-lsp-occurrence-text-write" }),
};
const fullLines = {
  text: Decoration.line({ class: KIND_CLASS.text }),
  read: Decoration.line({ class: KIND_CLASS.read }),
  write: Decoration.line({ class: KIND_CLASS.write }),
};

/**
 * 按 IDEA 的文本区间画高亮：单行只标文字；跨多行时形成块，从起点到行尾、中间整行、
 * 末行到终点。
 *
 * [参数] doc：当前文档；tabSize：制表符宽度；items：要画的区间。
 * [返回] DecorationSet：合并后的装饰集合。
 * 最近修改时间：2026-12-26 10:00:00 从旧 navigation.ts 移植。
 */
function highlightDeco(doc: Text, tabSize: number, items: readonly HighlightItem[]): DecorationSet {
  const out: Range<Decoration>[] = [];
  for (const i of items) {
    if (i.from >= i.to) continue;
    const first = doc.lineAt(i.from);
    const last = doc.lineAt(i.to);
    if (first.number === last.number) {
      out.push(marks[i.kind].range(i.from, i.to));
      continue;
    }
    const col = countColumn(first.text.slice(0, i.from - first.from), tabSize);
    const tail = Decoration.line({
      class: i.kind === "write" ? "cm-lsp-occurrence-tail cm-lsp-occurrence-tail-write" : "cm-lsp-occurrence-tail",
      attributes: { style: `--lsp-occurrence-from: calc(${LINE_INSET}px + ${col}ch)` },
    });
    out.push(tail.range(first.from), lineText[i.kind].range(i.from, last.from));
    for (let n = first.number + 1; n < last.number; n++) out.push(fullLines[i.kind].range(doc.line(n).from));
    if (i.to > last.from) out.push(marks[i.kind].range(last.from, i.to));
  }
  return Decoration.set(out, true);
}

/** 高亮区间字段：装饰随文档变更映射，编辑不丢粘滞高亮直到按 Escape。 */
const highlightField = StateField.define<HighlightState>({
  create: () => ({ deco: Decoration.none, ranges: [], sticky: false }),
  update(value, tr) {
    for (const e of tr.effects)
      if (e.is(setHighlights)) {
        const items = e.value.items.filter((i) => i.from < i.to);
        return {
          deco: highlightDeco(tr.state.doc, tr.state.tabSize, items),
          ranges: items.map(({ from, to, kind }) => ({ from, to, kind })),
          sticky: e.value.sticky,
        };
      }
    // 编辑后保持映射，直到重新计算或按 Escape 清除。
    if (tr.docChanged)
      return {
        deco: value.deco.map(tr.changes),
        ranges: value.ranges.map((r) => ({
          from: tr.changes.mapPos(r.from, 1),
          to: tr.changes.mapPos(r.to, -1),
          kind: r.kind,
        })),
        sticky: value.sticky,
      };
    return value;
  },
  provide: (f) => [
    EditorView.decorations.from(f, (v) => v.deco),
    // IDEA 的错误条会标记光标处元素的每个使用处，写引用用单独的颜色。
    scrollbarMarks.compute([f], (s): readonly ScrollbarMark[] =>
      s.field(f).ranges.map((r) => ({
        from: r.from,
        to: r.to,
        color:
          r.kind === "write" ? "var(--identifier-under-caret-write-stripe)" : "var(--identifier-under-caret-stripe)",
      })),
    ),
  ],
});

/** 折叠区域含高亮使用处时给占位符上色，写引用单独颜色，与 IDEA 一致。 */
const foldOccurrencePlugin = ViewPlugin.fromClass(
  class {
    constructor(view: EditorView) {
      this.schedule(view);
    }
    update(u: ViewUpdate) {
      if (
        u.docChanged ||
        u.viewportChanged ||
        u.state.field(highlightField) !== u.startState.field(highlightField) ||
        u.state.field(foldState, false) !== u.startState.field(foldState, false)
      )
        this.schedule(u.view);
    }
    schedule(view: EditorView) {
      view.requestMeasure({ key: this, read: () => null, write: () => paintFoldOccurrences(view) });
    }
  },
);

/** 给折叠占位符标上是否包裹了高亮使用处。 */
function paintFoldOccurrences(view: EditorView) {
  const { ranges } = view.state.field(highlightField);
  const folded = foldedRanges(view.state);
  for (const el of view.contentDOM.querySelectorAll<HTMLElement>(".cm-foldPlaceholder")) {
    let kind: "read" | "write" | null = null;
    if (ranges.length) {
      const at = view.posAtDOM(el);
      folded.between(at, at, (from, to) => {
        const inside = ranges.filter((r) => r.from >= from && r.to <= to);
        if (inside.length) kind = inside.some((r) => r.kind === "write") ? "write" : "read";
      });
    }
    el.classList.toggle("cm-lsp-fold-occurrence", kind !== null);
    el.classList.toggle("cm-lsp-fold-occurrence-write", kind === "write");
  }
}

/**
 * 每个编辑器最近一次找到的高亮，按当前文档保存：光标落入其中时立刻显示，同时再次询问服务器。
 */
const recentHighlights = new WeakMap<EditorView, { doc: Text; sets: HighlightItem[][] }>();
const RECENT_SETS = 8;

function rememberHighlights(view: EditorView, doc: Text, items: HighlightItem[]) {
  if (!items.length) return;
  let recent = recentHighlights.get(view);
  if (recent?.doc !== doc) recentHighlights.set(view, (recent = { doc, sets: [] }));
  recent.sets = [items, ...recent.sets].slice(0, RECENT_SETS);
}

function recentHighlightsAt(view: EditorView, doc: Text, head: number): HighlightItem[] | null {
  const recent = recentHighlights.get(view);
  if (recent?.doc !== doc) return null;
  return recent.sets.find((set) => set.some((i) => i.from <= head && head <= i.to)) ?? null;
}

/** 状态栏显示的命名使用处高亮文本。 */
export const useUsagesStatus = create<{ text: string | null; owner: EditorView | null }>(() => ({
  text: null,
  owner: null,
}));

function setUsagesStatus(owner: EditorView | null, text: string | null) {
  useUsagesStatus.setState({ owner, text });
}

/**
 * 状态栏文案：找到多少处某符号的使用处，以及再次按键或 Escape 清除高亮的提示。
 *
 * [参数] count：使用处数量；name：符号名（含引号）或无名称时的占位文字；
 * toggleKeys：高亮快捷键标签，可为空。
 * [返回] string：状态栏显示文本。
 * 最近修改时间：2026-12-26 10:00:00 移植并接入文案目录。
 */
export function usagesStatusText(count: number, name: string, toggleKeys: string | null): string {
  const template =
    count === 1
      ? toggleKeys
        ? "{count} usage of {name} found (press {keys} again to remove the highlighting, Escape to remove all highlighting)"
        : "{count} usage of {name} found (Escape to remove all highlighting)"
      : toggleKeys
        ? "{count} usages of {name} found (press {keys} again to remove the highlighting, Escape to remove all highlighting)"
        : "{count} usages of {name} found (Escape to remove all highlighting)";
  return formatMessage(tx(template), { count, name, keys: toggleKeys ?? "" });
}

function clearHighlights(view: EditorView) {
  view.dispatch({ effects: setHighlights.of({ items: [], sticky: false }) });
  if (useUsagesStatus.getState().owner === view) setUsagesStatus(null, null);
}

/**
 * 向语言服务器请求光标处符号的文档内高亮并应用；粘滞模式会显示状态栏计数。
 *
 * [参数] view：编辑器；sticky：是否为快捷键触发的高亮。
 * [返回] Promise<void>：高亮应用结束。
 * 最近修改时间：2026-12-26 10:00:00 从旧 navigation.ts 移植并去掉语法回退。
 */
async function fetchHighlights(view: EditorView, sticky: boolean) {
  const doc = docOf(view);
  if (!doc) return;
  await whenSynced(view);
  const state = view.state;
  const head = state.selection.main.head;
  const stale = () => view.state.doc !== state.doc || view.state.selection.main.head !== head;
  const apply = (items: HighlightItem[]) => {
    view.dispatch({ effects: setHighlights.of({ items, sticky: sticky && items.length > 0 }) });
    rememberHighlights(view, state.doc, items);
    if (!sticky) return;
    if (!items.length) {
      if (useUsagesStatus.getState().owner === view) setUsagesStatus(null, null);
      return;
    }
    const at = items.find((i) => i.from <= head && head <= i.to) ?? state.wordAt(head);
    const name = at ? state.sliceDoc(at.from, at.to) : "";
    setUsagesStatus(
      view,
      usagesStatusText(
        items.length,
        name ? `'${name}'` : tx("the element"),
        shortcutLabel("find.highlightUsages") ?? null,
      ),
    );
  };
  let lspError: unknown = null;
  try {
    const items = await call(commands.lspDocumentHighlights(doc.path, offsetToPos(state.doc, head)));
    if (stale()) return;
    if (sticky && !items.length) showHint(view, "No usages found in file");
    apply(items.map((h) => ({ ...rangeToOffsets(state.doc, h.range), kind: h.kind })));
    return;
  } catch (e) {
    if (isCancelled(e)) return;
    lspError = e;
  }
  if (stale()) return;
  if (lspError) reportLspError(view, lspError, sticky);
  // 清掉旧光标位置留下的过时标记。
  if (view.state.field(highlightField).ranges.length) apply([]);
}

/**
 * 高亮光标处符号的使用处直到按 Escape；在已高亮的使用处上再次触发会清除。
 *
 * [参数] view：编辑器。
 * [返回] 无。
 * 最近修改时间：2026-12-26 10:00:00 从旧 navigation.ts 移植。
 */
export function highlightUsages(view: EditorView) {
  const st = view.state.field(highlightField, false);
  const head = view.state.selection.main.head;
  const onUsage = !!st?.ranges.some(({ from, to }) => from <= head && head <= to);
  if (st?.sticky && onUsage) {
    clearHighlights(view);
    return;
  }
  void fetchHighlights(view, true);
}

/**
 * 跳到下一个或上一个已高亮使用处，可回绕，并保持光标在区间里的相对偏移。
 *
 * [参数] view：编辑器；dir：1 为下一个，-1 为上一个。
 * [返回] boolean：成功跳转时为真；不足两处或当前不在高亮内时为假。
 * 最近修改时间：2026-12-26 10:00:00 从旧 navigation.ts 移植。
 */
export function gotoHighlightedUsage(view: EditorView, dir: 1 | -1): boolean {
  const st = view.state.field(highlightField, false);
  const ranges = [...(st?.ranges ?? [])].sort((a, b) => a.from - b.from);
  const head = view.state.selection.main.head;
  const current = ranges.findIndex((r) => r.from <= head && head <= r.to);
  if (ranges.length < 2 || current < 0) return false;
  const target = ranges[(current + dir + ranges.length) % ranges.length]!;
  const pos = Math.min(target.from + (head - ranges[current]!.from), target.to);
  view.dispatch({ selection: EditorSelection.cursor(pos), scrollIntoView: true, userEvent: "select.navigate" });
  return true;
}

/**
 * 简易防抖：等待期间再次调用会重新计时，可取消。
 *
 * [参数] fn：要执行的回调；wait：等待毫秒。
 * [返回] 可调用并带 cancel 的防抖函数。
 * 最近修改时间：2026-12-26 10:00:00 新增高亮防抖助手。
 */
function debounce<A extends unknown[]>(
  fn: (...args: A) => void,
  wait: number,
): ((...args: A) => void) & { cancel(): void } {
  let timer: ReturnType<typeof setTimeout> | null = null;
  const debounced = (...args: A) => {
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      fn(...args);
    }, wait);
  };
  debounced.cancel = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };
  return debounced;
}

/** 光标移动或编辑后按设置自动请求高亮，点击立即请求。 */
const highlightPlugin = ViewPlugin.fromClass(
  class {
    // 键盘移动稍等，避免按住方向键时每行都发请求。
    private readonly request: ((...args: unknown[]) => void) & { cancel(): void };
    constructor(private readonly view: EditorView) {
      this.request = debounce(() => void fetchHighlights(this.view, false), 100);
    }
    update(u: ViewUpdate) {
      // 光标移动与编辑后重新计算，与 IDEA 的守护进程一致。
      if (!u.selectionSet && !u.docChanged) return;
      const st = u.state.field(highlightField);
      if (st.sticky) {
        this.request.cancel();
        return;
      }
      const clear = () => {
        this.request.cancel();
        if (st.ranges.length)
          queueMicrotask(() => this.view.dispatch({ effects: setHighlights.of({ items: [], sticky: false }) }));
      };
      // Code Editing › 光标处元素的使用处。
      if (!editorPrefs().codeEditing.highlightUsages || !u.state.selection.main.empty) {
        clear();
        return;
      }
      const doc = u.state.doc;
      const head = u.state.selection.main.head;
      const known = u.docChanged ? null : recentHighlightsAt(this.view, doc, head);
      if (known)
        queueMicrotask(() => {
          const now = this.view.state;
          if (now.doc === doc && now.selection.main.head === head)
            this.view.dispatch({ effects: setHighlights.of({ items: known, sticky: false }) });
        });
      // 点击立即请求，与 IDEA 光标落下即高亮一致。
      if (u.transactions.some((tr) => tr.isUserEvent("select.pointer"))) {
        this.request.cancel();
        void fetchHighlights(this.view, false);
      } else this.request();
    }
    destroy() {
      this.request.cancel();
      if (useUsagesStatus.getState().owner === this.view) setUsagesStatus(null, null);
    }
  },
);

/** 编辑器扩展：高亮字段、折叠占位符上色、自动高亮插件与 Escape 清除。 */
export function usagesHighlightExtension(): Extension {
  return [
    highlightField,
    foldOccurrencePlugin,
    highlightPlugin,
    Prec.high(
      keymap.of([
        {
          key: "Escape",
          run: (view) => {
            const st = view.state.field(highlightField, false);
            if (!st?.sticky) return false;
            clearHighlights(view);
            return true;
          },
        },
      ]),
    ),
  ];
}
