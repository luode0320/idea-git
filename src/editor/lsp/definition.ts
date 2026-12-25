/**
 * 跳转到定义：按住 ⌘/Ctrl 点击符号，或执行「Go to Declaration or Usages」动作。
 *
 * 定义位置由文件所属语言的语言服务器给出：请求经后端 `lsp_definition` 命令，
 * 由它同步文档、询问服务器并返回定义位置。点在声明自身时改为弹出该符号的使用处，
 * 否则打开第一个位置并把光标放到定义上。
 */
import { EditorSelection, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { openCodeLocation, whenAllSynced } from "@/editor/api";
import { call, commands, type Location } from "@/platform/ipc";
import { isNavigationGesture, navigationModifierHeld, onNavigationModifier } from "@/platform/navigationModifier";
import { showUsagesPopup } from "@/editor/usages/usages";
import { docOf, reportLspError } from "./lsp";
import { offsetToPos } from "./positions";
import { showHint } from "./hint";

/**
 * 判断偏移量处是否落在符号上：光标所在位置有单词才算。
 * 点空白、括号或标点不算跳转请求。
 *
 * [参数] view：发生点击的编辑器；offset：文档偏移量。
 * [返回] boolean：偏移量处是符号时为真。
 * 最近修改时间：2026-12-18 22:22:43 补齐函数头并改为中文注释。
 */
function isSymbolAt(view: EditorView, offset: number): boolean {
  return !!view.state.wordAt(offset);
}

/**
 * 判断定义位置是否就是点击处自身：同文件且点击位置落在定义区间内，即点在声明上。
 *
 * [参数] path：点击所在文件；position：点击位置；location：语言服务器返回的定义位置。
 * [返回] boolean：定义位置就是点击处自身时为真。
 * 最近修改时间：2026-12-25 23:50:00 新增声明自身判定。
 */
function isDeclarationAt(path: string, position: { line: number; col: number }, location: Location): boolean {
  if (location.path !== path) return false;
  const { start, end } = location.range;
  const afterStart = position.line > start.line || (position.line === start.line && position.col >= start.col);
  const beforeEnd = position.line < end.line || (position.line === end.line && position.col < end.col);
  return afterStart && beforeEnd;
}

/**
 * 询问语言服务器偏移量处符号的定义位置：点在声明自身时弹出使用处，否则打开第一个定义。
 *
 * 请求前先把文档改动刷给后端：服务器按自己的文件副本作答，未保存的改动对它不可见。
 *
 * [参数] view：发起请求的编辑器；offset：符号在文档中的偏移量。
 * [返回] Promise<void>：请求与跳转或弹窗结束；失败时在光标处给出提示。
 * 最近修改时间：2026-12-25 23:50:00 声明自身改弹使用处弹窗。
 */
export async function gotoDeclarationOrUsages(view: EditorView, offset: number): Promise<void> {
  const doc = docOf(view);
  if (!doc) return;
  const position = offsetToPos(view.state.doc, offset);
  try {
    // 1. 等待文档同步完成，再把定义请求交给语言服务器。
    await whenAllSynced();
    const locations = await call(commands.lspDefinition(doc.path, position));
    // 2. 没有定义位置时给出提示，不打开文件。
    if (!locations.length) {
      showHint(view, "Cannot find declaration to go to");
      return;
    }
    // 3. 定义正是点击处自身（点在声明上）时改为弹出使用处。
    if (isDeclarationAt(doc.path, position, locations[0]!)) {
      await showUsagesPopup(view);
      return;
    }
    // 4. 打开第一个定义位置。
    await openLocation(locations[0]!);
  } catch (e) {
    // 5. 失败按既有 LSP 错误策略提示，取消错误静默。
    reportLspError(view, e, true);
  }
}

/**
 * 打开定义位置：切到它所在文件，把光标放到定义所在行与列。
 *
 * [参数] location：语言服务器给出的定义位置。
 * [返回] Promise<void>：文件打开并定位完成。
 * 最近修改时间：2026-12-18 22:22:43 改为中文注释。
 */
async function openLocation(location: Location): Promise<void> {
  await openCodeLocation(location.path, { line: location.range.start.line, col: location.range.start.col });
}

/**
 * 把光标放到点击位置：跳转点击先落光标，让请求针对用户指向的符号而非旧选区。
 *
 * [参数] view：发生点击的编辑器；offset：点击处的文档偏移量。
 * [返回] 无。
 * 最近修改时间：2026-12-18 22:22:43 补齐函数头并改为中文注释。
 */
function placeCaret(view: EditorView, offset: number) {
  view.dispatch({ selection: EditorSelection.cursor(offset), userEvent: "select.pointer" });
}

/**
 * ⌘/Ctrl 点击符号：请求它的定义并打开；点在声明自身时弹出使用处。
 *
 * 只有单独按住主修饰键才算跳转手势：另一平台的修饰键、⌥ 与 ⇧ 属于其它手势，
 * 普通点击保留默认行为。
 *
 * [参数] view：发生点击的编辑器；offset：点击处的文档偏移量。
 * [返回] boolean：是否拦下了这次点击（为真时不执行默认行为）。
 * 最近修改时间：2026-12-25 23:50:00 改为交给跳转或使用处入口。
 */
export function navigateFromPointer(view: EditorView, offset: number): boolean {
  if (!isSymbolAt(view, offset)) return false;
  placeCaret(view, offset);
  void gotoDeclarationOrUsages(view, offset);
  return true;
}

/** 悬停高亮复用的链接样式类，定义在主题模块里。 */
const HOVER_LINK_MARK = Decoration.mark({ class: "cm-lsp-link" });

/** 悬停链接范围：文档偏移区间，空表示不显示。 */
type HoverRange = { from: number; to: number } | null;

/** 设置或清除悬停链接范围的状态效果。 */
const setHoverRange = StateEffect.define<HoverRange>();

/**
 * 悬停链接范围字段：装饰由字段提供，字段变化随视图更新重新渲染。
 * 文档变更时清空，避免旧偏移指向错误位置。
 */
const hoverRangeField = StateField.define<HoverRange>({
  create: () => null,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setHoverRange)) return e.value;
    return tr.docChanged ? null : value;
  },
  provide: (f) =>
    EditorView.decorations.from(f, (range) =>
      range ? Decoration.set([HOVER_LINK_MARK.range(range.from, range.to)]) : Decoration.none,
    ),
});

