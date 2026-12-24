import { clearLineTokens } from "@/editor/lineTokens";

export { releasePreview, takePreview } from "../common/preview";

/** 清空预览使用的语法着色缓存（Find in Files 每次重新搜索或替换后调用）。 */
export function clearPreviewCache() {
  clearLineTokens();
}
