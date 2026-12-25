/**
 * Show Usages 弹窗的尺寸计算，对应 IDEA 的 ShowUsagesAction.calcMaxWidth、
 * getPreferredBounds 与 ShowUsagesTable.MAX_COLUMN_WIDTH。纯函数便于不经布局校验边界。
 */

/** 非末列测量宽度的上限（ShowUsagesTable.MAX_COLUMN_WIDTH）。 */
export const MAX_COLUMN_WIDTH = 500;
/** 行数上限：带代码预览 20 行，不带预览 30 行。 */
export const MAX_VISIBLE_ROWS = 30;
export const MAX_VISIBLE_ROWS_WITH_PREVIEW = 20;
/** 弹窗与屏幕边缘保留的间距。 */
export const SCREEN_PADDING = 6;

/** 最多显示的行数：不超过上限与结果总行数。 */
export function visibleRowCount(modelRows: number, showCodePreview: boolean): number {
  return Math.min(showCodePreview ? MAX_VISIBLE_ROWS_WITH_PREVIEW : MAX_VISIBLE_ROWS, modelRows);
}

/**
 * 测量列宽：除末列外取历史最大值并按上限截断，末列可继续增长。
 *
 * [参数] previous：之前测得的列宽；measured：本次测得的列宽。
 * [返回] number[]：累计后的列宽。
 */
export function calcColumnWidths(previous: readonly number[], measured: readonly number[]): number[] {
  return measured.map((value, index) =>
    Math.max(previous[index] ?? 0, index === measured.length - 1 ? value : Math.min(MAX_COLUMN_WIDTH, value)),
  );
}

/** 把宽度裁到视口内并保留左右间距。 */
export function fitWidth(width: number, viewportWidth: number): number {
  return Math.min(width, Math.max(1, viewportWidth - 2 * SCREEN_PADDING));
}

/** getPreferredBounds 的入参。 */
export interface PreferredBoundsParams {
  visibleRows: number;
  modelRows: number;
  rowHeight: number;
  /** 行区之外的全部高度：标题、提示、边框与分隔。 */
  minHeight: number;
  /** 行区上下内边距；所有行放得下时补上。 */
  rowPadding: number;
  availableHeight: number;
}

/**
 * 计算弹窗高度：最多显示 visibleRows 行，滚动时保留半行提示，超出屏幕时按整行对齐裁切。
 *
 * [参数] params：行数、行高、固定高度与可用高度。
 * [返回] 高度与最终显示的行数。
 */
export function getPreferredBounds({
  visibleRows,
  modelRows,
  rowHeight,
  minHeight,
  rowPadding,
  availableHeight,
}: PreferredBoundsParams): { height: number; rows: number } {
  const space = visibleRows < modelRows ? rowHeight / 2 : 0;
  let height = visibleRows * rowHeight + minHeight + space;
  if (space === 0 && visibleRows === modelRows) height += rowPadding;
  if (height <= availableHeight) return { height, rows: visibleRows };
  const fittedMinHeight = minHeight + (space === 0 ? rowHeight / 2 : space);
  const rows = Math.max(1, Math.floor((availableHeight - fittedMinHeight) / rowHeight));
  return { height: rows * rowHeight + fittedMinHeight, rows };
}