/**
 * 悬停高亮插件：按住导航修饰键且指针停在符号上时，给该符号附加链接下划线。
 *
 * 指针位置由内容区的移动与离开事件更新；修饰键状态来自平台窗口级监听，
 * 所以指针静止时按下或松开修饰键也会立即刷新。文档变更时清空，避免旧偏移残留。
 *
 * [参数] 无。
 * [返回] Extension：提供悬停链接装饰的视图插件。
 * 最近修改时间：2026-12-19 23:30:00 新增悬停符号下划线装饰插件。
 */
function hoverLink(): Extension {
  return ViewPlugin.fromClass(
    class {
      private offset: number | null = null;
      private readonly unsubscribe: () => void;

      constructor(private readonly view: EditorView) {
        this.unsubscribe = onNavigationModifier(() => this.refresh());
      }

      update(update: ViewUpdate) {
        if (!update.docChanged) return;
        this.offset = null;
        this.refresh();
      }

      destroy() {
        this.unsubscribe();
      }

      /** 指针移到内容区时记录文档偏移并刷新装饰。 */
      move(event: MouseEvent) {
        this.offset = this.view.posAtCoords({ x: event.clientX, y: event.clientY }, false);
        this.refresh();
      }

      /** 指针离开内容区时清空偏移与装饰。 */
      leave() {
        this.offset = null;
        this.refresh();
      }

      /** 按当前修饰键状态与指针偏移重算装饰。 */
      refresh() {
        // 1. 未按住修饰键或指针不在文档上时不显示下划线。
        const word = navigationModifierHeld() && this.offset != null ? this.view.state.wordAt(this.offset) : null;
        // 2. 命中符号时给整个符号加既有链接样式，否则清空。
        const next: HoverRange = word ? { from: word.from, to: word.to } : null;
        if (sameRange(this.view.state.field(hoverRangeField, false), next)) return;
        this.view.dispatch({ effects: setHoverRange.of(next) });
      }
    },
    {
      eventHandlers: {
        mousemove(event) {
          this.move(event);
        },
        mouseleave() {
          this.leave();
        },
      },
    },
  );
}

/**
 * 判断两个悬停链接范围是否相同，避免重复派发。
 *
 * [参数] a：当前范围；b：下一范围。
 * [返回] boolean：范围相同时为真。
 * 最近修改时间：2026-12-19 23:30:00 新增悬停链接范围比较。
 */
function sameRange(a: HoverRange | undefined, b: HoverRange): boolean {
  if (!a || !b) return a === b || (!a && !b);
  return a.from === b.from && a.to === b.to;
}

/**
 * 编辑器扩展：按住修饰键悬停符号时显示链接下划线，点击符号时请求它的定义。
 *
 * [参数] 无。
 * [返回] Extension：处理修饰键点击与悬停高亮的编辑器扩展。
 * 最近修改时间：2026-12-19 23:30:00 追加悬停链接装饰插件并保留点击跳转处理器。
 */
export function definitionExtension(): Extension {
  return [
    EditorView.domEventHandlers({
      mousedown(event, view) {
        // 1. 只处理左键加主修饰键的点击。
        if (event.button !== 0) return false;
        if (!isNavigationGesture(event)) return false;
        // 2. 取点击处的文档偏移量。
        const offset = view.posAtCoords({ x: event.clientX, y: event.clientY }, false);
        if (offset == null) return false;
        // 3. 命中符号则拦下默认行为。
        if (!navigateFromPointer(view, offset)) return false;
        event.preventDefault();
        return true;
      },
    }),
    hoverRangeField,
    hoverLink(),
  ];
}
