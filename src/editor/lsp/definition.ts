/**
 * 跳转到定义：按住 ⌘/Ctrl 点击符号，或执行「Go to Declaration or Usages」动作。
 *
 * 定义位置由文件所属语言的语言服务器给出：请求经后端 `lsp_definition` 命令，
 * 由它同步文档、询问服务器并返回定义位置。打开第一个位置并把光标放到定义上。
 */
import { EditorSelection, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { openCodeLocation, whenAllSynced } from "@/editor/api";
import { call, commands, type Location } from "@/platform/ipc";
import { isNavigationGesture } from "@/platform/navigationModifier";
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
 * 询问语言服务器偏移量处符号的定义位置，并打开第一个定义。
 *
 * 请求前先把文档改动刷给后端：服务器按自己的文件副本作答，未保存的改动对它不可见。
 *
 * [参数] view：发起请求的编辑器；offset：符号在文档中的偏移量。
 * [返回] Promise<void>：请求与跳转结束；失败时在光标处给出提示。
 * 最近修改时间：2026-12-18 22:22:43 改为中文注释并补编号步骤。
 */
export async function gotoDefinition(view: EditorView, offset: number): Promise<void> {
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
    // 3. 打开第一个定义位置。
    await openLocation(locations[0]!);
  } catch (e) {
    // 4. 失败按既有 LSP 错误策略提示，取消错误静默。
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
 * ⌘/Ctrl 点击符号：请求它的定义并打开。
 *
 * 只有单独按住主修饰键才算跳转手势：另一平台的修饰键、⌥ 与 ⇧ 属于其它手势，
 * 普通点击保留默认行为。
 *
 * [参数] view：发生点击的编辑器；offset：点击处的文档偏移量。
 * [返回] boolean：是否拦下了这次点击（为真时不执行默认行为）。
 * 最近修改时间：2026-12-18 22:22:43 改为中文注释。
 */
export function navigateFromPointer(view: EditorView, offset: number): boolean {
  if (!isSymbolAt(view, offset)) return false;
  placeCaret(view, offset);
  void gotoDefinition(view, offset);
  return true;
}

/**
 * 编辑器扩展：按住修饰键点击符号时请求它的定义。
 *
 * [参数] 无。
 * [返回] Extension：处理修饰键点击的编辑器扩展。
 * 最近修改时间：2026-12-18 22:22:43 改为中文注释并补编号步骤。
 */
export function definitionExtension(): Extension {
  return EditorView.domEventHandlers({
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
  });
}
